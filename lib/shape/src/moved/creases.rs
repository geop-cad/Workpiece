//! Where the contour across a face runs along a crease of it.
//!
//! A face may be smooth everywhere but along lines of its (u, v) where
//! its surface is only continuous: knot lines where its pieces meet at
//! an angle, as on a face drafted both ways from a parting line. There
//! `n · v` jumps. The contour on one side runs up to the crease where
//! `n · v` is nothing on that side, and goes on, on the other, from
//! where it is nothing on that side; between the two it runs along the
//! crease itself, where the face leads on one side of it and trails on
//! the other, as it does along an edge. Where both are one place, the
//! contour only turns there.
//!
//! The contour followed across the face steps over the crease: the
//! places on it are found and put in, and the curve is fitted in
//! pieces that meet there at an angle. (Fitted smooth across the
//! corner it would take ever more knots there, and what it sweeps
//! would bend tighter than a crossing with it can be followed.)

use anyhow::Context;
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::{ControlPoint, Curve2, Curve3, NurbsCurve, NurbsSurface};

use super::Leading;

/// Where a curve of the contour across a face has corners: its
/// parameters there, and the stretches of it that run along a crease.
#[derive(Debug, Clone, Default)]
pub(super) struct Bends {
    /// The parameters of its corners, in order.
    pub corners: Vec<f64>,
    /// The stretches between corners that run along a crease.
    pub along: Vec<(f64, f64)>,
}

impl Bends {
    /// The stretches of a curve over `domain` between its corners, in
    /// order.
    pub fn ranges(&self, (a, b): (f64, f64)) -> Vec<(f64, f64)> {
        let mut at = vec![a];
        at.extend(self.corners.iter().copied().filter(|c| *c > a && *c < b));
        at.push(b);
        at.windows(2).map(|w| (w[0], w[1])).collect()
    }

    /// The pieces of `curve` between its corners.
    pub fn pieces(&self, curve: &Curve3) -> anyhow::Result<Vec<Curve3>> {
        if self.corners.is_empty() {
            return Ok(vec![curve.clone()]);
        }
        self.ranges(curve.domain())
            .into_iter()
            .map(|(s, t)| Ok(curve.trimmed(s, t)?))
            .collect()
    }

    /// Whether the place at `t` is on a stretch along a crease.
    pub fn on_crease(&self, t: f64) -> bool {
        self.along.iter().any(|(s, e)| t >= *s && t <= *e)
    }
}

/// The lines of `surface`'s (u, v) where it is only continuous: of each,
/// which parameter is fixed on it (0 for u, 1 for v) and its value.
fn creases(surface: &NurbsSurface) -> Vec<(usize, f64)> {
    let (du, dv) = surface.degrees();
    let (ku, kv) = surface.knots();
    let mut out = Vec::new();
    for (which, (degree, knots)) in [(du, ku), (dv, kv)].into_iter().enumerate() {
        let (first, last) = (knots[0], knots[knots.len() - 1]);
        let mut k = 0;
        while k < knots.len() {
            let mut n = 1;
            while k + n < knots.len() && knots[k + n] == knots[k] {
                n += 1;
            }
            if knots[k] > first && knots[k] < last && n >= degree {
                out.push((which, knots[k]));
            }
            k += n;
        }
    }
    out
}

/// The parameter nearest `t0` within `range` where `g` is nothing,
/// if it changes sign anywhere there.
fn root(g: &dyn Fn(f64) -> f64, t0: f64, (lo, hi): (f64, f64)) -> Option<f64> {
    let bisect = |mut a: f64, mut b: f64| {
        let ga = g(a);
        for _ in 0..100 {
            let m = (a + b) / 2.0;
            if (g(m) > 0.0) == (ga > 0.0) {
                a = m;
            } else {
                b = m;
            }
        }
        (a + b) / 2.0
    };
    let g0 = g(t0);
    if g0 == 0.0 {
        return Some(t0);
    }
    let mut last = [t0, t0];
    let mut d = (hi - lo) * 1e-5;
    while last[0] > lo || last[1] < hi {
        for (k, way) in [-1.0, 1.0].into_iter().enumerate() {
            let t = (t0 + way * d).clamp(lo, hi);
            if t != last[k] && (g(t) > 0.0) != (g(last[k]) > 0.0) {
                return Some(bisect(last[k], t));
            }
            last[k] = t;
        }
        d *= 1.5;
    }
    None
}

/// `track` (places of the contour across the face, in (u, v)) with the
/// places put in where it crosses a crease: the places, the indices of
/// its corners, and of each stretch along a crease the index it starts
/// at.
fn crossed(leading: &Leading, track: &[Point2]) -> (Vec<Point2>, Vec<usize>, Vec<usize>) {
    let surface = &leading.face.surface;
    let lines = creases(surface);
    if lines.is_empty() {
        return (track.to_vec(), Vec::new(), Vec::new());
    }
    let ((u0, u1), (v0, v1)) = surface.domain();
    let normal = |uv: Point2| {
        let (_, du, dv) = surface.derivatives_at(uv.x, uv.y);
        du.cross(dv).normalize_or_zero()
    };
    let mut out = vec![track[0]];
    let (mut corners, mut along) = (Vec::new(), Vec::new());
    // (Past a crease the contour is followed from the wrong side of it
    // until it comes back onto where `n · v` is nothing: those places
    // are left out.)
    let off = |uv: Point2| leading.at(uv).abs() > 1e-9;
    let mut p = track[0];
    let mut past = false;
    for (n, &q) in track.iter().enumerate().skip(1) {
        let last = n == track.len() - 1;
        if past {
            if off(q) && !last {
                continue;
            }
            past = false;
            out.push(q);
            p = q;
            continue;
        }
        for &(which, k) in &lines {
            let (a, b) = if which == 0 { (p.x, q.x) } else { (p.y, q.y) };
            if (a - k) * (b - k) >= 0.0 {
                continue;
            }
            // On the crease, a hair to one side of it or the other.
            let (width, range) = if which == 0 {
                (u1 - u0, (v0, v1))
            } else {
                (v1 - v0, (u0, u1))
            };
            let hair = width * 1e-9 * (a - k).signum();
            let on = |side: f64, t: f64| {
                if which == 0 {
                    Point2::new(k + side, t)
                } else {
                    Point2::new(t, k + side)
                }
            };
            let other = |x: Point2| if which == 0 { x.y } else { x.x };
            let share = (k - a) / (b - a);
            let middle = other(p) + (other(q) - other(p)) * share;
            // (Not a crease where the face goes on smooth.)
            if normal(on(hair, middle)).dot(normal(on(-hair, middle))) > 1.0 - 1e-12 {
                continue;
            }
            let near = root(&|t| leading.at(on(hair, t)), other(p), range);
            let far = root(&|t| leading.at(on(-hair, t)), middle, range);
            let (Some(near), Some(far)) = (near, far) else {
                continue;
            };
            corners.push(out.len());
            out.push(on(0.0, near));
            if (far - near).abs() > (range.1 - range.0) * 1e-9 {
                along.push(out.len() - 1);
                corners.push(out.len());
                out.push(on(0.0, far));
            }
            past = off(q) && !last;
            break;
        }
        if !past {
            out.push(q);
        }
        p = q;
    }
    (out, corners, along)
}

/// The contour across a face through the places `track` (in its
/// (u, v)) as a curve from `first` to `last`, as [`super::fitted`]
/// makes it — in pieces that meet at an angle where it crosses or runs
/// along a crease of the face, and where its corners are.
pub(super) fn fitted_across(
    leading: &Leading,
    track: &[Point2],
    first: Point3,
    last: Point3,
    size: f64,
) -> anyhow::Result<(Curve3, Curve2, Bends)> {
    let (track, corners, along) = crossed(leading, track);
    if corners.is_empty() {
        let (curve, pcurve) = super::fitted(leading, &track, first, last, size)?;
        return Ok((curve, pcurve, Bends::default()));
    }
    let surface = &leading.face.surface;
    let point = |uv: Point2| surface.point_at(uv.x, uv.y);
    let mut cuts = vec![0];
    cuts.extend(corners.iter().copied());
    cuts.push(track.len() - 1);
    let mut curves = Vec::new();
    let mut pcurves = Vec::new();
    let mut bends = Bends::default();
    for (n, w) in cuts.windows(2).enumerate() {
        let (i, j) = (w[0], w[1]);
        let from = if i == 0 { first } else { point(track[i]) };
        let to = if j == track.len() - 1 {
            last
        } else {
            point(track[j])
        };
        let (curve, pcurve) = if along.contains(&i) {
            on_crease(surface, track[i], track[j], size)?
        } else {
            super::fitted(leading, &track[i..=j], from, to, size)?
        };
        curves.push(cubic(&curve)?);
        pcurves.push(cubic(&pcurve)?);
        if n > 0 {
            bends.corners.push(n as f64);
        }
        if along.contains(&i) {
            bends.along.push((n as f64, (n + 1) as f64));
        }
    }
    Ok((joined(&curves)?, joined(&pcurves)?, bends))
}

/// The stretch of a crease from `a` to `b` (a line in (u, v)), as a
/// cubic spline within a billionth of `size` of it.
fn on_crease(
    surface: &NurbsSurface,
    a: Point2,
    b: Point2,
    size: f64,
) -> anyhow::Result<(Curve3, Curve2)> {
    let carrier = Curve3::line(Point3::ZERO, Point3::X)?;
    let range = carrier.domain();
    let mut sections = |t: f64| -> anyhow::Result<Vec<[f64; 4]>> {
        let s = (t - range.0) / (range.1 - range.0);
        let uv = a + (b - a) * s;
        let p = surface.point_at(uv.x, uv.y);
        Ok(vec![[p.x, p.y, p.z, 1.0]])
    };
    let (degree, knots, rings) =
        crate::sweep::along(&carrier, range, size * 1e-9, size, &mut sections)?;
    let points: Vec<Point3> = rings
        .iter()
        .map(|r| Point3::new(r[0][0], r[0][1], r[0][2]) / r[0][3])
        .collect();
    let curve = Curve3::new(degree, knots, points, None)?;
    // (In (u, v) a line, over the same parameters.)
    let pcurve = Curve2::new(
        1,
        vec![range.0, range.0, range.1, range.1],
        vec![a, b],
        None,
    )?;
    Ok((curve, pcurve))
}

/// `curve` (a line, or a cubic) as a cubic over 0 to 1.
fn cubic<P: ControlPoint>(curve: &NurbsCurve<P>) -> anyhow::Result<NurbsCurve<P>> {
    let (a, b) = curve.domain();
    match curve.degree() {
        // (A line's cubic has its control points evenly along it.)
        1 if curve.control_points().len() == 2 => Ok(NurbsCurve::new(
            3,
            vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            (0..4)
                .map(|k| curve.point_at(a + (b - a) * f64::from(k) / 3.0))
                .collect(),
            None,
        )?),
        3 => {
            let knots = curve.knots().iter().map(|k| (k - a) / (b - a)).collect();
            Ok(NurbsCurve::new(
                3,
                knots,
                curve.control_points().to_vec(),
                Some(curve.weights().to_vec()),
            )?)
        }
        d => anyhow::bail!("a piece of the contour of degree {d} is not joined to others"),
    }
}

/// Cubics over 0 to 1, each starting where the one before ends, as one
/// curve: the k-th over k to k + 1, meeting the next at an angle.
fn joined<P: ControlPoint>(pieces: &[NurbsCurve<P>]) -> anyhow::Result<NurbsCurve<P>> {
    let first = pieces.first().context("no pieces to join")?;
    let mut knots = first.knots().to_vec();
    let mut points = first.control_points().to_vec();
    let mut weights = first.weights().to_vec();
    for (k, piece) in pieces.iter().enumerate().skip(1) {
        knots.pop();
        knots.extend(piece.knots()[4..].iter().map(|t| t + k as f64));
        points.extend(piece.control_points()[1..].iter().cloned());
        weights.extend(piece.weights()[1..].iter().copied());
    }
    Ok(NurbsCurve::new(3, knots, points, Some(weights))?)
}

#[cfg(test)]
mod tests {
    use super::super::{Motion, passed};
    use std::sync::Arc;
    use workpiece_boolean::measure;
    use workpiece_core::math::Point3;
    use workpiece_core::world::topo::NurbsSurface;

    #[test]
    fn a_contour_runs_along_a_crease_where_it_meets_it() -> anyhow::Result<()> {
        // A block 8 tall, 4 wide, from x = 10 out: its side facing the
        // z axis creased at z = 0, drafted out to 10.14 at z = ±4 (one
        // face of two flat pieces), its far side flat and turned 30°
        // about z so that it leads all over as the block turns.
        let tan = libm::tan(30f64.to_radians());
        let near = |y: f64, z: f64| Point3::new(10.0 + 0.035 * z.abs(), y, z);
        let far = |y: f64, z: f64| Point3::new(13.0 - y * tan, y, z);
        // Up z (in three, across the crease) and across from `a` to `b`.
        let creased = |a: &dyn Fn(f64) -> Point3, b: &dyn Fn(f64) -> Point3| {
            let points = [-4.0, 0.0, 4.0]
                .iter()
                .flat_map(|z| [a(*z), b(*z)])
                .collect();
            let surface = NurbsSurface::new(
                1,
                1,
                vec![0.0, 0.0, 0.5, 1.0, 1.0],
                vec![0.0, 0.0, 1.0, 1.0],
                3,
                2,
                points,
                None,
            )?;
            crate::surface::whole(&Arc::new(surface), "side")
        };
        let flat = |z: f64| -> anyhow::Result<_> {
            let surface =
                NurbsSurface::bilinear(near(-2.0, z), near(2.0, z), far(-2.0, z), far(2.0, z))?;
            crate::surface::whole(&Arc::new(surface), "end")
        };
        let block = crate::surface::knitted(
            &[
                creased(&|z| near(-2.0, z), &|z| near(2.0, z))?,
                creased(&|z| far(-2.0, z), &|z| far(2.0, z))?,
                creased(&|z| near(2.0, z), &|z| far(2.0, z))?,
                creased(&|z| near(-2.0, z), &|z| far(-2.0, z))?,
                flat(4.0)?,
                flat(-4.0)?,
            ],
            "block",
        )?;
        // Turned 60° about z, each circle about it meets the block in
        // one arc: what it passes through is the block and, over the
        // turn, its shadow on a half-plane through the axis, ρ from the
        // near side (at y = 0) out to the far corner at y = −2.
        let turn = Motion::turn(Point3::ZERO, Point3::Z, 0.0, 60f64.to_radians());
        let made = passed(&block, &turn, "turned")?;
        let out = (13.0 + 2.0 * tan) * (13.0 + 2.0 * tan) + 4.0;
        let inner = 2.0 * (libm::pow(10.14, 3.0) - 1000.0) / 0.105;
        let volume = 4.0 * (24.0 - 0.56) + std::f64::consts::PI / 6.0 * (8.0 * out - inner);
        let measured = measure(&made).volume;
        assert!(
            (measured / volume - 1.0).abs() < 1e-9,
            "{measured} against {volume}"
        );
        // What the contour sweeps by the crease meets the rest at an
        // angle: no sheet has knots crowded towards a corner.
        for face in &made.faces {
            let (u, v) = face.surface.knots();
            assert!(u.len() + v.len() < 32, "{} knots", u.len() + v.len());
        }
        Ok(())
    }
}
