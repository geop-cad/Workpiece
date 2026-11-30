//! Where the sheet a contour sweeps is not the boundary of what the
//! solid passes through, and so cannot be sewn into it.
//!
//! A point of the contour is passed by the solid: at the instant it is
//! on the contour the solid's surface touches it, and just before and
//! just after it is outside — or inside. Which is told by how the
//! point's place in the solid bends as the solid moves: seen from the
//! solid the point runs along the surface at `−v` and turns as the
//! motion turns, and it stays outside if the surface bends away from
//! it more than the turn carries it in,
//!
//! ```text
//! q = −n · γ″ + n · (ω × v) ≥ 0,
//! ```
//!
//! `γ″` the surface's bend along `v` (its second derivative along any
//! curve of it that runs at `v`), `ω` the rate of turn. Where `q < 0`
//! the solid covers the point just before and just after: the sheet
//! there is inside what the solid passes through, folded back over
//! itself (a tube about a path that turns tighter than it is wide, a
//! ring pushed at so steep a lean that its outline seen along the push
//! cusps, a solid turned about an axis that runs through it).
//!
//! An edge of the contour is the same: where its faces meet in a hollow
//! (the solid wider than a half space about it), what it sweeps is
//! inside, covered by one face or the other just before or just after.
//!
//! Neither is trimmed yet: the sheet would have to be cut where it
//! crosses itself and the pieces of the solid's surface. A contour
//! along a hollow edge is refused. A fold is not, since what a sweep is
//! cut from often lies wholly where the sheet does not fold (a wheel
//! leaning across a turn folds on its far side, away from the rod it
//! grooves): [`folded`] says where a sweep folds, for what uses all of
//! it.

use workpiece_boolean::Solid;
use workpiece_boolean::model::Face;
use workpiece_boolean::model::Walk;
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::{Curve2, Curve3};

use super::{LEADS, Leading, Motion, Twist};

/// How far below nothing `q` (scaled by the speed squared over the
/// size) has to be for the sheet to be folded.
const FOLDED: f64 = 1e-4;

/// Where the sheet that [`super::passed`] sews as `tool` moves under
/// `motion` folds back inside what it passes through, if anywhere (a
/// place on the contour where it does, as the tool is where it
/// starts): the solid made is then sound only away from what that
/// part of the contour sweeps. Refused as `passed` would refuse it.
pub fn folded(tool: &Solid, motion: &Motion) -> anyhow::Result<Option<Point3>> {
    use anyhow::Context;
    let first = motion.place(0.0);
    let start = tool.moved(&|p| first.of(p))?;
    let twist = motion
        .steady()
        .context("only a slide, a turn or a screw is swept so far")?;
    let size = super::reach(&start, motion);
    let contour = super::contour(&start, &twist, size)?;
    if let Some(p) = contour.across_axis {
        return Ok(Some(p));
    }
    for crossing in &contour.crossings {
        let face = &start.faces[crossing.face];
        let Some(pcurve) = &crossing.pcurve else {
            // (Across a flat face, which does not bend: only the turn
            // carries the point in.)
            let (a, b) = crossing.curve.domain();
            for k in 1..64 {
                let p = crossing.curve.point_at(a + (b - a) * f64::from(k) / 64.0);
                if flat_bend(face, &twist, p, size).is_some_and(|q| q < -FOLDED) {
                    return Ok(Some(p));
                }
            }
            continue;
        };
        let (a, b) = pcurve.domain();
        for k in 1..64 {
            let t = a + (b - a) * f64::from(k) / 64.0;
            // (Along a crease the face does not bend either way: it is
            // an edge there, and hollow or not as [`hollows`] tells.)
            if crossing.bends.on_crease(t) {
                continue;
            }
            let uv = pcurve.point_at(t);
            if bend(face, &twist, uv, size).is_some_and(|q| q < -FOLDED) {
                return Ok(Some(face.surface.point_at(uv.x, uv.y)));
            }
        }
    }
    Ok(None)
}

/// `q` at the point `p` of the flat `face`, scaled as [`bend`] scales
/// it: `n · (ω × v)`, the face not bending at all.
fn flat_bend(
    face: &workpiece_boolean::model::Face,
    twist: &Twist,
    p: Point3,
    size: f64,
) -> Option<f64> {
    let ((u0, u1), (v0, v1)) = face.surface.domain();
    let (_, du, dv) = face
        .surface
        .derivatives_at((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let normal = du.cross(dv).try_normalize()?;
    let normal = if face.outward { normal } else { -normal };
    let v = twist.velocity(p);
    let speed = v.length_squared();
    if speed <= 1e-18 * size * size {
        return None;
    }
    Some(normal.dot(twist.spin.cross(v)) * size / speed)
}

/// `q` at (u, v) of `face`, scaled by the speed squared over `size`:
/// less than nothing where the solid covers the point just before and
/// after it touches it. None where it does not move, or the face has
/// no way along its velocity.
fn bend(
    face: &workpiece_boolean::model::Face,
    twist: &Twist,
    uv: Point2,
    size: f64,
) -> Option<f64> {
    let s = &face.surface;
    let (p, du, dv) = s.derivatives_at(uv.x, uv.y);
    let normal = du.cross(dv).try_normalize()?;
    let normal = if face.outward { normal } else { -normal };
    let v = twist.velocity(p);
    let speed = v.length_squared();
    if speed <= 1e-18 * size * size {
        return None;
    }
    // The way in (u, v) that runs at `v` (as near as the face goes).
    let (uu, uw, ww) = (du.dot(du), du.dot(dv), dv.dot(dv));
    let det = uu * ww - uw * uw;
    if det.abs() <= 1e-300 {
        return None;
    }
    let (bu, bv) = (du.dot(v), dv.dot(v));
    let d = Point2::new((ww * bu - uw * bv) / det, (uu * bv - uw * bu) / det);
    // Its bend by central differences, a ten-thousandth of the face's
    // (u, v) along — or, at the rim of its (u, v) (on a seam), by
    // differences all to the side within it.
    let ((u0, u1), (v0, v1)) = s.domain();
    let h = (u1 - u0).max(v1 - v0) * 1e-4 / d.length().max(1e-300);
    let within = |t: f64| {
        let x = uv + d * t;
        (u0..=u1).contains(&x.x) && (v0..=v1).contains(&x.y)
    };
    let at = |t: f64| {
        let x = uv + d * t;
        s.point_at(x.x, x.y)
    };
    let second: Point3 = match (within(-h), within(h)) {
        (false, true) => (at(2.0 * h) - at(h) * 2.0 + p) / (h * h),
        (true, false) => (at(-2.0 * h) - at(-h) * 2.0 + p) / (h * h),
        _ => (at(h) + at(-h) - p * 2.0) / (h * h),
    };
    let q = -normal.dot(second) + normal.dot(twist.spin.cross(v));
    Some(q * size / speed)
}

/// Where along the curve `pcurve` across `face` (in its (u, v)) the
/// sheet it sweeps does not fold: the stretches of its parameter where
/// `q` is not less than nothing, its zeros found by bisection.
pub(super) fn unfolded_stretches(
    face: &Face,
    pcurve: &Curve2,
    twist: &Twist,
    size: f64,
) -> Vec<(f64, f64)> {
    let q = |t: f64| bend(face, twist, pcurve.point_at(t), size).unwrap_or(0.0);
    stretches_where(&|t| q(t) >= -FOLDED, pcurve.domain())
}

/// The stretches of `curve`, a curve of the contour across the flat
/// `face`, where what it sweeps does not fold, as [`unfolded_stretches`]
/// finds them across a face that bends.
pub(super) fn unfolded_flat_stretches(
    face: &Face,
    curve: &workpiece_core::world::topo::Curve3,
    twist: &Twist,
    size: f64,
) -> Vec<(f64, f64)> {
    let q = |t: f64| flat_bend(face, twist, curve.point_at(t), size).unwrap_or(0.0);
    stretches_where(&|t| q(t) >= -FOLDED, curve.domain())
}

/// The stretches of `(a, b)` where `good` holds, their ends found by
/// bisection between 256 samples.
fn stretches_where(good: &dyn Fn(f64) -> bool, (a, b): (f64, f64)) -> Vec<(f64, f64)> {
    let n = 256;
    let at = |k: usize| a + (b - a) * k as f64 / n as f64;
    let mut out = Vec::new();
    let mut open = good(at(0)).then_some(a);
    for k in 0..n {
        let (mut x, mut y) = (at(k), at(k + 1));
        let (gx, gy) = (good(x), good(y));
        if gx == gy {
            continue;
        }
        for _ in 0..60 {
            let m = (x + y) / 2.0;
            if good(m) == gx { x = m } else { y = m }
        }
        let t = (x + y) / 2.0;
        match open.take() {
            Some(from) => out.push((from, t)),
            None => open = Some(t),
        }
    }
    if let Some(from) = open {
        out.push((from, b));
    }
    out
}

/// Whether the sheet `contour` (a piece of the contour along an edge
/// of `solid`, in the middle of it) sweeps is inside: whether the edge
/// it runs along is hollow there.
pub(super) fn hollow_along(solid: &Solid, twist: &Twist, contour: &Curve3) -> bool {
    let (a, b) = contour.domain();
    let middle = contour.point_at((a + b) / 2.0);
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    edge_uses(solid).into_iter().any(|(e, [x, y])| {
        let edge = &solid.edges[e];
        let (from, to) = edge.range;
        (0..=256).any(|k| {
            let t = from + (to - from) * f64::from(k) / 256.0;
            edge.curve.point_at(t).distance(middle) <= size * 1e-2 / 256.0 && {
                // (The nearest place, by Newton's method along it.)
                let mut t = t;
                for _ in 0..20 {
                    let (p, d) = edge.curve.derivative_at(t);
                    let step = (p - middle).dot(d) / d.length_squared().max(1e-300);
                    t = (t - step).clamp(from.min(to), from.max(to));
                }
                edge.curve.point_at(t).distance(middle) <= size * 1e-7
                    && hollow_at(solid, twist, x, y, t)
            }
        })
    })
}

/// Of each edge walked by two faces, the edge and the two uses.
fn edge_uses(solid: &Solid) -> Vec<(usize, [(usize, &workpiece_boolean::model::Use); 2])> {
    let mut uses: Vec<Vec<(usize, &workpiece_boolean::model::Use)>> =
        vec![Vec::new(); solid.edges.len()];
    for (f, face) in solid.faces.iter().enumerate() {
        for step in face.loops.iter().flatten() {
            if let Walk::Edge { edge, .. } = step.walk {
                uses[edge].push((f, step));
            }
        }
    }
    uses.into_iter()
        .enumerate()
        .filter_map(|(e, by)| match by.as_slice() {
            [x, y] if x.0 != y.0 => Some((e, [*x, *y])),
            _ => None,
        })
        .collect()
}

/// Refused if a piece of an edge of the contour (a leading face on one
/// side, a trailing one on the other) is hollow: its faces meet with
/// the solid on more than half the way round it.
pub(super) fn hollows(solid: &Solid, twist: &Twist) -> anyhow::Result<()> {
    for (e, [x, y]) in edge_uses(solid) {
        let (from, to) = solid.edges[e].range;
        for k in 1..16 {
            let t = from + (to - from) * f64::from(k) / 16.0;
            if hollow_at(solid, twist, x, y, t) {
                let p = solid.edges[e].curve.point_at(t);
                anyhow::bail!(
                    "the contour runs along a hollow edge (at {p}), where one face leads and \
                     the other trails: what it sweeps is inside what the solid passes through, \
                     and is trimmed only by `passed_trimmed`"
                );
            }
        }
    }
    Ok(())
}

/// Whether, at `t` along the edge two faces walk as `x` and `y`, one
/// face leads and the other trails and they meet in a hollow there: the
/// way into one goes out of the other.
fn hollow_at(
    solid: &Solid,
    twist: &Twist,
    (fa, a): (usize, &workpiece_boolean::model::Use),
    (fb, b): (usize, &workpiece_boolean::model::Use),
    t: f64,
) -> bool {
    let (lo, hi) = solid.extent();
    let scale = (0..8)
        .map(|k| {
            let corner = Point3::new(
                if k & 1 == 0 { lo.x } else { hi.x },
                if k & 2 == 0 { lo.y } else { hi.y },
                if k & 4 == 0 { lo.z } else { hi.z },
            );
            twist.velocity(corner).length()
        })
        .fold(0.0, f64::max);
    let la = Leading {
        face: &solid.faces[fa],
        twist,
        scale,
    };
    let lb = Leading {
        face: &solid.faces[fb],
        twist,
        scale,
    };
    if (la.beside(a, t) > LEADS) == (lb.beside(b, t) > LEADS) {
        return false;
    }
    let ua = a.pcurve.point_at(t);
    let (_, du, dv) = la.face.surface.derivatives_at(ua.x, ua.y);
    let inward = la.inward(a, t);
    let into = (du * inward.x + dv * inward.y).normalize_or_zero();
    let ub = b.pcurve.point_at(t);
    let (_, eu, ev) = lb.face.surface.derivatives_at(ub.x, ub.y);
    let other = eu.cross(ev).normalize_or_zero();
    let other = if lb.face.outward { other } else { -other };
    other.dot(into) > 1e-6
}

/// Whether the sheet any of `contour` sweeps is inside what `solid`
/// passes through under `twist`: where it folds, or along a hollow
/// edge.
pub(super) fn any(solid: &Solid, contour: &super::Contour, twist: &Twist, size: f64) -> bool {
    contour.crossings.iter().any(|c| {
        let face = &solid.faces[c.face];
        match c.pcurve.as_ref() {
            Some(pcurve) => {
                let (a, b) = pcurve.domain();
                (1..64).any(|k| {
                    let t = a + (b - a) * f64::from(k) / 64.0;
                    !c.bends.on_crease(t)
                        && bend(face, twist, pcurve.point_at(t), size).is_some_and(|q| q < -FOLDED)
                })
            }
            // (Across a flat face.)
            None => {
                let (a, b) = c.curve.domain();
                (1..64).any(|k| {
                    let p = c.curve.point_at(a + (b - a) * f64::from(k) / 64.0);
                    flat_bend(face, twist, p, size).is_some_and(|q| q < -FOLDED)
                })
            }
        }
    }) || edge_uses(solid).into_iter().any(|(e, [x, y])| {
        let (from, to) = solid.edges[e].range;
        (1..16).any(|k| hollow_at(solid, twist, x, y, from + (to - from) * f64::from(k) / 16.0))
    })
}
