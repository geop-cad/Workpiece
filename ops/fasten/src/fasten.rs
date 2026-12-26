//! [`Fasten`]: screws through a stack of parts, with their holes.

use std::collections::BTreeMap;

use anyhow::{Context, ensure};
use workpiece_boolean::{Holder, Op, Solid, combine, read};
use workpiece_core::arguments::Field;
use workpiece_core::math::Point3;
use workpiece_core::widgets::{ReferenceInput, ReferenceList, Widget};
use workpiece_core::world::topo::{BodyId, BodyKind, EntityId, Topo};
use workpiece_core::world::{
    Annotation, Approach, Assembling, Callout, Connector, DatumAxis, DatumPlane, Instance, Joint,
    JointKind, Limits, Note, Thread,
};
use workpiece_core::{
    Builder, EditContext, Made, Measure, Operation, Pose, Reference, ReferenceKind, Source,
    Targets, World,
};
use workpiece_ops_features::{Clearance, HoleKind, HoleShape, drill, norm};
use workpiece_ops_standard::{
    Detail, StandardKind, head_width, lengths, nut_height, washer_size, world_of,
};
use workpiece_shape::bodies::Out;

use crate::stack::{Layer, Line, layers, together};

/// What head a screw has.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Screw {
    /// A hexagon socket head cap screw (ISO 4762).
    #[default]
    Socket,
    /// A hexagon head screw (ISO 4017).
    Hexagon,
    /// A hexagon socket countersunk head screw (ISO 10642), its head
    /// flush with the part.
    Countersunk,
}

impl workpiece_core::Choices for Screw {
    const ALL: &'static [Self] = &[Screw::Socket, Screw::Hexagon, Screw::Countersunk];

    fn label(self) -> &'static str {
        match self {
            Screw::Socket => "Socket head",
            Screw::Hexagon => "Hexagon head",
            Screw::Countersunk => "Countersunk",
        }
    }
}

impl Screw {
    /// The kind of standard part it is.
    pub fn kind(self) -> StandardKind {
        match self {
            Screw::Socket => StandardKind::SocketScrew,
            Screw::Hexagon => StandardKind::HexScrew,
            Screw::Countersunk => StandardKind::CountersunkScrew,
        }
    }
}

/// What holds a screw at its other end.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum End {
    /// A hexagon nut (ISO 4032) against the last part.
    #[default]
    Nut,
    /// The last part, which has a tapped hole.
    Tapped,
}

impl workpiece_core::Choices for End {
    const ALL: &'static [Self] = &[End::Nut, End::Tapped];

    fn label(self) -> &'static str {
        match self {
            End::Nut => "Nut",
            End::Tapped => "Tapped hole",
        }
    }
}

/// Where washers go (ISO 7089).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Washers {
    /// Nowhere.
    #[default]
    None,
    /// Under the head.
    Head,
    /// Under the nut.
    Nut,
    /// Under both.
    Both,
}

impl workpiece_core::Choices for Washers {
    const ALL: &'static [Self] = &[Washers::None, Washers::Head, Washers::Nut, Washers::Both];

    fn label(self) -> &'static str {
        match self {
            Washers::None => "None",
            Washers::Head => "Head",
            Washers::Nut => "Nut",
            Washers::Both => "Both",
        }
    }
}

/// Where fasteners go, what they go through, and what they are.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
#[serde(default)]
pub struct FastenArgs {
    /// Holes there are already: the wall of each, or its rim, on which
    /// the head then is.
    #[arg(with = "holes_field", group = "Where")]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Reference<DatumAxis>>,
    /// A flat face a fastener goes into, square to it, where it was
    /// clicked.
    #[arg(with = "face_field")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face: Option<Reference<DatumPlane>>,
    /// Where on that face: along its plane's axes.
    #[arg(label = "x|y", when = "self.face.is_some()")]
    pub at: [Measure; 2],
    /// A sketch, with a point where each fastener goes in, square to it.
    #[arg(with = "sketch_field")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sketch: Option<Reference<workpiece_core::Sketched>>,
    /// Whether they go in from the other side.
    #[arg(with = "flip_field")]
    #[serde(skip_serializing_if = "is_false")]
    pub flip: bool,
    /// The bodies they go through, which get the holes: found as places
    /// are picked, and to correct.
    #[arg(edits, label = "Parts", empty = "None there")]
    pub through: Targets,
    /// The screw's head.
    #[arg(choice, label = "Screw", group = "Fastener")]
    pub screw: Screw,
    /// The thread's size: `M5`.
    #[arg(with = "size_field")]
    pub size: String,
    /// The screw's length, one of those its size comes in; none for what
    /// the stack needs.
    #[arg(with = "length_field")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    /// What holds it.
    #[arg(choice, label = "Into")]
    pub end: End,
    /// Its washers.
    #[arg(with = "washers_field")]
    pub washers: Washers,
    /// Whether the head is sunk into the part, in a counterbore.
    #[arg(
        label = "Head",
        options = "On the part|Sunk in",
        when = "self.screw != Screw::Countersunk",
        group = "Holes"
    )]
    pub sunk: bool,
    /// How easily the screw goes through its holes.
    #[arg(choice, label = "Fit")]
    pub clearance: Clearance,
}

fn is_false(b: &bool) -> bool {
    !b
}

impl Default for FastenArgs {
    fn default() -> Self {
        Self {
            holes: Vec::new(),
            face: None,
            at: [Measure::new(0.0), Measure::new(0.0)],
            sketch: None,
            flip: false,
            through: Targets::default(),
            screw: Screw::default(),
            size: "M5".into(),
            length: None,
            end: End::default(),
            washers: Washers::default(),
            sunk: false,
            clearance: Clearance::default(),
        }
    }
}

/// Screws through the parts of an assembly: their holes in each of the
/// parts, and the screws, washers and nuts, placed.
pub type Fasten = workpiece_core::Step<FastenArgs>;

/// A place a fastener goes in at.
#[derive(Debug, Clone, Copy)]
struct Place {
    /// Its axis, the way it goes in.
    line: Line,
    /// Where along it its head comes to what it goes through first (none:
    /// wherever the parts about the axis' point begin).
    start: Option<f64>,
}

/// A body fasteners may go through.
struct Body {
    /// What it is called in messages: of a placed part, that and the body.
    said: String,
    /// The placed part it is of; none for one of the assembly's own.
    instance: Option<String>,
    /// Its id and its name in the world that is changed, if it is there.
    own: Option<(BodyId, String)>,
    solid: Solid,
}

/// What is drilled in one layer.
struct Bore {
    /// How far along the axis it starts, and how deep it is from there.
    from: f64,
    depth: f64,
    /// Its shape at the mouth, with the mouth's own sizes; `radius` is
    /// the bore's.
    kind: HoleKind,
    radius: f64,
    head: f64,
    head_depth: f64,
    /// Whether it goes through; else it ends in a drill's point.
    through: bool,
}

/// The sizes of what is put in.
struct Sizes {
    norm: &'static norm::Size,
    /// The clearance hole's diameter.
    clear: f64,
    /// The head's width.
    head: f64,
    /// The washer's thickness under the head, and under the nut: nothing
    /// without one.
    under_head: f64,
    under_nut: f64,
    /// The counterbore's diameter and depth, for a sunk head.
    sunk: Option<(f64, f64)>,
    /// The countersink's diameter.
    sink: Option<f64>,
}

impl FastenArgs {
    fn sizes(&self) -> anyhow::Result<Sizes> {
        let name = &self.size;
        let norm =
            norm::sized(name).with_context(|| format!("there is no thread size {name:?}"))?;
        let kind = self.screw.kind();
        let head = head_width(kind, name)
            .filter(|_| kind.sizes().contains(&name.as_str()))
            .with_context(|| format!("there is no {} {name}", kind.label().to_lowercase()))?;
        let (wide, thick) =
            washer_size(name).with_context(|| format!("there is no washer for {name}"))?;
        let (head_washer, nut_washer) = self.washed();
        let under_head = if head_washer { thick } else { 0.0 };
        let sunk = match self.screw {
            Screw::Countersunk => None,
            _ if !self.sunk => None,
            screw => {
                let (bore, high) = match screw {
                    Screw::Hexagon => norm.hexagon,
                    _ => norm.cap.map(|bore| (bore, norm.diameter)),
                }
                .with_context(|| format!("DIN 974 has no counterbore for {name}"))?;
                // (A washer goes down there with the head.)
                let bore = if head_washer {
                    bore.max(wide + 1.0)
                } else {
                    bore
                };
                let deep = high + under_head + norm::head_allowance(norm.diameter);
                Some((bore, deep))
            }
        };
        let sink = match self.screw {
            Screw::Countersunk => Some(
                norm.socket_sink
                    .with_context(|| format!("DIN 74 has no countersink for {name}"))?,
            ),
            _ => None,
        };
        Ok(Sizes {
            norm,
            clear: norm.clearance[self.clearance as usize],
            head,
            under_head,
            under_nut: if nut_washer { thick } else { 0.0 },
            sunk,
            sink,
        })
    }

    /// Whether there is a washer under the head, and under a nut.
    fn washed(&self) -> (bool, bool) {
        let head = matches!(self.washers, Washers::Head | Washers::Both);
        let nut = matches!(self.washers, Washers::Nut | Washers::Both);
        (
            head && self.screw != Screw::Countersunk,
            nut && self.end == End::Nut,
        )
    }

    /// Where the fasteners go, among `solids`: `resolved` with what the
    /// arguments refer to.
    fn places(
        &self,
        resolved: &Resolved,
        solids: &[&Solid],
        radius: f64,
    ) -> anyhow::Result<Vec<Place>> {
        let mut places: Vec<Place> = Vec::new();
        let mut put = |at: Point3, way: Point3, sided: bool| -> anyhow::Result<()> {
            let way = way.try_normalize().context("a fastener has a direction")?;
            let line = Line { at, way, radius };
            // Which side of the point the material is on: a head stands
            // on the other.
            let near = 1e-6 * (1.0 + radius);
            let (mut ahead, mut behind) = (false, false);
            if sided {
                for l in layers(solids, &line) {
                    ahead |= l.from < near * 10.0 && l.to > near * 10.0;
                    behind |= l.to > -near * 10.0 && l.from < -near * 10.0;
                }
            }
            let (way, start) = match (ahead, behind) {
                (true, false) => (way, Some(0.0)),
                (false, true) => (-way, Some(0.0)),
                // (Within it, or a hole's wall: all go the same way.)
                // (The first as it is before all are turned round.)
                _ => match places.first() {
                    Some(first) if (first.line.way.dot(way) < 0.0) != self.flip => (-way, None),
                    _ => (way, None),
                },
            };
            let (way, start) = match self.flip {
                true => (-way, None),
                false => (way, start),
            };
            places.push(Place {
                line: Line { way, ..line },
                start,
            });
            Ok(())
        };
        for (at, way, rim) in &resolved.holes {
            put(*at, *way, *rim)?;
        }
        for (at, normal) in &resolved.points {
            put(*at, -*normal, true)?;
        }
        ensure!(
            !places.is_empty(),
            "pick where the fasteners go: holes, a face, or a sketch with points"
        );
        Ok(places)
    }

    /// The bodies in `world` fasteners as these go through, in the order
    /// they do: what [`through`](Self::through) is, found.
    pub fn found(&self, world: &World) -> Targets {
        let resolved = Resolved::of(self, world, &|m| Ok(m.value), &|_| {});
        let (Ok(resolved), Ok(sizes)) = (resolved, self.sizes()) else {
            return self.through.clone();
        };
        let mut all: Vec<(Source, Solid)> = own_solids(&world.topo)
            .into_iter()
            .map(|(_, name, solid)| (Source::Topology(name), solid))
            .collect();
        // (Of a pattern's copies the part they are copies of is changed;
        // what is out of the standards is no part to drill.)
        let parts = world.instances.iter();
        for (name, placed) in
            parts.filter(|(n, i)| !n.contains('/') && i.world.designation.is_none())
        {
            for (_, body, solid) in own_solids(&placed.world.topo) {
                if let Ok(solid) = solid.moved(&|p| placed.pose.transform_point(p)) {
                    let source = Source::Topology(body);
                    all.push((Source::placed(std::slice::from_ref(name), source), solid));
                }
            }
        }
        let solids: Vec<&Solid> = all.iter().map(|(_, s)| s).collect();
        let radius = sizes.bears_at();
        let Ok(places) = self.places(&resolved, &solids, radius) else {
            return Targets::default();
        };
        let mut through = Targets::default();
        for place in places {
            let stack = layers(&solids, &place.line);
            for layer in together(&stack, place.start, sizes.norm.diameter) {
                let source = &all[layer.body].0;
                if through.0.iter().all(|r| r.source != *source) {
                    through.0.push(Reference::new(source.clone()));
                }
            }
        }
        through
    }

    /// These, with the bodies they go through as found in `world`.
    fn filled(mut self, world: &World) -> Self {
        self.through = self.found(world);
        self
    }
}

impl Sizes {
    /// How far off the axis the head bears on what is under it: in the
    /// middle of its ring.
    fn bears_at(&self) -> f64 {
        (self.clear + self.head.max(self.clear)) / 4.0
    }
}

/// What the arguments refer to, as it is in a world.
struct Resolved {
    /// A point of each hole's axis, the axis' direction, and whether the
    /// hole is told by its rim (the point is in the rim's plane then).
    holes: Vec<(Point3, Point3, bool)>,
    /// The points on faces and sketches, with the way out there.
    points: Vec<(Point3, Point3)>,
}

impl Resolved {
    /// `args` in `world`; `measure` values its numbers, and `reads` is
    /// told what is looked at.
    fn of(
        args: &FastenArgs,
        world: &World,
        measure: &dyn Fn(&Measure) -> anyhow::Result<f64>,
        reads: &dyn Fn(&Source),
    ) -> anyhow::Result<Self> {
        let mut holes = Vec::new();
        for hole in &args.holes {
            reads(&hole.source);
            let axis = world.resolve(hole)?;
            holes.push((
                axis.origin(),
                axis.direction(),
                is_edge(world, &hole.source),
            ));
        }
        let mut points = Vec::new();
        if let Some(face) = &args.face {
            reads(&face.source);
            let on: DatumPlane = world.resolve(face)?;
            let (x, y) = (measure(&args.at[0])?, measure(&args.at[1])?);
            let at = on.origin() + on.x_dir() * x + on.y_dir() * y;
            points.push((at, on.normal()));
        }
        if let Some(sketch) = &args.sketch {
            reads(&sketch.source);
            let name = sketch.name();
            let profile = world
                .profiles
                .get(name)
                .with_context(|| format!("there is no sketch {name:?}"))?;
            let ends = |v: usize| profile.edges.iter().any(|e| e.start == v || e.end == v);
            let pose = profile.plane.pose();
            let before = points.len();
            for (v, vertex) in profile.vertices.iter().enumerate() {
                if !ends(v) {
                    let at = pose.transform_point(vertex.point.extend(0.0));
                    points.push((at, profile.plane.normal()));
                }
            }
            ensure!(
                points.len() > before,
                "the sketch {name:?} has no points: put one where each fastener goes"
            );
        }
        Ok(Self { holes, points })
    }
}

/// Whether `source` is an edge, of whichever placed part.
fn is_edge(world: &World, source: &Source) -> bool {
    match source {
        Source::Placed { instance, source } => world
            .instances
            .get(instance)
            .is_some_and(|placed| is_edge(&placed.world, source)),
        Source::Topology(name) => matches!(world.topo.referred(name), Some(EntityId::Edge(_))),
        _ => false,
    }
}

/// The solid bodies of `topo`, with their names.
fn own_solids(topo: &Topo) -> Vec<(BodyId, String, Solid)> {
    let solids = topo.bodies().iter();
    let solids = solids.filter(|(_, b)| b.kind == BodyKind::Solid);
    solids
        .filter_map(|(id, _)| {
            let name = topo.name_of(id)?.to_owned();
            Some((id, name, read(topo, id).ok()?))
        })
        .collect()
}

/// The solids of what is placed at `pose` with `world`, in turn, with what
/// each is called.
fn placed_solids(said: &str, world: &World, pose: Pose, out: &mut Vec<(String, Solid)>) {
    for (_, _, solid) in own_solids(&world.topo) {
        if let Ok(solid) = solid.moved(&|p| pose.transform_point(p)) {
            out.push((said.to_owned(), solid));
        }
    }
    for (name, inner) in &world.instances {
        placed_solids(
            &format!("{said}/{name}"),
            &inner.world,
            pose * inner.pose,
            out,
        );
    }
}

/// Whether the segment of `line` from `from` to `to`, as thick as the
/// line's radius, comes near the box from `lo` to `hi`.
fn passes(line: &Line, (from, to): (f64, f64), (lo, hi): (Point3, Point3)) -> bool {
    let (a, b) = (line.point(from), line.point(to));
    let r = Point3::splat(line.radius);
    let (least, most) = (a.min(b) - r, a.max(b) + r);
    least.cmple(hi).all() && most.cmpge(lo).all()
}

/// `x` to a hundredth, for a message.
fn said(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// How far beyond a layer its bore's tool goes: clear of the face.
const BEYOND: f64 = 0.5;
/// The angle of a drill's point, in radians.
const POINT: f64 = 118.0 / 180.0 * std::f64::consts::PI;

impl Operation for FastenArgs {
    const KIND: &'static str = "Fasten";
    type EditState = ();

    /// All of it: what each part gets depends on the others (the last is
    /// tapped as deep as the rest is thick).
    fn done_to(&self, _: &str) -> Self {
        self.clone()
    }

    /// All of it: the screws are the assembly's.
    fn done_here(&self) -> Option<Self> {
        Some(self.clone())
    }

    fn make<'a>(&'a self, id: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>> {
        let mut out = Out::default();
        let world = builder.tracked();
        let sizes = self.sizes()?;
        if self.through.is_empty() {
            let found = self.found(builder.world());
            anyhow::bail!(
                "no parts are said for the fasteners to go through{}",
                match found.is_empty() {
                    true => ", and none are found where they go".to_owned(),
                    false => format!(": those there are {}", found.described("")),
                }
            );
        }
        let mut bodies = Vec::new();
        for reference in &self.through.0 {
            bodies.push(Body::of(builder, &reference.source)?);
        }
        let solids: Vec<&Solid> = bodies.iter().map(|b| &b.solid).collect();
        let measure = |m: &Measure| builder.measure(m, "where on the face");
        let reads = |source: &Source| {
            if let Some(trace) = builder.trace() {
                trace.note(workpiece_core::Read::Source(source.clone()));
            }
        };
        let resolved = Resolved::of(self, world, &measure, &reads)?;
        let places = self.places(&resolved, &solids, sizes.bears_at())?;

        let mut bores: Vec<(usize, usize, Bore, Line)> = Vec::new();
        let mut reached = vec![false; bodies.len()];
        for (k, place) in places.iter().enumerate() {
            let line = &place.line;
            let stack = together(&layers(&solids, line), place.start, sizes.norm.diameter);
            let at = |t: f64| {
                let p = line.point(t).to_array().map(said);
                format!("({}, {}, {})", p[0], p[1], p[2])
            };
            let (Some(first), Some(last)) = (stack.first(), stack.last()) else {
                anyhow::bail!(
                    "none of the parts is all round the axis at {} for the head of {} to bear on: \
                     the hole there is too wide, or too near an edge",
                    at(0.0),
                    self.size
                );
            };
            for layer in &stack {
                reached[layer.body] = true;
            }
            let laid = self.laid(&sizes, &stack).with_context(|| {
                format!(
                    "the fastener at {} through {}",
                    at(first.from),
                    names(&bodies, &stack)
                )
            })?;
            out.made
                .warnings
                .extend(laid.warnings.iter().map(|w| (id.to_owned(), w.clone())));
            self.in_the_way(id, builder, &bodies, line, &stack, &laid, &mut out.made);
            for (layer, bore) in stack.iter().zip(laid.bores) {
                bores.push((k, layer.body, bore, *line));
            }
            // What is put in: fastened to the part under the head, to go
            // where that goes.
            let host = bodies[first.body].instance.clone();
            let under = host.as_deref().and_then(|h| builder.placed(h));
            let to_host = under.map_or(Pose::IDENTITY, |placed| placed.pose.inverse());
            let head = StandardFrame::new(-line.way);
            let foot = StandardFrame::new(line.way);
            let mut put = |what: &str, kind, length: f64, pose: Pose| -> anyhow::Result<()> {
                let name = format!("{id}/{}/{what}", k + 1);
                ensure!(
                    !world.instances.contains_key(&name),
                    "instance {name:?} exists"
                );
                let part =
                    std::sync::Arc::new(world_of(what, kind, &self.size, length, Detail::Simple)?);
                out.made.instances.push((
                    name.clone(),
                    Some(Instance {
                        pose,
                        world: part,
                        fixed: false,
                        assembling: Assembling {
                            way: Approach::Own {
                                points: vec![Point3::Z],
                                either: false,
                            },
                            ..Assembling::default()
                        },
                    }),
                ));
                out.made.joints.push(Joint {
                    name: name.clone(),
                    kind: JointKind::Fastened,
                    a: Connector {
                        instance: host.clone(),
                        frame: to_host * pose,
                    },
                    b: Connector {
                        instance: Some(name),
                        frame: Pose::IDENTITY,
                    },
                    limits: Limits::default(),
                });
                Ok(())
            };
            let (head_washer, nut_washer) = self.washed();
            if head_washer {
                let t = laid.seat + sizes.under_head;
                put("washer", StandardKind::Washer, 0.0, head.at(line.point(t)))?;
            }
            let seat = head.at(line.point(laid.seat));
            put("screw", self.screw.kind(), laid.length, seat)?;
            if self.end == End::Nut {
                if nut_washer {
                    let pose = foot.at(line.point(last.to));
                    put("nut-washer", StandardKind::Washer, 0.0, pose)?;
                }
                let pose = foot.at(line.point(last.to + sizes.under_nut));
                put("nut", StandardKind::HexNut, 0.0, pose)?;
            }
        }
        for (body, _) in bodies.iter().zip(&reached).filter(|(_, r)| !**r) {
            out.made.warnings.push((
                id.to_owned(),
                format!(
                    "no fastener goes through {}: take it out of the parts, or put one there",
                    body.said
                ),
            ));
        }
        self.drill_all(id, builder, &sizes, &mut bodies, &bores, &mut out)?;
        Ok(out.made)
    }

    fn summary(&self) -> String {
        let washers = match self.washed() {
            (true, true) => ", 2 washers",
            (false, false) => "",
            _ => ", washer",
        };
        let end = match self.end {
            End::Nut => "nut",
            End::Tapped => "tapped",
        };
        let length = self.length.map(|l| format!("×{l}")).unwrap_or_default();
        format!(
            "{} {}{length}, {end}{washers}, through {}",
            self.screw.kind().norm(),
            self.size,
            self.through.described("nothing")
        )
    }
}

/// How a fastener lies in its stack.
struct Laid {
    /// How far along the axis the screw's origin is: under its head, or
    /// at the top of a countersunk one.
    seat: f64,
    /// The screw's length.
    length: f64,
    /// How far along the end of all that is put in is.
    end: f64,
    /// What is drilled in each layer.
    bores: Vec<Bore>,
    warnings: Vec<String>,
}

impl FastenArgs {
    /// How the fastener lies in `stack`.
    fn laid(&self, sizes: &Sizes, stack: &[Layer]) -> anyhow::Result<Laid> {
        let (first, last) = (stack[0], stack[stack.len() - 1]);
        let (d, pitch) = (sizes.norm.diameter, sizes.norm.coarse);
        let mut warnings = Vec::new();
        ensure!(
            self.end == End::Nut || stack.len() > 1,
            "only one part is there: a screw into a tapped hole holds another part under its head \
             (or have it go into a nut)"
        );
        // Where the screw is.
        let deep = sizes.sunk.map_or(0.0, |s| s.1);
        let seat = match sizes.sink {
            // (A countersink is a little wider than its head, which lies
            // as much deeper in it.)
            Some(sink) => first.from + (sink - sizes.head) / 2.0,
            None => first.from + deep - sizes.under_head,
        };
        let thick = first.to - first.from;
        let needs = match sizes.sink {
            Some(sink) => (sink - sizes.clear) / 2.0,
            None => deep,
        };
        ensure!(
            needs < thick - 1e-6,
            "the head goes {} deep, and the part under it is only {} thick",
            said(needs),
            said(thick)
        );
        // How long it is.
        let all = lengths(&self.size);
        let longest = all.last().copied().unwrap_or(0.0);
        let least = |need: f64| -> anyhow::Result<f64> {
            let fits = all.iter().copied().find(|l| *l >= need - 1e-6);
            fits.with_context(|| {
                format!(
                    "it would have to be {} long, and {} comes no longer than {longest}: take a \
                     larger size",
                    said(need),
                    self.size
                )
            })
        };
        let length = |need: f64| self.length.map_or_else(|| least(need), Ok);
        let clear = sizes.clear / 2.0;
        let bore = |layer: &Layer, radius: f64| Bore {
            from: layer.from,
            depth: layer.to - layer.from,
            kind: HoleKind::Simple,
            radius,
            head: 0.0,
            head_depth: 0.0,
            through: true,
        };
        let mut bores: Vec<Bore> = stack.iter().map(|l| bore(l, clear)).collect();
        let (length, end) = match self.end {
            End::Nut => {
                let high = nut_height(&self.size)
                    .with_context(|| format!("there is no nut {}", self.size))?;
                let nut = last.to + sizes.under_nut + high;
                // (Two threads show past the nut.)
                let length = length(nut + 2.0 * pitch - seat)?;
                let tip = seat + length;
                if tip < nut - 1e-6 {
                    warnings.push(format!(
                        "a screw {length} long ends {} short of the nut's far side: take a longer \
                         one",
                        said(nut - tip)
                    ));
                }
                (length, tip.max(nut))
            }
            End::Tapped => {
                let thick = last.to - last.from;
                // As deep in as the thread is wide, at least.
                let wanted = d.min(thick);
                let need = last.from + wanted - seat;
                let length = length(need)?;
                let tip = seat + length;
                let held = (tip.min(last.to) - last.from).max(0.0);
                if held < 0.8 * d {
                    warnings.push(format!(
                        "the screw holds in only {} of thread: {}",
                        said(held),
                        match thick < 0.8 * d {
                            true => "the tapped part is that thin (a nut holds better)",
                            false => "take a longer one",
                        }
                    ));
                }
                let deep = tip - last.from;
                let thread = norm::tap_depth(d).max(((deep + 2.0 * pitch) * 10.0).ceil() / 10.0);
                let drilled = norm::tap_drill_depth(d, thread);
                let radius = norm::tap_drill(d, pitch) / 2.0;
                let point = radius / libm::tan(POINT / 2.0);
                // (Blind, where it leaves a floor; else right through.)
                let through = drilled + point + 0.2 * d > thick;
                if let Some(tapped) = bores.last_mut() {
                    tapped.kind = HoleKind::Tapped;
                    tapped.radius = radius;
                    tapped.through = through;
                    // (Of the thread, for a blind one: the bore is by rule
                    // deeper.)
                    tapped.head_depth = if through { thick } else { thread };
                    if !through {
                        tapped.depth = drilled;
                    }
                }
                (length, tip.max(last.from))
            }
        };
        let mouth = &mut bores[0];
        if let Some((wide, deep)) = sizes.sunk {
            mouth.kind = HoleKind::Counterbore;
            (mouth.head, mouth.head_depth) = (wide / 2.0, deep);
        } else if let Some(sink) = sizes.sink {
            mouth.kind = HoleKind::Countersink;
            (mouth.head, mouth.head_depth) = (sink / 2.0, needs);
        }
        Ok(Laid {
            seat,
            length,
            end,
            bores,
            warnings,
        })
    }

    /// Warns of what lies where a fastener goes but is not among the parts
    /// it is said to go through.
    #[allow(clippy::too_many_arguments)]
    fn in_the_way(
        &self,
        id: &str,
        builder: &dyn Builder,
        bodies: &[Body],
        line: &Line,
        stack: &[Layer],
        laid: &Laid,
        made: &mut Made<'_>,
    ) {
        let along = (stack[0].from, laid.end);
        let mut others: Vec<(String, Solid)> = Vec::new();
        for (_, name, solid) in own_solids(&builder.tracked().topo) {
            let known = |b: &Body| b.own.as_ref().is_some_and(|o| o.1 == name);
            if !bodies.iter().any(known) && passes(line, along, solid.extent()) {
                others.push((name, solid));
            }
        }
        for name in builder.placed_names() {
            // (Said by itself: only what is not among the parts at all.)
            let known = |b: &Body| b.instance.as_ref() == Some(&name);
            if bodies.iter().any(known)
                || !builder
                    .placed_reach(&name)
                    .is_some_and(|reach| passes(line, along, reach))
            {
                continue;
            }
            if let Some(placed) = builder.placed(&name) {
                placed_solids(&name, &placed.world, placed.pose, &mut others);
            }
        }
        let solids: Vec<&Solid> = others.iter().map(|(_, s)| s).collect();
        let mut told: Vec<&str> = Vec::new();
        for layer in layers(&solids, line) {
            let name = others[layer.body].0.as_str();
            let within = layer.from.max(along.0) < layer.to.min(along.1) - 1e-6;
            if within && !told.contains(&name) {
                told.push(name);
                made.warnings.push((
                    id.to_owned(),
                    format!(
                        "{name} is in the way of a fastener and is not drilled: add it to the \
                         parts it goes through"
                    ),
                ));
            }
        }
    }

    /// Drills `bores` — each of a place, in one of `bodies` — into those of
    /// them that are in the world that is changed.
    fn drill_all(
        &self,
        id: &str,
        builder: &dyn Builder,
        sizes: &Sizes,
        bodies: &mut [Body],
        bores: &[(usize, usize, Bore, Line)],
        out: &mut Out<'_>,
    ) -> anyhow::Result<()> {
        let topo = &builder.tracked().topo;
        let (d, pitch) = (sizes.norm.diameter, sizes.norm.coarse);
        let mut nth = 0;
        for (b, body) in bodies.iter_mut().enumerate() {
            let Some((own, name)) = body.own.clone() else {
                continue;
            };
            // (Faces of the first body that is here are called after the
            // step alone, wherever that is among the parts.)
            let stem = match nth {
                0 => id.to_owned(),
                n => format!("{id}/b{n}"),
            };
            nth += 1;
            let before = body.solid.clone();
            let holder = Holder::new(&before);
            let mut changed = false;
            let mut threads = Vec::new();
            let mut callouts: BTreeMap<String, (usize, Annotation)> = BTreeMap::new();
            let mine = bores.iter().filter(|(_, of, ..)| *of == b);
            for (n, (_, _, bore, line)) in mine.enumerate() {
                let tool_id = format!("{stem}/h{}", n + 1);
                let Some((outline, side)) = bore.outline(&holder, line)? else {
                    if bore.kind == HoleKind::Tapped
                        && !body.is_threaded(builder, line.at, line.way)
                    {
                        out.made.warnings.push((
                            id.to_owned(),
                            format!(
                                "the hole in {} is as wide as the drill for {} already, or wider: \
                                 no thread is cut there",
                                body.said, self.size
                            ),
                        ));
                    }
                    continue;
                };
                let tool = drill(&tool_id, line.point(bore.from), line.way, &outline)?;
                let done = combine(Op::Cut, &body.solid, &tool)
                    .with_context(|| format!("drilling {}", body.said))?;
                if !done.touched {
                    continue;
                }
                body.solid = done.solid;
                changed = true;
                let faces: Vec<String> = (0..outline.len())
                    .map(|e| format!("{tool_id}/side/e{e}"))
                    .collect();
                if bore.kind == HoleKind::Tapped {
                    let said = Thread {
                        face: faces[side].clone(),
                        origin: line.point(bore.from),
                        axis: line.way,
                        length: bore.head_depth,
                        major: d,
                        minor: bore.radius * 2.0,
                        pitch,
                        left: false,
                        internal: true,
                        designation: sizes.norm.designation(pitch),
                        ends: [false, !bore.through],
                    };
                    threads.push((format!("{tool_id}/thread"), said));
                }
                let lines = self.callout(sizes, bore);
                let radius = bore.radius.max(if bore.kind == HoleKind::Tapped {
                    d / 2.0
                } else {
                    0.0
                });
                let centre = line.point(bore.from);
                callouts
                    .entry(format!("{lines:?}"))
                    .and_modify(|(times, _)| *times += 1)
                    .or_insert_with(|| {
                        let note = Note::Hole {
                            centre,
                            axis: line.way,
                            radius,
                            lines,
                            outside: false,
                            faces,
                        };
                        let at = centre + line.way.any_orthonormal_vector() * (radius * 3.0);
                        let note = Annotation {
                            at,
                            sketch: None,
                            note,
                        };
                        (1, note)
                    });
            }
            if !changed {
                continue;
            }
            out.remove(topo, own);
            if !body.solid.is_empty() {
                out.write(&body.solid, &name);
            }
            for (k, (times, note)) in callouts.into_values().enumerate() {
                let name = format!("{stem}/callout{}", k + 1);
                let note = note.counted(times).unwrap_or(note);
                out.made.annotations.push((name, note));
            }
            out.made.threads.extend(threads);
        }
        Ok(())
    }

    /// The callout of `bore` (ISO 129-1).
    fn callout(&self, sizes: &Sizes, bore: &Bore) -> Vec<Vec<Callout>> {
        let text = |t: &str| Callout::Text(t.to_owned());
        let wide = |x: f64| vec![text("Ø"), Callout::Number(said(x))];
        if bore.kind == HoleKind::Tapped {
            let mut first = vec![text(sizes.norm.name)];
            if bore.through {
                first.push(text(" THRU"));
                return vec![first];
            }
            first.extend([
                text(" "),
                Callout::Depth,
                Callout::Number(said(bore.head_depth)),
            ]);
            let mut drilled = wide(bore.radius * 2.0);
            drilled.extend([text(" "), Callout::Depth, Callout::Number(said(bore.depth))]);
            return vec![first, drilled];
        }
        let mut first = wide(bore.radius * 2.0);
        first.push(Callout::Tolerance {
            tolerance: workpiece_notation::Tolerance::Fit(self.clearance.class().to_owned()),
            size: bore.radius * 2.0,
        });
        first.push(text(" THRU"));
        let mut lines = vec![first];
        match bore.kind {
            HoleKind::Counterbore => {
                let mut line = vec![Callout::Counterbore];
                line.extend(wide(bore.head * 2.0));
                let deep = Callout::Number(said(bore.head_depth));
                line.extend([text(" "), Callout::Depth, deep]);
                lines.push(line);
            }
            HoleKind::Countersink => {
                let mut line = vec![Callout::Countersink];
                line.extend(wide(bore.head * 2.0));
                line.extend([text(" × "), Callout::Number(90.0), text("°")]);
                lines.push(line);
            }
            HoleKind::Simple | HoleKind::Tapped => {}
        }
        lines
    }
}

impl Bore {
    /// The outline of what is drilled of it into `solid` along `line`, from
    /// where the bore starts, and which side of it is the bore's wall:
    /// none, where the hole is there already. The tool starts a little
    /// before the part and, going through, ends a little after it.
    #[allow(clippy::type_complexity)]
    fn outline(
        &self,
        solid: &Holder<'_>,
        line: &Line,
    ) -> anyhow::Result<Option<(Vec<(f64, f64)>, usize)>> {
        let span = (self.from, self.from + self.depth);
        let bored = line.is_free(solid, self.radius, span);
        let up = BEYOND;
        let shape = |radius: f64, depth: f64| HoleShape {
            kind: self.kind,
            radius,
            depth,
            point: None,
            head: self.head,
            head_depth: self.head_depth + up,
            head_angle: std::f64::consts::FRAC_PI_2,
            entry: None,
            exit: None,
        };
        // Along the axis from the mouth, not from where the tool starts.
        let from_mouth = |(outline, side): (Vec<(f64, f64)>, usize)| {
            let outline = outline.into_iter().map(|(r, t)| (r, t - up)).collect();
            Some((outline, side))
        };
        let beyond = if self.through { BEYOND } else { 0.0 };
        let depth = self.depth + up + beyond;
        match self.kind {
            HoleKind::Simple if bored => Ok(None),
            HoleKind::Tapped if bored => Ok(None),
            HoleKind::Simple | HoleKind::Tapped => {
                let mut shape = shape(self.radius, depth);
                shape.point = (!self.through).then_some(POINT);
                Ok(from_mouth(shape.walled()?))
            }
            HoleKind::Counterbore => {
                let to = self.from + self.head_depth;
                match (bored, line.is_free(solid, self.head, (self.from, to))) {
                    (true, true) => Ok(None),
                    // (The bore is there: the counterbore alone.)
                    (true, false) => {
                        let mut only = shape(self.head, self.head_depth + up);
                        only.kind = HoleKind::Simple;
                        Ok(from_mouth(only.walled()?))
                    }
                    _ => Ok(from_mouth(shape(self.radius, depth).walled()?)),
                }
            }
            HoleKind::Countersink => {
                // (A cone of 90°: as much wider as it starts higher.)
                let wide = self.head + up;
                if bored {
                    let cone = vec![(0.0, 0.0), (wide, 0.0), (0.0, wide)];
                    // (There already: halfway down, all of the cone's
                    // width.)
                    let half = self.head_depth / 2.0;
                    let at = (self.from, self.from + half);
                    let there = line.is_free(solid, self.head - half, at);
                    return Ok(from_mouth((cone, 1)).filter(|_| !there));
                }
                let mut shape = shape(self.radius, depth);
                shape.head = wide;
                Ok(from_mouth(shape.walled()?))
            }
        }
    }
}

impl Body {
    /// The body `source` names.
    fn of(builder: &dyn Builder, source: &Source) -> anyhow::Result<Self> {
        let missing = || format!("there is no body {}", source.described());
        match source {
            Source::Topology(name) => {
                let topo = &builder.tracked().topo;
                let body: BodyId = topo.resolve(name).with_context(missing)?;
                // (A placed part's body, here under a name of its own.)
                let said = name.replacen(':', ": ", 1);
                let instance = name.split_once(':').map(|(of, _)| of.to_owned());
                Ok(Self {
                    said,
                    instance: instance.filter(|of| builder.placed(of).is_some()),
                    own: Some((body, name.clone())),
                    solid: read(topo, body)?,
                })
            }
            Source::Placed { instance, source } => {
                let placed = builder
                    .placed(instance)
                    .with_context(|| format!("{instance} is not placed"))?;
                let Source::Topology(name) = &**source else {
                    anyhow::bail!(
                        "{} is a part of a sub-assembly: open that and fasten it there",
                        source.described()
                    );
                };
                let topo = &placed.world.topo;
                let body: BodyId = topo.resolve(name).with_context(missing)?;
                let pose = placed.pose;
                Ok(Self {
                    said: format!("{instance}: {name}"),
                    instance: Some(instance.clone()),
                    own: None,
                    solid: read(topo, body)?.moved(&|p| pose.transform_point(p))?,
                })
            }
            _ => anyhow::bail!("{} is no body", source.described()),
        }
    }

    /// Whether the part it is of has a thread on the axis through `at`
    /// along `way`.
    fn is_threaded(&self, builder: &dyn Builder, at: Point3, way: Point3) -> bool {
        let on = |t: &Thread, pose: Pose| {
            let (o, a) = (
                pose.transform_point(t.origin),
                pose.transform_vector(t.axis),
            );
            a.cross(way).length() < 1e-6 && (o - at).cross(way).length() < 1e-3
        };
        match self.instance.as_deref().and_then(|i| builder.placed(i)) {
            Some(placed) => {
                let mut threads = placed.world.threads.values();
                threads.any(|t| on(t, placed.pose))
            }
            None => {
                let mut threads = builder.tracked().threads.values();
                threads.any(|t| on(t, Pose::IDENTITY))
            }
        }
    }
}

/// The names of the bodies of `stack`, for a message.
fn names(bodies: &[Body], stack: &[Layer]) -> String {
    let names: Vec<&str> = stack.iter().map(|l| bodies[l.body].said.as_str()).collect();
    names.join(", ")
}

/// The axes of a standard part that stands with its z along a direction.
struct StandardFrame {
    x: Point3,
    y: Point3,
}

impl StandardFrame {
    fn new(z: Point3) -> Self {
        let x = z.any_orthonormal_vector();
        Self { x, y: z.cross(x) }
    }

    fn at(&self, origin: Point3) -> Pose {
        Pose::from_axes(origin, self.x, self.y)
    }
}

/// The field of the holes there are: with each picked, what the fasteners
/// go through is found.
fn holes_field(args: &FastenArgs, context: &EditContext<'_>) -> Vec<Widget<FastenArgs>> {
    let values = args.holes.iter().map(|r| r.source.clone()).collect();
    let (args, world) = (args.clone(), context.world.clone());
    let field = ReferenceList::new("Holes", vec![ReferenceKind::Axis], values, move |all| {
        let mut new = args.clone();
        new.holes = all.into_iter().map(Reference::new).collect();
        new.filled(&world)
    });
    vec![field.with_icon("hole").into()]
}

/// The field of the face a fastener goes into: where it is clicked.
fn face_field(args: &FastenArgs, context: &EditContext<'_>) -> Vec<Widget<FastenArgs>> {
    let value = args.face.as_ref().map(|r| r.source.clone());
    let (put, at, clear) = (args.clone(), args.clone(), args.clone());
    let (world, there, without) = (
        context.world.clone(),
        context.world.clone(),
        context.world.clone(),
    );
    let field = ReferenceInput::of_kind("Or on", ReferenceKind::Plane, value, move |source| {
        let mut new = put.clone();
        new.face = Some(Reference::new(source));
        new.filled(&world)
    })
    .picked_at(move |source, point| {
        let mut new = at.clone();
        let face = Reference::<DatumPlane>::new(source);
        if let Ok(plane) = there.resolve(&face) {
            let d = point - plane.origin();
            let round = |x: f64| Measure::new((x * 1000.0).round() / 1000.0);
            new.at = [d.dot(plane.x_dir()), d.dot(plane.y_dir())].map(round);
        }
        new.face = Some(face);
        new.filled(&there)
    })
    .optional("No face", move || {
        let mut new = clear.clone();
        new.face = None;
        new.filled(&without)
    });
    vec![field.into()]
}

/// The field of the sketch with a point for each fastener.
fn sketch_field(args: &FastenArgs, context: &EditContext<'_>) -> Vec<Widget<FastenArgs>> {
    let (put, clear) = (args.clone(), args.clone());
    let (world, without) = (context.world.clone(), context.world.clone());
    let field = ReferenceInput::new("Or at the points of", args.sketch.clone(), move |sketch| {
        let mut new = put.clone();
        new.sketch = Some(sketch);
        new.filled(&world)
    })
    .optional("No sketch", move || {
        let mut new = clear.clone();
        new.sketch = None;
        new.filled(&without)
    });
    vec![field.into()]
}

/// The options of a field called `label`.
fn options(
    label: &'static str,
    empty: Option<&'static str>,
) -> workpiece_core::arguments::FieldOptions {
    workpiece_core::arguments::FieldOptions {
        label,
        required: false,
        placed: false,
        empty,
        options: None,
        flip: false,
        icon: None,
        icons: None,
    }
}

/// The button that has them go in from the other side.
fn flip_field(args: &FastenArgs, context: &EditContext<'_>) -> Vec<Widget<FastenArgs>> {
    let (with, world) = (args.clone(), context.world.clone());
    let options = workpiece_core::arguments::FieldOptions {
        flip: true,
        ..options("From the other side", None)
    };
    vec![args.flip.widget(&options, context, move |flip| {
        let mut new = with.clone();
        new.flip = flip;
        new.filled(&world)
    })]
}

/// The field of the thread's size: those the screw comes in. Another keeps
/// the length only if it comes in it.
fn size_field(args: &FastenArgs, _: &EditContext<'_>) -> Vec<Widget<FastenArgs>> {
    let sizes = args.screw.kind().sizes();
    let labels = sizes.iter().map(|s| (*s).to_owned()).collect();
    // (One the screw does not come in, with another head: said by the
    // step, and the first is offered.)
    let chosen = sizes.iter().position(|s| *s == args.size).unwrap_or(0);
    let with = args.clone();
    let field = workpiece_core::widgets::Choice::new("Size", labels, chosen, move |i| {
        let mut new = with.clone();
        new.size = sizes.get(i).map_or(new.size, |s| (*s).to_owned());
        new.length = new.length.filter(|l| lengths(&new.size).contains(l));
        new
    });
    vec![field.drop_down().into()]
}

/// The field of the screw's length: what the stack needs, or one of those
/// it comes in.
fn length_field(args: &FastenArgs, context: &EditContext<'_>) -> Vec<Widget<FastenArgs>> {
    let all: Vec<String> = lengths(&args.size).iter().map(f64::to_string).collect();
    let with = args.clone();
    vec![workpiece_core::arguments::one_of(
        &args.length.map(|l| l.to_string()),
        all,
        &options("Length", Some("As the parts need")),
        context,
        move |length| FastenArgs {
            length: length.and_then(|l| l.parse().ok()),
            ..with.clone()
        },
    )]
}

/// The field of the washers, where there are any to have.
fn washers_field(args: &FastenArgs, context: &EditContext<'_>) -> Vec<Widget<FastenArgs>> {
    let head = args.screw != Screw::Countersunk;
    let offered: &[Washers] = match (head, args.end) {
        (true, End::Nut) => <Washers as workpiece_core::Choices>::ALL,
        (true, End::Tapped) => &[Washers::None, Washers::Head],
        (false, End::Nut) => &[Washers::None, Washers::Nut],
        (false, End::Tapped) => return Vec::new(),
    };
    let now = match args.washed() {
        (true, true) => Washers::Both,
        (true, false) => Washers::Head,
        (false, true) => Washers::Nut,
        (false, false) => Washers::None,
    };
    let with = args.clone();
    let options = options("Washers", None);
    vec![workpiece_core::arguments::among(
        &now,
        offered,
        &options,
        context,
        move |washers| FastenArgs {
            washers,
            ..with.clone()
        },
    )]
}
