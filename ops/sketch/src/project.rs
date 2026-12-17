//! Projecting the model onto the sketch plane: vertices become points,
//! edges become lines, arcs, circles or splines (what each is within its
//! tolerance, see [`recognize`]), faces their edges, and axes construction
//! lines. What is projected follows the model: every build projects it
//! again.

use anyhow::Context;
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::nurbs::{Recognized, recognize};
use workpiece_core::world::topo::{Curve2, EdgeId, EntityId};
use workpiece_core::world::{DatumAxis, DatumPlane, Profile, ProfileEdge};
use workpiece_core::{Position, Resolve, Source, World};

use crate::model::{Entity, Id, Point, Shape, SketchArgs};

/// How long the projection of an axis is drawn, either way from its
/// origin.
const AXIS_REACH: f64 = 2.0;

/// The projection of one reference.
#[derive(Clone)]
pub(crate) struct Found {
    /// What it is the projection of.
    pub(crate) source: Source,
    /// What it is.
    pub(crate) shape: Recognized,
    /// How far the true curve may be from it.
    pub(crate) tolerance: f64,
    /// Whether it was not asked for: it lies in the sketch plane.
    pub(crate) auto: bool,
    /// Whether it is where `source` passes through the plane (a point),
    /// not `source` dropped onto it.
    pub(crate) through: bool,
}

fn drop_onto(plane: &DatumPlane, p: Point3) -> Point2 {
    plane.pose().inverse().transform_point(p).truncate()
}

fn edge(world: &World, plane: &DatumPlane, id: EdgeId, source: Source) -> anyhow::Result<Found> {
    let topo = &world.topo;
    let edge = topo.edge(id).context("the edge is gone")?;
    let curve = topo.curve(edge.curve).context("the edge has no curve")?;
    // Dropping onto a plane is affine: the control points drop, the knots
    // and weights stay.
    let flat = Curve2::new(
        curve.degree(),
        curve.knots().to_vec(),
        curve
            .control_points()
            .iter()
            .map(|&p| drop_onto(plane, p))
            .collect(),
        Some(curve.weights().to_vec()),
    )?;
    let (shape, deviation) =
        recognize(&flat, edge.t0, edge.t1, edge.tolerance).context("the edge has no length")?;
    Ok(Found {
        source,
        shape,
        tolerance: edge.tolerance + deviation,
        auto: false,
        through: false,
    })
}

/// Curve `curve` of `profile` (its pieces, where it is cut, joined into
/// one again), dropped onto `plane`.
fn profile_curve(
    profile: &Profile,
    curve: &str,
    plane: &DatumPlane,
    source: Source,
) -> anyhow::Result<Found> {
    let mut pieces: Vec<&ProfileEdge> =
        profile.edges.iter().filter(|e| e.entity == curve).collect();
    pieces.sort_by(|a, b| a.span.0.total_cmp(&b.span.0));
    let mut whole: Option<Curve2> = None;
    let mut tolerance = 0.0_f64;
    for piece in pieces {
        let (t0, t1) = (piece.t0.min(piece.t1), piece.t0.max(piece.t1));
        let trimmed = piece.curve.trimmed(t0, t1)?;
        tolerance = tolerance.max(piece.tolerance);
        whole = Some(match whole {
            None => trimmed,
            Some(sofar) => sofar.joined(&trimmed, 1.0)?,
        });
    }
    let whole = whole.with_context(|| format!("the sketch has no curve {curve:?}"))?;
    // From the sketch's plane to this one: affine, as dropping is.
    let pose = profile.plane.pose();
    let flat = Curve2::new(
        whole.degree(),
        whole.knots().to_vec(),
        whole
            .control_points()
            .iter()
            .map(|&p| drop_onto(plane, pose.transform_point(p.extend(0.0))))
            .collect(),
        Some(whole.weights().to_vec()),
    )?;
    let (t0, t1) = flat.domain();
    let (shape, deviation) =
        recognize(&flat, t0, t1, tolerance).context("the curve has no length")?;
    Ok(Found {
        source,
        shape,
        tolerance: tolerance + deviation,
        auto: false,
        through: false,
    })
}

/// How many pieces a curve is looked at in for where it passes through a
/// plane.
const PIERCE_SAMPLES: usize = 64;

/// Where the curve `at` (a point for each parameter from `t0` to `t1`)
/// passes through `plane`, found by halving; with `ends`, its ends that
/// lie on it (within `reach`) too.
fn piercings(
    plane: &DatumPlane,
    t0: f64,
    t1: f64,
    reach: f64,
    ends: bool,
    at: &dyn Fn(f64) -> Point3,
) -> Vec<Point3> {
    let to_plane = plane.pose().inverse();
    let height = |t: f64| to_plane.transform_point(at(t)).z;
    let t = |k: usize| t0 + (t1 - t0) * k as f64 / PIERCE_SAMPLES as f64;
    let mut out = Vec::new();
    // An end on the plane (within `reach`): there. (A curve that ends on
    // another sketch's plane, as two sketches meet.)
    for end in [t0, t1] {
        if ends && height(end).abs() <= reach {
            out.push(at(end));
        }
    }
    for k in 0..PIERCE_SAMPLES {
        let (mut a, mut b) = (t(k), t(k + 1));
        let (mut ha, hb) = (height(a), height(b));
        // (Ends on the plane are found above.)
        if (k == 0 && ha.abs() <= reach) || (k + 1 == PIERCE_SAMPLES && hb.abs() <= reach) {
            continue;
        }
        // (A sample just on the plane, between the ends: there.)
        if ha == 0.0 && k > 0 {
            out.push(at(a));
            continue;
        }
        if ha * hb >= 0.0 {
            continue;
        }
        for _ in 0..60 {
            let m = (a + b) / 2.0;
            let hm = height(m);
            if (hm < 0.0) == (ha < 0.0) {
                (a, ha) = (m, hm);
            } else {
                b = m;
            }
        }
        out.push(at((a + b) / 2.0));
    }
    out
}

/// Where `source` passes through `plane`, each place with its
/// tolerance: a named edge (not one that lies in the plane, nor at its
/// ends, which are vertices), a curve of a sketch (`sketch1/e7`, its ends
/// too), a datum axis; of a placed part, as the part is placed.
pub(crate) fn through(
    world: &World,
    plane: &DatumPlane,
    source: &Source,
) -> anyhow::Result<Vec<(Point3, f64)>> {
    use workpiece_core::world::ProfilePart;
    let to_plane = plane.pose().inverse();
    match source {
        Source::Placed {
            instance,
            source: inner,
        } => {
            let placed = world
                .instances
                .get(instance)
                .with_context(|| format!("no part is placed as {instance:?}"))?;
            let back = placed.pose.inverse();
            let local = DatumPlane::new(
                back.transform_point(plane.origin()),
                back.transform_vector(plane.normal()),
                back.transform_vector(plane.x_dir()),
            )?;
            Ok(through(&placed.world, &local, inner)?
                .into_iter()
                .map(|(p, t)| (placed.pose.transform_point(p), t))
                .collect())
        }
        Source::Topology(name) => {
            let topo = &world.topo;
            let Some(EntityId::Edge(id)) = topo.referred(name) else {
                anyhow::bail!("there is no edge {name:?}");
            };
            let e = topo.edge(id).context("the edge is gone")?;
            let curve = topo.curve(e.curve).context("the edge has no curve")?;
            let reach = e.tolerance.max(crate::model::DEFAULT_TOLERANCE);
            // (One that lies in the plane is projected whole.)
            if curve
                .control_points()
                .iter()
                .all(|&p| to_plane.transform_point(p).z.abs() <= reach)
            {
                return Ok(Vec::new());
            }
            Ok(
                piercings(plane, e.t0, e.t1, reach, false, &|t| curve.point_at(t))
                    .into_iter()
                    .map(|p| (p, e.tolerance))
                    .collect(),
            )
        }
        Source::Profile(name) => {
            let Some((profile, ProfilePart::Curve(curve))) = world.profile_named(name) else {
                anyhow::bail!("there is no sketch curve {name:?}");
            };
            // (One in a plane parallel to this one never passes through.)
            if profile.plane.normal().cross(plane.normal()).length() <= 1e-9 {
                return Ok(Vec::new());
            }
            let pose = profile.plane.pose();
            let mut out = Vec::new();
            for e in profile.edges.iter().filter(|e| e.entity == curve) {
                let at = |t: f64| pose.transform_point(e.curve.point_at(t).extend(0.0));
                let reach = e.tolerance.max(crate::model::DEFAULT_TOLERANCE);
                for p in piercings(plane, e.t0, e.t1, reach, true, &at) {
                    // (Pieces of one curve meet: once where they do.)
                    if !out
                        .iter()
                        .any(|(q, _): &(Point3, f64)| q.distance(p) <= reach)
                    {
                        out.push((p, e.tolerance));
                    }
                }
            }
            Ok(out)
        }
        _ => {
            let axis = DatumAxis::resolve(world, source)?;
            let (o, d) = (
                to_plane.transform_point(axis.origin()),
                to_plane.transform_vector(axis.direction()),
            );
            if d.z.abs() <= 1e-9 {
                return Ok(Vec::new());
            }
            Ok(vec![(axis.origin() + axis.direction() * (-o.z / d.z), 0.0)])
        }
    }
}

/// Where what crosses `plane` passes through it: the model's named edges
/// (a body's or a curve's), the curves of other sketches and the datum
/// axes. Points to snap to; none that is already one of the ends of
/// `curves` (where the plane cuts a body, its edges pass through the ends
/// of the cut).
pub(crate) fn pierced(world: &World, plane: &DatumPlane, curves: &[Found]) -> Vec<Found> {
    let topo = &world.topo;
    let mut found: Vec<Found> = Vec::new();
    let mut add = |p: Point3, tolerance: f64, source: Source| {
        let at = drop_onto(plane, p);
        let near = |q: Point2| q.distance(at) <= tolerance.max(crate::model::DEFAULT_TOLERANCE);
        let taken = curves.iter().any(|f| match &f.shape {
            Recognized::Line(a, b) => near(*a) || near(*b),
            Recognized::Arc { start, end, .. } => near(*start) || near(*end),
            Recognized::Spline(c) => {
                let (t0, t1) = c.domain();
                near(c.point_at(t0)) || near(c.point_at(t1))
            }
            Recognized::Point(q) => near(*q),
            Recognized::Circle { .. } => false,
        }) || found
            .iter()
            .any(|f| matches!(f.shape, Recognized::Point(q) if near(q)));
        if !taken {
            found.push(Found {
                source,
                shape: Recognized::Point(at),
                tolerance,
                auto: false,
                through: true,
            });
        }
    };
    // Each named edge, each curve of a sketch, each datum axis.
    let mut sources: Vec<Source> = topo
        .names()
        .iter()
        .filter(|(_, id)| matches!(id, EntityId::Edge(_)))
        .map(|(name, _)| Source::Topology(name.to_owned()))
        .collect();
    for (name, profile) in &world.profiles {
        let mut curves: Vec<&str> = profile.edges.iter().map(|e| e.entity.as_str()).collect();
        curves.dedup();
        curves.sort_unstable();
        curves.dedup();
        sources.extend(
            curves
                .into_iter()
                .map(|c| Source::Profile(format!("{name}/{c}"))),
        );
    }
    sources.extend(
        world
            .datums
            .iter()
            .filter(|(_, d)| matches!(d, workpiece_core::world::Datum::Axis(_)))
            .map(|(name, _)| Source::Datum(name.clone())),
    );
    for source in sources {
        for (p, tolerance) in through(world, plane, &source).unwrap_or_default() {
            add(p, tolerance, source.clone());
        }
    }
    found
}

/// The projections of `source` onto `plane`: one, or one per edge of a
/// face.
pub(crate) fn project(
    world: &World,
    plane: &DatumPlane,
    source: &Source,
) -> anyhow::Result<Vec<Found>> {
    // Something of a placed part: projected in that part's own world, onto
    // the sketch plane as that part sees it; what it follows is the
    // placed source (so it moves with the part).
    if let Source::Placed {
        instance,
        source: inner,
    } = source
    {
        let placed = world
            .instances
            .get(instance)
            .with_context(|| format!("no part is placed as {instance:?}"))?;
        let back = placed.pose.inverse();
        let local = DatumPlane::new(
            back.transform_point(plane.origin()),
            back.transform_vector(plane.normal()),
            back.transform_vector(plane.x_dir()),
        )?;
        let mut found = project(&placed.world, &local, inner)?;
        for each in &mut found {
            each.source = Source::Placed {
                instance: instance.clone(),
                source: Box::new(each.source.clone()),
            };
        }
        return Ok(found);
    }
    // A sketch: each of its curves, by itself (so that each follows its
    // own); or one curve of it, `sketch/e7`.
    if let Source::Profile(name) = source {
        use workpiece_core::world::ProfilePart;
        let (profile, part) = world
            .profile_named(name)
            .with_context(|| format!("there is no sketch {name:?}"))?;
        return match part {
            ProfilePart::Whole => {
                let mut curves: Vec<&str> = Vec::new();
                for e in &profile.edges {
                    if !curves.contains(&e.entity.as_str()) {
                        curves.push(&e.entity);
                    }
                }
                curves
                    .into_iter()
                    .map(|c| {
                        let source = Source::Profile(format!("{name}/{c}"));
                        profile_curve(profile, c, plane, source)
                    })
                    .collect()
            }
            ProfilePart::Curve(curve) => {
                Ok(vec![profile_curve(profile, curve, plane, source.clone())?])
            }
            // A vertex of it: a point.
            ProfilePart::Vertex(v) => {
                let vertex = &profile.vertices[v];
                let at = profile
                    .plane
                    .pose()
                    .transform_point(vertex.point.extend(0.0));
                Ok(vec![Found {
                    source: source.clone(),
                    shape: Recognized::Point(drop_onto(plane, at)),
                    tolerance: vertex.tolerance,
                    auto: false,
                    through: false,
                }])
            }
        };
    }
    let topo = &world.topo;
    if let Source::Topology(name) = source {
        match topo
            .referred(name)
            .with_context(|| format!("nothing is named {name:?}"))?
        {
            EntityId::Vertex(id) => {
                let vertex = topo.vertex(id).context("the vertex is gone")?;
                return Ok(vec![Found {
                    source: source.clone(),
                    shape: Recognized::Point(drop_onto(plane, vertex.point)),
                    tolerance: vertex.tolerance,
                    auto: false,
                    through: false,
                }]);
            }
            EntityId::Edge(id) => return Ok(vec![edge(world, plane, id, source.clone())?]),
            EntityId::Face(id) => {
                let mut found = Vec::new();
                let mut seen: Vec<EdgeId> = Vec::new();
                let face = topo.face(id).context("the face is gone")?;
                let coedges = face
                    .loops
                    .iter()
                    .filter_map(|&l| topo.loop_(l))
                    .flat_map(|l| &l.coedges)
                    .filter_map(|&c| topo.coedge(c));
                for coedge in coedges {
                    let Some(id) = coedge.edge_id().filter(|e| !seen.contains(e)) else {
                        continue;
                    };
                    seen.push(id);
                    // Only named edges can be found again later.
                    if let Some(name) = topo.name_of(id) {
                        found.push(edge(world, plane, id, Source::Topology(name.to_owned()))?);
                    }
                }
                return Ok(found);
            }
            _ => anyhow::bail!("{name:?} cannot be projected"),
        }
    }
    if let Ok(axis) = DatumAxis::resolve(world, source) {
        let o = drop_onto(plane, axis.origin());
        let end = drop_onto(plane, axis.origin() + axis.direction() * AXIS_REACH);
        let shape = if o.distance(end) > 1e-9 {
            Recognized::Line(o * 2.0 - end, end)
        } else {
            Recognized::Point(o)
        };
        return Ok(vec![Found {
            source: source.clone(),
            shape,
            tolerance: 0.0,
            auto: false,
            through: false,
        }]);
    }
    // A datum plane: where it crosses the sketch plane (a plane square
    // to the sketch shows as that line).
    if let (Source::Datum(_), Ok(other)) = (source, DatumPlane::resolve(world, source)) {
        let way = plane.normal().cross(other.normal());
        anyhow::ensure!(
            way.length() > 1e-9,
            "the plane is parallel to the sketch's: it does not cross it"
        );
        let way = way.normalize();
        // The point of both planes nearest the sketch plane's origin.
        let (n1, n2) = (plane.normal(), other.normal());
        let (d1, d2) = (n1.dot(plane.origin()), n2.dot(other.origin()));
        let at = (n2.cross(way) * d1 + way.cross(n1) * d2) / way.dot(n1.cross(n2));
        let (a, b) = (
            drop_onto(plane, at - way * AXIS_REACH),
            drop_onto(plane, at + way * AXIS_REACH),
        );
        return Ok(vec![Found {
            source: source.clone(),
            shape: Recognized::Line(a, b),
            tolerance: 0.0,
            auto: false,
            through: false,
        }]);
    }
    let Position(p) = Position::resolve(world, source).context("it cannot be projected")?;
    Ok(vec![Found {
        source: source.clone(),
        shape: Recognized::Point(drop_onto(plane, p)),
        tolerance: 0.0,
        auto: false,
        through: false,
    }])
}

/// The projections of the named edges and vertices of `world` that lie in
/// `plane` (within their tolerances): what a sketch on the plane starts
/// with. Vertices at the ends of such edges come with the edges.
pub(crate) fn in_plane(world: &World, plane: &DatumPlane) -> Vec<Found> {
    let topo = &world.topo;
    let to_plane = plane.pose().inverse();
    let off = |p: Point3| to_plane.transform_point(p).z.abs();
    let mut found = Vec::new();
    let mut ends = Vec::new();
    let mut vertices = Vec::new();
    for (name, id) in topo.names().iter() {
        let source = Source::Topology(name.to_owned());
        match id {
            EntityId::Edge(id) => {
                let Some(e) = topo.edge(id) else { continue };
                let Some(curve) = topo.curve(e.curve) else {
                    continue;
                };
                let reach = e.tolerance.max(crate::model::DEFAULT_TOLERANCE);
                if curve.control_points().iter().all(|&p| off(p) <= reach)
                    && let Ok(mut flat) = edge(world, plane, id, source)
                {
                    flat.auto = true;
                    found.push(flat);
                    ends.extend([e.start, e.end]);
                }
            }
            EntityId::Vertex(id) => {
                let Some(v) = topo.vertex(id) else { continue };
                if off(v.point) <= v.tolerance.max(crate::model::DEFAULT_TOLERANCE) {
                    vertices.push((id, v, source));
                }
            }
            _ => {}
        }
    }
    for (id, vertex, source) in vertices {
        if !ends.contains(&id) {
            found.push(Found {
                source,
                shape: Recognized::Point(drop_onto(plane, vertex.point)),
                tolerance: vertex.tolerance,
                auto: true,
                through: false,
            });
        }
    }
    found.extend(profiles_in_plane(world, plane));
    found
}

/// What else of `world` lies in `plane`, besides its edges and
/// vertices: the curves of its sketches (each by itself: those of a
/// sketch on the same plane, and any other that lies in it), the datum
/// axes, and the origins of the frames (but the world's own origin, which
/// a sketch has already).
fn profiles_in_plane(world: &World, plane: &DatumPlane) -> Vec<Found> {
    use workpiece_core::world::Datum;
    let to_plane = plane.pose().inverse();
    let off = |p: Point3| to_plane.transform_point(p).z.abs();
    let mut found = Vec::new();
    for (name, profile) in &world.profiles {
        let pose = profile.plane.pose();
        let mut curves: Vec<&str> = profile.edges.iter().map(|e| e.entity.as_str()).collect();
        curves.sort_unstable();
        curves.dedup();
        for curve in curves {
            let edges = || profile.edges.iter().filter(|e| e.entity == curve);
            let lies = edges().all(|e| {
                let reach = e.tolerance.max(crate::model::DEFAULT_TOLERANCE);
                e.curve
                    .control_points()
                    .iter()
                    .all(|&p| off(pose.transform_point(p.extend(0.0))) <= reach)
            });
            if !lies {
                continue;
            }
            let source = Source::Profile(format!("{name}/{curve}"));
            if let Ok(mut f) = profile_curve(profile, curve, plane, source) {
                f.auto = true;
                found.push(f);
            }
        }
    }
    for (name, datum) in &world.datums {
        let source = Source::Datum(name.clone());
        let lies = match datum {
            Datum::Frame(frame) => {
                name != workpiece_core::world::ORIGIN
                    && off(frame.origin()) <= crate::model::DEFAULT_TOLERANCE
            }
            Datum::Axis(axis) => {
                off(axis.origin()) <= crate::model::DEFAULT_TOLERANCE
                    && to_plane.transform_vector(axis.direction()).z.abs() <= 1e-9
            }
            Datum::Plane(_) => false,
        };
        if !lies {
            continue;
        }
        for mut f in project(world, plane, &source).unwrap_or_default() {
            f.auto = true;
            found.push(f);
        }
    }
    found
}

/// Where the plane cuts the solid bodies of `world`: the outlines of
/// what it cuts through them, as curves in the plane. (Each comes with
/// its body as its source, which is not what it follows: these are
/// drawn once, and are the sketch's own.)
pub(crate) fn sections(world: &World, plane: &DatumPlane) -> Vec<Found> {
    use workpiece_boolean::model::Walk;
    use workpiece_core::world::topo::BodyKind;
    let topo = &world.topo;
    let mut found = Vec::new();
    for (id, body) in topo.bodies().iter() {
        if body.kind != BodyKind::Solid {
            continue;
        }
        let (Some(name), Ok(solid)) = (topo.name_of(id), workpiece_boolean::read(topo, id)) else {
            continue;
        };
        // All of the body behind the plane: its face in the plane is
        // the section.
        let (lo, hi) = solid.extent();
        let far = (hi - lo).length() + lo.distance(plane.origin()) + hi.distance(plane.origin());
        let (x, y, normal) = (plane.x_dir(), plane.y_dir(), plane.normal());
        let corner = plane.origin() - (x + y + normal) * far;
        let Ok(behind) = workpiece_boolean::block(
            "section",
            corner,
            [x, y, normal],
            [far * 2.0, far * 2.0, far],
        ) else {
            continue;
        };
        let Ok(cut) = workpiece_boolean::combine(workpiece_boolean::Op::Intersect, &solid, &behind)
        else {
            continue;
        };
        let cut = cut.solid;
        let mut seen: Vec<usize> = Vec::new();
        for face in &cut.faces {
            if !face
                .name
                .as_deref()
                .is_some_and(|n| n.starts_with("section/f1"))
            {
                continue;
            }
            for step in face.loops.iter().flatten() {
                let Walk::Edge { edge, .. } = step.walk else {
                    continue;
                };
                if seen.contains(&edge) {
                    continue;
                }
                seen.push(edge);
                let e = &cut.edges[edge];
                let flat = Curve2::new(
                    e.curve.degree(),
                    e.curve.knots().to_vec(),
                    e.curve
                        .control_points()
                        .iter()
                        .map(|&p| drop_onto(plane, p))
                        .collect(),
                    Some(e.curve.weights().to_vec()),
                );
                let Ok(flat) = flat else {
                    continue;
                };
                if let Some((shape, deviation)) =
                    recognize(&flat, e.range.0, e.range.1, e.tolerance)
                {
                    found.push(Found {
                        source: Source::Topology(name.to_owned()),
                        shape,
                        tolerance: e.tolerance + deviation,
                        auto: false,
                        through: false,
                    });
                }
            }
        }
    }
    found
}

/// Whether a constraint uses entity `id` or one of its points.
pub(crate) fn used(args: &SketchArgs, id: Id) -> bool {
    let own = args.points_of(id);
    args.constraints.values().any(|c| {
        let (points, entities) = c.kind.operands();
        entities.contains(&id) || points.iter().any(|p| own.contains(p))
    })
}

/// What `sections` found for the world with this stamp and this plane:
/// the plane's cut is worked out once, not for every build of the sketch.
type Cut = (u64, [u64; 6], std::sync::Arc<Vec<Found>>);
static CUT: std::sync::Mutex<Option<Cut>> = std::sync::Mutex::new(None);

fn cut_by(world: &World, plane: &DatumPlane) -> std::sync::Arc<Vec<Found>> {
    let (o, n) = (plane.origin(), plane.normal());
    let key = [o.x, o.y, o.z, n.x, n.y, n.z].map(f64::to_bits);
    if world.stamp != 0
        && let Ok(guard) = CUT.lock()
        && let Some((stamp, at, found)) = guard.as_ref()
        && *stamp == world.stamp
        && *at == key
    {
        return found.clone();
    }
    let mut cut = sections(world, plane);
    let through = pierced(world, plane, &cut);
    cut.extend(through);
    let found = std::sync::Arc::new(cut);
    if world.stamp != 0
        && let Ok(mut guard) = CUT.lock()
    {
        *guard = Some((world.stamp, key, found.clone()));
    }
    found
}

/// Whether entity `id` of the sketch is exactly where `found` is.
fn is_at(args: &SketchArgs, id: Id, found: &Recognized) -> bool {
    let near = |a: Point2, b: Point2| a.distance(b) < 1e-9;
    let at = |p: &Id| args.at(*p);
    let Some(e) = args.entities.get(&id) else {
        return false;
    };
    match (&e.shape, found) {
        (Shape::Line(a, b), Recognized::Line(p, q)) => {
            (near(at(a), *p) && near(at(b), *q)) || (near(at(a), *q) && near(at(b), *p))
        }
        (
            Shape::Circle { center, radius },
            Recognized::Circle {
                center: c,
                radius: r,
            },
        ) => near(at(center), *c) && (radius - r).abs() < 1e-9,
        (
            Shape::Arc { center, start, end },
            Recognized::Arc {
                center: c,
                start: s,
                end: f,
            },
        ) => near(at(center), *c) && near(at(start), *s) && near(at(end), *f),
        (Shape::Point(p), Recognized::Point(q)) => near(at(p), *q),
        (Shape::Spline { control, .. }, Recognized::Spline(curve)) => {
            control.len() == curve.control_points().len()
                && control
                    .iter()
                    .zip(curve.control_points())
                    .all(|(p, q)| near(at(p), *q))
        }
        _ => false,
    }
}

/// Offers where `plane` cuts the solid bodies, and where curves pass
/// through it, as curves and points of the sketch that are not drawn (see
/// `Entity::section`): what was offered before and is not there any more
/// goes (unless something uses it), what is there now and not offered
/// yet comes. (What stays keeps its id: offered again and again as the
/// sketch is shown, it is the same.)
fn offer_sections(args: &mut SketchArgs, world: &World, plane: &DatumPlane) {
    let cut = cut_by(world, plane);
    let stale: Vec<crate::model::Item> = args
        .entities
        .iter()
        .filter(|(id, e)| {
            e.section && !used(args, **id) && !cut.iter().any(|f| is_at(args, **id, &f.shape))
        })
        .map(|(&id, _)| crate::model::Item::Entity(id))
        .collect();
    args.remove(&stale);
    for found in cut.iter() {
        if args
            .entities
            .keys()
            .any(|&id| is_at(args, id, &found.shape))
        {
            continue;
        }
        let mut found = found.clone();
        found.auto = true;
        let through = found.through;
        let id = place(args, found);
        if let Some(entity) = args.entities.get_mut(&id) {
            // (Where a curve passes through the plane follows the curve;
            // where the plane cuts a body is the sketch's own.)
            if !through {
                entity.projected = None;
            }
            entity.section = true;
        }
    }
}

/// Projects what lies in `plane` into the sketch, for a sketch that was
/// just put on the plane: what was projected so for another plane goes
/// (unless something uses it), what is projected already stays.
pub(crate) fn auto(args: &mut SketchArgs, world: &World, plane: &DatumPlane) {
    let stale: Vec<crate::model::Item> = args
        .entities
        .iter()
        .filter(|(id, e)| e.auto && !used(args, **id))
        .map(|(&id, _)| crate::model::Item::Entity(id))
        .collect();
    args.remove(&stale);
    for found in in_plane(world, plane) {
        let have = args.entities.values().any(|e| {
            e.projected
                .as_ref()
                .is_some_and(|p| same(world, p, &found.source))
        });
        if !have {
            place(args, found);
        }
    }
    offer_sections(args, world, plane);
}

/// Makes the points offered where curves pass through the plane that a
/// sketch saved before they followed anything (offered where the plane
/// cuts, a point, following nothing: only a place something passes
/// through was offered so) follow it: each the place nearest it of those
/// there are now, which it follows from then on.
fn upgrade(args: &mut SketchArgs, world: &World, plane: &DatumPlane) {
    let old: Vec<(Id, Point2)> = args
        .entities
        .iter()
        .filter(|(_, e)| e.section && e.projected.is_none())
        .filter_map(|(&id, e)| match e.shape {
            Shape::Point(p) => Some((id, args.at(p))),
            _ => None,
        })
        .collect();
    if old.is_empty() {
        return;
    }
    let cut = cut_by(world, plane);
    for (id, at) in old {
        let nearest = cut
            .iter()
            .filter(|f| f.through)
            .filter_map(|f| match f.shape {
                Recognized::Point(q) => Some((q.distance(at), f)),
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let (Some((_, found)), Some(entity)) = (nearest, args.entities.get_mut(&id)) {
            entity.projected = Some(found.source.clone());
            entity.through = true;
        }
    }
}

/// Keeps what was projected unasked what lies in `plane` now: what no
/// longer does goes (unless something uses it), what does by now is
/// projected too. (The model before the sketch may have changed since
/// it was drawn, and what its edges are called with it.)
pub(crate) fn follow(args: &mut SketchArgs, world: &World, plane: &DatumPlane) {
    upgrade(args, world, plane);
    let now = in_plane(world, plane);
    let stale: Vec<crate::model::Item> = args
        .entities
        .iter()
        .filter(|(id, e)| {
            // (What is offered where the plane cuts is kept up below.)
            e.auto
                && !e.section
                && !used(args, **id)
                && !now.iter().any(|found| {
                    e.projected
                        .as_ref()
                        .is_some_and(|p| same(world, p, &found.source))
                })
        })
        .map(|(&id, _)| crate::model::Item::Entity(id))
        .collect();
    args.remove(&stale);
    for found in now {
        let have = args.entities.values().any(|e| {
            e.projected
                .as_ref()
                .is_some_and(|p| same(world, p, &found.source))
        });
        if !have {
            place(args, found);
        }
    }
    offer_sections(args, world, plane);
}

/// The kinds of reference that can be projected.
pub(crate) fn kinds() -> Vec<workpiece_core::ReferenceKind> {
    use workpiece_core::ReferenceKind as K;
    vec![
        K::Vertex,
        K::Edge,
        K::Face,
        K::Axis,
        K::Point,
        K::SketchCurve,
        K::SketchPoint,
        K::Profile,
    ]
}

/// Adds `found` to the sketch: fixed points and the entity through
/// them — as a reference: construction geometry, which the sketch's
/// areas are not made of until it is converted (or said to be drawn).
pub(crate) fn place(args: &mut SketchArgs, found: Found) -> Id {
    let tolerance = found.tolerance;
    let fixed = |args: &mut SketchArgs, at: Point2| {
        let id = args.fresh();
        let point = Point {
            at,
            fixed: true,
            tolerance,
        };
        args.points.insert(id, point);
        id
    };
    let shape = match found.shape {
        Recognized::Point(p) => Shape::Point(fixed(args, p)),
        Recognized::Line(a, b) => Shape::Line(fixed(args, a), fixed(args, b)),
        Recognized::Arc { center, start, end } => Shape::Arc {
            center: fixed(args, center),
            start: fixed(args, start),
            end: fixed(args, end),
        },
        Recognized::Circle { center, radius } => Shape::Circle {
            center: fixed(args, center),
            radius,
        },
        Recognized::Spline(curve) => Shape::Spline {
            control: curve
                .control_points()
                .iter()
                .map(|&p| fixed(args, p))
                .collect(),
            degree: curve.degree(),
            knots: curve.knots().to_vec(),
            weights: curve.weights().to_vec(),
        },
    };
    let id = args.fresh();
    let entity = Entity {
        shape,
        construction: true,
        tolerance,
        projected: Some(found.source),
        auto: found.auto,
        section: false,
        through: found.through,
        axis: None,
        equation: None,
    };
    args.entities.insert(id, entity);
    id
}

/// Where `source` passes through `plane` now, for the point entity `id`
/// of `args` that is that place: of the places, the nearest to where the
/// point is.
fn passing(
    args: &SketchArgs,
    id: Id,
    world: &World,
    plane: &DatumPlane,
    source: &Source,
) -> anyhow::Result<Option<Found>> {
    let was = args.points_of(id).first().map(|&p| args.at(p));
    let places = through(world, plane, source)?;
    let nearest = places.into_iter().min_by(|a, b| {
        let d = |p: Point3| was.map_or(0.0, |w| drop_onto(plane, p).distance(w));
        d(a.0).total_cmp(&d(b.0))
    });
    Ok(nearest.map(|(p, tolerance)| Found {
        source: source.clone(),
        shape: Recognized::Point(drop_onto(plane, p)),
        tolerance,
        auto: args.entities[&id].auto,
        through: true,
    }))
}

/// Projects everything projected in `args` again, moving its points to
/// where the model is now. Fails for a reference that is gone, or that
/// is no longer the kind of curve it was.
pub(crate) fn refresh(
    args: &mut SketchArgs,
    world: &World,
    plane: &DatumPlane,
) -> anyhow::Result<()> {
    if args.entities.values().any(|e| e.auto) {
        follow(args, world, plane);
    } else {
        upgrade(args, world, plane);
    }
    let projected: Vec<(Id, Source)> = args
        .entities
        .iter()
        .filter_map(|(&id, e)| Some((id, e.projected.clone()?)))
        .collect();
    for (id, source) in projected {
        let what = || format!("projecting {source:?}");
        let found = if args.entities[&id].through {
            passing(args, id, world, plane, &source)
        } else {
            project(world, plane, &source).map(|found| found.into_iter().next())
        };
        // What was projected unasked goes with what it was the projection
        // of, if nothing was built on it.
        if !matches!(found, Ok(Some(_))) && args.entities[&id].auto && !used(args, id) {
            args.remove(&[crate::model::Item::Entity(id)]);
            continue;
        }
        let found = found.with_context(what)?.with_context(what)?;
        let changed = || {
            anyhow::anyhow!(
                "{source:?} is no longer the kind of curve that was projected: project it again"
            )
        };
        let set = |args: &mut SketchArgs, point: Id, at: Point2| {
            if let Some(p) = args.points.get_mut(&point) {
                p.at = at;
                p.tolerance = found.tolerance;
            }
        };
        let shape = args.entities[&id].shape.clone();
        match (shape, &found.shape) {
            (Shape::Point(p), Recognized::Point(at)) => set(args, p, *at),
            (Shape::Line(a, b), Recognized::Line(pa, pb)) => {
                set(args, a, *pa);
                set(args, b, *pb);
            }
            (
                Shape::Arc { center, start, end },
                Recognized::Arc {
                    center: c,
                    start: s,
                    end: e,
                },
            ) => {
                set(args, center, *c);
                set(args, start, *s);
                set(args, end, *e);
            }
            (Shape::Circle { center, .. }, Recognized::Circle { center: c, radius }) => {
                set(args, center, *c);
                if let Some(Shape::Circle { radius: r, .. }) =
                    args.entities.get_mut(&id).map(|e| &mut e.shape)
                {
                    *r = *radius;
                }
            }
            (Shape::Spline { control, .. }, Recognized::Spline(curve))
                if control.len() == curve.control_points().len() =>
            {
                for (&p, &at) in control.iter().zip(curve.control_points()) {
                    set(args, p, at);
                }
                if let Some(Shape::Spline {
                    knots,
                    weights,
                    degree,
                    ..
                }) = args.entities.get_mut(&id).map(|e| &mut e.shape)
                {
                    *knots = curve.knots().to_vec();
                    *weights = curve.weights().to_vec();
                    *degree = curve.degree();
                }
            }
            // (What was projected unasked is projected anew as what
            // it is by now.)
            _ if args.entities[&id].auto && !used(args, id) => {
                args.remove(&[crate::model::Item::Entity(id)]);
                place(args, found);
                continue;
            }
            _ => return Err(changed()),
        }
        if let Some(entity) = args.entities.get_mut(&id) {
            entity.tolerance = found.tolerance;
        }
    }
    Ok(())
}

/// Whether `a` and `b` point at the same thing in `world`: by the same
/// name, or by two names of one piece of a body (the one it has, and
/// one it is also known by — what a part saved earlier calls it).
fn same(world: &World, a: &Source, b: &Source) -> bool {
    if a == b {
        return true;
    }
    match (a, b) {
        (Source::Topology(a), Source::Topology(b)) => {
            let (a, b) = (world.topo.referred(a), world.topo.referred(b));
            a.is_some() && a == b
        }
        _ => false,
    }
}
