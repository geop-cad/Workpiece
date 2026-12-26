//! Picking on the model: what a ray hits, as references (or, while a step
//! is edited, as its handles), from the world and the handles themselves,
//! not from what is drawn.
//!
//! What is drawn in front of everything comes first: the edited step's
//! handles, datum frames (and other datums and sketches while a field
//! takes them), by class and then by distance along the ray:
//!
//! 1. the centers of datum frames and gizmos (to drag freely),
//! 2. axes (frame and datum axes, gizmo and handle arrows),
//! 3. planes and rings (datum planes, frames' inset planes, gizmo rings).
//!
//! Everything else comes by depth: what is in front wins, so an edge or
//! a vertex behind a face comes after that face. Only of candidates at
//! about the same depth — within [`DEPTH_SLACK`] pick radii (at that
//! depth) of the nearest of them — does the class decide: 4. vertices,
//! then 5. edges, then 6. faces (and bodies by their faces after them).
//! An edge of the face under the pointer, within the pick radius, so
//! still comes before the face; an edge on the outline of a part, with
//! nothing in front of it, comes first.
//!
//! What a section cuts away is not there to pick: a hit there does not
//! count, and what is behind it shows.
//!
//! Sketches and bodies are candidates only for a field that takes them:
//! a sketch by its curves (as an edge) or inside one of its areas (as a
//! face), a body by its faces.
//!
//! Datums are drawn as large as their world says ([`FRAME_SIZE`],
//! [`PLANE_SIZE`], [`AXIS_SIZE`] times its datum size); picking uses
//! the same.

use std::collections::{BTreeMap, HashMap};

use workpiece_core::handles::shape::{Shape, ring_pieces};
use workpiece_core::handles::{GizmoKind, GizmoPart, Handle};
use workpiece_core::math::{Axis, Point2, Point3};
use workpiece_core::world::topo::{BodyKind, EntityId};
use workpiece_core::world::visibility::shown_topology;
use workpiece_core::world::{Cutting, Datum, Visibility, World};
use workpiece_core::{Pose, Ray, ReferenceKind, Source};
use workpiece_rasterize::Pick;
use workpiece_rasterize::tessellate;
use workpiece_rasterize::world::{AXIS_SIZE, FRAME_SIZE, INSET, PLANE_SIZE};

/// Something under the pointer that can be picked.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Candidate {
    /// A reference: `source` in the world of the instance at `instance`
    /// (instance names from the picked world down; empty for that world).
    Reference {
        /// The path of instances it is in.
        instance: Vec<String>,
        /// The datum, frame axis or named topology.
        source: Source,
    },
    /// A cable of the world of the instance at `instance` (names from
    /// the picked world down), anywhere along it.
    Cable {
        /// The path of instances it is in.
        instance: Vec<String>,
        /// Its name (its step's).
        name: String,
    },
    /// A joint of the assembly, at its glyph: while a field picks one.
    Joint {
        /// The joint's name.
        name: String,
        /// Its kind.
        kind: workpiece_core::world::JointKind,
    },
    /// A port of a placed part, at its marker: while a field picks one.
    Port {
        /// Which of the field's offers it is.
        offer: usize,
        /// The placed parts it is on.
        instance: Vec<String>,
        /// The port's name.
        name: String,
        /// What is said of it.
        said: String,
        /// Why it cannot be picked; `None` where it can.
        refused: Option<String>,
    },
    /// A piece of one of the edited step's handles.
    Handle {
        /// The handle's name.
        name: String,
        /// What it moves: a gizmo part, or `None` for a linear handle.
        part: Option<GizmoPart>,
    },
}

impl Candidate {
    /// The instances a reference is in, if it is of a placed part.
    pub fn instance_path(&self) -> Option<&[String]> {
        match self {
            Candidate::Reference { instance, .. } if !instance.is_empty() => Some(instance),
            _ => None,
        }
    }
}

impl From<&Candidate> for Pick {
    fn from(c: &Candidate) -> Self {
        match c {
            Candidate::Reference { instance, source } => Pick::Entity {
                instance: instance.clone(),
                source: source.clone(),
            },
            Candidate::Joint { name, .. } => Pick::Joint { name: name.clone() },
            Candidate::Port { instance, name, .. } => Pick::Port {
                instance: instance.clone(),
                name: name.clone(),
            },
            Candidate::Cable { instance, name } => Pick::Cable {
                instance: instance.clone(),
                name: name.clone(),
            },
            Candidate::Handle { name, part } => Pick::Handle {
                name: name.clone(),
                part: *part,
            },
        }
    }
}

/// The classes candidates are ordered by.
/// A sketch, where sketches are asked for: before everything, as it
/// is drawn in front of everything then.
const SKETCH: u8 = 0;
const CENTER: u8 = 0;
const AXIS: u8 = 1;
const PLANE: u8 = 2;
const VERTEX: u8 = 3;
const EDGE: u8 = 4;
const FACE: u8 = 5;
/// A body, by its faces: behind the face itself where a field takes
/// both, so that pointing at a part gives one of its faces first.
const BODY: u8 = 6;

/// How much farther along the ray than the nearest of them candidates
/// still count as at the same depth, in pick radii at that depth (the
/// pick radius is [`PICK_RADIUS_PX`](crate::model::camera::PICK_RADIUS_PX)
/// pixels): an edge of a face seen at a slant, within the pick radius of
/// where the ray meets the face, lies up to a radius over the tangent
/// of the slant behind it — at twice the radius, faces leaning up to
/// some 60° from facing the eye.
pub const DEPTH_SLACK: f64 = 2.0;

/// Where a candidate was hit: whether it is drawn in front of
/// everything, its class, and its distance along the ray.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Hit {
    front: bool,
    class: u8,
    t: f64,
}

/// Collects hits, keeping each candidate's best (class, distance).
#[derive(Default)]
struct Hits(HashMap<Candidate, Hit>);

impl Hits {
    fn add(
        &mut self,
        candidate: impl FnOnce() -> Candidate,
        front: bool,
        class: u8,
        t: Option<f64>,
    ) {
        let Some(t) = t else {
            return;
        };
        let hit = Hit { front, class, t };
        let best = self.0.entry(candidate()).or_insert(hit);
        if (class, t) < (best.class, best.t) {
            *best = hit;
        }
    }

    /// The candidates in picking order (see the module's documentation),
    /// for the pick radius of `ray`.
    fn sorted(self, ray: &Ray) -> Vec<Candidate> {
        let by_class = |a: &(Candidate, Hit), b: &(Candidate, Hit)| {
            a.1.class.cmp(&b.1.class).then(a.1.t.total_cmp(&b.1.t))
        };
        let (mut front, mut deep): (Vec<_>, Vec<_>) =
            self.0.into_iter().partition(|(_, hit)| hit.front);
        front.sort_by(by_class);
        deep.sort_by(|a, b| a.1.t.total_cmp(&b.1.t));
        // Runs of about the same depth, each in class order.
        let mut start = 0;
        while start < deep.len() {
            let t = deep[start].1.t;
            let reach = t + DEPTH_SLACK * ray.radius_at(t);
            let end = deep[start..]
                .iter()
                .position(|(_, hit)| hit.t > reach)
                .map_or(deep.len(), |k| start + k);
            deep[start..end].sort_by(by_class);
            start = end;
        }
        front.into_iter().chain(deep).map(|(c, _)| c).collect()
    }
}

/// Where `ray` passes within `r` (and its pick radius) of the segment
/// from `a` to `b`: how far along it.
fn ray_to_segment(ray: &Ray, a: Point3, b: Point3, r: f64) -> Option<f64> {
    let (o, d) = (ray.start(), ray.direction());
    let u = b - a;
    let w = o - a;
    let (uu, ud, dd) = (u.dot(u), u.dot(d), d.dot(d));
    let (uw, dw) = (u.dot(w), d.dot(w));
    let den = uu * dd - ud * ud;
    // The nearest point of the segment to the ray's line, then of the ray
    // to it.
    let s = if den.abs() < 1e-12 * uu.max(1e-300) {
        0.0
    } else {
        ((uw * dd - dw * ud) / den).clamp(0.0, 1.0)
    };
    let p = a + u * s;
    let t = (p - o).dot(d) / dd;
    if t < 0.0 {
        return None;
    }
    let off = (o + d * t).distance(p);
    (off <= r + ray.radius_at(t)).then_some(t)
}

fn hit_quad(ray: &Ray, [a, b, c, d]: [Point3; 4]) -> Option<f64> {
    ray.hit_triangle(a, b, c)
        .or_else(|| ray.hit_triangle(a, c, d))
}

/// The references in `world` (placed by `pose`, showing what `visibility`
/// does not hide, and cut open by `cut`, in the world's coordinates, if
/// it is shown so) that `ray` hits and that resolve to one of `accepted`
/// (any reference if `accepted` is empty), in candidate order. Something
/// of a placed part counts as what it is seen as where the part is.
pub fn references(
    world: &World,
    pose: Pose,
    visibility: &Visibility,
    cut: Option<&Cutting>,
    ray: &Ray,
    accepted: &[ReferenceKind],
) -> Vec<Candidate> {
    references_for(world, pose, visibility, cut, ray, accepted, false, false)
}

/// [`references`], for a field that, if `placed`, takes pieces of placed
/// parts as what they are in those parts too (see
/// [`ReferenceKind::accepts_placed`]): their bodies, faces and edges. With
/// `cables`, the cables of `world` itself are taken too.
#[allow(clippy::too_many_arguments)]
pub fn references_for(
    world: &World,
    pose: Pose,
    visibility: &Visibility,
    cut: Option<&Cutting>,
    ray: &Ray,
    accepted: &[ReferenceKind],
    placed: bool,
    cables: bool,
) -> Vec<Candidate> {
    let mut hits = Hits::default();
    // Picking in the world's own coordinates.
    let Some(local) = place(ray, pose.inverse()) else {
        return Vec::new();
    };
    collect(
        &mut hits,
        world,
        &local,
        visibility,
        cut,
        &mut Vec::new(),
        &mut HashMap::new(),
    );
    let parts = |k: &ReferenceKind| {
        matches!(
            k,
            ReferenceKind::Profile | ReferenceKind::SketchCurve | ReferenceKind::SketchPoint
        )
    };
    if accepted.iter().any(parts) {
        // (A curve or a point of a sketch asked for: the sketches' come
        // before the bodies' edges they lie on.)
        let front = visibility.sketches_in_front
            || accepted
                .iter()
                .any(|k| matches!(k, ReferenceKind::SketchCurve | ReferenceKind::SketchPoint));
        profiles(&mut hits, world, &local, visibility, front);
    }
    if accepted.contains(&ReferenceKind::Body) {
        bodies(&mut hits, world, &local, visibility, cut, &[], placed);
    }
    let accepts = |c: &Candidate| match c {
        Candidate::Reference { instance, source } => {
            // Something of a placed part is taken as seen where the
            // part is: a face of it as a plane, an edge as an axis.
            let source = Source::placed(instance, source.clone());
            let takes = |k: &ReferenceKind| {
                k.accepts(world, &source) || placed && k.accepts_placed(world, &source)
            };
            accepted.is_empty() || accepted.iter().any(takes)
        }
        Candidate::Cable { instance, .. } => accepted.is_empty() || cables && instance.is_empty(),
        Candidate::Handle { .. } | Candidate::Joint { .. } | Candidate::Port { .. } => false,
    };
    hits.sorted(&local).into_iter().filter(accepts).collect()
}

/// Where `ray` meets `source` of the instance at `instance` (names from
/// `world` down) — a vertex itself, the point of an edge nearest the ray,
/// where it goes into a face, a datum's origin — in that instance's
/// coordinates.
pub fn hit_point(world: &World, ray: &Ray, instance: &[String], source: &Source) -> Option<Point3> {
    let (mut within, mut local) = (world, *ray);
    for name in instance {
        let placed = within.instances.get(name)?;
        local = place(&local, placed.pose.inverse())?;
        within = &placed.world;
    }
    let topo = &within.topo;
    let off = |p: Point3| {
        let d = p - local.start();
        d.reject_from(local.direction()).length()
    };
    match source {
        Source::Datum(name) | Source::FrameAxis { frame: name, .. } => {
            Some(match within.datums.get(name)? {
                Datum::Frame(frame) => frame.origin(),
                Datum::Plane(plane) => plane.origin(),
                Datum::Axis(axis) => axis.origin(),
            })
        }
        Source::Profile(_) | Source::Placed { .. } => None,
        Source::Topology(name) => match topo.referred(name)? {
            EntityId::Vertex(v) => Some(topo.vertex(v)?.point),
            EntityId::Edge(e) => {
                let edge = topo.edge(e)?;
                let curve = topo.curve(edge.curve)?;
                (0..=256)
                    .map(|k| curve.point_at(edge.t0 + (edge.t1 - edge.t0) * f64::from(k) / 256.0))
                    .min_by(|a, b| off(*a).total_cmp(&off(*b)))
            }
            EntityId::Face(f) => tessellate::face(topo, f)?
                .triangles
                .iter()
                .filter_map(|([a, b, c], _)| local.hit_triangle(*a, *b, *c))
                .min_by(f64::total_cmp)
                .map(|t| local.at(t)),
            _ => None,
        },
    }
}

/// The shown sketches of `world` that `ray` hits: on a curve, or inside
/// an area — each the sketch whole, and on a curve that curve
/// (`sketch1/e7`), near a vertex that vertex (`sketch1/p3`), for the
/// fields that take one of them.
fn profiles(hits: &mut Hits, world: &World, ray: &Ray, visibility: &Visibility, front: bool) {
    for (name, profile) in world.shown_profiles(visibility) {
        let candidate = || Candidate::Reference {
            instance: Vec::new(),
            source: Source::Profile(name.clone()),
        };
        let part = |part: &str| {
            let source = Source::Profile(format!("{name}/{part}"));
            move || Candidate::Reference {
                instance: Vec::new(),
                source,
            }
        };
        let pose = profile.plane.pose();
        let place = |p: Point2| pose.transform_point(p.extend(0.0));
        let outlines: Vec<Vec<Point2>> = profile
            .edges
            .iter()
            .map(|e| e.curve.polyline(e.t0, e.t1))
            .collect();
        // Each curve it is on (all the pieces of it), the nearest first.
        let mut on_curve: Option<f64> = None;
        for (edge, points) in profile.edges.iter().zip(&outlines) {
            let t = points
                .windows(2)
                .filter_map(|p| ray.hit_segment(place(p[0]), place(p[1])))
                .min_by(f64::total_cmp);
            if let Some(t) = t {
                on_curve = Some(on_curve.map_or(t, |u| u.min(t)));
                // (A hair behind: a vertex at its end, as near, comes
                // first.)
                hits.add(
                    part(&edge.entity),
                    front,
                    SKETCH,
                    Some(t * (1.0 + 1e-6) + 1e-9),
                );
            }
        }
        for vertex in &profile.vertices {
            let t = ray.hit_point(place(vertex.point));
            hits.add(part(&vertex.name), front, SKETCH, t);
            // (A sketch of points alone, for holes, has nothing else to
            // be picked by.)
            if let Some(t) = t {
                on_curve = Some(on_curve.map_or(t, |u| u.min(t)));
            }
        }
        // (The sketch whole after the curve and the vertex there: a box
        // that takes both gets what is under the pointer first.)
        let on_curve = on_curve.map(|t| t * (1.0 + 2e-6) + 2e-9);
        hits.add(candidate, front, SKETCH, on_curve);
        // Inside an area: inside an odd number of the outlines' turns.
        let plane = &profile.plane;
        let inside = ray
            .intersect_plane(plane.origin(), plane.normal())
            .filter(|&t| {
                let at = pose.inverse().transform_point(ray.at(t));
                let at = Point2::new(at.x, at.y);
                profile.regions.iter().any(|region| {
                    let within = |walk: &Vec<(usize, bool)>| {
                        let ring: Vec<Point2> = walk
                            .iter()
                            .flat_map(|&(e, reversed)| {
                                let mut piece = outlines[e].clone();
                                if reversed {
                                    piece.reverse();
                                }
                                piece
                            })
                            .collect();
                        contains(&ring, at)
                    };
                    within(&region.outer) && !region.holes.iter().any(within)
                })
            });
        hits.add(candidate, front, SKETCH, inside);
    }
}

/// Whether the polygon `ring` is around `p`, by the even-odd rule.
fn contains(ring: &[Point2], p: Point2) -> bool {
    let mut inside = false;
    for (k, &a) in ring.iter().enumerate() {
        let b = ring[(k + 1) % ring.len()];
        if (a.y > p.y) != (b.y > p.y) && a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) > p.x {
            inside = !inside;
        }
    }
    inside
}

/// A box: its least and greatest corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bounds {
    pub(crate) lo: Point3,
    pub(crate) hi: Point3,
}

impl Bounds {
    /// Around `points`; `None` of none.
    fn of<'a>(points: impl IntoIterator<Item = &'a Point3>) -> Option<Self> {
        points.into_iter().fold(None, |b: Option<Self>, &p| {
            Some(b.map_or(Self { lo: p, hi: p }, |b| Self {
                lo: b.lo.min(p),
                hi: b.hi.max(p),
            }))
        })
    }

    fn join(a: Option<Self>, b: Option<Self>) -> Option<Self> {
        match (a, b) {
            (Some(a), Some(b)) => Some(Self {
                lo: a.lo.min(b.lo),
                hi: a.hi.max(b.hi),
            }),
            (a, b) => a.or(b),
        }
    }

    /// Around this box as `pose` places it.
    fn placed(&self, pose: Pose) -> Self {
        let (lo, hi) = (self.lo, self.hi);
        let corners = (0..8).map(|k| {
            pose.transform_point(Point3::new(
                if k & 1 == 0 { lo.x } else { hi.x },
                if k & 2 == 0 { lo.y } else { hi.y },
                if k & 4 == 0 { lo.z } else { hi.z },
            ))
        });
        let corners: Vec<Point3> = corners.collect();
        Self::of(&corners).unwrap_or(*self)
    }

    /// Whether `ray` could hit anything in the box: whether it passes
    /// through it grown by the pick radius (at the box's far corner,
    /// where a cone is widest).
    pub(crate) fn near(&self, ray: &Ray) -> bool {
        let (s, d) = (ray.start(), ray.direction());
        let far = (self.lo - s).abs().max((self.hi - s).abs()).length();
        let r = ray.radius_at(far);
        let (lo, hi) = (self.lo - Point3::splat(r), self.hi + Point3::splat(r));
        let (mut t0, mut t1) = (0.0_f64, f64::INFINITY);
        for k in 0..3 {
            if d[k].abs() < 1e-300 {
                if s[k] < lo[k] || s[k] > hi[k] {
                    return false;
                }
                continue;
            }
            let (a, b) = ((lo[k] - s[k]) / d[k], (hi[k] - s[k]) / d[k]);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
            if t0 > t1 {
                return false;
            }
        }
        true
    }
}

/// How many triangles of a face a box is kept around: a ray tries the
/// triangles of the boxes it passes through only.
const CHUNK: usize = 32;

/// What a ray is tried against of a world's topology: every edge as
/// points along it, every face as triangles, each with a box around it
/// (and a face's triangles in boxes of a few), and a box around them
/// all. Made once for a world as it was built (told apart by its
/// [stamp](World::stamp)) and kept: pointing at a part does not sample
/// its faces again with every move of the pointer, and a ray tries only
/// what it passes near.
#[derive(Default)]
pub(crate) struct Sampled {
    pub(crate) edges: HashMap<workpiece_core::world::topo::EdgeId, Vec<Point3>>,
    /// (The meshes the faces are drawn with.)
    pub(crate) faces:
        HashMap<workpiece_core::world::topo::FaceId, std::sync::Arc<tessellate::FaceMesh>>,
    edge_bounds: HashMap<workpiece_core::world::topo::EdgeId, Bounds>,
    face_bounds: HashMap<workpiece_core::world::topo::FaceId, (Bounds, Vec<(Bounds, usize)>)>,
    /// Around all the world's own topology (not what it places).
    bounds: Option<Bounds>,
    /// What of it shows with no body hidden (as a placed part's shows).
    shown: std::sync::OnceLock<workpiece_core::world::visibility::Shown>,
    /// How many triangles it holds, to keep no more than so many.
    triangles: usize,
}

impl Sampled {
    /// Where `ray` first meets the face `id`, if anywhere.
    fn hit_face(
        &self,
        ray: &Ray,
        id: workpiece_core::world::topo::FaceId,
        cut: Option<&Cutting>,
    ) -> Option<f64> {
        let (whole, chunks) = self.face_bounds.get(&id)?;
        if !whole.near(ray) {
            return None;
        }
        let triangles = &self.faces.get(&id)?.triangles;
        chunks
            .iter()
            .filter(|(b, _)| b.near(ray))
            .flat_map(|&(_, at)| &triangles[at..(at + CHUNK).min(triangles.len())])
            .filter_map(|([a, b, c], _)| ray.hit_triangle(*a, *b, *c))
            .filter(|&t| kept(ray, cut, t))
            .min_by(f64::total_cmp)
    }

    /// Where `ray` comes nearest the edge `id`, if it passes within the
    /// pick radius.
    fn hit_edge(
        &self,
        ray: &Ray,
        id: workpiece_core::world::topo::EdgeId,
        cut: Option<&Cutting>,
    ) -> Option<f64> {
        if !self.edge_bounds.get(&id)?.near(ray) {
            return None;
        }
        self.edges
            .get(&id)?
            .windows(2)
            .filter_map(|p| ray.hit_segment(p[0], p[1]))
            .filter(|&t| kept(ray, cut, t))
            .min_by(f64::total_cmp)
    }

    /// The topology of `world` shown under `visibility`: kept, where no
    /// body is hidden.
    fn shown<'a>(
        &'a self,
        world: &World,
        visibility: &Visibility,
    ) -> std::borrow::Cow<'a, workpiece_core::world::visibility::Shown> {
        if visibility.bodies.is_empty() {
            std::borrow::Cow::Borrowed(self.shown.get_or_init(|| shown_topology(world, visibility)))
        } else {
            std::borrow::Cow::Owned(shown_topology(world, visibility))
        }
    }
}

pub(crate) fn sampled(world: &World) -> std::sync::Arc<Sampled> {
    use std::sync::{Arc, Mutex};
    // (Kept: as many worlds as an assembly of many parts has, up to
    // some millions of triangles in all.)
    const TRIANGLES: usize = 24_000_000;
    // (By stamp: when each was used last, and it.)
    type Kept = Option<HashMap<u64, (u64, Arc<Sampled>)>>;
    static KEPT: Mutex<Kept> = Mutex::new(None);
    static USE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let make = || {
        let topo = &world.topo;
        let mut out = Sampled::default();
        for (id, edge) in topo.edges().iter() {
            if let Some(curve) = topo.curve(edge.curve) {
                let points = curve.polyline(edge.t0, edge.t1);
                if let Some(b) = Bounds::of(&points) {
                    out.edge_bounds.insert(id, b);
                    out.bounds = Bounds::join(out.bounds, Some(b));
                }
                out.edges.insert(id, points);
            }
        }
        let faces = tessellate::Faces::of(topo);
        for id in topo.faces().ids() {
            if let Some(mesh) = faces.face(id) {
                let triangles = &mesh.triangles;
                let chunks: Vec<(Bounds, usize)> = (0..triangles.len())
                    .step_by(CHUNK)
                    .filter_map(|at| {
                        let end = (at + CHUNK).min(triangles.len());
                        Bounds::of(triangles[at..end].iter().flat_map(|t| &t.0)).map(|b| (b, at))
                    })
                    .collect();
                let whole = chunks.iter().fold(None, |b, c| Bounds::join(b, Some(c.0)));
                if let Some(whole) = whole {
                    out.face_bounds.insert(id, (whole, chunks));
                    out.bounds = Bounds::join(out.bounds, Some(whole));
                }
                out.triangles += triangles.len();
                out.faces.insert(id, mesh);
            }
        }
        let points: Vec<Point3> = topo.vertices().iter().map(|(_, v)| v.point).collect();
        out.bounds = Bounds::join(out.bounds, Bounds::of(&points));
        Arc::new(out)
    };
    // A world that was not built by the engine has no stamp to know it
    // by.
    if world.stamp == 0 {
        return make();
    }
    let now = USE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    {
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(found) = kept.get_or_insert_with(HashMap::new).get_mut(&world.stamp) {
            found.0 = now;
            return found.1.clone();
        }
    }
    // (Made without holding the others up: another thread may be picking.)
    let made = make();
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_with(HashMap::new);
    kept.insert(world.stamp, (now, made.clone()));
    let mut held: usize = kept.values().map(|k| k.1.triangles).sum();
    while held > TRIANGLES && kept.len() > 1 {
        // The one used longest ago goes.
        let Some((&oldest, _)) = kept
            .iter()
            .filter(|(stamp, _)| **stamp != world.stamp)
            .min_by_key(|(_, k)| k.0)
        else {
            break;
        };
        if let Some(gone) = kept.remove(&oldest) {
            held -= gone.1.triangles;
        }
    }
    made
}

/// A box around what `world` shows of its own and of what it places
/// (each as its pose places it): what a ray must pass near to hit any
/// of it. Each world once a pick (`known`, by where it is).
fn extent(world: &World, known: &mut HashMap<*const World, Option<Bounds>>) -> Option<Bounds> {
    let key = std::ptr::from_ref(world);
    if let Some(found) = known.get(&key) {
        return *found;
    }
    let mut out = sampled(world).bounds;
    for inst in world.instances.values() {
        let inner = extent(&inst.world, known).map(|b| b.placed(inst.pose));
        out = Bounds::join(out, inner);
    }
    known.insert(key, out);
    out
}

/// The shown, named bodies of `world` (the instance at `within`) that
/// `ray` hits, by their faces (where `cut` leaves them); with `placed`,
/// those of the parts placed in it too.
fn bodies(
    hits: &mut Hits,
    world: &World,
    ray: &Ray,
    visibility: &Visibility,
    cut: Option<&Cutting>,
    within: &[String],
    placed: bool,
) {
    for (name, inst) in world.shown_instances(visibility).filter(|_| placed) {
        let back = inst.pose.inverse();
        let Some(ray) = place(ray, back) else {
            continue;
        };
        let cut = cut
            .map(|cut| cut.moved(back))
            .filter(|cut| !workpiece_shape::cut::left_whole(&inst.world, cut));
        let within: Vec<String> = within.iter().chain([name]).cloned().collect();
        let shown = visibility.inside(name, &inst.world);
        bodies(hits, &inst.world, &ray, &shown, cut.as_ref(), &within, true);
    }
    let topo = &world.topo;
    let sampled = sampled(world);
    for body in topo.bodies().ids() {
        let Some(name) = topo.name_of(body) else {
            continue;
        };
        if visibility.bodies.contains(name) {
            continue;
        }
        let t = topo
            .body_faces(body)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|face| sampled.hit_face(ray, face, cut))
            .min_by(f64::total_cmp);
        let candidate = || Candidate::Reference {
            instance: within.to_vec(),
            source: Source::Topology(name.to_owned()),
        };
        hits.add(candidate, false, BODY, t);
    }
}

/// `ray` moved by `pose`.
pub(crate) fn place(ray: &Ray, pose: Pose) -> Option<Ray> {
    Ray::new(
        pose.transform_point(ray.start()),
        pose.transform_vector(ray.direction()),
        ray.projection(),
    )
}

/// Where `ray` first meets the face `cut` leaves on the solid of
/// `triangles` (closed): a point on the cut's surface, kept, inside
/// the solid (an odd number of its triangles beyond it along the ray).
fn cut_face(ray: &Ray, cut: &Cutting, triangles: &[&[Point3; 3]]) -> Option<f64> {
    if triangles.is_empty() {
        return None;
    }
    let normal = cut.x.cross(cut.y);
    let pieces = cut.path.len().saturating_sub(1);
    let mut found: Option<f64> = None;
    for (k, w) in cut.path.windows(2).enumerate() {
        // The piece's plane: through its line, square to the cut's plane.
        let along = w[1] - w[0];
        let a = cut.origin + cut.x * w[0].x + cut.y * w[0].y;
        let d = (cut.x * along.x + cut.y * along.y).normalize_or_zero();
        let n = d.cross(normal);
        let facing = ray.direction().dot(n);
        if facing.abs() < 1e-12 {
            continue;
        }
        let t = (a - ray.start()).dot(n) / facing;
        if t < 0.0 || found.is_some_and(|f| f <= t) {
            continue;
        }
        let p = ray.at(t);
        // On the piece (the first and the last run on, unless bounded).
        let s = (p - a).dot(d) / along.length().max(1e-300);
        let lo = if k == 0 && !cut.bounded {
            f64::NEG_INFINITY
        } else {
            0.0
        };
        let hi = if k + 1 == pieces && !cut.bounded {
            f64::INFINITY
        } else {
            1.0
        };
        if !(lo..=hi).contains(&s) {
            continue;
        }
        let beyond = triangles
            .iter()
            .filter_map(|[a, b, c]| ray.hit_triangle(*a, *b, *c))
            .filter(|&h| h > t)
            .count();
        if beyond % 2 == 1 {
            found = Some(t);
        }
    }
    found
}

/// Whether the point `t` along `ray` is there to pick: not cut away by
/// `cut`.
fn kept(ray: &Ray, cut: Option<&Cutting>, t: f64) -> bool {
    cut.is_none_or(|cut| !cut.takes_away(ray.at(t)))
}

/// Collects what `ray` hits of `world` (cut open by `cut`, in its
/// coordinates), and of what it places, into `hits`.
fn collect(
    hits: &mut Hits,
    world: &World,
    ray: &Ray,
    visibility: &Visibility,
    cut: Option<&Cutting>,
    instance: &mut Vec<String>,
    known: &mut HashMap<*const World, Option<Bounds>>,
) {
    let reference = |source: Source| {
        let instance = instance.clone();
        move || Candidate::Reference { instance, source }
    };
    let size = visibility.datum_size.unwrap_or_else(|| world.datum_size());
    // (Frames are drawn in front of everything; other datums while a
    // field takes them.)
    let datums_front = visibility.datums_in_front;
    for (name, datum) in world.shown_datums(visibility) {
        let datum_ref = || reference(Source::Datum(name.clone()));
        match datum {
            Datum::Frame(frame) => {
                let o = frame.origin();
                hits.add(datum_ref(), true, CENTER, ray.hit_point(o));
                for axis in Axis::ALL {
                    let axis_ref = || {
                        reference(Source::FrameAxis {
                            frame: name.clone(),
                            axis,
                        })
                    };
                    let end = o + frame.direction(axis) * (FRAME_SIZE * size);
                    hits.add(axis_ref(), true, AXIS, ray.hit_segment(o, end));
                    let u = frame.direction(axis.next()) * (FRAME_SIZE * size);
                    let v = frame.direction(axis.next().next()) * (FRAME_SIZE * size);
                    let (lo, hi) = INSET;
                    let corners = [
                        o + u * lo + v * lo,
                        o + u * hi + v * lo,
                        o + u * hi + v * hi,
                        o + u * lo + v * hi,
                    ];
                    hits.add(axis_ref(), true, PLANE, hit_quad(ray, corners));
                }
            }
            Datum::Axis(axis) => {
                let (o, d) = (axis.origin(), axis.direction() * (AXIS_SIZE * size));
                let t = ray.hit_segment(o - d, o + d);
                hits.add(datum_ref(), datums_front, AXIS, t);
            }
            Datum::Plane(plane) => {
                let (o, x, y) = (
                    plane.origin(),
                    plane.x_dir() * (PLANE_SIZE * size),
                    plane.y_dir() * (PLANE_SIZE * size),
                );
                let t = hit_quad(ray, [o - x - y, o + x - y, o + x + y, o - x + y]);
                hits.add(datum_ref(), datums_front, PLANE, t);
            }
        }
    }

    let topo = &world.topo;
    let sampled = sampled(world);
    // (Of a world the ray passes far from, nothing of its own.)
    let near = sampled.bounds.is_some_and(|b| b.near(ray));
    let shown = if near {
        sampled.shown(world, visibility)
    } else {
        std::borrow::Cow::Owned(workpiece_core::world::visibility::Shown::default())
    };
    let named = |id: workpiece_core::world::topo::EntityId| {
        topo.name_of(id)
            .map(|n| reference(Source::Topology(n.to_owned())))
    };
    for &id in &shown.vertices {
        if let (Some(candidate), Some(v)) = (named(id.into()), topo.vertex(id)) {
            let t = ray.hit_point(v.point).filter(|&t| kept(ray, cut, t));
            hits.add(candidate, false, VERTEX, t);
        }
    }
    for &id in &shown.edges {
        if let Some(t) = sampled.hit_edge(ray, id, cut)
            && let Some(candidate) = named(id.into())
        {
            hits.add(candidate, false, EDGE, Some(t));
        }
    }
    for &id in &shown.faces {
        if let Some(t) = sampled.hit_face(ray, id, cut)
            && let Some(candidate) = named(id.into())
        {
            hits.add(candidate, false, FACE, Some(t));
        }
    }
    // Where the cut opens a solid body, its cut face: drawn, and in
    // front of what is behind it, though the world has no face there.
    // It is the body's.
    if let Some(cut) = cut.filter(|_| near) {
        for body in topo.bodies().ids() {
            let Some(name) = topo.name_of(body) else {
                continue;
            };
            if visibility.bodies.contains(name)
                || topo.body(body).is_none_or(|b| b.kind != BodyKind::Solid)
            {
                continue;
            }
            let triangles: Vec<&[Point3; 3]> = topo
                .body_faces(body)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|face| sampled.faces.get(&face))
                .flat_map(|mesh| mesh.triangles.iter().map(|t| &t.0))
                .collect();
            let t = cut_face(ray, cut, &triangles);
            hits.add(reference(Source::Topology(name.to_owned())), false, FACE, t);
        }
    }

    // Its cables, as they lie now: tubes, at the depth the ray meets them.
    for (name, cable) in world
        .cables
        .iter()
        .filter(|(n, _)| !visibility.cables.contains(*n))
    {
        let Some(laid) = cable.laid(world) else {
            continue;
        };
        let r = cable.diameter / 2.0;
        let t = laid
            .line
            .windows(2)
            .filter_map(|w| ray_to_segment(ray, w[0], w[1], r))
            .min_by(f64::total_cmp);
        let instance = instance.clone();
        let name = name.clone();
        hits.add(move || Candidate::Cable { instance, name }, false, EDGE, t);
    }

    for (name, inst) in world.shown_instances(visibility) {
        let Some(inner) = place(ray, inst.pose.inverse()) else {
            continue;
        };
        // (Of a placed part the ray passes far from, nothing.)
        if !extent(&inst.world, known).is_some_and(|b| b.near(&inner)) {
            continue;
        }
        // Cut as it is drawn: in its own coordinates, unless the cut
        // leaves it whole (a screw, not sectioned).
        let cut = cut.and_then(|cut| {
            let back = inst.pose.inverse();
            let inner = Cutting {
                origin: back.transform_point(cut.origin),
                x: back.transform_vector(cut.x),
                y: back.transform_vector(cut.y),
                ..cut.clone()
            };
            (!workpiece_shape::cut::left_whole(&inst.world, &inner)).then_some(inner)
        });
        instance.push(name.clone());
        // Of a placed part, what shows: its bodies.
        collect(
            hits,
            &inst.world,
            &inner,
            &visibility.inside(name, &inst.world),
            cut.as_ref(),
            instance,
            known,
        );
        instance.pop();
    }
}

/// The pieces of `handles` (placed by `pose`) that `ray` hits, in
/// candidate order. `pixel` gives the size of a pixel in model units at a
/// (placed) point, and gizmos show what `kind` says, as for drawing.
pub fn handles<M: 'static>(
    handles: &BTreeMap<String, Handle<M>>,
    pose: Pose,
    ray: &Ray,
    pixel: &dyn Fn(Point3) -> f64,
    kind: GizmoKind,
) -> Vec<Candidate> {
    let mut hits = Hits::default();
    let Some(ray) = place(ray, pose.inverse()) else {
        return Vec::new();
    };
    for (name, handle) in handles {
        let scale = pixel(pose.transform_point(handle.anchor()));
        for piece in handle.pieces(scale, -ray.direction(), kind) {
            let candidate = || Candidate::Handle {
                name: name.clone(),
                part: piece.part,
            };
            let (class, t) = match piece.shape {
                Shape::Knob(at) => {
                    let class = if piece.part == Some(GizmoPart::Free) {
                        CENTER
                    } else {
                        AXIS
                    };
                    (class, ray.hit_point(at))
                }
                Shape::Arrow(from, to) => (AXIS, ray.hit_segment(from, to)),
                Shape::Ring {
                    center,
                    normal,
                    radius,
                } => (PLANE, ray.hit_circle(center, normal, radius)),
                Shape::Arc {
                    center,
                    normal,
                    radius,
                    facing,
                } => {
                    let near = ring_pieces(center, normal, radius, Some(facing))
                        .into_iter()
                        .filter_map(|[a, b]| ray.hit_segment(a, b))
                        .min_by(f64::total_cmp);
                    (PLANE, near)
                }
                Shape::Bar(from, to) => (AXIS, ray.hit_segment(from, to)),
                Shape::Quad([a, b, c, d]) => (PLANE, hit_quad(&ray, [a, b, c, d])),
            };
            // (Handles are drawn in front of everything.)
            hits.add(candidate, true, class, t);
        }
    }
    hits.sorted(&ray)
}

#[cfg(test)]
mod tests {
    use super::*;
    use workpiece_core::{Projection, Standalone};
    use workpiece_ops_testing::{block, block_face};

    fn reference(source: Source) -> Candidate {
        Candidate::Reference {
            instance: Vec::new(),
            source,
        }
    }

    fn topology(name: &str) -> Candidate {
        reference(Source::Topology(name.into()))
    }

    /// The face `which` (`top`, `bottom`, …) of the box.
    fn face(which: &str) -> Candidate {
        topology(&block_face("box", which))
    }

    /// A box of 1 around the origin.
    fn boxed() -> anyhow::Result<World> {
        let mut b = Standalone::new();
        block(&mut b, "box", "origin", [1.0; 3])?;
        Ok(b.world)
    }

    fn down(x: f64, y: f64) -> Ray {
        let ortho = Projection::Orthographic { radius: 0.02 };
        Ray::new(Point3::new(x, y, 10.0), -Point3::Z, ortho).expect("ray")
    }

    #[test]
    fn a_sketch_is_picked_whole_by_its_curves_or_by_its_points() -> anyhow::Result<()> {
        // A line on the plane z = 0 from (0, 0) to (2, 0).
        let mut b = Standalone::new();
        let mut sketch = workpiece_ops_sketch::SketchArgs::new("s");
        sketch.args.plane = Some(workpiece_core::Reference::frame_axis("origin", Axis::Z));
        let (p, q) = (
            sketch.args.add_point(Point2::new(0.0, 0.0)),
            sketch.args.add_point(Point2::new(2.0, 0.0)),
        );
        let line = sketch.args.add_line(p, q);
        sketch.apply(&mut b)?;
        let world = b.world;
        let all = Visibility::ALL;
        let pick = |x: f64, kinds: &[ReferenceKind]| {
            references(&world, Pose::IDENTITY, &all, None, &down(x, 0.0), kinds)
        };
        let curve = reference(Source::Profile(format!("s/e{line}")));
        let whole = reference(Source::Profile("s".into()));
        // A field of sketches gets the sketch; one of sketch curves the
        // curve; one that takes both the curve first.
        assert_eq!(pick(1.0, &[ReferenceKind::Profile])[0], whole);
        assert_eq!(
            pick(1.0, &[ReferenceKind::SketchCurve]),
            std::slice::from_ref(&curve)
        );
        let both = [ReferenceKind::SketchCurve, ReferenceKind::Profile];
        assert_eq!(pick(1.0, &both), [curve.clone(), whole.clone()]);
        // At its end: the point there, before the curve.
        let kinds = [
            ReferenceKind::SketchPoint,
            ReferenceKind::SketchCurve,
            ReferenceKind::Profile,
        ];
        let at_end = pick(2.0, &kinds);
        let Candidate::Reference {
            source: Source::Profile(name),
            ..
        } = &at_end[0]
        else {
            panic!("{at_end:?}");
        };
        assert!(
            ReferenceKind::SketchPoint.accepts(&world, &Source::Profile(name.clone())),
            "{at_end:?}"
        );
        assert_eq!(at_end[1..], [curve, whole]);
        Ok(())
    }

    #[test]
    fn classes_come_first_then_distance() -> anyhow::Result<()> {
        let world = boxed()?;
        let all = Visibility {
            datum_size: Some(1.0),
            ..Visibility::ALL
        };
        // Straight down through the origin: the origin frame's center
        // first, then its z axis, then (the plane it shows is seen
        // edge-on) the top and bottom faces, nearest first.
        let hits = references(&world, Pose::IDENTITY, &all, None, &down(0.0, 0.0), &[]);
        assert_eq!(hits[0], reference(Source::Datum("origin".into())));
        assert!(matches!(
            &hits[1],
            Candidate::Reference {
                source: Source::FrameAxis { axis: Axis::Z, .. },
                ..
            }
        ));
        let faces: Vec<_> = hits
            .iter()
            .filter(|c| **c == face("top") || **c == face("bottom"))
            .collect();
        assert_eq!(faces, [&face("top"), &face("bottom")]);
        // On the top's edge at x = 0.5 (and off the frame): the edge
        // before the face.
        let hits = references(&world, Pose::IDENTITY, &all, None, &down(0.5, -0.3), &[]);
        assert!(is(&world, &hits[0], true), "{hits:?}");
        Ok(())
    }

    #[test]
    fn filters_and_visibility_drop_candidates() -> anyhow::Result<()> {
        let world = boxed()?;
        let all = Visibility {
            datum_size: Some(1.0),
            ..Visibility::ALL
        };
        // Planes only: the frame's XY plane (inset at 0.2–0.5) and the
        // planar faces; no axes, edges or vertices.
        let planes = references(
            &world,
            Pose::IDENTITY,
            &all,
            None,
            &down(0.3, 0.3),
            &[ReferenceKind::Plane],
        );
        assert_eq!(
            planes[0],
            reference(Source::FrameAxis {
                frame: "origin".into(),
                axis: Axis::Z
            })
        );
        assert!(planes.contains(&face("top")));
        assert!(planes.iter().all(|c| !matches!(
            c,
            Candidate::Reference {
                source: Source::Datum(_),
                ..
            }
        )));
        // Hiding the frame and the box leaves nothing.
        let hidden = Visibility {
            datums: ["origin".to_owned()].into(),
            bodies: ["box".to_owned()].into(),
            ..Visibility::default()
        };
        assert!(references(&world, Pose::IDENTITY, &hidden, None, &down(0.3, 0.3), &[]).is_empty());
        Ok(())
    }

    /// Whether `c` is an edge (or else a vertex) of `world`.
    fn is(world: &World, c: &Candidate, edge: bool) -> bool {
        use workpiece_core::world::topo::{EdgeId, VertexId};
        let Candidate::Reference {
            source: Source::Topology(name),
            ..
        } = c
        else {
            return false;
        };
        match edge {
            true => world.topo.resolve::<EdgeId>(name).is_some(),
            false => world.topo.resolve::<VertexId>(name).is_some(),
        }
    }

    #[test]
    fn what_is_in_front_wins_and_at_one_depth_vertex_edge_face() -> anyhow::Result<()> {
        let world = boxed()?;
        let (lo, hi) = world.extent().expect("the box");
        // (Its frame hidden: it is drawn in front of everything and
        // comes first anyway.)
        let bare = Visibility {
            datums: ["origin".to_owned()].into(),
            ..Visibility::ALL
        };
        let ortho = Projection::Orthographic { radius: 0.02 };
        // Slanted, through the middle of the top to its far bottom edge:
        // that edge is behind the top, and comes after it.
        let edge = Point3::new(hi.x, (lo.y + hi.y) / 2.0, lo.z);
        let along = Point3::new(1.0, 0.0, -2.0).normalize();
        let top = edge - along * ((hi.z - lo.z) * 5.0f64.sqrt() / 2.0);
        let ray = Ray::new(top - along * 10.0, along, ortho).expect("ray");
        let hits = references(&world, Pose::IDENTITY, &bare, None, &ray, &[]);
        assert_eq!(hits[0], face("top"), "{hits:?}");
        let hidden = hits.iter().position(|c| is(&world, c, true));
        assert!(hidden.is_some_and(|k| k > 0), "{hits:?}");
        // Straight down, just inside the top's edge (within the pick
        // radius): the edge, then the top it bounds.
        let hits = references(
            &world,
            Pose::IDENTITY,
            &bare,
            None,
            &down(hi.x - 0.01, 0.0),
            &[],
        );
        assert!(is(&world, &hits[0], true), "{hits:?}");
        assert_eq!(hits[1], face("top"));
        // At a corner of the top: the vertex, then its two edges.
        let corner = down(hi.x - 0.01, hi.y - 0.01);
        let hits = references(&world, Pose::IDENTITY, &bare, None, &corner, &[]);
        assert!(is(&world, &hits[0], false), "{hits:?}");
        assert!(
            is(&world, &hits[1], true) && is(&world, &hits[2], true),
            "{hits:?}"
        );
        // Cut open across its middle, the top half away: the top is not
        // there to pick, nor what is cut away of its sides. The face the
        // cut leaves is the box's, and in front of the bottom.
        let middle = (lo + hi) / 2.0;
        let cut = Cutting::plane(middle, Point3::Z);
        let hits = references(
            &world,
            Pose::IDENTITY,
            &bare,
            Some(&cut),
            &down(0.0, 0.0),
            &[],
        );
        assert_eq!(hits, [topology("box"), face("bottom")]);
        // Beside the box, the cut leaves nothing to pick.
        let hits = references(
            &world,
            Pose::IDENTITY,
            &bare,
            Some(&cut),
            &down(3.0, 0.0),
            &[],
        );
        assert!(hits.is_empty(), "{hits:?}");
        Ok(())
    }

    #[test]
    fn a_ray_passes_near_a_box_within_its_pick_radius_only() {
        use workpiece_core::Projection;
        let b = Bounds {
            lo: Point3::new(-1.0, -1.0, -1.0),
            hi: Point3::new(1.0, 1.0, 1.0),
        };
        let ray = |x: f64, projection| {
            Ray::new(Point3::new(x, 0.0, -10.0), Point3::Z, projection).expect("a ray")
        };
        let ortho = Projection::Orthographic { radius: 0.5 };
        assert!(b.near(&ray(0.0, ortho)));
        assert!(b.near(&ray(1.4, ortho)));
        assert!(!b.near(&ray(1.6, ortho)));
        // (A cone is widest at the far corner: 0.05 a unit, 11 away.)
        let cone = Projection::Perspective { slope: 0.05 };
        assert!(b.near(&ray(1.5, cone)));
        assert!(!b.near(&ray(1.7, cone)));
        // Behind where the ray starts, nothing.
        let away = Ray::new(Point3::new(0.0, 0.0, 10.0), Point3::Z, ortho).expect("a ray");
        assert!(!b.near(&away));
    }
}
