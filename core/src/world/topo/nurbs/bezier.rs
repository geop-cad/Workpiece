//! Bézier pieces of B-splines, in homogeneous form: what cutting a
//! NURBS curve or surface into polynomial pieces needs, and so what
//! every search for where two of them meet starts from.
//!
//! Points are kept homogeneous, `(w·x, w·y, w·z, w)`, so rational
//! curves and surfaces go through the same arithmetic as polynomial
//! ones and nothing is divided before it has to be.

use crate::math::Point3;

/// A homogeneous point `(w·x, w·y, w·z, w)`.
pub type Homogeneous = [f64; 4];

/// The point of `h` in space.
pub fn point(h: &Homogeneous) -> Point3 {
    Point3::new(h[0], h[1], h[2]) / h[3]
}

/// The point a share `s` of the way from `a` to `b`.
pub fn lerp(a: &Homogeneous, b: &Homogeneous, s: f64) -> Homogeneous {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * s)
}

/// The Bézier points over `[lo, hi]` of the B-spline of `degree` on
/// `knots` whose control points around `span` are `points`: the blossom
/// at `lo` and `hi` in every mix.
pub fn extract(
    degree: usize,
    knots: &[f64],
    span: usize,
    points: &[Homogeneous],
    lo: f64,
    hi: f64,
) -> Vec<Homogeneous> {
    let mut out = Vec::with_capacity(degree + 1);
    // (Room to work in, held in place for the degrees there are in
    // practice: this is done for every span of every curve.)
    let mut held = [[0.0; 4]; 16];
    let mut more = Vec::new();
    let d: &mut [Homogeneous] = if degree < held.len() {
        &mut held[..=degree]
    } else {
        more.resize(degree + 1, [0.0; 4]);
        &mut more
    };
    for k in 0..=degree {
        d.copy_from_slice(points);
        for r in 1..=degree {
            // The blossom's arguments: `lo` first, then `hi` k times.
            let x = if r > degree - k { hi } else { lo };
            for j in (r..=degree).rev() {
                let i = span - degree + j;
                let a = (x - knots[i]) / (knots[i + degree - r + 1] - knots[i]);
                d[j] = lerp(&d[j - 1], &d[j], a);
            }
        }
        out.push(d[degree]);
    }
    out
}

/// The knot spans of a spline of `degree` with `count` control points
/// that reach into `[lo, hi]`: the span's index and the part of it in
/// the range.
pub fn spans(
    degree: usize,
    knots: &[f64],
    count: usize,
    lo: f64,
    hi: f64,
) -> Vec<(usize, f64, f64)> {
    let tiny = (hi - lo).abs() * 1e-12;
    (degree..count)
        .filter(|&i| knots[i + 1] > knots[i])
        .filter_map(|i| {
            let (a, b) = (knots[i].max(lo), knots[i + 1].min(hi));
            (b - a > tiny).then_some((i, a, b))
        })
        .collect()
}

/// The polynomial with Bernstein coefficients `c` at `t`.
pub fn bernstein(c: &[f64], t: f64) -> f64 {
    let mut c = c.to_vec();
    for r in 1..c.len() {
        for k in 0..c.len() - r {
            c[k] += (c[k + 1] - c[k]) * t;
        }
    }
    c[0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::topo::Curve3;

    #[test]
    fn the_pieces_of_a_spline_are_the_spline() -> anyhow::Result<()> {
        // A quadratic of two spans: its pieces meet where the spans do,
        // and each is the curve over its span.
        let knots = vec![0.0, 0.0, 0.0, 1.0, 2.0, 2.0, 2.0];
        let at = [[0.0, 0.0], [1.0, 2.0], [3.0, 2.0], [4.0, 0.0]];
        let space: Vec<Point3> = at.iter().map(|p| Point3::new(p[0], p[1], 0.0)).collect();
        let points: Vec<Homogeneous> = space.iter().map(|p| [p.x, p.y, p.z, 1.0]).collect();
        let curve = Curve3::new(2, knots.clone(), space, None)?;
        let found = spans(2, &knots, points.len(), 0.0, 2.0);
        assert_eq!(found.len(), 2);
        for &(i, a, b) in &found {
            let piece = extract(2, &knots, i, &points[i - 2..=i], a, b);
            for share in [0.0, 0.3, 0.5, 1.0] {
                // (By de Casteljau on the piece's own points.)
                let coordinate =
                    |k: usize| bernstein(&piece.iter().map(|h| h[k]).collect::<Vec<_>>(), share);
                let here = Point3::new(coordinate(0), coordinate(1), coordinate(2)) / coordinate(3);
                assert!(here.distance(curve.point_at(a + (b - a) * share)) < 1e-12);
            }
        }
        Ok(())
    }
}
