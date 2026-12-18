//! Curves in space, each a body of its own (a wire) to sweep along or
//! to build on — each way of making one its own step:
//!
//! * [`CurveThrough`]: a smooth curve through picked points, in the
//!   order picked (vertices, frames' origins, points on faces).
//! * [`Helix`]: a helix about an axis, or a spiral.
//! * [`CurveIntersection`]: where two faces cross.
//! * [`CurveProjection`]: curves — edges, curves in space, the curves
//!   of sketches — thrown onto faces along a direction.
//! * [`CurveFromViews`]: the curve two views of it make, each seen
//!   along its way (a sketch's along its normal).

use std::collections::BTreeMap;
use std::sync::Arc;
use workpiece_core::math::rotation;

use anyhow::{Context, ensure};
use workpiece_boolean::{Solid, read, read_sheet};
use workpiece_core::handles::{AngularHandle, LinearHandle};
use workpiece_core::math::Point3;
use workpiece_core::widgets::{Label, Mood, ReferenceList};
use workpiece_core::world::DatumAxis;
use workpiece_core::world::topo::{Body, BodyId, BodyKind, Curve3, Edge, FaceId, Topo, Vertex};
use workpiece_core::{
    Anything, Builder, Edit, EditContext, EditVisualization, Measure, Operation, Position,
    Reference, ReferenceKind, Resolve, Source, Widget,
};

use workpiece_shape::ui;

fn nothing() -> Measure {
    Measure::new(0.0)
}

/// How a curve through points is held at one of its ends: the way it
/// leaves (or arrives) and how it bends there, where they are given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EndHeld {
    /// The direction it runs along there (either way along it; it is
    /// taken the way the points go).
    pub along: Option<Point3>,
    /// How it bends there: the curvature vector (towards the centre of
    /// the circle it bends along, as long as one over its radius).
    pub bend: Option<Point3>,
    /// Whether it runs the other way along the direction: against the
    /// way the points go (its bend stays as given).
    pub flip: bool,
    /// How long the way it leaves is, as a share of its natural length
    /// (1): longer, the curve keeps to the direction further.
    pub length: f64,
}

impl Default for EndHeld {
    fn default() -> Self {
        Self {
            along: None,
            bend: None,
            flip: false,
            length: 1.0,
        }
    }
}

impl EndHeld {
    /// The way it leaves, as `through` takes it: along the direction the
    /// way `forward` (the points) goes, flipped as said; unit long.
    pub fn way(&self, forward: Point3) -> Option<Point3> {
        let d = self.along?.try_normalize()?;
        let d = if d.dot(forward) < 0.0 { -d } else { d };
        Some(if self.flip { -d } else { d })
    }
}

/// A smooth curve through `points`, in order. Open, it is one cubic
/// spline through them (curving evenly from one to the next, its
/// parameter how far along the points it is), held at its ends as
/// `ends` say: leaving its first point and arriving at its last along
/// a direction, and bending there as given (curvature continuous with
/// what it runs on from). Closed, it runs on from the last point back
/// to the first, smooth there too: a cubic from each point to the next,
/// leaving every point the way the points beside it lie.
pub fn through(points: &[Point3], closed: bool, ends: [EndHeld; 2]) -> anyhow::Result<Curve3> {
    let n = points.len();
    ensure!(
        n >= 2,
        "a curve goes through two points or more: pick another"
    );
    ensure!(
        !closed || n >= 3,
        "a closed curve goes through three points or more"
    );
    for pair in points.windows(2) {
        ensure!(
            pair[0].distance(pair[1]) > 0.0,
            "two points after each other are one place"
        );
    }
    if !closed {
        return through_open(points, ends);
    }
    ensure!(
        points[0].distance(points[n - 1]) > 0.0,
        "the last point is the first: it closes by itself"
    );
    let mut at: Vec<Point3> = points.to_vec();
    at.push(points[0]);
    // The way through each point: along the chord of its neighbours.
    let way = |k: usize| -> Point3 {
        let k = k % n;
        (points[(k + 1) % n] - points[(k + n - 1) % n]) * 0.5
    };
    let mut control = vec![at[0]];
    let mut knots = vec![0.0; 4];
    for k in 0..n {
        control.push(at[k] + way(k) / 3.0);
        control.push(at[k + 1] - way(k + 1) / 3.0);
        control.push(at[k + 1]);
        let t = (k + 1) as f64;
        knots.extend(if k + 1 == n { vec![t; 4] } else { vec![t; 3] });
    }
    Ok(Curve3::new(3, knots, control, None)?)
}

/// [`through`] an open run of points: the cubic spline through them,
/// by how far along they are, held at its ends.
fn through_open(points: &[Point3], ends: [EndHeld; 2]) -> anyhow::Result<Curve3> {
    use workpiece_shape::interpolate::{Held, interpolate};
    let n = points.len();
    let mut params = vec![0.0];
    for pair in points.windows(2) {
        params.push(params[params.len() - 1] + pair[0].distance(pair[1]));
    }
    // (Its parameter about how far along it is: a direction given is
    // as long as one, a bend given is the curvature vector itself.)
    let row = |p: Point3, w: f64| vec![[p.x, p.y, p.z, w]];
    // (As long as asked: the direction that much longer, the bend as
    // much again, its curvature as it was.)
    let held = |end: &EndHeld, forward: Point3| -> Held {
        let along = end.way(forward);
        let bend = end.bend.zip(along).map(|(k, d)| k - d * k.dot(d));
        let m = end.length;
        Held {
            first: along.map(|d| row(d * m, 0.0)),
            second: bend.map(|k| row(k * (m * m), 0.0)),
            third: None,
        }
    };
    let start = held(&ends[0], points[1] - points[0]);
    let end = held(&ends[1], points[n - 1] - points[n - 2]);
    let rows = points.iter().map(|p| row(*p, 1.0)).collect();
    let (degree, knots, control) = interpolate(&params, rows, [&start, &end])?;
    let control = control
        .iter()
        .map(|row| Point3::new(row[0][0], row[0][1], row[0][2]))
        .collect();
    Ok(Curve3::new(degree, knots, control, None)?)
}

/// The kinds of reference a curve through points goes through.
const THROUGH: [ReferenceKind; 3] = [
    ReferenceKind::Vertex,
    ReferenceKind::Point,
    ReferenceKind::Face,
];

/// How a curve through points runs at one of its ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum EndWay {
    /// As the points lie.
    #[default]
    Free,
    /// Along an edge or an axis (G1): tangent to it where it is nearest.
    Tangent,
    /// Along an edge, and bending as it does there (G2): it runs on
    /// from the edge smoothly, its curvature too.
    Curvature,
    /// Lying in a face or a plane: tangent to it, the way the points
    /// lean along it.
    InFace,
    /// Square to a face or a plane.
    Normal,
}

impl workpiece_core::arguments::Choices for EndWay {
    const ALL: &'static [Self] = &[
        Self::Free,
        Self::Tangent,
        Self::Curvature,
        Self::InFace,
        Self::Normal,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Tangent => "Tangent (G1)",
            Self::Curvature => "Curvature (G2)",
            Self::InFace => "In face",
            Self::Normal => "Normal",
        }
    }

    fn icon(self) -> Option<&'static str> {
        Some(match self {
            Self::Free => "end-free",
            Self::Tangent => "end-tangent",
            Self::Curvature => "end-curvature",
            Self::InFace => "end-in-face",
            Self::Normal => "end-normal",
        })
    }
}

impl EndWay {
    /// What it is held to: lines and edges, or faces and planes.
    fn kinds(self) -> Vec<ReferenceKind> {
        match self {
            Self::Free => Vec::new(),
            Self::Tangent => vec![ReferenceKind::Edge, ReferenceKind::Axis],
            Self::Curvature => vec![ReferenceKind::Edge],
            Self::InFace | Self::Normal => vec![ReferenceKind::Face, ReferenceKind::Plane],
        }
    }
}

/// How a curve through points runs at one of its ends, and what it is
/// held to there.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct CurveEnd {
    /// How it runs.
    #[serde(default)]
    #[arg(hidden)]
    pub way: EndWay,
    /// What it is held to: an edge or an axis (tangent, curvature), a
    /// face or a plane (in face, normal).
    #[serde(default)]
    #[arg(hidden)]
    pub to: Option<Reference<Anything>>,
    /// Whether it runs the other way along what it is held to: against
    /// the way the points go (bending as it is held to, all the same).
    #[serde(default)]
    #[arg(hidden)]
    pub flip: bool,
    /// How full the end is: the length of the way it leaves, as a share
    /// of its natural one (1). Longer, the curve keeps to the direction
    /// further before it turns to its points.
    #[serde(default = "one")]
    #[arg(hidden)]
    pub magnitude: f64,
    /// Lying in a face: the way within it, in degrees from the way the
    /// points lean along it (turning about the face's normal).
    #[serde(default)]
    #[arg(hidden)]
    pub angle: f64,
}

fn one() -> f64 {
    1.0
}

impl Default for CurveEnd {
    fn default() -> Self {
        Self {
            way: EndWay::Free,
            to: None,
            flip: false,
            magnitude: 1.0,
            angle: 0.0,
        }
    }
}

/// The direction the curve `curve` runs along at its parameter `t`, and
/// its curvature vector there.
fn bend_of(curve: &Curve3, t: f64) -> (Point3, Point3) {
    let (a, b) = curve.domain();
    let h = (b - a) * 1e-5;
    let (lo, hi) = ((t - h).max(a), (t + h).min(b));
    let d = curve.derivative_at(t).1;
    let dd = (curve.derivative_at(hi).1 - curve.derivative_at(lo).1) / (hi - lo);
    let speed = d.length_squared();
    if speed == 0.0 {
        return (d, Point3::ZERO);
    }
    let unit = d / speed.sqrt();
    (unit, (dd - unit * dd.dot(unit)) / speed)
}

/// The parameter of `curve` within `range` nearest `to`.
fn nearest_on(curve: &Curve3, (a, b): (f64, f64), to: Point3) -> f64 {
    let mut best = (f64::INFINITY, a);
    for k in 0..=256 {
        let t = a + (b - a) * f64::from(k) / 256.0;
        let far = curve.point_at(t).distance(to);
        if far < best.0 {
            best = (far, t);
        }
    }
    let mut t = best.1;
    for _ in 0..30 {
        let (p, d) = curve.derivative_at(t);
        let step = (to - p).dot(d) / d.length_squared().max(1e-300);
        t = (t + step).clamp(a.min(b), a.max(b));
        if step.abs() <= (b - a).abs() * 1e-14 {
            break;
        }
    }
    t
}

impl CurveEnd {
    /// How the curve is held at its end `at`, the points lying `free`
    /// from it, in `world`.
    fn held(
        &self,
        world: &workpiece_core::World,
        at: Point3,
        free: Point3,
    ) -> anyhow::Result<EndHeld> {
        if self.way == EndWay::Free {
            return Ok(EndHeld::default());
        }
        let (flip, length) = (self.flip, self.magnitude);
        let to = self.to.as_ref().context("pick what the end is held to")?;
        let source = &to.source;
        let edge = match source {
            Source::Topology(name) => world
                .topo
                .resolve::<workpiece_core::world::topo::EdgeId>(name)
                .and_then(|e| world.topo.edge(e))
                .and_then(|e| Some((world.topo.curve(e.curve)?.clone(), (e.t0, e.t1)))),
            _ => None,
        };
        let face = match source {
            Source::Topology(name) if world.topo.resolve::<FaceId>(name).is_some() => {
                Some(face_sheet(&world.topo, name)?)
            }
            _ => None,
        };
        Ok(match self.way {
            EndWay::Free => EndHeld::default(),
            EndWay::Tangent | EndWay::Curvature => {
                let (along, bend) = match edge {
                    Some((curve, range)) => bend_of(&curve, nearest_on(&curve, range, at)),
                    None => {
                        ensure!(
                            self.way == EndWay::Tangent,
                            "a curve bends as an edge does: pick an edge"
                        );
                        let axis: Reference<DatumAxis> = Reference::new(source.clone());
                        (world.resolve(&axis)?.direction(), Point3::ZERO)
                    }
                };
                EndHeld {
                    along: Some(along),
                    bend: (self.way == EndWay::Curvature).then_some(bend),
                    flip,
                    length,
                }
            }
            EndWay::InFace | EndWay::Normal => {
                let normal = match &face {
                    Some(sheet) => nearest(&sheet.faces[0], at).1,
                    None => {
                        let plane: Reference<workpiece_core::world::DatumPlane> =
                            Reference::new(source.clone());
                        world.resolve(&plane)?.normal()
                    }
                };
                let along = if self.way == EndWay::Normal {
                    normal
                } else {
                    let lying = free - normal * free.dot(normal);
                    let lying = lying
                        .try_normalize()
                        .context("the points run square to the face: the curve cannot lie in it")?;
                    // (Turned within the face as asked.)
                    let a = self.angle.to_radians();
                    lying * libm::cos(a) + normal.cross(lying) * libm::sin(a)
                };
                EndHeld {
                    along: Some(along),
                    bend: None,
                    flip,
                    length,
                }
            }
        })
    }
}

/// What a curve through points goes through, and how.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct CurveThroughArgs {
    /// What it goes through, in order: vertices, frames (their
    /// origins), and faces (at a point on each).
    #[arg(with = "through_field")]
    pub points: Vec<Reference<Anything>>,
    /// Where on the face at the same place in `points` it goes through
    /// (as the face was when it was pointed at; the point of the face
    /// nearest that, as the face is now); nothing for what is a point
    /// by itself.
    #[serde(default)]
    #[arg(hidden)]
    pub spots: Vec<Option<[f64; 3]>>,
    /// How far off the faces it goes through its points on them — a
    /// cable's radius, laid along them.
    #[serde(default = "nothing")]
    #[arg(
        label = "Off the faces",
        when = "self.spots.iter().any(Option::is_some)"
    )]
    pub offset: Measure,
    /// Whether it runs on from the last point back to the first.
    #[serde(default)]
    #[arg(
        label = "Ends",
        options = "Open|Closed",
        icons = "ends-open|ends-closed"
    )]
    pub closed: bool,
    /// How it leaves its first point (of an open one).
    #[serde(default)]
    #[arg(nested, with = "start_fields", when = "!self.closed")]
    pub start: CurveEnd,
    /// How it arrives at its last point.
    #[serde(default)]
    #[arg(nested, with = "end_fields", when = "!self.closed")]
    pub end: CurveEnd,
}

impl Default for CurveThroughArgs {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            spots: Vec::new(),
            offset: nothing(),
            closed: false,
            start: CurveEnd::default(),
            end: CurveEnd::default(),
        }
    }
}

/// The fields of how a curve through points runs at an end: the way,
/// as pictures, and what it is held to.
fn end_widgets(
    args: &CurveThroughArgs,
    label: &'static str,
    of: fn(&mut CurveThroughArgs) -> &mut CurveEnd,
) -> Vec<Widget<CurveThroughArgs>> {
    let now = of(&mut args.clone()).clone();
    let context_free = args.clone();
    // (Its caption says which way it is: the pictures alone do not.)
    use workpiece_core::arguments::Choices;
    let all = EndWay::ALL;
    let way = workpiece_core::widgets::Choice::new(
        format!("{label}: {}", now.way.label()),
        all.iter().map(|w| w.label().to_owned()).collect(),
        all.iter().position(|w| *w == now.way).unwrap_or(0),
        move |i: usize| {
            let way = all[i.min(all.len() - 1)];
            let mut new = context_free.clone();
            let end = of(&mut new);
            if end.way.kinds() != way.kinds() {
                end.to = None;
            }
            end.way = way;
            new
        },
    )
    .with_icons(all.iter().map(|w| w.icon()).collect())
    .with_icon("f-extent");
    let mut out = vec![way.into()];
    if now.way != EndWay::Free {
        let kinds = now.way.kinds();
        let said = match now.way {
            EndWay::Tangent => "Edge or axis",
            EndWay::Curvature => "Edge",
            _ => "Face or plane",
        };
        let (set, clear) = (args.clone(), args.clone());
        let input = workpiece_core::widgets::ReferenceInput::of_kind(
            said,
            kinds[0],
            now.to.as_ref().map(|r| r.source.clone()),
            move |source: Source| {
                let mut new = set.clone();
                of(&mut new).to = Some(source.into());
                new
            },
        )
        .taking(&kinds)
        .optional("Pick what it is held to", move || {
            let mut new = clear.clone();
            of(&mut new).to = None;
            new
        });
        out.push(input.into());
        // How full it is, which way within a face, and the flip.
        let put = |put: fn(&mut CurveEnd, f64)| {
            let now = args.clone();
            move |x: f64| {
                let mut new = now.clone();
                put(of(&mut new), x);
                new
            }
        };
        let mut row: Vec<Widget<CurveThroughArgs>> = vec![
            workpiece_core::widgets::NumericInput::new(
                "Tangent length ×",
                now.magnitude,
                put(|e, x| e.magnitude = x),
            )
            .into(),
        ];
        if now.way == EndWay::InFace {
            row.push(
                workpiece_core::widgets::NumericInput::new(
                    "Angle °",
                    now.angle,
                    put(|e, x| e.angle = x),
                )
                .into(),
            );
        }
        let flipped = args.clone();
        row.push(
            workpiece_core::widgets::ToolButton::new(
                "flip",
                "Flip",
                workpiece_core::Hotkey::key(if label == "Start" { 'X' } else { 'Z' }),
                move || {
                    let mut new = flipped.clone();
                    let end = of(&mut new);
                    end.flip = !end.flip;
                    new
                },
            )
            .with_hint("Run the other way along what it is held to")
            .into(),
        );
        out.push(workpiece_core::widgets::HBox::new(row).into());
    }
    out
}

/// Which end of a curve through points's arguments.
type EndOf = fn(&mut CurveThroughArgs) -> &mut CurveEnd;

/// The handle of how the curve runs at its end (`last`: its end, else
/// its start), held as `of` says: an arrow along the way it leaves, its
/// tip as far out as the end is full — dragged through the end, it runs
/// the other way; lying in a face, a knob moved in the face's tangent
/// plane, turning it within the face as well.
fn end_handle(
    args: &CurveThroughArgs,
    world: &workpiece_core::World,
    points: &[Point3],
    last: bool,
    of: EndOf,
) -> Option<workpiece_core::handles::Handle<CurveThroughArgs>> {
    let end = of(&mut args.clone()).clone();
    let n = points.len();
    if end.way == EndWay::Free || n < 2 || args.closed {
        return None;
    }
    let (at, forward) = if last {
        (points[n - 1], points[n - 1] - points[n - 2])
    } else {
        (points[0], points[1] - points[0])
    };
    let held = end.held(world, at, forward).ok()?;
    let way = held.way(forward)?;
    let reach = forward.length() / 3.0;
    if end.way != EndWay::InFace {
        let now = args.clone();
        let drag = move |x: f64| {
            let mut new = now.clone();
            let end = of(&mut new);
            if x < 0.0 {
                end.flip = !end.flip;
            }
            end.magnitude = (x.abs() / reach).max(1e-3);
            new
        };
        return LinearHandle::new(at, way, end.magnitude * reach, drag).map(Into::into);
    }
    // Lying in a face: its way from the way the points lean (turned by
    // nothing, not flipped).
    let plain = CurveEnd {
        angle: 0.0,
        flip: false,
        ..end.clone()
    };
    let lean = plain.held(world, at, forward).ok()?.way(forward)?;
    // (The face's normal, as the end is turned about it: what an end
    // held square to the face runs along.)
    let square = CurveEnd {
        way: EndWay::Normal,
        ..plain.clone()
    };
    let normal = square
        .held(world, at, forward)
        .ok()?
        .along?
        .try_normalize()?;
    let now = args.clone();
    let tip = at + way * (end.magnitude * reach);
    let handle = workpiece_core::handles::PlanarHandle::new(tip, normal, move |p| {
        let v = p - at;
        let v = v - normal * v.dot(normal);
        let mut new = now.clone();
        let end = of(&mut new);
        end.magnitude = (v.length() / reach).max(1e-3);
        let angle = libm::atan2(normal.cross(lean).dot(v), lean.dot(v)).to_degrees();
        // (Beyond square to the points it is the other way along, turned
        // back.)
        end.flip = angle.abs() > 90.0;
        end.angle = if end.flip {
            angle - 180.0_f64.copysign(angle)
        } else {
            angle
        };
        new
    })?
    .from(at);
    Some(handle.into())
}

fn start_fields(args: &CurveThroughArgs, _: &EditContext<'_>) -> Vec<Widget<CurveThroughArgs>> {
    end_widgets(args, "Start", |a| &mut a.start)
}

fn end_fields(args: &CurveThroughArgs, _: &EditContext<'_>) -> Vec<Widget<CurveThroughArgs>> {
    end_widgets(args, "End", |a| &mut a.end)
}

/// Adds a smooth curve through picked points, in the order picked, as
/// a wire body named after the operation's id (its edge `{id}/e0`).
pub type CurveThrough = workpiece_core::Step<CurveThroughArgs>;

impl CurveThroughArgs {
    /// The points the curve goes through, in `world`.
    fn places(&self, builder: &dyn Builder) -> anyhow::Result<Vec<Point3>> {
        let offset = (*builder).measure(&self.offset, "the distance off the faces")?;
        self.places_in(builder.tracked(), offset)
    }

    /// The points the curve goes through, in `world`, `offset` off the
    /// faces they are on.
    fn places_in(&self, world: &workpiece_core::World, offset: f64) -> anyhow::Result<Vec<Point3>> {
        let mut points = Vec::new();
        for (k, source) in self.points.iter().enumerate() {
            points.push(match self.spots.get(k).copied().flatten() {
                // A point on a face: where the face is nearest to where
                // it was put, and off it.
                Some(at) => {
                    let sheet = face_sheet(&world.topo, source.name())?;
                    let (on, out) = nearest(&sheet.faces[0], Point3::from_array(at));
                    on + out * offset
                }
                None => Position::resolve(world, source)?.0,
            });
        }
        Ok(points)
    }

    /// The curve, through `points`.
    fn curve(&self, world: &workpiece_core::World, points: &[Point3]) -> anyhow::Result<Curve3> {
        let n = points.len();
        let ends = if self.closed || n < 2 {
            [EndHeld::default(); 2]
        } else {
            [
                self.start.held(world, points[0], points[1] - points[0])?,
                self.end
                    .held(world, points[n - 1], points[n - 1] - points[n - 2])?,
            ]
        };
        through(points, self.closed, ends)
    }
}

impl Operation for CurveThroughArgs {
    const KIND: &'static str = "CurveThrough";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let points = self.places(builder)?;
        let curve = self.curve(builder.tracked(), &points)?;
        Ok(wire(id, whole(curve)))
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        (): &(),
    ) -> EditVisualization<Edit<CurveThroughArgs, ()>> {
        let args = self;
        let fields = workpiece_core::Arguments::fields(args, context);
        let mut handles = BTreeMap::new();
        let offset = args
            .offset
            .resolve(context.parameters)
            .unwrap_or(args.offset.value);
        if let Ok(points) = args.places_in(context.world, offset) {
            let ends: [(&str, bool, EndOf); 2] = [
                ("start", false, |a| &mut a.start),
                ("end", true, |a| &mut a.end),
            ];
            for (name, last, of) in ends {
                if let Some(handle) = end_handle(args, context.world, &points, last, of) {
                    handles.insert(name.to_owned(), handle);
                }
            }
        }
        EditVisualization::new(workpiece_core::widgets::VBox::new(fields), handles).map(Edit::args)
    }

    fn summary(&self) -> String {
        let closed = if self.closed { ", closed" } else { "" };
        format!("through {} points{closed}", self.points.len())
    }
}

/// The box of what the curve goes through: what is picked is added in
/// order (a face at the point pointed at; again, at another); picking a
/// point that is in it already takes it out.
fn through_field(
    args: &CurveThroughArgs,
    context: &EditContext<'_>,
) -> Vec<Widget<CurveThroughArgs>> {
    let picked = Reference::sources(&args.points);
    let set = ui::set(args, |a, picked: Vec<Source>| {
        // What went out of the box takes its place on a face with it.
        let was = Reference::sources(&a.points);
        let mut spots = a.spots.clone();
        spots.resize(was.len(), None);
        if picked.len() + 1 == was.len() {
            let gone = (0..picked.len())
                .find(|&k| picked[k] != was[k])
                .unwrap_or(picked.len());
            spots.remove(gone);
        } else {
            spots.resize(picked.len(), None);
        }
        a.spots = spots;
        a.points = Reference::each(picked);
    });
    let at = {
        let (args, world) = (args.clone(), context.world.clone());
        move |source: Source, at: Point3| {
            let mut a = args.clone();
            a.spots.resize(a.points.len(), None);
            let face = matches!(&source, Source::Topology(name)
                if world.topo.resolve::<FaceId>(name).is_some());
            let held = a.points.iter().position(|p| p.source == source);
            match held {
                // A point picked again goes out; a face takes another
                // point on it.
                Some(k) if !face => {
                    a.points.remove(k);
                    a.spots.remove(k);
                }
                _ => {
                    a.points.push(source.into());
                    a.spots.push(face.then(|| at.to_array()));
                }
            }
            a
        }
    };
    let count = args.points.len();
    let said = match count {
        0 => "Pick the points in order: vertices, frames, or places on faces".to_owned(),
        1 => "1 point: pick the next".to_owned(),
        n => format!("{n} points, in the order picked"),
    };
    vec![
        ReferenceList::new("Through", THROUGH.to_vec(), picked, set)
            .required()
            .picked_at(at)
            .into(),
        Label::new("", said, Mood::Plain).into(),
    ]
}

/// A helix's axis, radius, rise, turns and growth.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct HelixArgs {
    /// The axis it turns about.
    pub axis: Option<Reference<DatumAxis>>,
    /// Its radius where it starts.
    pub radius: Measure,
    /// How far it advances along the axis in a turn; nothing for a flat
    /// spiral.
    pub pitch: Measure,
    /// How many turns it makes.
    pub turns: Measure,
    /// How much its radius grows in a turn: a spiral.
    #[serde(default = "nothing")]
    #[arg(label = "Grows a turn")]
    pub grow: Measure,
    /// Where about the axis it starts, in degrees from the axis's own
    /// zero direction (a frame's axis: its next axis; z: x).
    #[serde(default = "nothing")]
    #[arg(label = "Start angle °")]
    pub start: Measure,
    /// Whether it is a left-handed helix.
    #[serde(default)]
    #[arg(flip, row)]
    pub left: bool,
}

impl Default for HelixArgs {
    fn default() -> Self {
        Self {
            axis: None,
            radius: Measure::new(10.0),
            pitch: Measure::new(5.0),
            turns: Measure::new(3.0),
            grow: nothing(),
            start: nothing(),
            left: false,
        }
    }
}

/// Adds a helix about an axis (or, growing as it turns, a spiral) as a
/// wire body named after the operation's id (its edge `{id}/e0`).
pub type Helix = workpiece_core::Step<HelixArgs>;

/// Where a helix is: its axis's point and direction, the direction it
/// starts in from the axis and its zero direction, and the way it turns
/// about the axis.
struct Laid {
    origin: Point3,
    axis: Point3,
    zero: Point3,
    start: Point3,
    sense: f64,
}

impl Laid {
    fn of(axis: &DatumAxis, start_degrees: f64, left: bool) -> Self {
        let (origin, axis) = (axis.origin(), axis.direction().normalize_or_zero());
        let zero = axis.any_orthonormal_vector();
        let start = rotation(axis, start_degrees.to_radians()) * zero;
        Self {
            origin,
            axis,
            zero,
            start,
            sense: if left { -1.0 } else { 1.0 },
        }
    }

    /// The direction from the axis after `turns` turns.
    fn after(&self, turns: f64) -> Point3 {
        let angle = self.sense * turns * std::f64::consts::TAU;
        rotation(self.axis, angle) * self.start
    }
}

impl Operation for HelixArgs {
    const KIND: &'static str = "Helix";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let args = self;
        let radius = (*builder).measure(&args.radius, "the radius")?;
        let pitch = (*builder).measure(&args.pitch, "the pitch")?;
        let turns = (*builder).measure(&args.turns, "the turns")?;
        let grow = (*builder).measure(&args.grow, "the growth")?;
        let start = (*builder).measure(&args.start, "the start angle")?;
        ensure!(radius > 0.0, "a helix has some radius");
        ensure!(
            pitch != 0.0 || grow != 0.0,
            "a helix advances as it turns, or a spiral grows"
        );
        let axis = args.axis.as_ref().context("pick the axis of the helix")?;
        let axis = builder.tracked().resolve(axis)?;
        let laid = Laid::of(&axis, start, args.left);
        let from = laid.origin + laid.start * radius;
        let curve = workpiece_shape::swept::helix(
            laid.origin,
            laid.axis,
            from,
            pitch,
            turns,
            grow,
            args.left,
        )?;
        Ok(wire(id, whole(curve)))
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        (): &(),
    ) -> EditVisualization<Edit<HelixArgs, ()>> {
        let args = self;
        let fields = workpiece_core::Arguments::fields(args, context);
        let mut handles = BTreeMap::new();
        let value = |m: &Measure| m.resolve(context.parameters).unwrap_or(m.value);
        let axis = args
            .axis
            .as_ref()
            .and_then(|a| context.world.resolve(a).ok());
        if let Some(axis) = axis {
            let (radius, pitch, turns, grow, start) = (
                value(&args.radius),
                value(&args.pitch),
                value(&args.turns),
                value(&args.grow),
                value(&args.start),
            );
            let laid = Laid::of(&axis, start, args.left);
            let height = pitch * turns;
            let top = laid.origin + laid.axis * height;
            let end = laid.after(turns);
            let mut add =
                |name: &str, handle: Option<workpiece_core::handles::Handle<HelixArgs>>| {
                    if let Some(handle) = handle {
                        handles.insert(name.to_owned(), handle);
                    }
                };
            // Its radius where it starts, out from the axis to the start.
            let set = ui::set(args, |a, r: f64| a.radius = Measure::new(r.max(1e-9)));
            add(
                "radius",
                LinearHandle::new(laid.origin, laid.start, radius, set).map(Into::into),
            );
            // (The rings that turn it stand a little off its ends along
            // the axis: their knobs clear of the arrows at its ends.)
            let apart = laid.axis * (0.3 * radius.abs().max(height.abs() * 0.1));
            // Where it starts, turned about the axis.
            let set = ui::set(args, |a, degrees: f64| a.start = Measure::new(degrees));
            add(
                "start",
                AngularHandle::new(laid.origin - apart, laid.axis, laid.zero, start, set)
                    .map(Into::into),
            );
            // How high it rises, up the axis: the pitch, for the turns it
            // makes.
            let set = ui::set(args, move |a, h: f64| {
                if turns > 0.0 {
                    a.pitch = Measure::new(h / turns);
                }
            });
            add(
                "height",
                LinearHandle::new(laid.origin, laid.axis, height, set).map(Into::into),
            );
            // How many turns, turned about the axis at its top.
            let set = ui::set(args, |a, degrees: f64| {
                a.turns = Measure::new((degrees / 360.0).max(0.01));
            });
            add(
                "turns",
                AngularHandle::new(
                    top + apart,
                    laid.axis * laid.sense,
                    laid.start,
                    turns * 360.0,
                    set,
                )
                .map(Into::into),
            );
            // Its radius where it ends: out from the axis at its top;
            // more than where it starts, a spiral that grows.
            let set = ui::set(args, move |a, r: f64| {
                if turns > 0.0 {
                    a.grow = Measure::new((r - radius) / turns);
                }
            });
            add(
                "end radius",
                LinearHandle::new(top, end, radius + grow * turns, set).map(Into::into),
            );
        }
        EditVisualization::new(workpiece_core::widgets::VBox::new(fields), handles).map(Edit::args)
    }

    fn summary(&self) -> String {
        let a = self;
        if a.grow.value != 0.0 && a.pitch.value == 0.0 {
            format!("a spiral of {} turns", a.turns)
        } else {
            format!("a helix of {} turns", a.turns)
        }
    }
}

/// A curve given by equations: its x, y and z as formulas of `t`, as
/// `t` runs from one number to another, in a frame.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct EquationCurveArgs {
    /// The frame its coordinates are in; the origin's, if none.
    #[serde(default)]
    pub frame: Option<Reference<workpiece_core::world::DatumFrame>>,
    /// x as a formula of `t` (and of the part's parameters): `+ - * / ^`,
    /// `sqrt`, `abs`, `sin`, `cos`, `tan` (of degrees), `min`, `max`, `pi`.
    #[arg(label = "x(t)")]
    pub x: String,
    /// y as a formula of `t`.
    #[arg(label = "y(t)")]
    pub y: String,
    /// z as a formula of `t`.
    #[arg(label = "z(t)")]
    pub z: String,
    /// Where `t` starts.
    #[arg(label = "t from")]
    pub from: Measure,
    /// Where `t` ends.
    #[arg(label = "t to", row)]
    pub to: Measure,
    /// How many points along it the curve is fitted through: more follow
    /// a curve that turns quickly more closely.
    #[arg(label = "Points")]
    pub points: usize,
}

impl Default for EquationCurveArgs {
    fn default() -> Self {
        // A helix of two turns: t in degrees, as the formulas' sine and
        // cosine take it.
        Self {
            frame: None,
            x: "20 * cos(t)".into(),
            y: "20 * sin(t)".into(),
            z: "t / 36".into(),
            from: Measure::new(0.0),
            to: Measure::new(720.0),
            points: 96,
        }
    }
}

/// Adds the curve that formulas of `t` give its x, y and z by (in a
/// frame) as a wire body named after the operation's id (its edge
/// `{id}/e0`): a smooth curve through as many of its points as asked,
/// closed if it ends where it starts.
pub type EquationCurve = workpiece_core::Step<EquationCurveArgs>;

impl EquationCurveArgs {
    /// The points of the curve, `count` of them evenly along `t` from
    /// `from` to `to`, in the frame's coordinates; with `parameters` for
    /// what else the formulas name.
    pub fn points_of(
        &self,
        parameters: &workpiece_core::Parameters,
        from: f64,
        to: f64,
        count: usize,
    ) -> anyhow::Result<Vec<Point3>> {
        let mut with_t = parameters.clone();
        let mut out = Vec::with_capacity(count);
        for k in 0..count {
            let t = from + (to - from) * k as f64 / (count - 1) as f64;
            with_t.insert("t".into(), t);
            let of = |formula: &str, which: &str| {
                workpiece_core::measure::evaluate(formula, &with_t)
                    .with_context(|| format!("{which} at t = {t}"))
            };
            out.push(Point3::new(
                of(&self.x, "x")?,
                of(&self.y, "y")?,
                of(&self.z, "z")?,
            ));
        }
        Ok(out)
    }
}

impl Operation for EquationCurveArgs {
    const KIND: &'static str = "EquationCurve";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let from = (*builder).measure(&self.from, "where t starts")?;
        let to = (*builder).measure(&self.to, "where t ends")?;
        ensure!(from != to, "t runs from one number to another");
        ensure!(
            (4..=5000).contains(&self.points),
            "fit it through 4 to 5000 points"
        );
        let pose = match &self.frame {
            Some(frame) => builder.tracked().resolve(frame)?.pose(),
            None => workpiece_core::Pose::IDENTITY,
        };
        let mut points: Vec<Point3> = self
            .points_of(builder.parameters(), from, to, self.points)?
            .into_iter()
            .map(|p| pose.transform_point(p))
            .collect();
        // (Where the formulas stand still, one point stands for them.)
        points.dedup_by(|a, b| a.distance(*b) <= 1e-9 * (1.0 + b.length()));
        let reach = points
            .iter()
            .fold(0.0_f64, |m, p| m.max(p.length()))
            .max(1.0);
        let closed =
            points.len() > 3 && points[0].distance(points[points.len() - 1]) <= 1e-7 * reach;
        if closed {
            points.pop();
        }
        let curve = through(&points, closed, [EndHeld::default(); 2])?;
        Ok(wire(id, whole(curve)))
    }

    fn summary(&self) -> String {
        format!("({}, {}, {})", self.x, self.y, self.z)
    }
}

/// The two faces a crossing is of.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    workpiece_core::Arguments,
)]
pub struct CurveIntersectionArgs {
    /// One face.
    #[arg(label = "First face")]
    pub first: Option<Reference<FaceId>>,
    /// The other.
    #[arg(label = "Second face")]
    pub second: Option<Reference<FaceId>>,
}

/// Adds where two faces cross as a wire body named after the
/// operation's id: its edges `{id}/e0`, `{id}/e1`, … one a piece.
pub type CurveIntersection = workpiece_core::Step<CurveIntersectionArgs>;

impl Operation for CurveIntersectionArgs {
    const KIND: &'static str = "CurveIntersection";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let args = self;
        let first = args.first.as_ref().context("pick the first face")?;
        let second = args.second.as_ref().context("pick the second face")?;
        let topo = &builder.tracked().topo;
        let pieces = crossing(
            &face_sheet(topo, first.name())?,
            &face_sheet(topo, second.name())?,
        )?;
        Ok(wire(id, pieces))
    }

    fn summary(&self) -> String {
        "where two faces cross".to_owned()
    }
}

/// What is thrown onto which faces, and along what.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    workpiece_core::Arguments,
)]
pub struct CurveProjectionArgs {
    /// The faces it is thrown onto.
    #[arg(label = "Onto faces", required = "pick the faces to throw onto")]
    pub onto: Vec<Reference<FaceId>>,
    /// What is thrown: edges, curves in space (wire bodies), sketches
    /// (all their curves).
    #[arg(with = "curves_field")]
    pub curves: Vec<Reference<Anything>>,
    /// The direction it is thrown along; none for a sketch's normal.
    #[arg(label = "Along", empty = "Normal of the sketch")]
    pub along: Option<Reference<DatumAxis>>,
}

/// Adds curves thrown onto faces along a direction — edges, curves in
/// space, the curves of sketches — as a wire body named after the
/// operation's id: its edges `{id}/e0`, `{id}/e1`, … one a piece.
pub type CurveProjection = workpiece_core::Step<CurveProjectionArgs>;

/// The kinds of what a projection throws.
const THROWN: [ReferenceKind; 3] = [
    ReferenceKind::Profile,
    ReferenceKind::Edge,
    ReferenceKind::Body,
];

/// The box of what is thrown onto the faces.
fn curves_field(
    args: &CurveProjectionArgs,
    _: &EditContext<'_>,
) -> Vec<Widget<CurveProjectionArgs>> {
    let set = ui::set(args, |a, picked: Vec<Source>| {
        a.curves = Reference::each(picked)
    });
    vec![
        ReferenceList::new(
            "Project",
            THROWN.to_vec(),
            Reference::sources(&args.curves),
            set,
        )
        .required()
        .into(),
    ]
}

impl Operation for CurveProjectionArgs {
    const KIND: &'static str = "CurveProjection";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let args = self;
        let world = builder.tracked();
        let topo = &world.topo;
        ensure!(!args.curves.is_empty(), "pick what to throw onto the faces");
        let along = args
            .along
            .as_ref()
            .map(|a| Ok::<_, anyhow::Error>(world.resolve(a)?.direction()))
            .transpose()?;
        // What is thrown, each curve with its range and the direction it
        // goes along.
        let mut thrown: Vec<(Curve3, (f64, f64), Point3)> = Vec::new();
        for source in &args.curves {
            match &source.source {
                Source::Profile(name) => {
                    let profile = world
                        .profiles
                        .get(name)
                        .with_context(|| format!("there is no sketch {name:?}"))?;
                    let frame = workpiece_shape::sweep::Frame::of(profile);
                    let way = along.unwrap_or_else(|| frame.normal());
                    for edge in &profile.edges {
                        let curve = &edge.curve;
                        let points = curve
                            .control_points()
                            .iter()
                            .map(|&p| frame.place(p))
                            .collect();
                        let lifted = Curve3::new(
                            curve.degree(),
                            curve.knots().to_vec(),
                            points,
                            Some(curve.weights().to_vec()),
                        )?;
                        thrown.push((lifted, (edge.t0, edge.t1), way));
                    }
                }
                Source::Topology(name) => {
                    let way = along.context("pick the direction to throw it along")?;
                    let edges: Vec<workpiece_core::world::topo::EdgeId> =
                        match topo.resolve::<BodyId>(name).and_then(|b| topo.body(b)) {
                            Some(body) if body.kind == BodyKind::Wire => body.free_edges.clone(),
                            Some(_) => {
                                anyhow::bail!("{name:?} is a body, but no curve: pick its edges")
                            }
                            None => {
                                vec![topo.resolve(name).with_context(|| {
                                    format!("there is no edge or curve {name:?}")
                                })?]
                            }
                        };
                    for id in edges {
                        let edge = topo.edge(id).context("an edge is gone")?;
                        let line = topo.curve(edge.curve).context("an edge without a curve")?;
                        thrown.push((line.clone(), (edge.t0, edge.t1), way));
                    }
                }
                other => anyhow::bail!("{} cannot be thrown onto a face", other.described()),
            }
        }
        let faces: Vec<Solid> = args
            .onto
            .iter()
            .map(|f| face_sheet(topo, f.name()))
            .collect::<anyhow::Result<_>>()?;
        let mut found = Vec::new();
        for (k, (line, range, way)) in thrown.iter().enumerate() {
            let way = way.try_normalize().context("the direction has no length")?;
            for onto in &faces {
                // The curve carried along the direction, both ways, as
                // far as the face is: where that wall crosses the face.
                let (lo, hi) = onto.extent();
                let from = line.point_at(range.0);
                let size = (hi - lo).length();
                let corners = (0..8).map(|c| {
                    let pick = |bit: usize, a: f64, b: f64| if c & bit == 0 { a } else { b };
                    Point3::new(
                        pick(1, lo.x, hi.x),
                        pick(2, lo.y, hi.y),
                        pick(4, lo.z, hi.z),
                    )
                });
                let (near, far) = corners.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                    let s = (p - from).dot(way);
                    (a.min(s), b.max(s))
                });
                let (near, far) = (near - size * 0.1, far + size * 0.1);
                let wall = workpiece_shape::ruled(
                    line,
                    *range,
                    way * (far - near),
                    &format!("{}/w{k}", id),
                )?
                .moved(&|p| p + way * near)?;
                if let Ok(pieces) = crossing(&wall, onto) {
                    found.extend(pieces);
                }
            }
        }
        ensure!(
            !found.is_empty(),
            "along the direction, the curves miss the faces"
        );
        Ok(wire(id, found))
    }

    fn summary(&self) -> String {
        let n = self.curves.len();
        format!(
            "{n} {} thrown onto {} faces",
            if n == 1 { "curve" } else { "curves" },
            self.onto.len()
        )
    }
}

/// All of `curve`.
fn whole(curve: Curve3) -> Vec<Piece> {
    let range = curve.domain();
    vec![(Arc::new(curve), range)]
}

/// What a curve step makes: the wire body `id` of `curves`.
fn wire(id: &str, curves: Vec<Piece>) -> workpiece_core::Made<'static> {
    let made = move |topo: &mut Topo, name: &str| write_wire(topo, name, &curves).map(|_| ());
    workpiece_core::Made::body(id, made)
}

/// A curve, and the part of it that counts.
pub type Piece = (Arc<Curve3>, (f64, f64));

/// Where the sheets `a` and `b` cross: the pieces of the crossing that
/// are on both, each a curve and the part of it that counts.
pub fn crossing(a: &Solid, b: &Solid) -> anyhow::Result<Vec<Piece>> {
    let reach = {
        let ((lo, hi), (lo2, hi2)) = (a.extent(), b.extent());
        (hi.max(hi2) - lo.min(lo2)).length()
    };
    ensure!(reach > 0.0, "the faces have some size");
    // Where the faces meet: where they cross, and where an edge of one
    // lies in the other (two faces of a body side by side meet along
    // the edge between them).
    let found = workpiece_boolean::meeting_curves(a, b)
        .map_err(|why| anyhow::anyhow!("where the faces cross could not be told: {why}"))?;
    let found: Vec<Piece> = found
        .into_iter()
        .filter(|(c, (t0, t1))| {
            let (p, q) = (c.point_at(*t0), c.point_at(*t1));
            let middle = c.point_at((t0 + t1) / 2.0);
            p.distance(q).max(p.distance(middle)) > reach * 1e-9
        })
        .collect();
    ensure!(!found.is_empty(), "the faces do not cross in a curve");
    Ok(found)
}

/// Adds `curves` (each with the part of it that counts) to `topo` as a
/// wire body called `name`, its edges `{name}/e0`, …; ends at one place
/// are one vertex.
pub fn write_wire(topo: &mut Topo, name: &str, curves: &[Piece]) -> anyhow::Result<BodyId> {
    ensure!(!curves.is_empty(), "there is no curve");
    let ends: Vec<[Point3; 2]> = curves
        .iter()
        .map(|(c, (t0, t1))| [c.point_at(*t0), c.point_at(*t1)])
        .collect();
    let size = ends
        .iter()
        .flatten()
        .fold(0.0_f64, |m, p| m.max(p.length()));
    let longest = ends.iter().map(|e| e[0].distance(e[1])).fold(0.0, f64::max);
    let tolerance = size.max(longest).max(1e-9) * 1e-9;
    let mut vertices: Vec<(Point3, workpiece_core::world::topo::VertexId)> = Vec::new();
    let mut edges = Vec::new();
    for (k, (curve, (t0, t1))) in curves.iter().enumerate() {
        let mut at = |topo: &mut Topo, p: Point3| -> anyhow::Result<_> {
            if let Some((_, v)) = vertices
                .iter()
                .find(|(q, _)| q.distance(p) <= tolerance * 100.0)
            {
                return Ok(*v);
            }
            let v = topo.add_vertex(Vertex {
                point: p,
                tolerance: tolerance * 100.0,
            })?;
            vertices.push((p, v));
            Ok(v)
        };
        let (start, end) = (at(topo, ends[k][0])?, at(topo, ends[k][1])?);
        let curve = topo.add_curve((**curve).clone());
        let edge = topo.add_edge(Edge {
            curve,
            t0: *t0,
            t1: *t1,
            start,
            end,
            tolerance,
            smooth: false,
        })?;
        topo.set_name(edge, format!("{name}/e{k}"))?;
        edges.push(edge);
    }
    let body = topo.add_body(Body {
        kind: BodyKind::Wire,
        lumps: Vec::new(),
        free_edges: edges,
        free_vertices: Vec::new(),
    })?;
    topo.set_name(body, name)?;
    Ok(body)
}

/// The point of `face`'s surface nearest `to`, and the way out of the
/// body there.
fn nearest(face: &workpiece_boolean::model::Face, to: Point3) -> (Point3, Point3) {
    let surface = &face.surface;
    let ((u0, u1), (v0, v1)) = surface.domain();
    // From the nearest of a grid of its points, closer step by step.
    const GRID: usize = 16;
    let mut best = (f64::INFINITY, u0, v0);
    for i in 0..=GRID {
        for j in 0..=GRID {
            let u = u0 + (u1 - u0) * i as f64 / GRID as f64;
            let v = v0 + (v1 - v0) * j as f64 / GRID as f64;
            let far = surface.point_at(u, v).distance(to);
            if far < best.0 {
                best = (far, u, v);
            }
        }
    }
    let (_, mut u, mut v) = best;
    for _ in 0..40 {
        let (p, du, dv) = surface.derivatives_at(u, v);
        let off = to - p;
        // (The step in u and v that takes the point nearest in the
        // tangent plane.)
        let (a, b, c) = (du.dot(du), du.dot(dv), dv.dot(dv));
        let (r, s) = (off.dot(du), off.dot(dv));
        let det = a * c - b * b;
        if det.abs() < 1e-300 {
            break;
        }
        let (su, sv) = ((r * c - s * b) / det, (s * a - r * b) / det);
        u = (u + su).clamp(u0, u1);
        v = (v + sv).clamp(v0, v1);
        if su.abs() <= 1e-14 * (u1 - u0) && sv.abs() <= 1e-14 * (v1 - v0) {
            break;
        }
    }
    let (p, du, dv) = surface.derivatives_at(u, v);
    let normal = du.cross(dv).normalize_or_zero();
    (p, if face.outward { normal } else { -normal })
}

/// The sheet of the one face called `name`, of whatever body has it.
fn face_sheet(topo: &Topo, name: &str) -> anyhow::Result<Solid> {
    for (id, body) in topo.bodies().iter() {
        let solid = match body.kind {
            BodyKind::Solid => read(topo, id),
            BodyKind::Sheet => read_sheet(topo, id),
            _ => continue,
        };
        let Ok(solid) = solid else {
            continue;
        };
        let found = solid
            .faces
            .iter()
            .position(|f| f.name.as_deref() == Some(name) || f.also.iter().any(|n| n == name));
        if let Some(face) = found {
            return Ok(workpiece_shape::faces_of(&solid, &[face]));
        }
    }
    anyhow::bail!("there is no face {name:?}")
}

/// Curves seen from two sides, each with the way it is seen along: the
/// curve in space that looks like the first from the one side and like
/// the second from the other.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Default,
    serde::Serialize,
    serde::Deserialize,
    workpiece_core::Arguments,
)]
pub struct CurveFromViewsArgs {
    /// What it looks like from the first side: curves of sketches (or
    /// sketches whole), edges, curves in space.
    #[arg(with = "first_field")]
    pub first: Vec<Reference<Anything>>,
    /// The way the first is seen along: an axis, a straight edge, a
    /// plane's or a flat face's normal; none for the normal of the
    /// sketch its curves are of.
    #[serde(default)]
    #[arg(with = "first_along_field")]
    pub first_along: Option<Reference<Anything>>,
    /// What it looks like from the second side.
    #[arg(with = "second_field")]
    pub second: Vec<Reference<Anything>>,
    /// The way the second is seen along.
    #[serde(default)]
    #[arg(with = "second_along_field")]
    pub second_along: Option<Reference<Anything>>,
}

/// Adds the curve that two views of it make, as a wire body named after
/// the operation's id (its edges `{id}/e0`, `{id}/e1`, …): each view's
/// curves swept along the way it is seen, where the two walls cross.
pub type CurveFromViews = workpiece_core::Step<CurveFromViewsArgs>;

/// The kinds a view's box takes.
const VIEWED: [ReferenceKind; 4] = [
    ReferenceKind::SketchCurve,
    ReferenceKind::Profile,
    ReferenceKind::Edge,
    ReferenceKind::Body,
];

/// The box of a view's curves.
fn view_list<A: 'static>(
    label: &str,
    curves: &[Reference<Anything>],
    with: impl Fn(Vec<Source>) -> A + 'static,
) -> Widget<A> {
    // (One picked, the other view's box is next: picked again, a box
    // takes more.)
    ReferenceList::new(label, VIEWED.to_vec(), Reference::sources(curves), with)
        .required()
        .moving_on()
        .into()
}

fn first_field(args: &CurveFromViewsArgs, _: &EditContext<'_>) -> Vec<Widget<CurveFromViewsArgs>> {
    let set = ui::set(args, |a, picked: Vec<Source>| {
        a.first = Reference::each(picked)
    });
    vec![view_list("First view", &args.first, set)]
}

fn second_field(args: &CurveFromViewsArgs, _: &EditContext<'_>) -> Vec<Widget<CurveFromViewsArgs>> {
    let set = ui::set(args, |a, picked: Vec<Source>| {
        a.second = Reference::each(picked)
    });
    vec![view_list("Second view", &args.second, set)]
}

fn first_along_field(
    args: &CurveFromViewsArgs,
    _: &EditContext<'_>,
) -> Vec<Widget<CurveFromViewsArgs>> {
    let (set, clear) = (args.clone(), args.clone());
    vec![ui::direction_input(
        &args.first_along,
        move |way| CurveFromViewsArgs {
            first_along: Some(way.into()),
            ..set.clone()
        },
        move || CurveFromViewsArgs {
            first_along: None,
            ..clear.clone()
        },
    )]
}

fn second_along_field(
    args: &CurveFromViewsArgs,
    _: &EditContext<'_>,
) -> Vec<Widget<CurveFromViewsArgs>> {
    let (set, clear) = (args.clone(), args.clone());
    vec![ui::direction_input(
        &args.second_along,
        move |way| CurveFromViewsArgs {
            second_along: Some(way.into()),
            ..set.clone()
        },
        move || CurveFromViewsArgs {
            second_along: None,
            ..clear.clone()
        },
    )]
}

/// A curve and the parameters the part of it that counts is between.
type Stretch = (Curve3, f64, f64);

/// The pieces of curve a view is, and the way it is seen along: as
/// picked, or the normal of the one sketch its curves are all of.
fn view(
    world: &workpiece_core::World,
    curves: &[Reference<Anything>],
    along: &Option<Reference<Anything>>,
    which: &str,
) -> anyhow::Result<(Vec<Stretch>, Point3)> {
    ensure!(!curves.is_empty(), "pick the curves of the {which} view");
    let names: Vec<&str> = curves.iter().map(|c| c.name()).collect();
    let pieces = workpiece_shape::outline::curve_pieces(world, &names)?;
    let way = match along {
        Some(way) => workpiece_shape::outline::direction_of(world, way)?,
        None => {
            let mut planes = curves.iter().map(|c| match &c.source {
                Source::Profile(name) => world.profile_named(name).map(|(p, _)| &p.plane),
                _ => None,
            });
            let first = planes.next().flatten();
            let one = first.filter(|f| {
                planes.all(|p| p.is_some_and(|p| p.normal().cross(f.normal()).length() < 1e-9))
            });
            one.map(|p| p.normal())
                .with_context(|| format!("pick the way the {which} view is seen along"))?
        }
    };
    let way = way.try_normalize().context("the direction has no length")?;
    Ok((pieces, way))
}

impl Operation for CurveFromViewsArgs {
    const KIND: &'static str = "CurveFromViews";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let world = builder.tracked();
        let (a, way_a) = view(world, &self.first, &self.first_along, "first")?;
        let (b, way_b) = view(world, &self.second, &self.second_along, "second")?;
        ensure!(
            way_a.cross(way_b).length() > 1e-6,
            "the two views are seen the same way: they meet nowhere in particular"
        );
        // How far the walls reach: past all of both views, either way.
        let points: Vec<Point3> = a
            .iter()
            .chain(&b)
            .flat_map(|(c, t0, t1)| c.polyline(*t0, *t1))
            .collect();
        let size = points
            .iter()
            .flat_map(|p| points.iter().map(move |q| p.distance(*q)))
            .fold(0.0_f64, f64::max)
            .max(1e-6);
        let walls = |pieces: &[Stretch], way: Point3, name: &str| {
            pieces
                .iter()
                .enumerate()
                .map(|(k, (curve, t0, t1))| {
                    let from = curve.point_at(*t0);
                    let (near, far) = points.iter().fold((0.0_f64, 0.0_f64), |(n, f), p| {
                        let s = (*p - from).dot(way);
                        (n.min(s), f.max(s))
                    });
                    let (near, far) = (near - size * 0.1, far + size * 0.1);
                    let wall = workpiece_shape::ruled(
                        curve,
                        (*t0, *t1),
                        way * (far - near),
                        &format!("{id}/{name}{k}"),
                    )?;
                    Ok(wall.moved(&|p| p + way * near)?)
                })
                .collect::<anyhow::Result<Vec<Solid>>>()
        };
        let (walls_a, walls_b) = (walls(&a, way_a, "a")?, walls(&b, way_b, "b")?);
        let mut found = Vec::new();
        for wa in &walls_a {
            for wb in &walls_b {
                if let Ok(pieces) = crossing(wa, wb) {
                    found.extend(pieces);
                }
            }
        }
        ensure!(
            !found.is_empty(),
            "the two views meet nowhere: seen along their ways, they do not overlap"
        );
        Ok(wire(id, found))
    }

    fn summary(&self) -> String {
        format!(
            "from two views: {} and {} curves",
            self.first.len(),
            self.second.len()
        )
    }
}
