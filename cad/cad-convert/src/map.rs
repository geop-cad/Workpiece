//! A history as a Workpiece part, built as it is made: what a feature
//! picks is looked for in the part as the features before it left it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::{Context, bail};
use workpiece_core::math::{Axis, Point2, Point3};
use workpiece_core::world::{AreaPick, DatumPlane, ORIGIN, Profile};
use workpiece_core::{Measure, Pose, Reference, Source, World};
use workpiece_ops_blend::{Chamfer, ChamferArgs, Fillet, FilletArgs};
use workpiece_ops_datum::{AddFrame, AddFrameArgs};
use workpiece_ops_sketch::{Kind, Sketch, SketchAxis};
use workpiece_ops_sweep::{Extent, Extrude, ExtrudeArgs, Revolve, RevolveArgs};
use workpiece_part::{AnyOperation, Cancel, Engine, Part, Workspace};

use crate::history::{Area, Areas, EdgeAt, Feature, History, Op, V3, What};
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
            What::Datum => Ok(Vec::new()),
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
                let (extent, distance, flip) = reached(*reach)?;
                let (sketch, areas) = self.areas(profile)?;
                let id = self.id(&f.name);
                self.step(Extrude {
                    id,
                    args: ExtrudeArgs {
                        sketch: Some(sketch::profile(&sketch).into()),
                        areas,
                        extent,
                        distance: Measure::new(distance),
                        flip,
                        combine: combine(*op),
                        ..ExtrudeArgs::default()
                    },
                })?;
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
                let z = p3(*direction)
                    .try_normalize()
                    .context("an axis without a direction")?;
                let x = z.any_orthonormal_vector();
                let pose = Pose::from_axes(p3(*origin), x, z.cross(x));
                // (The axis of a frame there is, where it is that.)
                let axis = self.axis(p3(*origin), z);
                let axis = match axis {
                    Some(axis) => axis,
                    None => Source::FrameAxis {
                        frame: self.frame(pose, &format!("{}_axis", f.name))?,
                        axis: Axis::Z,
                    },
                };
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
            What::Chamfer { edges, distance } => {
                let edges = self.edges(edges)?;
                let id = self.id(&f.name);
                self.step(Chamfer {
                    id,
                    args: ChamferArgs {
                        edges: Reference::each(edges),
                        distance: Measure::new(*distance),
                        ..ChamferArgs::default()
                    },
                })?;
                Ok(Vec::new())
            }
        }
    }

    fn axis(&self, origin: Point3, z: Point3) -> Option<Source> {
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
            found.insert(Self::area(area, drawn, profile)?);
        }
        if profile.regions.len() <= found.len() {
            found.clear();
        }
        let picks = found.iter().map(|&r| AreaPick::Bounded(profile.anchors(r)));
        Ok((drawn.step.clone(), picks.collect()))
    }

    fn area(area: &Area, drawn: &Drawn, profile: &Profile) -> anyhow::Result<usize> {
        let name = |curve: &String| -> anyhow::Result<String> {
            let id = drawn.curves.get(curve);
            Ok(format!(
                "e{}",
                id.context("an area of a curve that is not drawn")?
            ))
        };
        match area {
            Area::Around(curves) => {
                let wanted: BTreeSet<String> =
                    curves.iter().map(name).collect::<anyhow::Result<_>>()?;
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
                    (Some(r), None) => Ok(r),
                    _ => bail!("not supported yet: an area other curves cut through"),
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
                region.map_err(|e| anyhow::anyhow!("its area is not found in the sketch: {e:?}"))
            }
        }
    }

    /// The edges of the part as it is that are where `picked` were.
    fn edges(&self, picked: &[EdgeAt]) -> anyhow::Result<Vec<Source>> {
        let topo = &self.world.topo;
        let mut found = Vec::new();
        for (n, pick) in picked.iter().enumerate() {
            let (a, b, m) = (p3(pick.start), p3(pick.end), p3(pick.between));
            let mut here = Vec::new();
            for (id, edge) in topo.edges().iter() {
                let (Some(curve), Some(name)) = (topo.curve(edge.curve), topo.name_of(id)) else {
                    continue;
                };
                let (p, q) = (curve.point_at(edge.t0), curve.point_at(edge.t1));
                // (A closed edge may start anywhere on itself.)
                let closed = p.distance(q) < NEAR && a.distance(b) < NEAR;
                let ends = (p.distance(a) < NEAR && q.distance(b) < NEAR)
                    || (p.distance(b) < NEAR && q.distance(a) < NEAR);
                let on = |x| away(curve, edge.t0, edge.t1, x) < NEAR;
                if (ends && on(m)) || (closed && on(m) && on(a)) {
                    here.push(name.to_owned());
                }
            }
            match here.as_slice() {
                [name] => found.push(Source::Topology(name.clone())),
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
/// said.
fn reached((from, to): (f64, f64)) -> anyhow::Result<(Extent, f64, bool)> {
    let (lo, hi) = (tidy(from.min(to)), tidy(from.max(to)));
    anyhow::ensure!(hi - lo > 1e-9, "an extrusion of no height");
    if lo.abs() < 1e-12 {
        Ok((Extent::Distance, hi, false))
    } else if hi.abs() < 1e-12 {
        Ok((Extent::Distance, -lo, true))
    } else if (lo + hi).abs() < 1e-9 {
        Ok((Extent::Symmetric, tidy(hi - lo), false))
    } else if lo * hi < 0.0 {
        bail!("not supported by Workpiece yet: an extrusion both ways, not as far")
    } else {
        bail!("not supported by Workpiece yet: an extrusion that starts off its sketch")
    }
}
