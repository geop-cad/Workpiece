//! How a cable is routed: the points it goes by, each on a surface or
//! through the centre of a round edge, placed by hand or by distances to
//! what is beside it; and how it is routed in the view, by dragging.

use std::rc::Rc;
use std::sync::Arc;

use anyhow::Context;
use workpiece_core::handles::{CanvasEventKind, Handle, Space, SpaceEvent, SpaceShape, Tone};
use workpiece_core::math::Point3;
use workpiece_core::measure::Parameters;
use workpiece_core::widgets::{
    ConnectorInput, HBox, Label, Mood, NumericInput, Scope, ToolButton, Widget,
};
use workpiece_core::world::cable::world_at;
use workpiece_core::world::topo::FaceId;
use workpiece_core::world::{Cable, CablePoint, DatumAxis, DatumPlane, Through, World};
use workpiece_core::{Edit, EditContext, Hotkey, Key, Measure, Resolve, Source};
use workpiece_ops_instances::connector::{self, Snap};
use workpiece_rasterize::tessellate;

/// A distance of a point of a route from something of the part it is
/// on.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Off {
    /// What it is from: a flat face, a straight edge, a datum plane or
    /// axis. None yet while it is to be picked.
    #[serde(default)]
    pub from: Option<Source>,
    /// How far, as a hole's: from a face into the part, from an edge
    /// towards the middle of the face the point is on, from a datum plane
    /// to its front.
    pub distance: Measure,
}

impl Default for Off {
    fn default() -> Self {
        Self {
            from: None,
            distance: Measure::new(0.0),
        }
    }
}

/// A point a cable is routed by.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Via {
    /// The placed parts it is on, from the assembly down.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instance: Vec<String>,
    /// The face it was picked on (what it is told by, in words).
    #[serde(default)]
    pub face: String,
    /// Where, in that part's coordinates: on the surface, or the centre
    /// of the hole.
    pub at: [f64; 3],
    /// Through a hole's centre (along `axis`), not on a surface (off it
    /// along `normal`).
    #[serde(default)]
    pub centre: bool,
    /// The surface's normal, or the hole's axis.
    pub axis: [f64; 3],
    /// Whether it follows what it was picked on as the part changes: on
    /// a surface, the point of the face nearest `at`; through a hole, the
    /// centre `rim` says. (One of an old file stays where it was.)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// The round edge it goes through the centre of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rim: Option<Snap>,
    /// What says where on its face it is, at most two; what they leave
    /// open is where it was put.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<Off>,
}

fn v3(a: [f64; 3]) -> Point3 {
    Point3::from_array(a)
}

/// `x` to a thousandth: a click is no more precise than that.
fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// How far the point `p` is from the triangle `t`.
fn from_triangle(p: Point3, [a, b, c]: [Point3; 3]) -> f64 {
    let n = (b - a).cross(c - a);
    if let Some(unit) = n.try_normalize() {
        let foot = p - unit * (p - a).dot(unit);
        let inside = [(a, b), (b, c), (c, a)]
            .iter()
            .all(|(s, e)| (*e - *s).cross(foot - *s).dot(unit) >= 0.0);
        if inside {
            return p.distance(foot);
        }
    }
    [(a, b), (b, c), (c, a)]
        .iter()
        .map(|&(s, e)| {
            let d = e - s;
            let t = ((p - s).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0);
            p.distance(s + d * t)
        })
        .fold(f64::INFINITY, f64::min)
}

/// Whether the point `p` of its surface is on the face `face` itself, not
/// past its edges or in a hole in it.
fn is_on(world: &World, face: FaceId, p: Point3) -> bool {
    let Some(mesh) = tessellate::Faces::of(&world.topo).face(face) else {
        return false;
    };
    // (As near as the triangles are to the surface.)
    let (lo, hi) = mesh
        .triangles
        .iter()
        .flat_map(|(t, _)| t)
        .fold((Point3::INFINITY, Point3::NEG_INFINITY), |(lo, hi), q| {
            (lo.min(*q), hi.max(*q))
        });
    let near = 0.05 + 2e-3 * (hi - lo).length();
    mesh.triangles
        .iter()
        .any(|(t, _)| from_triangle(p, *t) <= near)
}

/// About the middle of `face`: of its corners.
fn middle(world: &World, face: FaceId) -> Option<Point3> {
    let topo = &world.topo;
    let points: Vec<Point3> = topo
        .face(face)?
        .loops
        .iter()
        .filter_map(|l| topo.loop_vertices(*l))
        .flatten()
        .filter_map(|v| topo.vertex(v).map(|v| v.point))
        .collect();
    (!points.is_empty()).then(|| points.iter().sum::<Point3>() / points.len() as f64)
}

/// The plane that a distance from `source` is measured from, for a point
/// of `face` where its normal is `normal`: a point of it, and the way the
/// distance goes.
fn measured_from(
    world: &World,
    face: FaceId,
    normal: Point3,
    source: &Source,
) -> anyhow::Result<(Point3, Point3)> {
    if let Ok(plane) = DatumPlane::resolve(world, source) {
        let inward = matches!(source, Source::Topology(_));
        let way = if inward {
            -plane.normal()
        } else {
            plane.normal()
        };
        return Ok((plane.origin(), way));
    }
    let line = DatumAxis::resolve(world, source).with_context(|| {
        format!(
            "{} is no flat face, straight edge, datum plane or axis: pick one of those",
            source.name()
        )
    })?;
    let across = line
        .direction()
        .cross(normal)
        .try_normalize()
        .context("the line it is a distance from goes through the face: pick one along it")?;
    let towards = match middle(world, face) {
        Some(c) if (c - line.origin()).dot(across) < 0.0 => -across,
        _ => across,
    };
    Ok((line.origin(), towards))
}

/// Which part it is on, for a message.
fn part_said(instance: &[String]) -> String {
    if instance.is_empty() {
        "this part".to_owned()
    } else {
        instance.join(" › ")
    }
}

impl Via {
    /// A point in the open, on nothing: at `at` of the assembly.
    pub fn open(at: Point3) -> Via {
        Via {
            at: at.to_array(),
            ..Via::default()
        }
    }

    /// Whether it is a point in the open.
    pub fn free(&self) -> bool {
        self.instance.is_empty() && self.face.is_empty() && self.axis == [0.0; 3]
    }

    /// What it is on, in words.
    pub fn describe(&self) -> String {
        if self.free() {
            let [x, y, z] = self.at;
            return format!("in the open at {x:.0}, {y:.0}, {z:.0}");
        }
        let mut on = self.instance.clone();
        on.push(self.face.clone());
        let how = if self.centre {
            "through the centre of a round edge of"
        } else {
            "on"
        };
        format!("{how} {}", on.join(" › "))
    }

    /// Where it is in the world `within` of the part it is on, and the
    /// surface's normal or the hole's axis there; a distance is what
    /// `measure` says it is.
    pub fn placed(
        &self,
        within: &World,
        measure: &dyn Fn(&Measure) -> anyhow::Result<f64>,
    ) -> anyhow::Result<(Point3, Point3)> {
        let (at, axis) = (v3(self.at), v3(self.axis));
        if !self.held {
            return Ok((at, axis));
        }
        if self.centre {
            let Some(rim) = &self.rim else {
                return Ok((at, axis));
            };
            let source = Source::Topology(self.face.clone());
            let frame = connector::frame(within, &source, rim).with_context(|| {
                format!(
                    "the round edge it goes through on {} is gone: drag the point elsewhere",
                    part_said(&self.instance)
                )
            })?;
            return Ok((frame.translation(), frame.rotation() * Point3::Z));
        }
        let face: FaceId = within.topo.resolve(&self.face).with_context(|| {
            format!(
                "the face {} of {} that it lies on is gone: drag the point elsewhere",
                self.face,
                part_said(&self.instance)
            )
        })?;
        let on = |p: Point3| {
            connector::on_surface(&within.topo, face, p).context("the face has no surface")
        };
        let (mut p, mut normal) = on(at)?;
        // Where each distance has it: a plane.
        let mut rows = Vec::new();
        for off in &self.off {
            if let Some(from) = &off.from {
                rows.push((from, measure(&off.distance)?));
            }
        }
        if rows.is_empty() {
            return Ok((p, normal));
        }
        // Step by step along the surface's tangent plane to where the
        // distances are as they are said (on a flat face: at once). One
        // alone moves it square to what it is from.
        let mut left = f64::INFINITY;
        for _ in 0..40 {
            let mut planes = Vec::new();
            for (from, distance) in &rows {
                let (origin, way) = measured_from(within, face, normal, from)?;
                // (The part of the way that is along the surface.)
                let along = way - normal * way.dot(normal);
                anyhow::ensure!(
                    along.length_squared() > 1e-9,
                    "the face is parallel to what the distance is from: pick something square to it"
                );
                planes.push((along, distance - (p - origin).dot(way)));
            }
            left = planes.iter().map(|(_, d)| d.abs()).fold(0.0, f64::max);
            if left < 1e-7 {
                break;
            }
            let step = match planes[..] {
                [(a, d)] => a * (d / a.length_squared()),
                [(a, d), (b, e), ..] => {
                    let volume = normal.dot(a.cross(b));
                    anyhow::ensure!(
                        volume.abs() > 1e-6,
                        "the two distances are along the same way: pick what they are from at an angle to each other"
                    );
                    (b.cross(normal) * d + normal.cross(a) * e) / volume
                }
                [] => break,
            };
            (p, normal) = on(p + step)?;
        }
        anyhow::ensure!(
            left < 1e-4,
            "no point of the face {} is as far from what is picked as said",
            self.face
        );
        anyhow::ensure!(
            is_on(within, face, p),
            "the distances put it past the edge of the face {}",
            self.face
        );
        Ok((p, normal))
    }

    /// As a point of a cable in `world`, the cable's.
    pub fn point(
        &self,
        world: &World,
        measure: &dyn Fn(&Measure) -> anyhow::Result<f64>,
    ) -> anyhow::Result<CablePoint> {
        let within = world_at(world, &self.instance)
            .with_context(|| format!("no placed part {}", self.instance.join(" › ")))?;
        let (at, axis) = self.placed(within, measure)?;
        Ok(CablePoint {
            instance: self.instance.clone(),
            at,
            through: if self.centre {
                Through::Centre { axis }
            } else {
                Through::Surface { normal: axis }
            },
            pins: Vec::new(),
        })
    }

    /// How far it is now from `source`, of the part it is on.
    fn distance_now(&self, within: &World, source: &Source, p: Point3) -> Option<f64> {
        let face: FaceId = within.topo.resolve(&self.face)?;
        let (p, normal) = connector::on_surface(&within.topo, face, p)?;
        let (origin, way) = measured_from(within, face, normal, source).ok()?;
        Some(round((p - origin).dot(way)))
    }

    /// It, dragged to `to`: on the same face it keeps what its distances
    /// are from, which become what they are there.
    fn moved(&self, to: Via, within: &World) -> Via {
        if to.centre || self.centre || to.instance != self.instance || to.face != self.face {
            return to;
        }
        let off = self
            .off
            .iter()
            .map(|off| {
                let now = off
                    .from
                    .as_ref()
                    .and_then(|from| to.distance_now(within, from, v3(to.at)));
                Off {
                    from: off.from.clone(),
                    distance: now.map_or(off.distance.clone(), |d| off.distance.valued(d)),
                }
            })
            .collect();
        Via { off, ..to }
    }
}

/// The point a cable is routed by where the pointer hit `hit`: the
/// centre of a round edge, on it (within `near`); else on the surface,
/// off which the cable lies by half its thickness.
fn via_at(world: &World, hit: &crate::Hit, near: f64) -> Option<Via> {
    let within = world_at(world, &hit.instance)?;
    let source = Source::Topology(hit.face.clone());
    if let Some(rim) = connector::round_edge(within, &hit.face, hit.at, near)
        && let Ok(frame) = connector::frame(within, &source, &rim)
    {
        return Some(Via {
            instance: hit.instance.clone(),
            face: hit.face.clone(),
            at: frame.translation().to_array(),
            centre: true,
            axis: (frame.rotation() * Point3::Z).to_array(),
            held: true,
            rim: Some(rim),
            off: Vec::new(),
        });
    }
    // (On the surface itself, not on the triangles it is drawn of.)
    let (at, normal) = within
        .topo
        .resolve::<FaceId>(&hit.face)
        .and_then(|face| connector::on_surface(&within.topo, face, hit.at))
        .unwrap_or((hit.at, hit.normal));
    Some(Via {
        instance: hit.instance.clone(),
        face: hit.face.clone(),
        at: at.to_array(),
        centre: false,
        axis: normal.to_array(),
        held: true,
        rim: None,
        off: Vec::new(),
    })
}

/// What of a route is dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grab {
    /// A point of it, by its place.
    Point(usize),
    /// A segment (0 from the first port): dragged onto something, it gets
    /// a point there.
    Segment(usize),
}

/// What of a route is picked while it is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RouteState {
    /// The segment the next point clicked goes in (after the point it
    /// starts at: 0 from the first port), if one is picked.
    pub segment: Option<usize>,
    /// The point whose place is shown, if one is picked.
    pub point: Option<usize>,
    /// What is dragged, if something is.
    pub dragging: Option<Grab>,
}

/// Makes the message of a change of a route: its points, if they change,
/// and what is picked then.
pub(crate) type Changed<M> = Rc<dyn Fn(Option<Vec<Via>>, RouteState) -> M>;

/// The handle a route is edited by in the view: `cable`, which goes by
/// `via` through `world`, with what is picked marked.
pub(crate) fn handle<M: 'static>(
    world: &Arc<World>,
    cable: &Cable,
    via: &[Via],
    state: RouteState,
    changed: Changed<M>,
) -> Option<Handle<M>> {
    let points = cable.points_in(world)?;
    // As it lies, segment by segment.
    let laid = cable.laid_through(&points);
    let spans: Vec<Vec<Point3>> = laid
        .points
        .windows(2)
        .map(|w| laid.line[w[0]..=w[1]].to_vec())
        .collect();
    let at: Vec<Point3> = points.iter().map(|p| p.at).collect();
    let anchor = *at.first()?;
    let (drawn, dots) = (spans.clone(), at.clone());
    let draw = move |_: &workpiece_core::handles::SpaceView| {
        let mut shapes = Vec::new();
        for (k, line) in drawn.iter().enumerate() {
            let picked = state.segment == Some(k) || state.dragging == Some(Grab::Segment(k));
            for w in line.windows(2) {
                shapes.push(SpaceShape::Line {
                    ends: [w[0], w[1]],
                    tone: if picked { Tone::Selected } else { Tone::Free },
                    width: if picked { 4.0 } else { 2.0 },
                    opacity: 0.9,
                    dashed: false,
                });
            }
        }
        for (k, &at) in dots.iter().enumerate() {
            let end = k == 0 || k + 1 == dots.len();
            let picked = !end && state.point == Some(k - 1);
            shapes.push(SpaceShape::Dot {
                at,
                tone: match (end, picked) {
                    (true, _) => Tone::Constrained,
                    (_, true) => Tone::Selected,
                    _ => Tone::Free,
                },
                size: if end { 7.0 } else { 10.0 },
                opacity: 1.0,
            });
        }
        shapes
    };
    let (world, via, diameter) = (world.clone(), via.to_vec(), cable.diameter);
    let on_event = move |event: SpaceEvent| {
        let ray = event.ray;
        let to = |state: RouteState| Some(changed(None, state));
        // The point of the route under the pointer, and the segment
        // there, with how far along the ray it is.
        let point_there = || {
            let reach = 8.0 * event.view.pixel;
            (1..at.len().saturating_sub(1))
                .filter_map(|k| {
                    let t = (at[k] - ray.start()).dot(ray.direction());
                    (t > 0.0 && ray.at(t).distance(at[k]) <= reach).then_some((k - 1, t))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(k, _)| k)
        };
        let on_model = || crate::hit::hit(&world, &ray);
        let segment_there = || {
            let (k, t) = spans
                .iter()
                .enumerate()
                .flat_map(|(k, line)| {
                    line.windows(2)
                        .filter_map(move |w| ray.hit_segment(w[0], w[1]).map(|t| (k, t)))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))?;
            // (Unless a face is in front of it.)
            on_model().is_none_or(|h| h.t >= t - diameter).then_some(k)
        };
        match event.kind {
            CanvasEventKind::Press => {
                let grab = point_there()
                    .map(Grab::Point)
                    .or_else(|| segment_there().map(Grab::Segment))?;
                to(RouteState {
                    dragging: Some(grab),
                    ..state
                })
            }
            CanvasEventKind::Drag => {
                let grab = state.dragging?;
                let hit = on_model()?;
                let new = via_at(&world, &hit, ray.radius_at(hit.t) * 2.0)?;
                let mut via = via.clone();
                let k = match grab {
                    Grab::Point(k) => {
                        let old = via.get_mut(k)?;
                        *old = match world_at(&world, &hit.instance) {
                            Some(within) => old.moved(new, within),
                            None => new,
                        };
                        k
                    }
                    Grab::Segment(k) => {
                        let k = k.min(via.len());
                        via.insert(k, new);
                        k
                    }
                };
                Some(changed(
                    Some(via),
                    RouteState {
                        segment: None,
                        point: Some(k),
                        dragging: Some(Grab::Point(k)),
                    },
                ))
            }
            CanvasEventKind::Release => {
                state.dragging?;
                to(RouteState {
                    dragging: None,
                    ..state
                })
            }
            CanvasEventKind::Click => {
                if let Some(k) = point_there() {
                    return to(RouteState {
                        point: Some(k),
                        ..RouteState::default()
                    });
                }
                if let Some(k) = segment_there() {
                    return to(RouteState {
                        segment: Some(k),
                        ..RouteState::default()
                    });
                }
                // A place on a surface, for the segment picked.
                let k = state.segment?;
                let hit = on_model()?;
                let new = via_at(&world, &hit, ray.radius_at(hit.t) * 2.0)?;
                let mut via = via.clone();
                let k = k.min(via.len());
                via.insert(k, new);
                // The segment after the new point, to go on along.
                Some(changed(
                    Some(via),
                    RouteState {
                        segment: Some(k + 1),
                        ..RouteState::default()
                    },
                ))
            }
            _ => None,
        }
    };
    Some(Handle::Space(Space::new(anchor, draw, on_event)))
}

/// The fields a route is edited by: its points, and of the one picked
/// where it is.
pub(crate) fn fields<M: 'static>(
    via: &[Via],
    state: RouteState,
    context: &EditContext<'_>,
    changed: &Changed<M>,
) -> Vec<Widget<M>> {
    let mut out: Vec<Widget<M>> = Vec::new();
    let hint = if state.segment.is_some() {
        "Click where on a surface or a round edge the picked piece goes; click another piece to pick it"
    } else if via.is_empty() {
        "Drag the wire onto a surface to lay it there, or onto a round edge to lead it through its middle"
    } else {
        "Drag the wire onto a surface or a round edge for another point; drag a point to move it, click it to set where it is"
    };
    out.push(Label::new("Route", hint, Mood::Plain).into());
    if via.is_empty() {
        return out;
    }
    let picked = state.point.filter(|k| *k < via.len());
    let Some(k) = picked else {
        return out;
    };
    // (Another is picked by clicking it.)
    let said = format!("{} of {}, {}", k + 1, via.len(), via[k].describe());
    out.push(Label::new("Point", said, Mood::Plain).into());
    let here = RouteState {
        point: Some(k),
        ..RouteState::default()
    };
    // Sets the point `k`, where it is now, as `f` changes it.
    let (mut all, on) = (via.to_vec(), changed.clone());
    if let Some(within) = world_at(context.world, &via[k].instance)
        && let Ok((at, axis)) = via[k].placed(within, &resolve(context.parameters))
    {
        (all[k].at, all[k].axis) = (at.to_array(), axis.to_array());
    }
    let set = Rc::new(move |f: &dyn Fn(&mut Via)| {
        let mut via = all.clone();
        f(&mut via[k]);
        on(Some(via), here)
    });
    let via_k = &via[k];
    if via_k.free() {
        let text = "It lies on nothing: drag it onto a surface, or remove it";
        out.push(Label::new("", text, Mood::Plain).into());
    } else if via_k.centre {
        let text = "It goes through the centre, along the axis";
        out.push(Label::new("", text, Mood::Plain).into());
    } else {
        for j in 0..via_k.off.len() {
            out.push(off_row(via_k, j, context, &set));
        }
        if via_k.off.len() < 2 {
            let set = set.clone();
            out.push(
                ToolButton::new(
                    "mate-add",
                    "Set a distance",
                    Hotkey::shift('M'),
                    move || {
                        set(&|via| {
                            via.held = true;
                            via.off.push(Off::default());
                        })
                    },
                )
                .with_hint("Place it as a hole is: pick a flat face, a straight edge or a datum of the part it lies on, and say how far from it it is")
                .into(),
            );
        }
    }
    let (all, on) = (via.to_vec(), changed.clone());
    out.push(
        ToolButton::new(
            "delete",
            "Remove this point",
            Hotkey::named(Key::Delete),
            move || {
                let mut via = all.clone();
                via.remove(k);
                on(Some(via), RouteState::default())
            },
        )
        .with_hint("The wire no longer goes by this point")
        .into(),
    );
    out
}

/// Sets the point picked as the function changes it.
type SetPoint<M> = Rc<dyn Fn(&dyn Fn(&mut Via)) -> M>;

/// The fields of the distance `j` of the point `via`: what it is from,
/// how far, and a button that takes it away.
fn off_row<M: 'static>(
    via: &Via,
    j: usize,
    context: &EditContext<'_>,
    set: &Rc<impl Fn(&dyn Fn(&mut Via)) -> M + 'static>,
) -> Widget<M> {
    let set: SetPoint<M> = set.clone();
    let off = &via.off[j];
    let world = context.world.clone();
    let (picks, now, here) = (set.clone(), via.clone(), via.instance.clone());
    // (Where it is now, by the distances it has.)
    let parameters = context.parameters.clone();
    let from = ConnectorInput::new(
        if j == 0 { "From" } else { "And" },
        off.from.as_ref().map(|s| s.name().to_owned()),
        move |picked| {
            // What is beside it on the same part; of another part, it
            // would not go along with this one.
            if picked.instance != here {
                return picks(&|_| {});
            }
            let distance = world_at(&world, &here).and_then(|within| {
                let (p, _) = now.placed(within, &resolve(&parameters)).ok()?;
                now.distance_now(within, &picked.source, p)
            });
            picks(&|via| {
                via.off[j] = Off {
                    from: Some(picked.source.clone()),
                    distance: Measure::new(distance.unwrap_or(0.0)),
                };
            })
        },
    );
    let from = match via.instance.first() {
        Some(part) => from.within(Scope::Inside(part.clone())),
        None => from,
    };
    let sets = set.clone();
    let distance = NumericInput::measure(
        "Distance",
        &off.distance,
        context.parameters,
        move |distance: Measure| sets(&|via| via.off[j].distance = distance.clone()),
    );
    let remove = ToolButton::new(
        "mate-remove",
        "Remove this distance",
        Hotkey::shift('X'),
        move || {
            set(&|via| {
                via.off.remove(j);
            })
        },
    )
    .with_hint("It stays where it is, and may be dragged there");
    HBox::new(vec![from.into(), distance.into(), remove.into()]).into()
}

/// How a distance is worked out with the part's `parameters`.
pub(crate) fn resolve(parameters: &Parameters) -> impl Fn(&Measure) -> anyhow::Result<f64> {
    move |m| Ok(m.resolve(parameters)?)
}

/// The message of a change of the route of a step's arguments, by `with`
/// that puts the points in them.
pub(crate) fn changing<A: 'static, S: 'static>(
    with: impl Fn(Vec<Via>) -> A + 'static,
    state: impl Fn(RouteState) -> S + 'static,
) -> Changed<Edit<A, S>> {
    Rc::new(move |via, route| match via {
        Some(via) => Edit::both(with(via), state(route)),
        None => Edit::state(state(route)),
    })
}
