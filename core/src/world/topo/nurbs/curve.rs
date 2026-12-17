//! NURBS curves in model space (edge curves) and parameter space (pcurves).

use super::basis::{HELD, basis, basis_derivatives, basis_held, derivatives_held, find_span};
use super::error::NurbsError;
use super::point::ControlPoint;
use super::validate::{check_basis, check_weights};
use crate::math::{Point2, Point3};

/// A NURBS curve over control points `P`: [`Point3`] for model-space edge
/// curves, [`Point2`] for pcurves in a surface's (u, v) space.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct NurbsCurve<P> {
    degree: usize,
    knots: Vec<f64>,
    control_points: Vec<P>,
    weights: Vec<f64>,
}

/// A model-space NURBS curve (the geometry of an edge).
pub type Curve3 = NurbsCurve<Point3>;
/// A parameter-space NURBS curve (a coedge's pcurve on its face's surface).
pub type Curve2 = NurbsCurve<Point2>;

/// Steps per knot span of a sampled curve: enough for a quarter circle
/// to look round.
pub const SEGMENTS_PER_SPAN: usize = 12;

/// How many directions along a span tell how far it turns.
const TURN_SAMPLES: usize = 8;

impl<P: ControlPoint> NurbsCurve<P> {
    /// A curve from its full definition. `weights: None` means non-rational
    /// (all weights 1).
    pub fn new(
        degree: usize,
        knots: Vec<f64>,
        control_points: Vec<P>,
        weights: Option<Vec<f64>>,
    ) -> Result<Self, NurbsError> {
        let n = control_points.len();
        check_basis(degree, n, &knots)?;
        if control_points.iter().any(|c| !c.is_finite()) {
            return Err(NurbsError::NonFinitePoint);
        }
        let weights = weights.unwrap_or_else(|| vec![1.0; n]);
        check_weights(&weights, n)?;
        Ok(Self {
            degree,
            knots,
            control_points,
            weights,
        })
    }

    /// The degree-1 segment from `a` to `b` on `[0, 1]`.
    pub fn line(a: P, b: P) -> Result<Self, NurbsError> {
        Self::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![a, b], None)
    }

    /// The cubic through `nodes` — parameter, point and derivative of
    /// each, parameters rising — with the derivatives it is given:
    /// between two nodes a Hermite cubic, all of them one B-spline.
    /// `None` for fewer than two nodes.
    pub fn hermite(nodes: &[(f64, P, P)]) -> Option<Self> {
        let (first, last) = (nodes.first()?, nodes.last()?);
        if nodes.len() < 2 {
            return None;
        }
        let mut knots = vec![first.0; 4];
        let mut points = vec![first.1];
        for pair in nodes.windows(2) {
            let ((t0, p0, d0), (t1, p1, d1)) = (pair[0], pair[1]);
            let third = (t1 - t0) / 3.0;
            points.push(p0 + d0 * third);
            points.push(p1 + d1 * -third);
            knots.extend([t1, t1]);
        }
        points.push(last.1);
        knots.extend([last.0, last.0]);
        Self::new(3, knots, points, None).ok()
    }

    /// Polynomial degree.
    pub fn degree(&self) -> usize {
        self.degree
    }

    /// Knot vector.
    pub fn knots(&self) -> &[f64] {
        &self.knots
    }

    /// Control points.
    pub fn control_points(&self) -> &[P] {
        &self.control_points
    }

    /// Weights, one per control point.
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    /// `true` when any weight differs from the first one.
    pub fn is_rational(&self) -> bool {
        self.weights.iter().any(|w| *w != self.weights[0])
    }

    /// The parameter domain `[knots[p], knots[n]]`.
    pub fn domain(&self) -> (f64, f64) {
        (
            self.knots[self.degree],
            self.knots[self.control_points.len()],
        )
    }

    /// Points along the curve from `t0` to `t1`, close enough together
    /// to stand in for it when it is drawn, picked or laid out flat:
    /// every knot between the two, and between knots as many steps as
    /// the curve turns there — one where it runs straight, up to
    /// [`SEGMENTS_PER_SPAN`] (a quarter circle's worth) where it bends.
    pub fn polyline(&self, t0: f64, t1: f64) -> Vec<P> {
        // (Half as far apart as a surface's own steps, and never fewer
        // than a handful to a bent span: a curve drawn or pointed at
        // shows its corners sooner than a face does.)
        let finest = core::f64::consts::FRAC_PI_4 / SEGMENTS_PER_SPAN as f64;
        self.polyline_turning(t0, t1, finest)
    }

    /// [`polyline`](Self::polyline) as fine as a curve is drawn: pieces
    /// along which it turns no more than a degree (halved where it bends
    /// more), so a long gentle curve shows no corners however near it is
    /// seen.
    pub fn drawn(&self, t0: f64, t1: f64) -> Vec<P> {
        let (lo, hi) = (t0.min(t1), t0.max(t1));
        let straight = self.degree <= 1 && !self.is_rational();
        if straight {
            return self.polyline(t0, t1);
        }
        let limit = 1f64.to_radians();
        let turn = |a: P, b: P| {
            let (aa, bb, ab) = (a.dot(a), b.dot(b), a.dot(b));
            if aa <= 0.0 || bb <= 0.0 {
                0.0
            } else {
                libm::acos((ab / (aa * bb).sqrt()).clamp(-1.0, 1.0))
            }
        };
        // Each span halved while the curve turns more than the limit along
        // a piece (where it bends most, the finest).
        let mut params: Vec<f64> = vec![lo];
        let mut stops = vec![lo];
        for &k in &self.knots {
            if k > lo && k < hi && stops.last().is_none_or(|&l| k > l) {
                stops.push(k);
            }
        }
        stops.push(hi);
        for pair in stops.windows(2) {
            let mut todo = vec![(pair[0], pair[1], 0usize)];
            // Depth first, left before right: the parameters in order.
            while let Some((a, b, depth)) = todo.pop() {
                let (da, db) = (self.derivative_at(a).1, self.derivative_at(b).1);
                let dm = self.derivative_at((a + b) / 2.0).1;
                let bent = turn(da, dm) + turn(dm, db);
                if bent > limit && depth < 16 {
                    let m = (a + b) / 2.0;
                    todo.push((m, b, depth + 1));
                    todo.push((a, m, depth + 1));
                } else {
                    params.push(b);
                }
            }
        }
        let mut points: Vec<P> = params.into_iter().map(|t| self.point_at(t)).collect();
        if t0 > t1 {
            points.reverse();
        }
        points
    }

    /// Points from `t0` to `t1`: every knot between, and between knots a
    /// step for every `angle` the curve turns there (at least four, at
    /// most four times [`SEGMENTS_PER_SPAN`]).
    fn polyline_turning(&self, t0: f64, t1: f64, angle: f64) -> Vec<P> {
        let most = 4 * SEGMENTS_PER_SPAN;
        let (lo, hi) = (t0.min(t1), t0.max(t1));
        let mut stops = vec![lo];
        for &k in &self.knots {
            if k > lo && k < hi && stops.last().is_none_or(|&l| k > l) {
                stops.push(k);
            }
        }
        stops.push(hi);
        let straight = self.degree <= 1 && !self.is_rational();
        // The angle between two directions.
        let turn = |a: P, b: P| {
            let (aa, bb, ab) = (a.dot(a), b.dot(b), a.dot(b));
            if aa <= 0.0 || bb <= 0.0 {
                0.0
            } else {
                libm::acos((ab / (aa * bb).sqrt()).clamp(-1.0, 1.0))
            }
        };
        let mut points = vec![self.point_at(lo)];
        for pair in stops.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let steps = if straight {
                1
            } else {
                // Inside the span, where the directions are its own: how
                // far it turns, direction by direction along it.
                let at = |f: f64| self.derivative_at(a + (b - a) * f).1;
                let ways: Vec<P> = (0..=TURN_SAMPLES)
                    .map(|k| at((1e-3 + (1.0 - 2e-3) * k as f64 / TURN_SAMPLES as f64).min(1.0)))
                    .collect();
                let turned: f64 = ways.windows(2).map(|w| turn(w[0], w[1])).sum();
                ((turned / angle).ceil() as usize).clamp(4, most)
            };
            for k in 1..=steps {
                points.push(self.point_at(a + (b - a) * k as f64 / steps as f64));
            }
        }
        if t0 > t1 {
            points.reverse();
        }
        points
    }

    /// The point at parameter `t` (clamped to the domain).
    pub fn point_at(&self, t: f64) -> P {
        let n = self.control_points.len();
        let span = find_span(self.degree, &self.knots, n, t);
        let (lo, hi) = self.domain();
        let t = t.clamp(lo, hi);
        let mut held = [0.0; HELD];
        let row;
        let b: &[f64] = if self.degree < HELD {
            basis_held(self.degree, &self.knots, span, t, &mut held);
            &held[..=self.degree]
        } else {
            row = basis(self.degree, &self.knots, span, t);
            &row
        };
        let mut acc = P::ZERO;
        let mut w = 0.0;
        for (k, bk) in b.iter().enumerate() {
            let i = span - self.degree + k;
            let wi = bk * self.weights[i];
            acc = acc + self.control_points[i] * wi;
            w += wi;
        }
        acc / w
    }

    /// The point at parameter `t` (clamped to the domain) and the
    /// derivative there.
    pub fn derivative_at(&self, t: f64) -> (P, P) {
        let n = self.control_points.len();
        let span = find_span(self.degree, &self.knots, n, t);
        let (lo, hi) = self.domain();
        let t = t.clamp(lo, hi);
        let (mut hb, mut hd) = ([0.0; HELD], [0.0; HELD]);
        let rows;
        let (b, d): (&[f64], &[f64]) = if self.degree < HELD {
            derivatives_held(self.degree, &self.knots, span, t, &mut hb, &mut hd);
            (&hb, &hd)
        } else {
            rows = basis_derivatives(self.degree, &self.knots, span, t);
            (&rows.0, &rows.1)
        };
        let (mut a, mut da) = (P::ZERO, P::ZERO);
        let (mut w, mut dw) = (0.0, 0.0);
        for k in 0..=self.degree {
            let i = span - self.degree + k;
            let (wi, c) = (self.weights[i], self.control_points[i]);
            a = a + c * (b[k] * wi);
            da = da + c * (d[k] * wi);
            w += b[k] * wi;
            dw += d[k] * wi;
        }
        let point = a / w;
        (point, (da + point * -dw) / w)
    }

    /// How often `u` occurs in the knot vector.
    fn multiplicity(&self, u: f64) -> usize {
        self.knots.iter().filter(|&&k| k == u).count()
    }

    /// The same curve with the knot `u` (inside the domain) inserted once
    /// (Boehm's algorithm, in homogeneous coordinates).
    fn with_knot(&self, u: f64) -> Self {
        let (p, n) = (self.degree, self.control_points.len());
        let k = find_span(p, &self.knots, n, u);
        let at = |i: usize| (self.control_points[i] * self.weights[i], self.weights[i]);
        let mut points = Vec::with_capacity(n + 1);
        let mut weights = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let (q, w) = if i + p <= k {
                at(i)
            } else if i > k {
                at(i - 1)
            } else {
                let a = (u - self.knots[i]) / (self.knots[i + p] - self.knots[i]);
                let ((p1, w1), (p0, w0)) = (at(i), at(i - 1));
                (p1 * a + p0 * (1.0 - a), w1 * a + w0 * (1.0 - a))
            };
            points.push(q / w);
            weights.push(w);
        }
        let mut knots = self.knots.clone();
        knots.insert(k + 1, u);
        Self {
            degree: p,
            knots,
            control_points: points,
            weights,
        }
    }

    /// The piece of the curve over `[t0, t1]` (clamped to the domain), as
    /// a curve of its own on that range: the same points at the same
    /// parameters, with control points of the piece alone.
    pub fn trimmed(&self, t0: f64, t1: f64) -> Result<Self, NurbsError> {
        let (lo, hi) = self.domain();
        let (t0, t1) = (t0.clamp(lo, hi), t1.clamp(lo, hi));
        if t0 >= t1 {
            return Err(NurbsError::EmptyDomain);
        }
        let p = self.degree;
        let mut c = self.clone();
        for t in [t0, t1] {
            while c.multiplicity(t) < p {
                c = c.with_knot(t);
            }
        }
        // The last knot at t0 and the first at t1 bound the piece.
        let ks = c.knots.iter().rposition(|&k| k <= t0).unwrap_or(p).max(p);
        let n = c.control_points.len();
        let ke = c.knots.iter().position(|&k| k >= t1).unwrap_or(n).min(n);
        let mut knots = vec![t0; p + 1];
        knots.extend_from_slice(&c.knots[ks + 1..ke]);
        knots.extend(std::iter::repeat_n(t1, p + 1));
        Self::new(
            p,
            knots,
            c.control_points[ks - p..ke].to_vec(),
            Some(c.weights[ks - p..ke].to_vec()),
        )
    }

    /// `curves` made alike exactly, each the same curve as it was: all
    /// of one degree (the highest of them), on parameters from 0 to 1,
    /// and with one knot vector (every knot of each put into the others)
    /// — so their control points pair up, as a surface through them
    /// wants. Knots closer than a part in 1e12 are one.
    pub fn compatible(curves: &[Self]) -> Result<Vec<Self>, NurbsError> {
        let p = curves
            .iter()
            .map(|c| c.degree)
            .max()
            .ok_or(NurbsError::EmptyDomain)?;
        let mut out: Vec<Self> = Vec::with_capacity(curves.len());
        for curve in curves {
            let raised = curve.elevated(p)?;
            let (a, b) = raised.domain();
            if b <= a {
                return Err(NurbsError::EmptyDomain);
            }
            let knots = raised.knots.iter().map(|k| (k - a) / (b - a)).collect();
            out.push(Self::new(
                p,
                knots,
                raised.control_points.clone(),
                Some(raised.weights.clone()),
            )?);
        }
        // The knots inside, each with as many times as the curve that has
        // it most has it.
        const SAME: f64 = 1e-12;
        let mut wanted: Vec<(f64, usize)> = Vec::new();
        for curve in &out {
            let n = curve.control_points.len();
            for &k in &curve.knots[p + 1..n] {
                let times = curve
                    .knots
                    .iter()
                    .filter(|&&j| (j - k).abs() <= SAME)
                    .count();
                match wanted.iter_mut().find(|(u, _)| (u - k).abs() <= SAME) {
                    Some(w) => w.1 = w.1.max(times),
                    None => wanted.push((k, times)),
                }
            }
        }
        for curve in &mut out {
            // (The knots as one value where they are one.)
            for k in &mut curve.knots {
                if let Some((u, _)) = wanted.iter().find(|(u, _)| (*u - *k).abs() <= SAME) {
                    *k = *u;
                }
            }
            for &(u, times) in &wanted {
                while curve.multiplicity(u) < times.min(p) {
                    *curve = curve.with_knot(u);
                }
            }
        }
        Ok(out)
    }

    /// The same curve at the same parameters, of the higher degree
    /// `degree` (itself, if it is of that degree or a higher one).
    pub fn elevated(&self, degree: usize) -> Result<Self, NurbsError> {
        let p = self.degree;
        if degree <= p {
            return Ok(self.clone());
        }
        let (lo, hi) = self.domain();
        let mut breaks: Vec<f64> = self
            .knots
            .iter()
            .copied()
            .filter(|k| *k >= lo && *k <= hi)
            .collect();
        breaks.dedup();
        let mut whole: Option<Self> = None;
        for pair in breaks.windows(2) {
            // One span: a Bézier piece, in weighted coordinates.
            let piece = self.trimmed(pair[0], pair[1])?;
            let mut points: Vec<(P, f64)> = piece
                .control_points
                .iter()
                .zip(&piece.weights)
                .map(|(&point, &w)| (point * w, w))
                .collect();
            for q in p..degree {
                let n = (q + 1) as f64;
                let mut raised = vec![points[0]];
                for i in 1..=q {
                    let f = i as f64 / n;
                    let (a, b) = (points[i - 1], points[i]);
                    raised.push((a.0 * f + b.0 * (1.0 - f), a.1 * f + b.1 * (1.0 - f)));
                }
                raised.push(points[q]);
                points = raised;
            }
            let mut knots = vec![pair[0]; degree + 1];
            knots.extend(std::iter::repeat_n(pair[1], degree + 1));
            let raised = Self::new(
                degree,
                knots,
                points.iter().map(|(point, w)| *point / *w).collect(),
                Some(points.iter().map(|(_, w)| *w).collect()),
            )?;
            whole = Some(match whole {
                None => raised,
                Some(sofar) => sofar.joined(&raised, 1.0)?,
            });
        }
        whole.ok_or(NurbsError::EmptyDomain)
    }

    /// This curve and then `next`, which starts where this one ends, as
    /// one curve of their degree (they have the same): this one at its
    /// own parameters, and `next` after it, its parameters stretched
    /// `stretch` times.
    pub fn joined(&self, next: &Self, stretch: f64) -> Result<Self, NurbsError> {
        let p = self.degree;
        if next.degree != p || stretch <= 0.0 || !stretch.is_finite() {
            return Err(NurbsError::EmptyDomain);
        }
        // Both ending and starting in a control point of their own.
        let (a0, a1) = self.domain();
        let (b0, b1) = next.domain();
        let (a, b) = (self.trimmed(a0, a1)?, next.trimmed(b0, b1)?);
        let n = a.control_points.len();
        let mut knots = a.knots[..n + p].to_vec();
        knots.extend(b.knots[p + 1..].iter().map(|k| a1 + (k - b0) * stretch));
        let mut points = a.control_points.clone();
        points.extend_from_slice(&b.control_points[1..]);
        // (As heavy where they meet.)
        let scale = a.weights[n - 1] / b.weights[0];
        let mut weights = a.weights.clone();
        weights.extend(b.weights[1..].iter().map(|w| w * scale));
        Self::new(p, knots, points, Some(weights))
    }

    /// The same curve traversed the other way, on the mirrored domain.
    pub fn reversed(&self) -> Self {
        let (lo, hi) = (self.knots[0], self.knots[self.knots.len() - 1]);
        Self {
            degree: self.degree,
            knots: self.knots.iter().rev().map(|k| lo + hi - k).collect(),
            control_points: self.control_points.iter().rev().copied().collect(),
            weights: self.weights.iter().rev().copied().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_are_made_alike_without_changing() -> anyhow::Result<()> {
        use crate::math::Point3;
        // A line (degree one, on 0..5) and a cubic with knots of its own
        // (on 2..3): alike, they are as they were.
        let line = Curve3::line(Point3::ZERO, Point3::new(4.0, 0.0, 0.0))?;
        let line = Curve3::new(
            1,
            vec![0.0, 0.0, 5.0, 5.0],
            line.control_points().to_vec(),
            None,
        )?;
        let wavy = Curve3::new(
            3,
            vec![2.0, 2.0, 2.0, 2.0, 2.3, 2.7, 3.0, 3.0, 3.0, 3.0],
            (0..6)
                .map(|k| Point3::new(f64::from(k), f64::from(k % 2), 1.0))
                .collect(),
            None,
        )?;
        let alike = Curve3::compatible(&[line.clone(), wavy.clone()])?;
        assert_eq!(alike[0].knots(), alike[1].knots());
        assert_eq!(alike[0].degree(), 3);
        assert_eq!(
            alike[0].control_points().len(),
            alike[1].control_points().len()
        );
        for (was, now) in [line, wavy].iter().zip(&alike) {
            let (a, b) = was.domain();
            for i in 0..=20 {
                let f = f64::from(i) / 20.0;
                let d = was.point_at(a + (b - a) * f).distance(now.point_at(f));
                assert!(d < 1e-9, "{d}");
            }
        }
        Ok(())
    }

    #[test]
    fn a_long_gentle_curve_is_drawn_without_corners() {
        use crate::math::Point2;
        // One quadratic span, 40 long, turning about 25 degrees (the car
        // hood's long spline): drawn, no corner of more than a degree
        // and a half.
        let curve = Curve2::new(
            2,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![
                Point2::new(8.0, 39.8),
                Point2::new(12.7, 33.1),
                Point2::new(17.7, 0.0),
            ],
            None,
        )
        .expect("a curve");
        let points = curve.drawn(0.0, 1.0);
        let corner = points
            .windows(3)
            .map(|w| {
                let (a, b) = (w[1] - w[0], w[2] - w[1]);
                libm::atan2(a.perp_dot(b), a.dot(b)).abs().to_degrees()
            })
            .fold(0.0_f64, f64::max);
        assert!(corner < 1.5, "{corner} degrees in {} points", points.len());
        assert!(points.len() < 60, "{}", points.len());
    }

    #[test]
    fn curves_end_to_end_are_joined_into_one() -> anyhow::Result<()> {
        let h = core::f64::consts::FRAC_1_SQRT_2;
        let quarter = |from: Point3, corner: Point3, to: Point3| {
            Curve3::new(
                2,
                vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                vec![from, corner, to],
                Some(vec![1.0, h, 1.0]),
            )
        };
        let a = quarter(Point3::X, Point3::new(1.0, 1.0, 0.0), Point3::Y)?;
        let b = quarter(Point3::Y, Point3::new(-1.0, 1.0, 0.0), -Point3::X)?;
        let both = a.joined(&b, 2.0)?;
        assert_eq!(both.domain(), (0.0, 3.0));
        for i in 0..=10 {
            let t = f64::from(i) / 10.0;
            assert!(both.point_at(t).distance(a.point_at(t)) < 1e-12);
            assert!(both.point_at(1.0 + 2.0 * t).distance(b.point_at(t)) < 1e-12);
        }
        assert!(a.joined(&Curve3::line(Point3::Y, Point3::Z)?, 1.0).is_err());
        // A curve of a higher degree is the same curve.
        let higher = both.elevated(4)?;
        assert_eq!((higher.degree(), higher.domain()), (4, (0.0, 3.0)));
        for i in 0..=30 {
            let t = f64::from(i) / 10.0;
            assert!(higher.point_at(t).distance(both.point_at(t)) < 1e-12);
        }
        Ok(())
    }

    #[test]
    fn rational_quarter_circle_is_on_the_circle() -> anyhow::Result<()> {
        let h = core::f64::consts::FRAC_1_SQRT_2;
        let c = Curve3::new(
            2,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![Point3::X, Point3::new(1.0, 1.0, 0.0), Point3::Y],
            Some(vec![1.0, h, 1.0]),
        )?;
        assert!(c.is_rational());
        for i in 0..=10 {
            let p = c.point_at(i as f64 / 10.0);
            assert!((p.length() - 1.0).abs() < 1e-12);
        }
        assert!(c.point_at(1.0).abs_diff_eq(Point3::Y, 1e-12));
        Ok(())
    }

    #[test]
    fn reversed_runs_backwards() -> anyhow::Result<()> {
        let c = Curve2::new(
            2,
            vec![0.0, 0.0, 0.0, 2.0, 2.0, 2.0],
            vec![Point2::ZERO, Point2::new(1.0, 2.0), Point2::new(3.0, 0.0)],
            None,
        )?;
        let r = c.reversed();
        for i in 0..=8 {
            let t = i as f64 / 4.0;
            assert!(c.point_at(t).abs_diff_eq(r.point_at(2.0 - t), 1e-12));
        }
        Ok(())
    }

    #[test]
    fn trimmed_pieces_keep_the_curve() -> anyhow::Result<()> {
        let h = core::f64::consts::FRAC_1_SQRT_2;
        // A half circle of two rational quadratic spans.
        let c = Curve2::new(
            2,
            vec![0.0, 0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.0],
            vec![
                Point2::new(1.0, 0.0),
                Point2::new(1.0, 1.0),
                Point2::new(0.0, 1.0),
                Point2::new(-1.0, 1.0),
                Point2::new(-1.0, 0.0),
            ],
            Some(vec![1.0, h, 1.0, h, 1.0]),
        )?;
        for (a, b) in [(0.2, 0.9), (0.0, 0.5), (0.5, 0.7), (0.0, 1.0)] {
            let piece = c.trimmed(a, b)?;
            assert_eq!(piece.domain(), (a, b));
            for i in 0..=10 {
                let t = a + (b - a) * f64::from(i) / 10.0;
                assert!(
                    piece.point_at(t).abs_diff_eq(c.point_at(t), 1e-12),
                    "{a} {b} {t}"
                );
            }
            // The piece's control points end on the curve.
            assert!(piece.control_points()[0].abs_diff_eq(c.point_at(a), 1e-12));
        }
        assert!(c.trimmed(0.5, 0.5).is_err());
        Ok(())
    }

    #[test]
    fn rejects_bad_input() {
        let (a, b) = (Point3::ZERO, Point3::ONE);
        assert_eq!(
            Curve3::new(0, vec![0.0, 1.0], vec![a], None),
            Err(NurbsError::ZeroDegree)
        );
        assert_eq!(
            Curve3::new(1, vec![0.0, 0.0, 1.0], vec![a, b], None),
            Err(NurbsError::KnotCountMismatch)
        );
        assert_eq!(
            Curve3::new(
                1,
                vec![0.0, 0.0, 1.0, 1.0],
                vec![a, b],
                Some(vec![1.0, 0.0])
            ),
            Err(NurbsError::BadWeight)
        );
        assert_eq!(
            Curve3::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![a, Point3::NAN], None),
            Err(NurbsError::NonFinitePoint)
        );
    }
}
