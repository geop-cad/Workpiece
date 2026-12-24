//! Cutting a world open: what of it is on one side of a plane.

use std::sync::Arc;

use workpiece_boolean::Solid;
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::World;
use workpiece_core::world::topo::{BodyKind, Curve3};

/// The corners of the box from `lo` to `hi`.
pub fn corners(lo: Point3, hi: Point3) -> [Point3; 8] {
    std::array::from_fn(|i| {
        let pick = |bit: usize, a: f64, b: f64| if i >> bit & 1 == 1 { b } else { a };
        Point3::new(
            pick(0, lo.x, hi.x),
            pick(1, lo.y, hi.y),
            pick(2, lo.z, hi.z),
        )
    })
}

/// `world` with what of its solid bodies is beyond the plane (through
/// `origin`, `normal` pointing beyond) cut away, all through what is
/// placed in it.
pub fn cut(world: &World, origin: Point3, normal: Point3, far: f64) -> World {
    let mut out = world.clone();
    let x = normal.any_orthonormal_vector();
    let y = normal.cross(x);
    let corner = origin - (x + y + normal) * far;
    let block = workpiece_boolean::block(
        "section",
        corner,
        [x, y, normal],
        [far * 2.0, far * 2.0, far],
    );
    let bodies: Vec<_> = out
        .topo
        .bodies()
        .iter()
        .filter(|(_, b)| b.kind == BodyKind::Solid)
        .map(|(id, _)| id)
        .collect();
    for body in bodies {
        let (Ok(solid), Ok(block)) = (workpiece_boolean::read(&out.topo, body), &block) else {
            continue;
        };
        let Some(name) = out.topo.name_of(body).map(str::to_owned) else {
            continue;
        };
        // All of it on one side: as it is, or gone.
        let (lo, hi) = solid.extent();
        let sides = corners(lo, hi).map(|c| (c - origin).dot(normal));
        if sides.iter().all(|s| *s <= 0.0) {
            continue;
        }
        if sides.iter().all(|s| *s >= 0.0) {
            workpiece_boolean::remove(&mut out.topo, body);
            continue;
        }
        let Ok(kept) = workpiece_boolean::combine(workpiece_boolean::Op::Intersect, &solid, block)
        else {
            continue;
        };
        workpiece_boolean::remove(&mut out.topo, body);
        if !kept.solid.is_empty() {
            // (A body that cannot be written back is not shown cut.)
            let _ = workpiece_boolean::write(&mut out.topo, &kept.solid, &name);
        }
    }
    for instance in out.instances.values_mut() {
        let back = instance.pose.inverse();
        // (A part a section leaves whole, as it is.)
        if !instance.world.sectioned.cuts(back.transform_vector(normal)) {
            continue;
        }
        let inner = cut(
            &instance.world,
            back.transform_point(origin),
            back.transform_vector(normal),
            far,
        );
        instance.world = Arc::new(inner);
    }
    out
}

/// `world` with what of its solid bodies is to the left of the path
/// `path` cut away, all through what is placed in it: the path lies in
/// the plane through `origin` along `x` and `y` (unit vectors, square
/// to each other), is gone along from its first point to its last, runs
/// on straight past both ends, and cuts square to the plane as far as
/// `far` either way.
pub fn cut_left_of(
    world: &World,
    origin: Point3,
    x: Point3,
    y: Point3,
    path: &[Point2],
    far: f64,
) -> World {
    let mut out = world.clone();
    let Some(prism) = prism(origin, x, y, path, far) else {
        return out;
    };
    // (What it is cut by, to know the same cut again.)
    let by = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for p in [origin, x, y] {
            p.to_array().map(f64::to_bits).hash(&mut h);
        }
        for p in path {
            p.to_array().map(f64::to_bits).hash(&mut h);
        }
        far.to_bits().hash(&mut h);
        h.finish()
    };
    let bodies: Vec<_> = out
        .topo
        .bodies()
        .iter()
        .filter(|(_, b)| b.kind == BodyKind::Solid)
        .map(|(id, _)| id)
        .collect();
    for body in bodies {
        let Some(name) = out.topo.name_of(body).map(str::to_owned) else {
            continue;
        };
        let what = (
            workpiece_core::world::topo::hashed::body(&out.topo, body),
            by,
        );
        let Some(kept) = left(what, || {
            let solid = workpiece_boolean::read(&out.topo, body).ok()?;
            let cut = workpiece_boolean::combine(workpiece_boolean::Op::Cut, &solid, &prism);
            Some(cut.ok()?.solid)
        }) else {
            continue;
        };
        workpiece_boolean::remove(&mut out.topo, body);
        if !kept.is_empty() {
            let _ = workpiece_boolean::write(&mut out.topo, &kept, &name);
        }
    }
    out.cut_away.push(workpiece_core::world::Cutting {
        origin,
        x,
        y,
        path: path.to_vec(),
        bounded: false,
    });
    for instance in out.instances.values_mut() {
        let back = instance.pose.inverse();
        let inner = workpiece_core::world::Cutting {
            origin: back.transform_point(origin),
            x: back.transform_vector(x),
            y: back.transform_vector(y),
            path: path.to_vec(),
            bounded: false,
        };
        if left_whole(&instance.world, &inner) {
            continue;
        }
        let inner = cut_left_of(&instance.world, inner.origin, inner.x, inner.y, path, far);
        instance.world = Arc::new(inner);
    }
    out
}

/// What a cut leaves of a body, kept by what the body is (hashed) and
/// what it is cut by: a model shown cut open is cut again with every
/// change to it, and most of its bodies are as they were — all of them,
/// while a sketch is drawn. None: it could not be cut.
fn left(what: (u64, u64), cut: impl FnOnce() -> Option<Solid>) -> Option<Arc<Solid>> {
    use std::sync::Mutex;
    static LEFT: Mutex<Option<workpiece_core::Keep<(u64, u64), Solid>>> = Mutex::new(None);
    // (In control points, of 32 bytes: some hundred megabytes.)
    const MOST: usize = 4_000_000;
    let kept = || workpiece_core::keep::held(&LEFT);
    if let Some(found) = kept().get_or_insert_default().get(&what) {
        return Some(found);
    }
    // (Made without holding the others: a cut may take long.)
    let made = cut()?;
    let weight = 64
        + made
            .faces
            .iter()
            .map(|f| 16 + f.surface.control_points().len())
            .sum::<usize>()
        + made
            .edges
            .iter()
            .map(|e| 8 + e.curve.control_points().len())
            .sum::<usize>();
    let made = Arc::new(made);
    Some(kept().get_or_insert_default().put(what, made, weight, MOST))
}

/// The solid of everything to the left of `path` (see [`cut_left_of`]).
fn prism(origin: Point3, x: Point3, y: Point3, path: &[Point2], far: f64) -> Option<Solid> {
    use crate::swept::{Outline, polygon, steady, swept};
    let mut points: Vec<Point2> = Vec::new();
    for p in path {
        if points.last().is_none_or(|q| q.distance(*p) > far * 1e-9) {
            points.push(*p);
        }
    }
    let (first, last) = (
        (points[1..].first()? - points[0]).normalize(),
        (*points.last()? - points[points.len() - 2]).normalize(),
    );
    // On past both ends, and around on the left.
    let start = points[0] - first * far;
    let end = *points.last()? + last * far;
    points[0] = start;
    *points.last_mut()? = end;
    points.push(end + last.perp() * far);
    points.push(start + first.perp() * far);
    // A point just left of the path's first piece is in it, whichever
    // way the outline is taken to lie.
    let probe = {
        let middle = (points[0] + points[1]) / 2.0 + first * (far * 0.5);
        let p = middle + first.perp() * (far * 1e-3);
        origin + x * p.x + y * p.y
    };
    let z = x.cross(y);
    let path3 = Curve3::line(origin - z * far, origin + z * far).ok()?;
    for mirror in [1.0, -1.0] {
        let corners: Vec<Point2> = points
            .iter()
            .map(|p| Point2::new(p.x * mirror, p.y))
            .collect();
        let (sides, weighted) = polygon(&corners);
        let at = steady(&weighted);
        let outline = Outline { sides, at: &at };
        let Ok(solid) = swept("section", &outline, &path3, path3.domain(), y, far * 4.0) else {
            continue;
        };
        if workpiece_boolean::holds(&solid, probe) == Some(true) {
            return Some(solid);
        }
    }
    None
}

/// Whether a section along `cut` leaves the part `world` (in its own
/// frame) whole: a part not sectioned along it (a shaft, a screw) that
/// the cut runs through or that stays all of it — not one all of which
/// the cut takes away.
pub fn left_whole(world: &World, cut: &workpiece_core::world::Cutting) -> bool {
    if world.sectioned.cut_by(cut) {
        return false;
    }
    // (Around its faces, not its vertices: a turned part's vertices are
    // all on one side of its axis.)
    let Some((lo, hi)) = world.reach() else {
        return true;
    };
    // (Taken: to the left of the piece of the line it is beside, the
    // first and the last running on.)
    let line = workpiece_core::world::Cutting {
        bounded: false,
        ..cut.clone()
    };
    let taken = |p: Point3| line.takes_away(p);
    !corners(lo, hi).into_iter().all(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_cut_the_same_again_is_not_cut_again() -> anyhow::Result<()> {
        let axes = [Point3::X, Point3::Y, Point3::Z];
        let block = |size: f64| {
            workpiece_boolean::block("b", Point3::ZERO, axes, [size; 3])
                .map_err(|e| anyhow::anyhow!("{e}"))
        };
        let mut made = 0;
        let mut cut = |what: (u64, u64), size: f64| -> anyhow::Result<Option<Arc<Solid>>> {
            let solid = block(size)?;
            Ok(left(what, || {
                made += 1;
                Some(solid)
            }))
        };
        // (Keys no body of another test has.)
        let first = cut((1, 1), 1.0)?;
        let again = cut((1, 1), 1.0)?;
        let other = cut((2, 1), 2.0)?;
        assert!(matches!((&first, &again), (Some(a), Some(b)) if Arc::ptr_eq(a, b)));
        assert!(matches!((&first, &other), (Some(a), Some(b)) if !Arc::ptr_eq(a, b)));
        assert_eq!(made, 2);
        Ok(())
    }
}
