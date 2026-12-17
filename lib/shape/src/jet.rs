//! How a surface goes on across a curve on it, measured: its jet at a
//! point, in a way along it. Blends and patches that are to join a face
//! tangent (G1), with its curvature (G2) or with the rate its curvature
//! changes too (G3) take these from the face itself, whatever surface
//! it is.
//!
//! The curve measured is the one the surface makes in the plane through
//! the point spanned by the way (`ahead`, in the surface's tangent
//! plane) and the surface's normal there: its normal section. Its
//! derivatives are by arc length: the first the unit way along it, the
//! second its curvature vector (the normal curvature of the surface
//! that way, along the normal), the third how that changes.

use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::NurbsSurface;

/// A point of a surface, the way out of it, and the derivatives of the
/// surface's normal section that way, by arc length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jet {
    /// The point.
    pub point: Point3,
    /// The first derivative: the unit way.
    pub d1: Point3,
    /// The second: the curvature vector.
    pub d2: Point3,
    /// The third.
    pub d3: Point3,
}

impl Jet {
    /// The jet of the straight line from `point` along `d1` (unit).
    pub fn straight(point: Point3, d1: Point3) -> Self {
        Self {
            point,
            d1,
            d2: Point3::ZERO,
            d3: Point3::ZERO,
        }
    }

    /// The same curve walked the other way from the same point: the odd
    /// derivatives turned around.
    pub fn turned(self) -> Self {
        Self {
            point: self.point,
            d1: -self.d1,
            d2: self.d2,
            d3: -self.d3,
        }
    }

    /// The point `s` along the curve, by its Taylor series.
    pub fn at(&self, s: f64) -> Point3 {
        self.point + self.d1 * s + self.d2 * (s * s / 2.0) + self.d3 * (s * s * s / 6.0)
    }
}

/// The unit normal of `surface` at `uv`, if it has one.
pub fn normal(surface: &NurbsSurface, uv: Point2) -> Option<Point3> {
    let (_, du, dv) = surface.derivatives_at(uv.x, uv.y);
    du.cross(dv).try_normalize()
}

/// The (u, v) of the point of `surface`'s normal section through `p` in
/// the plane with normal `across` (square to `ahead`), `sigma` along
/// `ahead` from `p`: looked for from `guess` by Newton's steps. `None`
/// where it leaves the surface's domain or is not found.
fn section_at(
    surface: &NurbsSurface,
    p: Point3,
    ahead: Point3,
    across: Point3,
    sigma: f64,
    guess: Point2,
) -> Option<Point2> {
    let ((u0, u1), (v0, v1)) = surface.domain();
    let span = (u1 - u0).abs().max(v1 - v0).max(1e-300);
    let mut uv = guess;
    for _ in 0..40 {
        let (x, du, dv) = surface.derivatives_at(uv.x, uv.y);
        let f = [(x - p).dot(across), (x - p).dot(ahead) - sigma];
        let j = [
            [du.dot(across), dv.dot(across)],
            [du.dot(ahead), dv.dot(ahead)],
        ];
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        if det.abs() < 1e-300 {
            return None;
        }
        let step = Point2::new(
            (f[0] * j[1][1] - f[1] * j[0][1]) / det,
            (j[0][0] * f[1] - j[1][0] * f[0]) / det,
        );
        uv -= step;
        // (A little past its edge is still the surface the edge is of.)
        let slack = span * 1e-9;
        if uv.x < u0 - slack || uv.x > u1 + slack || uv.y < v0 - slack || uv.y > v1 + slack {
            return None;
        }
        if step.length() <= span * 1e-14 {
            break;
        }
    }
    let x = surface.point_at(uv.x, uv.y);
    let off = (x - p).dot(across).abs() + ((x - p).dot(ahead) - sigma).abs();
    (off <= (sigma.abs() + 1.0) * 1e-9).then_some(uv)
}

/// The derivatives at 0 of what goes through `samples` (places and
/// points), by the polynomial through them: the first, second and
/// third.
fn derivatives(samples: &[(f64, Point3)]) -> [Point3; 3] {
    // Lagrange's polynomial, by its coefficients: solved from the
    // Vandermonde rows (few, and near 0).
    let n = samples.len();
    let mut rows: Vec<Vec<f64>> = samples
        .iter()
        .map(|(s, _)| (0..n).map(|k| s.powi(k as i32)).collect())
        .collect();
    let mut rhs: Vec<Point3> = samples.iter().map(|(_, x)| *x).collect();
    for c in 0..n {
        let pivot = (c..n)
            .max_by(|a, b| rows[*a][c].abs().total_cmp(&rows[*b][c].abs()))
            .unwrap_or(c);
        rows.swap(c, pivot);
        rhs.swap(c, pivot);
        let top = rows[c].clone();
        let lead = rhs[c];
        for r in 0..n {
            if r == c || top[c] == 0.0 {
                continue;
            }
            let m = rows[r][c] / top[c];
            for k in 0..n {
                rows[r][k] -= m * top[k];
            }
            rhs[r] -= lead * m;
        }
    }
    let coefficient = |k: usize| {
        if k < n && rows[k][k] != 0.0 {
            rhs[k] / rows[k][k]
        } else {
            Point3::ZERO
        }
    };
    [coefficient(1), coefficient(2) * 2.0, coefficient(3) * 6.0]
}

/// The jet of `surface` at `uv`, along `ahead` (in its tangent plane;
/// made square to the normal there): measured over its normal section
/// `step` either side where the surface goes on there, else on the one
/// side it does. `None` where too little of the section is found.
pub fn jet_at(surface: &NurbsSurface, uv: Point2, ahead: Point3, step: f64) -> Option<Jet> {
    let p = surface.point_at(uv.x, uv.y);
    let n = normal(surface, uv)?;
    let ahead = (ahead - n * ahead.dot(n)).try_normalize()?;
    let across = ahead.cross(n);
    // Out from the point each way, each found from the one before.
    let mut samples = vec![(0.0, p)];
    for way in [1.0, -1.0] {
        let mut guess = uv;
        for k in 1..=4 {
            let sigma = way * step * f64::from(k);
            match section_at(surface, p, ahead, across, sigma, guess) {
                Some(found) => {
                    guess = found;
                    samples.push((sigma, surface.point_at(found.x, found.y)));
                }
                None => break,
            }
        }
    }
    // Of those found, the five nearest the point.
    samples.sort_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
    samples.truncate(5);
    if samples.len() < 4 {
        return None;
    }
    // Scaled to the step, for the polynomial's sake.
    let scaled: Vec<(f64, Point3)> = samples.iter().map(|(s, x)| (s / step, *x)).collect();
    let [a, b, c] = derivatives(&scaled);
    let (a, b, c) = (a / step, b / (step * step), c / (step * step * step));
    Some(by_arc_length(p, a, b, c))
}

/// The jet of a curve through `p` with derivatives `a`, `b`, `c` by
/// some parameter: by its arc length instead.
pub fn by_arc_length(p: Point3, a: Point3, b: Point3, c: Point3) -> Jet {
    let v = a.length().max(f64::MIN_POSITIVE);
    let d1 = a / v;
    let dv = a.dot(b) / v;
    let ddv = (b.dot(b) + a.dot(c)) / v - a.dot(b) * a.dot(b) / (v * v * v);
    let d2 = (b - d1 * dv) / (v * v);
    let d3 = (c - d1 * ddv - d2 * (3.0 * v * dv)) / (v * v * v);
    Jet {
        point: p,
        d1,
        d2,
        d3,
    }
}

/// The way in `surface`'s tangent plane at `uv` that is square to
/// `along` (a way along a curve on it) and on the side `towards` points
/// to: across the curve, towards there.
pub fn across(
    surface: &NurbsSurface,
    uv: Point2,
    along: Point3,
    towards: Point3,
) -> Option<Point3> {
    let n = normal(surface, uv)?;
    let way = n.cross(along).try_normalize()?;
    Some(if way.dot(towards) < 0.0 { -way } else { way })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ball_is_measured_as_a_ball() {
        // A sphere of radius 2 (a rational surface of revolution): its
        // normal sections are great circles, of curvature 1/2.
        let solid = crate::blend::ball("b", Point3::ZERO, 2.0).unwrap();
        let ball = solid.faces[0].surface.clone();
        let ((u0, u1), (v0, v1)) = ball.domain();
        let uv = Point2::new((u0 + u1) * 0.37, (v0 + v1) * 0.55);
        let p = ball.point_at(uv.x, uv.y);
        let n = normal(&ball, uv).unwrap();
        let ahead = n.any_orthonormal_vector();
        let jet = jet_at(&ball, uv, ahead, 1e-2).unwrap();
        assert!((jet.d1.length() - 1.0).abs() < 1e-6);
        let towards_centre = -p.normalize();
        assert!(
            (jet.d2.dot(towards_centre) - 0.5).abs() < 1e-5,
            "{:?}",
            jet.d2
        );
        // A circle's curvature does not change: d3 = -κ²·d1.
        assert!((jet.d3 + jet.d1 * 0.25).length() < 1e-3, "{:?}", jet.d3);
    }
}
