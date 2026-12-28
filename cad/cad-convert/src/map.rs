//! A history as a Workpiece part, built as it is made: what a feature
//! picks is looked for in the part as the features before it left it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::{Context, bail};
use workpiece_core::math::{Axis, Point2, Point3};
use workpiece_core::world::topo::{EdgeId, FaceId};
use workpiece_core::world::{AreaPick, DatumPlane, ORIGIN, Profile};
use workpiece_core::{Measure, Pose, Reference, Source, World};
use workpiece_ops_blend::{Chamfer, ChamferArgs, Fillet, FilletArgs};
use workpiece_ops_bodies::{
    Along, CombineArgs, CombineBodies, DeleteBody, DeleteBodyArgs, Mirror, MirrorArgs, Motion,
    Pattern, PatternArgs, Repeat, Split, SplitArgs, Transform, TransformArgs,
};
use workpiece_ops_datum::{AddFrame, AddFrameArgs};
use workpiece_ops_faces::{Shell, ShellArgs};
use workpiece_ops_features::{Hole, HoleArgs, HoleKind, HolePlace, ThreadEnd};
use workpiece_ops_sketch::{Kind, Sketch, SketchAxis};
use workpiece_ops_sweep::{Extent, Extrude, ExtrudeArgs, Revolve, RevolveArgs};
use workpiece_part::{AnyOperation, Cancel, Engine, Part, Workspace};

use crate::history::{
    Area, Areas, Bevel, BodyPick, Deep, Drill, EdgeAt, EdgePick, End, FaceName, FacePart, FacePick,
    Feature, Head, History, Op, Places, Reach, Row, Swept, V3, What,
};
use crate::sketch;

/// How near an edge has to be to the one picked to be it (mm).
const NEAR: f64 = 1e-4;
/// The part's name while it is made.
const HERE: &str = "part.wpc";

/// What became of a feature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fate {
    /// Steps of the part do what it does.
    Mapped,
    /// Nothing of the part needs it.
    NotNeeded,
    /// It is suppressed in the source, and left out.
    LeftOut,
    /// Its result is in the imported shape only.
    Frozen,
}

impl Fate {
    /// Its name in the report.
    pub fn name(&self) -> &'static str {
        match self {
            Fate::Mapped => "mapped",
            Fate::NotNeeded => "not_needed",
            Fate::LeftOut => "left_out",
            Fate::Frozen => "frozen",
        }
    }
}

/// What became of one feature, and why.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// Its id in the source.
    pub id: String,
    /// Its name in the source.
    pub name: String,
    /// Its kind in the source.
    pub kind: String,
    /// What became of it.
    pub fate: Fate,
    /// The steps made of it.
    pub steps: Vec<String>,
    /// Why, where there is something to say.
    pub notes: Vec<String>,
}

/// A part made of a history.
pub struct Mapped {
    /// The part.
    pub part: Part,
    /// What it builds to.
    pub world: Arc<World>,
    /// What became of each feature.
    pub outcomes: Vec<Outcome>,
    /// Why the part is not the whole design, if it is not.
    pub stopped: Option<String>,
    /// What the file does not say and was taken for granted, if there is
    /// such: only the finished shape can tell whether it is so.
    pub doubt: Option<String>,
}

/// A sketch already drawn.
struct Drawn {
    step: String,
    curves: BTreeMap<String, workpiece_ops_sketch::Id>,
}

struct Maker<'a> {
    history: &'a History,
    engine: Engine,
    part: Part,
    world: Arc<World>,
    taken: BTreeSet<String>,
    sketches: BTreeMap<String, Drawn>,
    /// The frames added so far.
    frames: Vec<(String, Pose)>,
    /// The features that made bodies or changed them, in order, and the
    /// steps that do it.
    made: Vec<(String, Vec<String>)>,
    doubt: Option<String>,
}

/// Makes a part of `history`.
pub fn part(history: &History) -> anyhow::Result<Mapped> {
    let mut maker = Maker {
        history,
        engine: Engine::inline(),
        part: Part::default(),
        world: Arc::new(World::new()),
        taken: BTreeSet::from([ORIGIN.to_owned()]),
        sketches: BTreeMap::new(),
        frames: Vec::new(),
        made: Vec::new(),
        doubt: None,
    };
    maker.world = maker.build(&maker.part)?;
    let mut outcomes = Vec::new();
    let mut stopped: Option<String> = None;
    for f in &history.features {
        let mut outcome = Outcome {
            id: f.id.clone(),
            name: f.name.clone(),
            kind: f.kind.clone(),
            fate: Fate::Mapped,
            steps: Vec::new(),
            notes: Vec::new(),
        };
        let draws = matches!(f.what, Ok(What::Sketch(_)));
        if f.suppressed {
            outcome.fate = Fate::LeftOut;
        } else if let Ok(What::Says(what)) = &f.what {
            outcome.fate = Fate::LeftOut;
            outcome.notes.push(format!("{what}: it changes no shape"));
        } else if matches!(f.what, Ok(What::Datum)) {
            outcome.fate = Fate::NotNeeded;
            let note = "what is built on it keeps its place, but does not follow it";
            outcome.notes.push(note.to_owned());
        } else if let (Some(why), false) = (&stopped, draws) {
            outcome.fate = Fate::Frozen;
            outcome.notes.push(format!("after {why}"));
        } else {
            let before = (maker.part.program.len(), maker.frames.len());
            match maker.feature(f) {
                Ok(notes) => {
                    let made = maker.part.program[before.0..].iter();
                    outcome.steps = made.map(|s| s.id().to_owned()).collect();
                    outcome.notes = notes;
                    if !draws {
                        maker.made.push((f.id.clone(), outcome.steps.clone()));
                    }
                }
                Err(e) => {
                    maker.part.program.truncate(before.0);
                    maker.frames.truncate(before.1);
                    outcome.fate = Fate::Frozen;
                    outcome.notes.push(format!("{e:#}"));
                    // (A sketch that cannot be drawn stops only what is
                    // made of it.)
                    if !draws {
                        stopped = Some(format!("{:?}: {e:#}", f.name));
                    }
                }
            }
        }
        outcomes.push(outcome);
    }
    Ok(Mapped {
        part: maker.part,
        world: maker.world,
        outcomes,
        stopped,
        doubt: maker.doubt,
    })
}

/// Builds `part`, and gives what it builds to.
pub fn build(part: &Part) -> anyhow::Result<Arc<World>> {
    build_with(&Engine::inline(), part)
}

fn build_with(engine: &Engine, part: &Part) -> anyhow::Result<Arc<World>> {
    let parts = BTreeMap::from([(HERE.to_owned(), part.clone())]);
    let workspace = Arc::new(Workspace::new(parts));
    let built = engine.build(&workspace, HERE, None, &|_| true, &Cancel::new())?;
    Ok(built.world)
}

fn p3(v: V3) -> Point3 {
    Point3::from_array(v)
}

fn combine(op: Op) -> workpiece_shape::bodies::Combine {
    use workpiece_shape::bodies::Combine;
    match op {
        Op::New => Combine::NewBody,
        Op::Join => Combine::Join,
        Op::Cut => Combine::Cut,
        Op::Intersect => Combine::Intersect,
    }
}

/// What a pattern or a mirror does again.
#[derive(Clone)]
enum Again {
    /// What the steps did that made these faces.
    Features(Vec<Source>),
    /// These bodies, each copy one with its body or not.
    Bodies(Vec<Source>, bool),
}

impl Again {
    fn of(&self) -> Repeat {
        match self {
            Again::Features(_) => Repeat::Features,
            Again::Bodies(..) => Repeat::Bodies,
        }
    }

    fn features<T>(&self) -> Vec<Reference<T>> {
        match self {
            Again::Features(faces) => Reference::each(faces.clone()),
            Again::Bodies(..) => Vec::new(),
        }
    }

    fn bodies<T>(&self) -> Vec<Reference<T>> {
        match self {
            Again::Features(_) => Vec::new(),
            Again::Bodies(bodies, _) => Reference::each(bodies.clone()),
        }
    }

    /// What becomes of copies of bodies.
    fn becomes(&self) -> workpiece_shape::bodies::Combine {
        use workpiece_shape::bodies::Combine;
        match self {
            Again::Bodies(_, true) => Combine::Join,
            _ => Combine::NewBody,
        }
    }
}

impl Maker<'_> {
    fn build(&self, part: &Part) -> anyhow::Result<Arc<World>> {
        build_with(&self.engine, part)
    }

    /// Adds a step, and builds the part with it.
    fn step(&mut self, step: impl Into<AnyOperation>) -> anyhow::Result<()> {
        self.part.program.push(step.into());
        self.world = self.build(&self.part).inspect_err(|_| {
            self.part.program.pop();
        })?;
        Ok(())
    }

    /// An id for a step, after what the source calls it.
    fn id(&mut self, name: &str) -> String {
        let mut slug = String::new();
        for c in name.chars() {
            match c {
                c if c.is_ascii_alphanumeric() => slug.push(c.to_ascii_lowercase()),
                _ if slug.is_empty() || slug.ends_with('_') => {}
                _ => slug.push('_'),
            }
        }
        let slug = slug.trim_end_matches('_');
        let slug = if slug.is_empty() { "step" } else { slug };
        let mut id = slug.to_owned();
        let mut n = 2;
        while !self.taken.insert(id.clone()) {
            id = format!("{slug}_{n}");
            n += 1;
        }
        id
    }

    /// The plane with this pose: one of the origin's or of a frame's
    /// there is, else a new frame's.
    fn plane(&mut self, pose: Pose, name: &str) -> anyhow::Result<Reference<DatumPlane>> {
        let wanted = DatumPlane::from_pose(pose)?;
        let frames = self.frames.iter().map(|(name, _)| name.as_str());
        let there = std::iter::once(ORIGIN).chain(frames).find_map(|frame| {
            [Axis::Z, Axis::X, Axis::Y].into_iter().find_map(|axis| {
                let plane = Reference::new(Source::FrameAxis {
                    frame: frame.to_owned(),
                    axis,
                });
                let found: DatumPlane = self.world.resolve(&plane).ok()?;
                same(&found, &wanted).then_some(plane)
            })
        });
        if let Some(plane) = there {
            return Ok(plane);
        }
        let frame = self.frame(pose, name)?;
        Ok(Reference::new(Source::FrameAxis {
            frame,
            axis: Axis::Z,
        }))
    }

    fn frame(&mut self, pose: Pose, name: &str) -> anyhow::Result<String> {
        let id = self.id(&format!("{name}_frame"));
        self.step(AddFrame {
            id: id.clone(),
            args: AddFrameArgs {
                pose,
                ..AddFrameArgs::default()
            },
        })?;
        self.frames.push((id.clone(), pose));
        Ok(id)
    }

    /// Makes the steps of `f`: what there is to say of them.
    fn feature(&mut self, f: &Feature) -> anyhow::Result<Vec<String>> {
        let what = f.what.as_ref();
        match what.map_err(|e| anyhow::anyhow!("not supported yet: {e}"))? {
            What::Datum | What::Says(_) => Ok(Vec::new()),
            What::Sketch(id) => self.sketch(id, &f.name),
            What::Block {
                origin,
                x,
                y,
                size,
                op,
            } => {
                let pose = Pose::from_axes(p3(*origin), p3(*x), p3(*y));
                self.block(pose, *size, *op, &f.name)?;
                Ok(Vec::new())
            }
            What::Extrude { profile, reach, op } => {
                let mut args = self.reached(reach, &f.name)?;
                match profile {
                    Swept::Areas(areas) => {
                        let (sketch, areas) = self.areas(areas)?;
                        args.sketch = Some(sketch::profile(&sketch).into());
                        args.areas = areas;
                    }
                    Swept::Face(face) => {
                        args.curves = vec![Source::Topology(self.face(face)?).into()];
                    }
                }
                let id = self.id(&f.name);
                args.combine = combine(*op);
                self.step(Extrude { id, args })?;
                Ok(Vec::new())
            }
            What::Revolve {
                profile,
                origin,
                direction,
                angle,
                symmetric,
                op,
            } => {
                let (sketch, areas) = self.areas(profile)?;
                let axis = self.axis(*origin, *direction, &f.name)?;
                let id = self.id(&f.name);
                self.step(Revolve {
                    id,
                    args: RevolveArgs {
                        sketch: Some(sketch::profile(&sketch).into()),
                        areas,
                        axis: Some(axis.into()),
                        angle: Measure::new(tidy(angle.abs().to_degrees())),
                        flip: *angle < 0.0,
                        symmetric: *symmetric,
                        combine: combine(*op),
                        ..RevolveArgs::default()
                    },
                })?;
                Ok(Vec::new())
            }
            What::Fillet { edges, radius } => {
                let edges = self.edges(edges)?;
                let id = self.id(&f.name);
                self.step(Fillet {
                    id,
                    args: FilletArgs {
                        edges: Reference::each(edges),
                        size: Measure::new(*radius),
                        ..FilletArgs::default()
                    },
                })?;
                Ok(Vec::new())
            }
            What::Chamfer { edges: picks, cut } => {
                let edges = self.edges(picks)?;
                let mut args = ChamferArgs::default();
                match cut {
                    Bevel::Equal(distance) => args.distance = Measure::new(*distance),
                    Bevel::Two(first, second) => {
                        args.distance = Measure::new(*first);
                        args.second = Measure::new(*second);
                        args.two = true;
                        args.flip = self.second(picks, &edges)?;
                        let doubt = || format!("which side {:?} is measured on", f.name);
                        self.doubt.get_or_insert_with(doubt);
                    }
                    // (As far across both, whichever of them it is said
                    // of, where they stand square to each other.)
                    Bevel::Angled(distance, angle) => {
                        args.distance = Measure::new(*distance);
                        let half = (angle - std::f64::consts::FRAC_PI_4).abs() < 1e-6;
                        if !(half && self.square(&edges)) {
                            args.two = true;
                            args.by_angle = true;
                            args.angle = Measure::new(tidy(angle.to_degrees()));
                            args.flip = self.second(picks, &edges)?;
                            let doubt = || format!("which side {:?} is measured on", f.name);
                            self.doubt.get_or_insert_with(doubt);
                        }
                    }
                }
                args.edges = Reference::each(edges);
                let id = self.id(&f.name);
                self.step(Chamfer { id, args })?;
                Ok(Vec::new())
            }
            What::Hole {
                sketch,
                face,
                drill,
            } => self.hole(sketch, face.as_ref(), drill, &f.name),
            What::Repeat { features, places } => {
                for faces in self.groups(features)? {
                    self.repeat(&Again::Features(faces), places, &f.name)?;
                }
                Ok(Vec::new())
            }
            What::RepeatBodies {
                bodies,
                places,
                join,
            } => {
                let bodies = self.bodies(bodies)?;
                self.repeat(&Again::Bodies(bodies, *join), places, &f.name)?;
                Ok(Vec::new())
            }
            What::Combine { target, tools, op } => {
                let target = self.body(target)?;
                let tools = self.bodies(tools)?;
                for tool in tools {
                    // (What was one body with it before needs nothing.)
                    if tool == target {
                        continue;
                    }
                    let id = self.id(&f.name);
                    self.step(CombineBodies {
                        id,
                        args: CombineArgs {
                            target: Some(target.clone().into()),
                            how: combine(*op),
                            tool: Some(tool.into()),
                        },
                    })?;
                }
                Ok(Vec::new())
            }
            What::Split {
                bodies,
                origin,
                normal,
            } => {
                let bodies = self.bodies(bodies)?;
                let plane = self.flat_plane(*origin, *normal, &f.name)?;
                let id = self.id(&f.name);
                self.step(Split {
                    id,
                    args: SplitArgs {
                        target: workpiece_core::Targets(Reference::each(bodies)),
                        by: vec![Reference::new(plane.source)],
                        ..SplitArgs::default()
                    },
                })?;
                Ok(Vec::new())
            }
            What::Move {
                bodies,
                turn,
                by,
                copy,
            } => {
                for body in self.bodies(bodies)? {
                    self.carry(body, turn.as_ref(), *by, *copy, &f.name)?;
                }
                Ok(Vec::new())
            }
            What::Delete(bodies) => {
                let bodies = self.bodies(bodies)?;
                let id = self.id(&f.name);
                self.step(DeleteBody {
                    id,
                    args: DeleteBodyArgs {
                        bodies: Reference::each(bodies),
                    },
                })?;
                Ok(Vec::new())
            }
            What::Shell { open, thickness } => {
                let open = open.iter().map(|f| Ok(Source::Topology(self.face(f)?)));
                let faces = Reference::each(open.collect::<anyhow::Result<Vec<_>>>()?);
                let id = self.id(&f.name);
                self.step(Shell {
                    id,
                    args: ShellArgs {
                        faces,
                        thickness: Measure::new(*thickness),
                    },
                })?;
                Ok(Vec::new())
            }
        }
    }

    fn hole(
        &mut self,
        sketch: &str,
        face: Option<&FacePick>,
        drill: &Drill,
        name: &str,
    ) -> anyhow::Result<Vec<String>> {
        let drawn = self.sketches.get(sketch);
        let step = &drawn.context("its sketch could not be drawn")?.step;
        let profile = self.world.profiles.get(step);
        let plane = profile.context("its sketch has no points")?.plane;
        let mut args = HoleArgs {
            place: HolePlace::Sketch,
            sketch: Some(sketch::profile(step).into()),
            diameter: Measure::new(tidy(drill.diameter)),
            point: Measure::new(drill.point.map_or(180.0, |a| tidy(a.to_degrees()))),
            ..HoleArgs::default()
        };
        // Into the flat face the sketch is on: which way that is shows by
        // the face.
        let flat = self.flat_at(&plane);
        args.face = match (flat.as_slice(), face.map(|f| self.face(f))) {
            ([one], _) => Some(one.clone()),
            (_, Some(Ok(face))) => Some(Reference::new(Source::Topology(face))),
            _ => None,
        };
        // (From a plane inside the part, it goes the way of the plane's
        // normal, as far as the files at hand show.)
        if args.face.is_none() {
            args.flip = true;
            let doubt = || format!("which way {name:?} goes is not said");
            self.doubt.get_or_insert_with(doubt);
        }
        match &drill.end {
            Deep::By(deep) => {
                args.extent = Extent::Distance;
                args.depth = Measure::new(tidy(*deep));
            }
            Deep::To(End::Through) => args.extent = Extent::ThroughAll,
            Deep::To(End::Next) => args.extent = Extent::ToNext,
            Deep::To(End::Face(face)) => {
                args.extent = Extent::ToFace;
                args.up_to = Some(Reference::new(Source::Topology(self.face(face)?)));
            }
            Deep::To(End::Plane { origin, normal }) => {
                args.extent = Extent::ToFace;
                args.up_to = Some(self.flat_plane(*origin, *normal, name)?);
            }
        }
        match drill.head {
            Head::Plain => {}
            Head::Counterbore(diameter, depth) => {
                args.kind = HoleKind::Counterbore;
                args.head = Measure::new(tidy(diameter));
                args.head_depth = Measure::new(tidy(depth));
            }
            Head::Countersink(diameter, angle) => {
                args.kind = HoleKind::Countersink;
                args.head = Measure::new(tidy(diameter));
                args.head_angle = Measure::new(tidy(angle.to_degrees()));
            }
        }
        let mut notes = Vec::new();
        if let Some(thread) = &drill.thread {
            // (A tapped hole is as wide as its thread less the pitch: one
            // that is not stays a plain one.)
            let size = metric(&thread.name).filter(|(diameter, pitch)| {
                args.kind == HoleKind::Simple && (diameter - pitch - drill.diameter).abs() < 1e-6
            });
            let through = matches!(args.extent, Extent::ThroughAll | Extent::ToNext);
            match size {
                Some((diameter, pitch)) if through || thread.depth.is_some() => {
                    args.kind = HoleKind::Tapped;
                    args.diameter = Measure::new(diameter);
                    args.pitch = Measure::new(pitch);
                    match thread.depth {
                        Some(depth) => args.thread_depth = Some(Measure::new(tidy(depth))),
                        None => args.thread_end = ThreadEnd::Through,
                    }
                }
                _ => notes.push(format!("its thread {} is left out", thread.name)),
            }
        }
        let id = self.id(name);
        // (One that breaks out at a side is a milled one here.)
        let milled = HoleArgs {
            milled: true,
            ..args.clone()
        };
        let drilled = self.step(Hole {
            id: id.clone(),
            args,
        });
        if let Err(e) = drilled {
            self.step(Hole { id, args: milled }).map_err(|_| e)?;
        }
        Ok(notes)
    }

    /// The flat faces in `plane`, one for each way out of the body there.
    fn flat_at(&self, plane: &DatumPlane) -> Vec<Reference<DatumPlane>> {
        let topo = &self.world.topo;
        let mut found: Vec<(Point3, Reference<DatumPlane>)> = Vec::new();
        for (id, _) in topo.faces().iter() {
            let Some(name) = topo.name_of(id) else {
                continue;
            };
            let face = Reference::new(Source::Topology(name.to_owned()));
            let Ok(flat) = self.world.resolve::<DatumPlane>(&face) else {
                continue;
            };
            let way = flat.normal();
            let there = way.cross(plane.normal()).length() < 1e-7
                && (flat.origin() - plane.origin()).dot(way).abs() < 1e-6;
            if there && found.iter().all(|(w, _)| w.dot(way) < 0.0) {
                found.push((way, face));
            }
        }
        found.into_iter().map(|(_, face)| face).collect()
    }

    fn flat_plane(
        &mut self,
        origin: V3,
        normal: V3,
        name: &str,
    ) -> anyhow::Result<Reference<DatumPlane>> {
        let z = p3(normal).try_normalize();
        let z = z.context("a plane without a normal")?;
        let x = z.any_orthonormal_vector();
        self.plane(Pose::from_axes(p3(origin), x, z.cross(x)), name)
    }

    /// A face of each of the steps of `features`: those made one right
    /// after another together, as a pattern does with them all that is
    /// between them too.
    fn groups(&self, features: &[String]) -> anyhow::Result<Vec<Vec<Source>>> {
        let mut at = BTreeSet::new();
        for id in features {
            let k = self.made.iter().position(|(own, _)| own == id);
            at.insert(k.context("what is repeated was not made")?);
        }
        let mut groups: Vec<Vec<Source>> = Vec::new();
        let mut last = None;
        for k in at {
            if last.is_none_or(|last| last + 1 != k) {
                groups.push(Vec::new());
            }
            last = Some(k);
            for step in &self.made[k].1 {
                let mut program = self.part.program.iter();
                let kind = program.find(|s| s.id() == step).map(|s| s.kind());
                if matches!(kind, Some("Sketch" | "AddFrame") | None) {
                    continue;
                }
                let named = self.faces_of(step, |_| true);
                let face = named.first().and_then(|&f| self.world.topo.name_of(f));
                let face = face.with_context(|| format!("no face of {step} is left"))?;
                if let Some(group) = groups.last_mut() {
                    group.push(Source::Topology(face.to_owned()));
                }
            }
        }
        groups.retain(|g| !g.is_empty());
        anyhow::ensure!(!groups.is_empty(), "nothing to repeat");
        Ok(groups)
    }

    /// `body` (or a copy of it) turned about an axis, and moved then.
    fn carry(
        &mut self,
        mut body: Source,
        turn: Option<&(V3, V3, f64)>,
        by: V3,
        mut copy: bool,
        name: &str,
    ) -> anyhow::Result<()> {
        let mut steps = Vec::new();
        if let Some((origin, direction, angle)) = turn {
            steps.push(TransformArgs {
                motion: Motion::Rotate,
                axis: Some(self.axis(*origin, *direction, name)?.into()),
                angle: Measure::new(tidy(angle.to_degrees())),
                ..TransformArgs::default()
            });
        }
        if by.iter().any(|v| v.abs() > 1e-9) || steps.is_empty() {
            steps.push(TransformArgs {
                motion: Motion::Move,
                by: by.map(|v| Measure::new(tidy(v))),
                ..TransformArgs::default()
            });
        }
        for mut args in steps {
            let id = self.id(name);
            args.body = Some(body.clone().into());
            args.copy = copy;
            self.step(Transform {
                id: id.clone(),
                args,
            })?;
            if copy {
                (body, copy) = (Source::Topology(id), false);
            }
        }
        Ok(())
    }

    /// The bodies of the part as it is that `picked` pick, each once.
    fn bodies(&self, picked: &[BodyPick]) -> anyhow::Result<Vec<Source>> {
        let mut found = Vec::new();
        for pick in picked {
            let body = self.body(pick)?;
            if !found.contains(&body) {
                found.push(body);
            }
        }
        Ok(found)
    }

    /// The body of the part as it is that `pick` picks: the only one
    /// there is, or the one with the most of its edges.
    fn body(&self, pick: &BodyPick) -> anyhow::Result<Source> {
        let topo = &self.world.topo;
        let all = workpiece_shape::bodies::solids(topo);
        if let [(_, name)] = all.as_slice() {
            return Ok(Source::Topology(name.clone()));
        }
        anyhow::ensure!(
            !pick.edges.is_empty(),
            "the file does not say which body is picked"
        );
        // (A few of its edges tell it from the others.)
        let every = pick.edges.len().div_ceil(40);
        let picked = pick.edges.iter().step_by(every);
        let places: Vec<Vec<EdgeId>> = picked.map(|e| self.edges_at(e)).collect();
        let mut found: Vec<(usize, &String)> = Vec::new();
        for (id, name) in &all {
            let faces = topo.body_faces(*id).unwrap_or_default();
            let own: BTreeSet<EdgeId> = faces.into_iter().flat_map(|f| self.round(f)).collect();
            let has = |e: &&Vec<EdgeId>| e.iter().any(|e| own.contains(e));
            found.push((places.iter().filter(has).count(), name));
        }
        found.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
        match found.as_slice() {
            [(n, name), (next, _), ..] if n > next => Ok(Source::Topology((*name).clone())),
            [] => bail!("there is no body"),
            _ => bail!("a picked body is not found in the part"),
        }
    }

    fn repeat(&mut self, again: &Again, places: &Places, name: &str) -> anyhow::Result<()> {
        match places {
            Places::Mirror { origin, normal } => {
                let plane = self.flat_plane(*origin, *normal, name)?;
                let id = self.id(name);
                self.step(Mirror {
                    id,
                    args: MirrorArgs {
                        of: again.of(),
                        features: again.features(),
                        bodies: again.bodies(),
                        plane: Some(plane),
                        combine: again.becomes(),
                    },
                })
            }
            Places::Circle {
                origin,
                direction,
                count,
                apart,
            } => {
                let whole = 360.0;
                let (back, angle) = match apart {
                    None => (false, whole),
                    Some(a) => {
                        let each = a.abs().to_degrees();
                        let all = each * *count as f64;
                        if (all - whole).abs() < 1e-6 {
                            (*a < 0.0, whole)
                        } else {
                            let spread = tidy(each * count.saturating_sub(1) as f64);
                            anyhow::ensure!(
                                spread < whole,
                                "not supported yet: a pattern more than once around"
                            );
                            (*a < 0.0, spread)
                        }
                    }
                };
                let direction = if back {
                    direction.map(|v| -v)
                } else {
                    *direction
                };
                let axis = self.axis(*origin, direction, name)?;
                let id = self.id(name);
                self.step(Pattern {
                    id,
                    args: PatternArgs {
                        of: again.of(),
                        features: again.features(),
                        bodies: again.bodies(),
                        combine: again.becomes(),
                        along: Along::Circle,
                        axis: Some(axis.into()),
                        count: *count,
                        angle: Measure::new(angle),
                        ..PatternArgs::default()
                    },
                })
            }
            Places::Rows {
                first,
                second,
                only_first,
            } => {
                let row = self.row(again, first, name)?;
                let Some(second) = second else { return Ok(()) };
                let mut again = again.clone();
                match (row, &mut again) {
                    (Some(row), Again::Features(faces)) if !only_first => {
                        let copies = self.faces_of(&row, |_| true);
                        let copy = copies.first().and_then(|&f| self.world.topo.name_of(f));
                        let copy = copy.context("no face of the first row is left")?;
                        faces.push(Source::Topology(copy.to_owned()));
                    }
                    (Some(row), Again::Bodies(bodies, false)) if !only_first => {
                        let all = workpiece_shape::bodies::solids(&self.world.topo);
                        let own = format!("{row}/");
                        let copies = all.into_iter().map(|b| b.1);
                        let copies = copies.filter(|n| *n == row || n.starts_with(&own));
                        bodies.extend(copies.map(Source::Topology));
                    }
                    // (Joined with it, they go with it.)
                    _ => {}
                }
                self.row(&again, second, name)?;
                Ok(())
            }
        }
    }

    /// Copies along a line: the step that makes them, if there are any.
    fn row(&mut self, again: &Again, row: &Row, name: &str) -> anyhow::Result<Option<String>> {
        if row.count < 2 {
            return Ok(None);
        }
        let back = row.apart < 0.0;
        let direction = row.direction.map(|v| if back { -v } else { v });
        let axis = self.axis([0.0; 3], direction, name)?;
        let id = self.id(name);
        self.step(Pattern {
            id: id.clone(),
            args: PatternArgs {
                of: again.of(),
                features: again.features(),
                bodies: again.bodies(),
                combine: again.becomes(),
                along: Along::Line,
                axis: Some(axis.into()),
                count: row.count,
                spacing: Measure::new(row.apart.abs()),
                ..PatternArgs::default()
            },
        })?;
        Ok(Some(id))
    }

    /// How an extrusion that goes as far as `reach` is said.
    fn reached(&mut self, reach: &Reach, name: &str) -> anyhow::Result<ExtrudeArgs> {
        let mut args = ExtrudeArgs::default();
        match reach {
            Reach::Between(from, to) => {
                let (extent, start, distance, flip) = reached((*from, *to))?;
                args.extent = extent;
                args.start = Measure::new(start);
                args.distance = Measure::new(distance);
                args.flip = flip;
            }
            Reach::ThroughBoth => args.extent = Extent::ThroughBoth,
            Reach::To {
                start,
                end,
                against,
            } => {
                args.flip = *against;
                args.start = Measure::new(tidy(*start));
                args.extent = match end {
                    End::Through => Extent::ThroughAll,
                    End::Next => Extent::ToNext,
                    End::Face(_) | End::Plane { .. } => Extent::ToFace,
                };
                args.up_to = match end {
                    End::Through | End::Next => None,
                    End::Face(face) => Some(Source::Topology(self.face(face)?).into()),
                    End::Plane { origin, normal } => {
                        let plane = self.flat_plane(*origin, *normal, name)?;
                        Some(Reference::new(plane.source))
                    }
                };
            }
        }
        Ok(args)
    }

    /// The axis through `origin` along `direction`: of a frame there is,
    /// where it is that, else of a new one.
    fn axis(&mut self, origin: V3, direction: V3, name: &str) -> anyhow::Result<Source> {
        let (origin, z) = (p3(origin), p3(direction).try_normalize());
        let z = z.context("an axis without a direction")?;
        if let Some(axis) = self.axis_there(origin, z) {
            return Ok(axis);
        }
        let x = z.any_orthonormal_vector();
        let pose = Pose::from_axes(origin, x, z.cross(x));
        Ok(Source::FrameAxis {
            frame: self.frame(pose, &format!("{name}_axis"))?,
            axis: Axis::Z,
        })
    }

    fn axis_there(&self, origin: Point3, z: Point3) -> Option<Source> {
        let frames = self.frames.iter().map(|(n, p)| (n.as_str(), *p));
        std::iter::once((ORIGIN, Pose::IDENTITY))
            .chain(frames)
            .find_map(|(frame, pose)| {
                [Axis::X, Axis::Y, Axis::Z].into_iter().find_map(|axis| {
                    let along = pose.axis(axis);
                    let off = (origin - pose.translation()).cross(z).length();
                    (along.distance(z) < 1e-9 && off < 1e-7).then(|| Source::FrameAxis {
                        frame: frame.to_owned(),
                        axis,
                    })
                })
            })
    }

    fn sketch(&mut self, source: &str, name: &str) -> anyhow::Result<Vec<String>> {
        let drawing = self.history.sketches.get(source);
        let drawing = drawing.context("not supported yet: a sketch without a plane")?;
        let made = sketch::draw(drawing).context("not supported yet")?;
        let (x, z) = (p3(drawing.x), p3(drawing.normal));
        let pose = Pose::from_axes(p3(drawing.origin), x, z.cross(x));
        let plane = self.plane(pose, name)?;
        let id = self.id(name);
        let mut args = made.args;
        args.plane = Some(plane);
        self.step(Sketch {
            id: id.clone(),
            args,
        })?;
        if made.doubtful {
            let doubt = || format!("a curve of {name:?} could not be read");
            self.doubt.get_or_insert_with(doubt);
        }
        let drawn = Drawn {
            step: id,
            curves: made.curves,
        };
        self.sketches.insert(source.to_owned(), drawn);
        Ok(made.notes)
    }

    /// A box, as the rectangle and the extrusion it is.
    fn block(&mut self, pose: Pose, size: V3, op: Op, name: &str) -> anyhow::Result<()> {
        let plane = self.plane(pose, name)?;
        let empty = crate::history::Sketch {
            drilled: false,
            origin: [0.0; 3],
            x: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            entities: Vec::new(),
            constraints: Vec::new(),
        };
        let mut args = sketch::draw(&empty)?.args;
        let [w, h, d] = size.map(tidy);
        let origin = 1;
        let b = args.add_point(Point2::new(w, 0.0));
        let c = args.add_point(Point2::new(w, h));
        let e = args.add_point(Point2::new(0.0, h));
        for (p, q, axis) in [
            (origin, b, SketchAxis::U),
            (b, c, SketchAxis::V),
            (c, e, SketchAxis::U),
            (e, origin, SketchAxis::V),
        ] {
            args.add_line(p, q);
            args.constrain(Kind::Along { a: p, b: q, axis });
        }
        args.dimension(Kind::Distance(origin, b), w, Point2::new(w / 2.0, -h / 5.0));
        args.dimension(Kind::Distance(b, c), h, Point2::new(w * 1.2, h / 2.0));
        args.plane = Some(plane);
        let sketch = self.id(&format!("{name}_sketch"));
        self.step(Sketch {
            id: sketch.clone(),
            args,
        })?;
        let id = self.id(name);
        self.step(Extrude {
            id,
            args: ExtrudeArgs {
                sketch: Some(sketch::profile(&sketch).into()),
                distance: Measure::new(d.abs()),
                flip: d < 0.0,
                combine: combine(op),
                ..ExtrudeArgs::default()
            },
        })
    }

    /// The step of the sketch `of` takes areas of, and which: none for
    /// all of it.
    fn areas(&self, of: &Areas) -> anyhow::Result<(String, Vec<AreaPick>)> {
        let drawn = self.sketches.get(&of.sketch);
        let drawn = drawn.context("its sketch could not be drawn")?;
        let profile = self.world.profiles.get(&drawn.step);
        let profile = profile.context("its sketch has no areas")?;
        let mut found = BTreeSet::new();
        for area in &of.picks {
            found.extend(Self::area(area, drawn, profile)?);
        }
        if profile.regions.len() <= found.len() {
            found.clear();
        }
        let picks = found.iter().map(|&r| AreaPick::Bounded(profile.anchors(r)));
        Ok((drawn.step.clone(), picks.collect()))
    }

    fn area(area: &Area, drawn: &Drawn, profile: &Profile) -> anyhow::Result<Vec<usize>> {
        let name = |curve: &String| -> anyhow::Result<String> {
            let id = drawn.curves.get(curve);
            Ok(format!(
                "e{}",
                id.context("an area of a curve that is not drawn")?
            ))
        };
        match area {
            Area::Around(curves, holes) => {
                let ring = |curves: &[String]| -> anyhow::Result<BTreeSet<String>> {
                    curves.iter().map(name).collect()
                };
                let wanted = ring(curves)?;
                let around = |r: &workpiece_core::world::ProfileRegion| {
                    let of = r
                        .outer
                        .iter()
                        .map(|(e, _)| profile.edges[*e].entity.clone());
                    of.collect::<BTreeSet<_>>() == wanted
                };
                let mut regions =
                    (0..profile.regions.len()).filter(|&r| around(&profile.regions[r]));
                match (regions.next(), regions.next()) {
                    (Some(r), None) => Ok(vec![r]),
                    // Other curves cut through it: all the areas they cut
                    // it into.
                    _ => {
                        let holes = holes.iter().map(|h| ring(h));
                        let holes = holes.collect::<anyhow::Result<Vec<_>>>()?;
                        let within = |r: &usize| {
                            let Some(at) = inside(profile, *r) else {
                                return false;
                            };
                            within(profile, &wanted, at)
                                && !holes.iter().any(|hole| within(profile, hole, at))
                        };
                        let found: Vec<usize> = (0..profile.regions.len()).filter(within).collect();
                        anyhow::ensure!(!found.is_empty(), "its area is not found in the sketch");
                        Ok(found)
                    }
                }
            }
            Area::Beside(stretches) => {
                let anchors = stretches.iter().map(|s| {
                    let entity = name(&s.curve)?;
                    let own = profile.edges.iter().filter(|e| e.entity == entity);
                    let mut spans: Vec<(f64, f64)> = own.map(|e| e.span).collect();
                    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let (k, of) = s.piece;
                    let span = spans.get(k).filter(|_| spans.len() == of);
                    let span = span.context(
                        "not supported yet: an area whose curves are cut otherwise here",
                    )?;
                    Ok(workpiece_core::world::AreaAnchor {
                        entity,
                        left: s.left,
                        at: (span.0 + span.1) / 2.0,
                    })
                });
                let anchors = anchors.collect::<anyhow::Result<Vec<_>>>()?;
                let region = profile.region_at(&anchors);
                let region = region
                    .map_err(|e| anyhow::anyhow!("its area is not found in the sketch: {e:?}"));
                Ok(vec![region?])
            }
        }
    }

    /// The edges of the part as it is that are where `pick` was.
    fn edges_at(&self, pick: &EdgeAt) -> Vec<EdgeId> {
        let topo = &self.world.topo;
        let (a, b, m) = (p3(pick.start), p3(pick.end), p3(pick.between));
        let mut here = Vec::new();
        for (id, edge) in topo.edges().iter() {
            let Some(curve) = topo.curve(edge.curve) else {
                continue;
            };
            let (p, q) = (curve.point_at(edge.t0), curve.point_at(edge.t1));
            // (A closed edge may start anywhere on itself.)
            let closed = p.distance(q) < NEAR && a.distance(b) < NEAR;
            let ends = (p.distance(a) < NEAR && q.distance(b) < NEAR)
                || (p.distance(b) < NEAR && q.distance(a) < NEAR);
            let on = |x| away(curve, edge.t0, edge.t1, x) < NEAR;
            if (ends && on(m)) || (closed && on(m) && on(a)) {
                here.push(id);
            }
        }
        here
    }

    /// The edges round `face`.
    fn round(&self, face: FaceId) -> BTreeSet<EdgeId> {
        let topo = &self.world.topo;
        let loops = topo.face(face).into_iter().flat_map(|f| &f.loops);
        let coedges = loops
            .filter_map(|&l| topo.loop_(l))
            .flat_map(|l| &l.coedges);
        let edges = coedges.filter_map(|&c| topo.coedge(c)?.edge_id());
        edges.collect()
    }

    /// The faces of `step` whose name in it `is` one of those meant.
    fn faces_of(&self, step: &str, is: impl Fn(&str) -> bool) -> Vec<FaceId> {
        let topo = &self.world.topo;
        let own = |name: &str| {
            let rest = name.strip_prefix(step).and_then(|r| r.strip_prefix('/'));
            rest.is_some_and(&is)
        };
        let faces = topo.faces().iter().map(|(id, _)| id);
        faces
            .filter(|&id| {
                topo.name_of(id).is_some_and(own) || topo.also_of(id).into_iter().any(own)
            })
            .collect()
    }

    /// The faces that `name` may mean.
    fn faces_named(&self, name: &FaceName) -> Vec<FaceId> {
        let Some((_, steps)) = self.made.iter().find(|(f, _)| *f == name.feature) else {
            return Vec::new();
        };
        let Some(step) = steps.last() else {
            return Vec::new();
        };
        // (What a face is called, but for which piece of it it is.)
        let whole = |n: &str| n.split('#').next().unwrap_or(n).to_owned();
        match &name.part {
            FacePart::Start => self.faces_of(step, |n| whole(n) == "start"),
            FacePart::End => self.faces_of(step, |n| whole(n) == "end"),
            FacePart::Side(None) => self.faces_of(step, |n| n.starts_with("side/")),
            FacePart::Side(Some(curve)) => {
                let mut all = self.sketches.values();
                let Some(id) = all.find_map(|d| d.curves.get(curve)) else {
                    return Vec::new();
                };
                let side = format!("side/e{id}");
                self.faces_of(step, |n| whole(n) == side)
            }
            FacePart::Any => self.faces_of(step, |_| true),
        }
    }

    /// The name of the face of the part as it is that `pick` picks.
    fn face(&self, pick: &FacePick) -> anyhow::Result<String> {
        let topo = &self.world.topo;
        let round: Vec<Vec<EdgeId>> = pick.edges.iter().map(|e| self.edges_at(e)).collect();
        let mut found = Vec::new();
        if !round.is_empty() && round.iter().all(|e| !e.is_empty()) {
            found.extend(topo.faces().iter().map(|(id, _)| id).filter(|&f| {
                let own = self.round(f);
                own.len() == round.len() && round.iter().all(|e| e.iter().any(|e| own.contains(e)))
            }));
        }
        if let ([], Some(name)) = (found.as_slice(), &pick.name) {
            found = self.faces_named(name);
        }
        // (By its plane alone where no other face is in that.)
        if let ([], Some((origin, normal))) = (found.as_slice(), pick.flat) {
            let (origin, normal) = (p3(origin), p3(normal));
            let faces = topo.faces().iter().map(|(id, _)| id);
            found = faces
                .filter(|&f| {
                    let name = topo.name_of(f);
                    let face = name.map(|n| Reference::new(Source::Topology(n.to_owned())));
                    let flat = face.and_then(|f| self.world.resolve::<DatumPlane>(&f).ok());
                    flat.is_some_and(|flat| {
                        flat.normal().cross(normal).length() < 1e-7
                            && (flat.origin() - origin).dot(normal).abs() < 1e-6
                    })
                })
                .collect();
        }
        match found.as_slice() {
            [face] => Ok(topo
                .name_of(*face)
                .context("a face without a name")?
                .to_owned()),
            [] => bail!("a picked face is not found in the part"),
            _ => bail!("a picked face is several in the part"),
        }
    }

    /// The edges between the faces that `pick` names, that run up to
    /// those it names there.
    fn edges_named(&self, pick: &EdgePick) -> Vec<EdgeId> {
        let round = |name: &FaceName| -> BTreeSet<EdgeId> {
            let faces = self.faces_named(name).into_iter();
            faces.flat_map(|f| self.round(f)).collect()
        };
        let [a, b] = pick.beside.as_slice() else {
            return Vec::new();
        };
        let (a, b) = (round(a), round(b));
        let mut found: Vec<EdgeId> = a.intersection(&b).copied().collect();
        if found.len() > 1 {
            let topo = &self.world.topo;
            let corners = |edges: &BTreeSet<EdgeId>| -> BTreeSet<_> {
                let edges = edges.iter().filter_map(|&e| topo.edge(e));
                edges.flat_map(|e| [e.start, e.end]).collect()
            };
            for end in &pick.ends {
                let there = corners(&round(end));
                found.retain(|&e| {
                    let edge = topo.edge(e);
                    edge.is_some_and(|e| there.contains(&e.start) || there.contains(&e.end))
                });
            }
        }
        found
    }

    /// Whether the face a size is said of is the second one at each of
    /// `edges`, not the first.
    fn second(&self, picks: &[EdgePick], edges: &[Source]) -> anyhow::Result<bool> {
        let topo = &self.world.topo;
        let mut sides = BTreeSet::new();
        for (pick, edge) in picks.iter().zip(edges) {
            let face = FacePick {
                edges: pick.first.clone(),
                ..FacePick::default()
            };
            let face = self.face(&face);
            let face = face.context("the file does not say which side its size is of")?;
            let Source::Topology(edge) = edge else {
                bail!("an edge without a name")
            };
            let corner = workpiece_shape::on::corner(topo, edge);
            let corner = corner.context("an edge that is not between two faces")?;
            // (On the face, a little way in from the edge.)
            let (solid, k) = workpiece_shape::on::face(topo, &face)?;
            let on = corner.into.map(|into| {
                [1e-2, 1e-3]
                    .iter()
                    .any(|&h| workpiece_boolean::lies_on(&solid, k, corner.at + into * h, h * 1e-2))
            });
            match on {
                [true, false] => sides.insert(false),
                [false, true] => sides.insert(true),
                _ => bail!("the file does not say which side its size is of"),
            };
        }
        let mut sides = sides.into_iter();
        match (sides.next(), sides.next()) {
            (Some(side), None) => Ok(side),
            _ => bail!("not supported yet: a chamfer with its angle to either side"),
        }
    }

    /// Whether the faces at each of `edges` stand square to each other.
    fn square(&self, edges: &[Source]) -> bool {
        edges.iter().all(|e| {
            let Source::Topology(name) = e else {
                return false;
            };
            let corners = workpiece_shape::on::corners(&self.world.topo, name);
            !corners.is_empty()
                && corners
                    .iter()
                    .all(|c| c.into[0].dot(c.into[1]).abs() < 1e-6)
        })
    }

    /// The edges of the part as it is that `picked` pick.
    fn edges(&self, picked: &[EdgePick]) -> anyhow::Result<Vec<Source>> {
        let topo = &self.world.topo;
        let mut found = Vec::new();
        for (n, pick) in picked.iter().enumerate() {
            let mut here = pick
                .at
                .as_ref()
                .map_or_else(Vec::new, |at| self.edges_at(at));
            if here.is_empty() {
                here = self.edges_named(pick);
            }
            let here: Vec<&str> = here.iter().filter_map(|&e| topo.name_of(e)).collect();
            match here.as_slice() {
                [name] => found.push(Source::Topology((*name).to_owned())),
                [] => bail!(
                    "picked edge {} of {} is not found in the part",
                    n + 1,
                    picked.len()
                ),
                _ => bail!(
                    "picked edge {} of {} is several in the part",
                    n + 1,
                    picked.len()
                ),
            }
        }
        Ok(found)
    }
}

/// How far `x` is from the stretch of `curve` between `t0` and `t1`.
fn away(curve: &workpiece_core::world::topo::Curve3, t0: f64, t1: f64, x: Point3) -> f64 {
    const PIECES: usize = 64;
    let at = |k: f64| t0 + (t1 - t0) * k / PIECES as f64;
    let far = |t: f64| curve.point_at(t).distance(x);
    let near = (0..=PIECES)
        .map(|k| k as f64)
        .min_by(|a, b| far(at(*a)).total_cmp(&far(at(*b))))
        .unwrap_or(0.0);
    let (mut lo, mut hi) = (
        at((near - 1.0).max(0.0)),
        at((near + 1.0).min(PIECES as f64)),
    );
    for _ in 0..80 {
        let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if far(a) < far(b) { hi = b } else { lo = a }
    }
    far((lo + hi) / 2.0)
}

fn same(a: &DatumPlane, b: &DatumPlane) -> bool {
    let (a, b) = (a.pose(), b.pose());
    a.translation().distance(b.translation()) < 1e-7
        && [Axis::X, Axis::Z]
            .into_iter()
            .all(|k| a.axis(k).distance(b.axis(k)) < 1e-9)
}

/// A point of area `region` of `profile`, right beside its border.
fn inside(profile: &Profile, region: usize) -> Option<Point2> {
    let long = |e: usize| {
        let e = &profile.edges[e];
        e.curve
            .point_at(e.t0)
            .distance(e.curve.point_at((e.t0 + e.t1) / 2.0))
    };
    let outer = profile.regions[region].outer.iter();
    let &(edge, back) = outer.max_by(|a, b| long(a.0).total_cmp(&long(b.0)))?;
    let e = &profile.edges[edge];
    let (t, h) = ((e.t0 + e.t1) / 2.0, (e.t1 - e.t0) * 1e-4);
    let way = e.curve.point_at(t + h) - e.curve.point_at(t - h);
    let way = way.try_normalize()? * if back { -1.0 } else { 1.0 };
    Some(e.curve.point_at(t) + Point2::new(-way.y, way.x) * (long(edge) * 1e-4).min(1e-3))
}

/// Whether `at` is inside the ring that `curves` of `profile` make.
fn within(profile: &Profile, curves: &BTreeSet<String>, at: Point2) -> bool {
    const PIECES: usize = 256;
    let mut crossed = 0;
    for e in profile.edges.iter().filter(|e| curves.contains(&e.entity)) {
        let on = |k: usize| {
            e.curve
                .point_at(e.t0 + (e.t1 - e.t0) * k as f64 / PIECES as f64)
        };
        for k in 0..PIECES {
            let (a, b) = (on(k), on(k + 1));
            if (a.y > at.y) != (b.y > at.y) && at.x < a.x + (b.x - a.x) * (at.y - a.y) / (b.y - a.y)
            {
                crossed += 1;
            }
        }
    }
    crossed % 2 == 1
}

/// The diameter and the pitch of a metric thread named with both, as
/// `M5x0.8` is.
fn metric(name: &str) -> Option<(f64, f64)> {
    let (diameter, pitch) = name.trim().strip_prefix('M')?.split_once(['x', 'X'])?;
    Some((diameter.trim().parse().ok()?, pitch.trim().parse().ok()?))
}

/// `v` without the last digits a conversion of units left: 24, not
/// 24.000000000000004.
fn tidy(v: f64) -> f64 {
    let round = (v * 1e9).round() / 1e9;
    if (round - v).abs() <= 1e-13 * v.abs().max(1.0) {
        round
    } else {
        v
    }
}

/// How an extrusion from `from` to `to` along the sketch's normal is
/// said: where it ends, how far off the sketch it starts, how long it is,
/// and whether it goes against the normal.
fn reached((from, to): (f64, f64)) -> anyhow::Result<(Extent, f64, f64, bool)> {
    let (lo, hi) = (tidy(from.min(to)), tidy(from.max(to)));
    anyhow::ensure!(hi - lo > 1e-9, "an extrusion of no height");
    if lo.abs() < 1e-12 {
        Ok((Extent::Distance, 0.0, hi, false))
    } else if hi.abs() < 1e-12 {
        Ok((Extent::Distance, 0.0, -lo, true))
    } else if (lo + hi).abs() < 1e-9 {
        Ok((Extent::Symmetric, 0.0, tidy(hi - lo), false))
    } else if hi < 0.0 {
        Ok((Extent::Distance, -hi, tidy(hi - lo), true))
    } else {
        Ok((Extent::Distance, lo, tidy(hi - lo), false))
    }
}
