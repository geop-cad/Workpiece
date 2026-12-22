//! A patch over a hole of any number of sides that runs through the
//! sides and leaves each as the face beside it does: free (G0), tangent
//! (G1), with its curvature (G2) or with the rate its curvature changes
//! too (G3) — as one plain NURBS surface (trimmed, but for four sides).
//!
//! The method: a variational fill. The hole is laid over a domain
//! polygon shaped like it (its sides as long, its corners as wide, closed
//! up as little apart from those as it can be), in a square stretched so
//! that a unit of either parameter is as long as the hole makes it: the
//! domain is near an unrolled copy of the patch. The surface over the
//! square is the one, of its knots, that bends least: that is smallest
//! in an energy over the polygon — a membrane's (its area, near enough:
//! a soap film's) where every side is free, a thin plate's (its bending)
//! where some side is held to a face — while it runs through the sides
//! and leaves each as asked:
//!
//! - G1: its way across the side lies in the face's tangent plane, the
//!   face's way into the hole, at a pace one unit of the domain each
//!   unit (times the side's strength);
//! - G2: its curvature across the side the face's normal curvature that
//!   way;
//! - G3: the rate that curvature changes too.
//!
//! Each is a linear condition on the surface's control points once its
//! pace is known, so the whole is one least-squares problem; the parts of
//! the second and third derivatives a reparametrization changes are taken
//! from the surface found, a few times over. With more knots while the
//! sides are not run through closely enough.

use std::sync::Arc;

use anyhow::{Context, ensure};
use workpiece_boolean::Solid;
use workpiece_boolean::model::{Edge, Face, Use, Vertex, Walk};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface};

use crate::jet::Jet;

/// A side of the hole: a curve, the part of it that counts, and how the
/// patch leaves it.
pub struct Ribbon<'a> {
    /// The curve.
    pub curve: Arc<Curve3>,
    /// The part of it.
    pub range: (f64, f64),
    /// How the patch leaves the side, if not freely: at a parameter of
    /// the curve, the jet of what it goes on from, its first derivative
    /// pointing into the hole; and to what order it follows it (1:
    /// tangent, 2: curvature, 3: the rate of curvature too).
    pub across: Option<(&'a dyn Fn(f64) -> Jet, usize)>,
    /// How fast the patch leaves the side, as a share of its natural
    /// pace (1: as far across as along the hole's own size): less, it
    /// turns sooner; more, it keeps to the face's way longer.
    pub strength: f64,
    /// Its name, for its edge.
    pub name: Option<String>,
}

impl<'a> Ribbon<'a> {
    /// A side along `curve` over `range`, free.
    pub fn free(curve: Arc<Curve3>, range: (f64, f64), name: Option<String>) -> Self {
        Self {
            curve,
            range,
            across: None,
            strength: 1.0,
            name,
        }
    }
}

/// The sides in the order they are walked around the hole, each turned
/// or not, from the first; and how large the hole is.
fn around(sides: &[Ribbon<'_>]) -> anyhow::Result<(Vec<(usize, bool)>, f64)> {
    let end = |k: usize, last: bool| {
        let (a, b) = sides[k].range;
        sides[k].curve.point_at(if last { b } else { a })
    };
    let size = (0..sides.len())
        .flat_map(|k| [end(k, false), end(k, true)])
        .flat_map(|p| (0..sides.len()).map(move |k| (p, k)))
        .map(|(p, k)| p.distance(end(k, false)))
        .fold(0.0, f64::max);
    ensure!(size > 0.0, "the sides have some length");
    let near = size * 1e-5;
    let mut order = vec![(0, false)];
    let mut at = end(0, true);
    let mut left: Vec<usize> = (1..sides.len()).collect();
    while !left.is_empty() {
        let next = left
            .iter()
            .position(|&k| end(k, false).distance(at) <= near || end(k, true).distance(at) <= near)
            .context("the sides do not meet end to end around one hole")?;
        let k = left.remove(next);
        let flipped = end(k, false).distance(at) > near;
        at = end(k, !flipped);
        order.push((k, flipped));
    }
    ensure!(
        at.distance(end(0, false)) <= near,
        "the sides do not close around one hole"
    );
    Ok((order, size))
}

/// A piece of a side of the polygon: a side of the hole (which, walked
/// against its curve or not) and the share of the polygon's side it
/// takes (from, to).
#[derive(Clone, Copy)]
struct Piece {
    k: usize,
    flipped: bool,
    from: f64,
    to: f64,
}

/// The hole laid over its domain polygon.
struct Patch<'a, 'b> {
    sides: &'b [Ribbon<'a>],
    /// Each side of the polygon: the sides of the hole that run on into
    /// each other smoothly along it, one after the other.
    chains: Vec<Vec<Piece>>,
    /// The polygon's corners, in the surface's parameters: side i runs
    /// from corner i to i + 1.
    corners: Vec<Point2>,
    /// How long a unit of u, and of v, is.
    scale: Point2,
}

impl Patch<'_, '_> {
    fn n(&self) -> usize {
        self.chains.len()
    }

    /// Which side of the hole polygon side i is at `s` (0 to 1 as it is
    /// walked), and that side's curve's parameter there.
    fn t(&self, i: usize, s: f64) -> (Piece, f64) {
        let chain = &self.chains[i];
        let piece = *chain
            .iter()
            .find(|p| s <= p.to)
            .unwrap_or(&chain[chain.len() - 1]);
        let local = ((s - piece.from) / (piece.to - piece.from)).clamp(0.0, 1.0);
        let (a, b) = self.sides[piece.k].range;
        let t = if piece.flipped {
            b - (b - a) * local
        } else {
            a + (b - a) * local
        };
        (piece, t)
    }

    /// Side i's point at `s`, and its way along as walked (per unit of
    /// `s`).
    fn side(&self, i: usize, s: f64) -> (Point3, Point3) {
        let (piece, t) = self.t(i, s);
        let (a, b) = self.sides[piece.k].range;
        let (p, d) = self.sides[piece.k].curve.derivative_at(t);
        let per = if piece.flipped { a - b } else { b - a } / (piece.to - piece.from);
        (p, d * per)
    }
}

/// The patch over the hole `sides` go around (see the module): a sheet
/// of one face, `{id}/face`, each side an edge of it. For four sides the
/// face is a whole surface over the square; for others, a surface over
/// the square trimmed by the polygon.
pub fn patched(sides: &[Ribbon<'_>], id: &str) -> anyhow::Result<Solid> {
    ensure!(sides.len() >= 2, "a patch has two sides or more");
    let (order, size) = around(sides)?;
    let chains = chained(sides, &order);
    let n = chains.len();
    ensure!(n >= 3, "a patch has three corners at least");
    let mut patch = Patch {
        sides,
        chains,
        corners: Vec::new(),
        scale: Point2::ONE,
    };
    if n == 4 {
        // The square itself, each way as long as its two sides that way.
        let long = |i: usize| -> f64 {
            (0..=32)
                .map(|k| patch.side(i, f64::from(k) / 32.0).0)
                .collect::<Vec<_>>()
                .windows(2)
                .map(|w| w[0].distance(w[1]))
                .sum()
        };
        let scale = Point2::new((long(0) + long(2)) / 2.0, (long(1) + long(3)) / 2.0);
        patch.corners = vec![
            Point2::new(0.0, 0.0),
            Point2::new(1.0, 0.0),
            Point2::new(1.0, 1.0),
            Point2::new(0.0, 1.0),
        ];
        patch.scale = scale;
    } else {
        let (corners, scale) = shaped(&patch);
        patch.corners = corners;
        patch.scale = scale;
    }
    let surface = Arc::new(filled(&patch, size)?);
    face_over(&patch, surface, id, size)
}

/// The sides of the hole, walked in `order`, as the polygon's sides:
/// those that run on into each other smoothly (turning by less than 20°
/// where they meet) one side of it, so the polygon has corners only
/// where the hole does — three at least, the sharpest. Each piece takes
/// as much of its polygon side as it is long.
fn chained(sides: &[Ribbon<'_>], order: &[(usize, bool)]) -> Vec<Vec<Piece>> {
    let m = order.len();
    let way = |j: usize, last: bool| {
        let (k, flipped) = order[j];
        let (a, b) = sides[k].range;
        let at_end = last != flipped;
        let (_, d) = sides[k].curve.derivative_at(if at_end { b } else { a });
        (if flipped { -d } else { d }).normalize_or_zero()
    };
    let length = |j: usize| -> f64 {
        let (k, _) = order[j];
        let (a, b) = sides[k].range;
        sides[k]
            .curve
            .polyline(a.min(b), a.max(b))
            .windows(2)
            .map(|w| w[0].distance(w[1]))
            .sum::<f64>()
            .max(1e-12)
    };
    // How much the way turns where side j − 1 meets side j.
    let turn: Vec<f64> = (0..m)
        .map(|j| {
            libm::acos(
                way((j + m - 1) % m, true)
                    .dot(way(j, false))
                    .clamp(-1.0, 1.0),
            )
        })
        .collect();
    let mut corner: Vec<bool> = turn.iter().map(|t| *t >= 20f64.to_radians()).collect();
    if m >= 3 {
        let mut by: Vec<usize> = (0..m).collect();
        by.sort_by(|a, b| turn[*b].total_cmp(&turn[*a]));
        for &j in by.iter().take(3) {
            corner[j] = true;
        }
    } else {
        corner = vec![true; m];
    }
    let first = (0..m).find(|j| corner[*j]).unwrap_or(0);
    let mut chains: Vec<Vec<(usize, bool, f64)>> = Vec::new();
    for step in 0..m {
        let j = (first + step) % m;
        if corner[j] {
            chains.push(Vec::new());
        }
        if let Some(chain) = chains.last_mut() {
            chain.push((order[j].0, order[j].1, length(j)));
        }
    }
    chains
        .into_iter()
        .map(|chain| {
            let total: f64 = chain.iter().map(|p| p.2).sum();
            let mut at = 0.0;
            chain
                .into_iter()
                .map(|(k, flipped, l)| {
                    let from = at / total;
                    at += l;
                    Piece {
                        k,
                        flipped,
                        from,
                        to: at / total,
                    }
                })
                .collect()
        })
        .collect()
}

/// The domain polygon of a hole of other than four sides, and how long a
/// unit of u and of v is in it: its sides as
/// long as the hole's, its corners as wide as the hole's, the two made
/// to close it as little apart as they can be; laid in the square with
/// room around it (the surface goes on a little past each side, as a
/// blend beside it needs), stretched to fill it each way (which moves
/// no point's Wachspress coordinates). A regular polygon where the hole
/// gives no fit one.
fn shaped(patch: &Patch<'_, '_>) -> (Vec<Point2>, Point2) {
    let n = patch.n();
    let perimeter: f64 = (0..n)
        .map(|i| {
            patch.chains[i]
                .iter()
                .map(|p| {
                    let (a, b) = patch.sides[p.k].range;
                    patch.sides[p.k]
                        .curve
                        .polyline(a.min(b), a.max(b))
                        .windows(2)
                        .map(|w| w[0].distance(w[1]))
                        .sum::<f64>()
                })
                .sum::<f64>()
        })
        .sum();
    let regular = || -> (Vec<Point2>, Point2) {
        let corners: Vec<Point2> = (0..n)
            .map(|i| {
                let a = -std::f64::consts::FRAC_PI_2 - std::f64::consts::PI / n as f64
                    + std::f64::consts::TAU * i as f64 / n as f64;
                Point2::new(0.5 + 0.4 * libm::cos(a), 0.5 + 0.4 * libm::sin(a))
            })
            .collect();
        // (A unit of the square as long as the hole's sides make it.)
        let around: f64 = (0..n)
            .map(|k| corners[k].distance(corners[(k + 1) % n]))
            .sum();
        let unit = perimeter / around.max(1e-12);
        (corners, Point2::splat(unit))
    };
    let way = |i: usize, s: f64| patch.side(i, s).1;
    let lengths: Vec<f64> = patch
        .chains
        .iter()
        .map(|chain| {
            chain
                .iter()
                .map(|p| {
                    let (a, b) = patch.sides[p.k].range;
                    patch.sides[p.k]
                        .curve
                        .polyline(a.min(b), a.max(b))
                        .windows(2)
                        .map(|w| w[0].distance(w[1]))
                        .sum::<f64>()
                })
                .sum()
        })
        .collect();
    // The hole's corners' angles, made to add up as a polygon's do, none
    // too sharp or too flat.
    let mut angles: Vec<f64> = (0..n)
        .map(|k| {
            let (a, b) = (-way((k + n - 1) % n, 1.0), way(k, 0.0));
            let c = a
                .normalize_or_zero()
                .dot(b.normalize_or_zero())
                .clamp(-1.0, 1.0);
            libm::acos(c)
        })
        .collect();
    let total = std::f64::consts::PI * (n as f64 - 2.0);
    for _ in 0..20 {
        let sum: f64 = angles.iter().sum();
        if sum <= 0.0 {
            return regular();
        }
        for a in &mut angles {
            *a = (*a * total / sum).clamp(0.06 * std::f64::consts::PI, 0.94 * std::f64::consts::PI);
        }
    }
    // Each side's way: turned at each corner by what the corner leaves
    // of a half turn.
    let mut heading = 0.0;
    let ways: Vec<Point2> = (0..n)
        .map(|k| {
            if k > 0 {
                heading += std::f64::consts::PI - angles[k];
            }
            Point2::new(libm::cos(heading), libm::sin(heading))
        })
        .collect();
    // The lengths, changed as little as closes the polygon: L − Aᵀ(AAᵀ)⁻¹AL.
    let gap: Point2 = (0..n).map(|k| ways[k] * lengths[k]).sum();
    let (mut a11, mut a12, mut a22) = (0.0, 0.0, 0.0);
    for w in &ways {
        a11 += w.x * w.x;
        a12 += w.x * w.y;
        a22 += w.y * w.y;
    }
    let det = a11 * a22 - a12 * a12;
    if det.abs() < 1e-12 {
        return regular();
    }
    let y = Point2::new(
        (a22 * gap.x - a12 * gap.y) / det,
        (a11 * gap.y - a12 * gap.x) / det,
    );
    let closed: Vec<f64> = (0..n).map(|k| lengths[k] - ways[k].dot(y)).collect();
    if (0..n).any(|k| closed[k].is_nan() || closed[k] <= 0.2 * lengths[k]) {
        return regular();
    }
    let mut corners = vec![Point2::ZERO];
    for k in 0..n - 1 {
        let last = corners[k];
        corners.push(last + ways[k] * closed[k]);
    }
    // Into the square with room around it, each way.
    let (mut lo, mut hi) = (corners[0], corners[0]);
    for c in &corners {
        lo = lo.min(*c);
        hi = hi.max(*c);
    }
    let span = hi - lo;
    if span.x <= 0.0 || span.y <= 0.0 {
        return regular();
    }
    let placed: Vec<Point2> = corners
        .iter()
        .map(|c| {
            Point2::new(
                0.1 + 0.8 * (c.x - lo.x) / span.x,
                0.1 + 0.8 * (c.y - lo.y) / span.y,
            )
        })
        .collect();
    // (Counter-clockwise, as the sides are walked.)
    let area: f64 = (0..n)
        .map(|k| placed[k].perp_dot(placed[(k + 1) % n]))
        .sum();
    if area <= 0.0 {
        return regular();
    }
    (placed, span / 0.8)
}

/// The span of `knots` (degree `degree`) that `t` is in: the index of
/// its first basis function not zero there.
fn span_of(degree: usize, knots: &[f64], t: f64) -> usize {
    let last = knots.len() - degree - 2;
    if t >= knots[last + 1] {
        return last;
    }
    let mut k = degree;
    while k < last && t >= knots[k + 1] {
        k += 1;
    }
    k
}

/// The B-spline basis functions not zero at `t` and their derivatives up
/// to the `most`th (The NURBS Book, A2.3): the first one's index, and
/// `[d][j]` the `d`th derivative of the `j`th.
fn ders(degree: usize, knots: &[f64], t: f64, most: usize) -> (usize, Vec<Vec<f64>>) {
    let p = degree;
    let span = span_of(p, knots, t);
    let mut ndu = vec![vec![0.0; p + 1]; p + 1];
    let mut left = vec![0.0; p + 1];
    let mut right = vec![0.0; p + 1];
    ndu[0][0] = 1.0;
    for j in 1..=p {
        left[j] = t - knots[span + 1 - j];
        right[j] = knots[span + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            ndu[j][r] = right[r + 1] + left[j - r];
            let temp = ndu[r][j - 1] / ndu[j][r];
            ndu[r][j] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        ndu[j][j] = saved;
    }
    let n = most.min(p);
    let mut out = vec![vec![0.0; p + 1]; most + 1];
    for j in 0..=p {
        out[0][j] = ndu[j][p];
    }
    let mut a = vec![vec![0.0; p + 1]; 2];
    for r in 0..=p {
        let (mut s1, mut s2) = (0usize, 1usize);
        a[0][0] = 1.0;
        for k in 1..=n {
            let mut d = 0.0;
            let rk = r as isize - k as isize;
            let pk = p - k;
            if r >= k {
                let rk = rk as usize;
                a[s2][0] = a[s1][0] / ndu[pk + 1][rk];
                d = a[s2][0] * ndu[rk][pk];
            }
            let j1 = if rk >= -1 { 1 } else { (-rk) as usize };
            let j2 = if (r as isize) - 1 <= pk as isize {
                k - 1
            } else {
                p - r
            };
            for j in j1..=j2 {
                let idx = (rk + j as isize) as usize;
                a[s2][j] = (a[s1][j] - a[s1][j - 1]) / ndu[pk + 1][idx];
                d += a[s2][j] * ndu[idx][pk];
            }
            if r as isize <= pk as isize {
                a[s2][k] = -a[s1][k - 1] / ndu[pk + 1][r];
                d += a[s2][k] * ndu[r][pk];
            }
            out[k][r] = d;
            std::mem::swap(&mut s1, &mut s2);
        }
    }
    let mut factor = p as f64;
    for (k, row) in out.iter_mut().enumerate().take(n + 1).skip(1) {
        for value in row.iter_mut() {
            *value *= factor;
        }
        factor *= (p - k) as f64;
    }
    (span - p, out)
}

/// Cholesky's factor of `m` (symmetric, positive definite, `n` by `n`),
/// in place: its lower triangle.
fn factored(mut m: Vec<f64>, n: usize) -> anyhow::Result<Vec<f64>> {
    for j in 0..n {
        let mut d = m[j * n + j];
        for k in 0..j {
            d -= m[j * n + k] * m[j * n + k];
        }
        ensure!(d > 0.0, "the patch could not be solved for");
        let d = d.sqrt();
        m[j * n + j] = d;
        for i in j + 1..n {
            let mut x = m[i * n + j];
            for k in 0..j {
                x -= m[i * n + k] * m[j * n + k];
            }
            m[i * n + j] = x / d;
        }
    }
    Ok(m)
}

/// Solves `m x = r` by `m`'s Cholesky factor `l` (see [`factored`]), for
/// three right-hand sides at once.
fn solved(l: &[f64], mut r: Vec<[f64; 3]>, n: usize) -> Vec<[f64; 3]> {
    for i in 0..n {
        let mut x = r[i];
        for k in 0..i {
            for (x, y) in x.iter_mut().zip(r[k]) {
                *x -= l[i * n + k] * y;
            }
        }
        r[i] = x.map(|x| x / l[i * n + i]);
    }
    for i in (0..n).rev() {
        let mut x = r[i];
        for k in i + 1..n {
            for (x, y) in x.iter_mut().zip(r[k]) {
                *x -= l[k * n + i] * y;
            }
        }
        r[i] = x.map(|x| x / l[i * n + i]);
    }
    r
}

/// A place along a side where the surface is held as the face beside it
/// goes on: where in the square, the way into the polygon there (per
/// unit of length: `(a, b)` such that the derivative that way is
/// `a ∂u + b ∂v`), the side's way along, the face's jet, to what order,
/// and the side's strength.
struct Held {
    at: Point2,
    way: (f64, f64),
    along: Point3,
    jet: Jet,
    order: usize,
    strength: f64,
    /// Which side of the hole it is on, and where.
    side: usize,
    point: Point3,
    /// The face's normal there.
    normal: Point3,
    /// The face's second fundamental form across and along the side:
    /// II(across, along) and II(along, along) (from how its normal turns
    /// along the side).
    twist: f64,
    lengthwise: f64,
    /// The face's normal curvature across the side there, and its rate
    /// (smoothed along the side: measured place by place, they are not
    /// as smooth as the face).
    bend: f64,
    rate: f64,
}

/// The surface over the square that bends least while it runs through
/// the sides of `patch` and leaves them as asked (see the module).
fn filled(patch: &Patch<'_, '_>, size: f64) -> anyhow::Result<NurbsSurface> {
    let n = patch.n();
    let most = patch
        .sides
        .iter()
        .filter_map(|s| s.across.as_ref().map(|(_, o)| *o))
        .max()
        .unwrap_or(0);
    // (A quintic where curvature is held: a cubic's curvature runs
    // straight from knot to knot, and held all along a side it rings;
    // its third derivative is not smooth at all.)
    let degree = if most >= 2 { 5 } else { 3 };
    let inside = |x: Point2| {
        (0..n).all(|j| {
            let (a, b) = (patch.corners[j], patch.corners[(j + 1) % n]);
            (x - a).perp_dot(b - a) <= 1e-12
        })
    };
    // Worked in a copy of the hole moved to the origin and made about one
    // across: every weight below is for that size.
    let centre: Point3 = (0..n).map(|i| patch.side(i, 0.0).0).sum::<Point3>() / n as f64;
    let unit = size.max(1e-12);
    let into = |p: Point3| (p - centre) / unit;
    let scale = patch.scale / unit;
    // The places the surface runs through, along each side.
    let mut through: Vec<(Point2, Point3)> = Vec::new();
    let mut held: Vec<Held> = Vec::new();
    for i in 0..n {
        let (a, b) = (patch.corners[i], patch.corners[(i + 1) % n]);
        let along = b - a;
        // The way in, per unit of length: at right angles to the side in
        // the hole's own lengths.
        let side = Point2::new(along.x * scale.x, along.y * scale.y);
        let inward = Point2::new(-side.y, side.x).normalize_or_zero();
        let way = (inward.x / scale.x, inward.y / scale.y);
        let count = 160;
        for k in 0..=count {
            let s = f64::from(k) / f64::from(count);
            let x = a + along * s;
            let (p, d) = patch.side(i, s);
            through.push((x, into(p)));
            if k % 2 == 1 && (0.02..=0.98).contains(&s) {
                let (piece, t) = patch.t(i, s);
                if let Some((jet, order)) = &patch.sides[piece.k].across {
                    let jet = jet(t);
                    let along = d.normalize_or_zero();
                    let normal = along.cross(jet.d1).normalize_or_zero();
                    held.push(Held {
                        at: x,
                        way,
                        along,
                        point: p,
                        normal,
                        twist: 0.0,
                        lengthwise: 0.0,
                        bend: jet.d2.dot(normal),
                        rate: jet.d3.dot(normal),
                        jet,
                        order: *order,
                        strength: patch.sides[piece.k].strength.max(1e-3),
                        side: piece.k,
                    });
                }
            }
        }
    }
    // The curvatures held, smoothed along each side of the hole: each
    // the mean of those near it, more of the nearer (a Gaussian over a
    // few places either way).
    let smooth = |values: Vec<f64>, sides: &[usize]| -> Vec<f64> {
        (0..values.len())
            .map(|k| {
                let (mut sum, mut total) = (0.0, 0.0);
                for j in k.saturating_sub(8)..(k + 9).min(values.len()) {
                    if sides[j] != sides[k] {
                        continue;
                    }
                    let d = (j as f64 - k as f64) / 4.0;
                    let w = libm::exp(-d * d / 2.0);
                    sum += values[j] * w;
                    total += w;
                }
                sum / total
            })
            .collect()
    };
    let sides_of: Vec<usize> = held.iter().map(|h| h.side).collect();
    // How the face's normal turns along the side: −dN/ds is the shape
    // operator along it, whose parts across and along are II(across,
    // along) and II(along, along).
    let turned: Vec<(f64, f64)> = (0..held.len())
        .map(|k| {
            let before = (k > 0 && sides_of[k - 1] == sides_of[k]).then(|| k - 1);
            let after = (k + 1 < held.len() && sides_of[k + 1] == sides_of[k]).then_some(k + 1);
            let (a, b) = match (before, after) {
                (Some(a), Some(b)) => (a, b),
                (None, Some(b)) => (k, b),
                (Some(a), None) => (a, k),
                (None, None) => return (0.0, 0.0),
            };
            let ds = held[a].point.distance(held[b].point);
            if ds <= 0.0 {
                return (0.0, 0.0);
            }
            // (The normals on one side: a face's normal does not flip.)
            let nb = if held[b].normal.dot(held[a].normal) < 0.0 {
                -held[b].normal
            } else {
                held[b].normal
            };
            let turn = (nb - held[a].normal) / ds;
            let h = &held[k];
            (-turn.dot(h.jet.d1), -turn.dot(h.along))
        })
        .collect();
    let twists = smooth(turned.iter().map(|t| t.0).collect(), &sides_of);
    let lengthwise = smooth(turned.iter().map(|t| t.1).collect(), &sides_of);
    for (h, (t, l)) in held.iter_mut().zip(twists.into_iter().zip(lengthwise)) {
        h.twist = t;
        h.lengthwise = l;
    }
    // Into the copy's lengths: a curvature there is `unit` times the
    // hole's, its rate `unit²` times.
    for h in &mut held {
        h.bend *= unit;
        h.twist *= unit;
        h.lengthwise *= unit;
        h.rate *= unit * unit;
    }
    let bends = smooth(held.iter().map(|h| h.bend).collect(), &sides_of);
    let rates = smooth(held.iter().map(|h| h.rate).collect(), &sides_of);
    for (h, (b, r)) in held.iter_mut().zip(bends.into_iter().zip(rates)) {
        h.bend = b;
        h.rate = r;
    }
    // The energy: a membrane's where every side is free (a soap film),
    // a thin plate's where some side is held (with a little of the
    // membrane's, so it stays taut). Outside the polygon, faintly, so the
    // surface there is defined.
    let (membrane, plate) = if held.is_empty() {
        (1.0, 0.05 * 0.05)
    } else {
        (0.02, 1.0)
    };
    let grid: u32 = 120;
    let cell = 1.0 / f64::from(grid);
    let area = cell * cell * scale.x * scale.y;
    let mut quadrature: Vec<(Point2, f64)> = Vec::with_capacity((grid * grid) as usize);
    for i in 0..grid {
        for j in 0..grid {
            let x = Point2::new((f64::from(i) + 0.5) * cell, (f64::from(j) + 0.5) * cell);
            quadrature.push((x, if inside(x) { area } else { area * 1e-3 }));
        }
    }
    let pace = |h: &Held| h.strength;
    let mut best: Option<(f64, NurbsSurface)> = None;
    for spans in [8usize, 12, 16, 24, 32] {
        let mut knots = vec![0.0; degree + 1];
        knots.extend((1..spans).map(|k| k as f64 / spans as f64));
        knots.extend(vec![1.0; degree + 1]);
        let count = spans + degree;
        let cells = count * count;
        let index = |i: usize, j: usize| i * count + j;
        // A row: the coefficients of the control points in one linear
        // functional of the surface (a point, a derivative).
        let row = |x: Point2, du: usize, dv: usize| -> Vec<(usize, f64)> {
            let (iu, bu) = ders(degree, &knots, x.x, du);
            let (iv, bv) = ders(degree, &knots, x.y, dv);
            let mut out = Vec::with_capacity((degree + 1) * (degree + 1));
            for (a, wu) in bu[du].iter().enumerate() {
                for (b, wv) in bv[dv].iter().enumerate() {
                    let c = wu * wv;
                    if c != 0.0 {
                        out.push((index(iu + a, iv + b), c));
                    }
                }
            }
            out
        };
        // The derivative `order` times along `way` (per unit length).
        let directed = |x: Point2, way: (f64, f64), order: usize| -> Vec<(usize, f64)> {
            let (a, b) = way;
            let terms: Vec<(usize, usize, f64)> = match order {
                1 => vec![(1, 0, a), (0, 1, b)],
                2 => vec![(2, 0, a * a), (1, 1, 2.0 * a * b), (0, 2, b * b)],
                _ => vec![
                    (3, 0, a * a * a),
                    (2, 1, 3.0 * a * a * b),
                    (1, 2, 3.0 * a * b * b),
                    (0, 3, b * b * b),
                ],
            };
            let mut out: Vec<(usize, f64)> = Vec::new();
            for (du, dv, f) in terms {
                if f == 0.0 {
                    continue;
                }
                for (k, c) in row(x, du, dv) {
                    match out.iter_mut().find(|(j, _)| *j == k) {
                        Some((_, v)) => *v += c * f,
                        None => out.push((k, c * f)),
                    }
                }
            }
            out
        };
        let mut m = vec![0.0; cells * cells];
        let add_matrix = |m: &mut Vec<f64>, row: &[(usize, f64)], weight: f64| {
            for &(a, x) in row {
                for &(b, y) in row {
                    m[a * cells + b] += x * y * weight;
                }
            }
        };
        for &(x, w) in &quadrature {
            let rows = [
                (row(x, 1, 0), membrane / (scale.x * scale.x)),
                (row(x, 0, 1), membrane / (scale.y * scale.y)),
                (row(x, 2, 0), plate / scale.x.powi(4)),
                (
                    row(x, 1, 1),
                    2.0 * plate / (scale.x * scale.x * scale.y * scale.y),
                ),
                (row(x, 0, 2), plate / scale.y.powi(4)),
            ];
            for (r, f) in &rows {
                add_matrix(&mut m, r, w * f);
            }
        }
        // The conditions, weighed far above the energy: the places run
        // through most, the ways held a little less.
        let through_weight = 1e7 / through.len() as f64;
        let held_weight = 1e4 / held.len().max(1) as f64;
        let through_rows: Vec<Vec<(usize, f64)>> =
            through.iter().map(|(x, _)| row(*x, 0, 0)).collect();
        for r in &through_rows {
            add_matrix(&mut m, r, through_weight);
        }
        let held_rows: Vec<[Vec<(usize, f64)>; 3]> = held
            .iter()
            .map(|h| {
                [
                    directed(h.at, h.way, 1),
                    directed(h.at, h.way, 2),
                    directed(h.at, h.way, 3),
                ]
            })
            .collect();
        let value = |control: &[[f64; 3]], r: &[(usize, f64)]| -> Point3 {
            r.iter().fold(Point3::ZERO, |acc, &(k, c)| {
                acc + Point3::new(control[k][0], control[k][1], control[k][2]) * c
            })
        };
        // In stages, each holding one more derivative: first only the
        // places run through (a free fill), then the ways across, then
        // the curvatures, then their rates. What a stage's conditions
        // leave free — the way along the side, the parts of the higher
        // derivatives a reparametrization changes — is as the stage
        // before found it, worked out again a few times: so nothing is
        // held that the conditions do not ask for. The places run through
        // are aimed past by what the last stage missed, closer each time.
        let top = held.iter().map(|h| h.order.min(3)).max().unwrap_or(0);
        let mut control: Vec<[f64; 3]> = vec![[0.0; 3]; cells];
        let mut missed: Vec<Point3> = vec![Point3::ZERO; through.len()];
        for level in 0..=top {
            let mut stage = m.clone();
            for (h, rows) in held.iter().zip(&held_rows) {
                for r in rows.iter().take(h.order.min(level)) {
                    add_matrix(&mut stage, r, held_weight);
                }
            }
            let l = factored(stage, cells)?;
            let last = level == top;
            let rounds = match (level, last) {
                (0, false) => 1,
                (_, false) => 2,
                (_, true) => 4,
            };
            for round in 0..rounds {
                let mut r = vec![[0.0; 3]; cells];
                let mut add_target = |row: &[(usize, f64)], target: Point3, weight: f64| {
                    for &(a, x) in row {
                        r[a][0] += x * target.x * weight;
                        r[a][1] += x * target.y * weight;
                        r[a][2] += x * target.z * weight;
                    }
                };
                for (k, (_, p)) in through.iter().enumerate() {
                    add_target(&through_rows[k], *p + missed[k], through_weight);
                }
                for (h, rows) in held.iter().zip(&held_rows) {
                    let order = h.order.min(level);
                    if order == 0 {
                        continue;
                    }
                    let normal = h.along.cross(h.jet.d1).normalize_or_zero();
                    let speed = pace(h);
                    let (s1, s2, s3) = (
                        value(&control, &rows[0]),
                        value(&control, &rows[1]),
                        value(&control, &rows[2]),
                    );
                    // The first derivative: into the face's way at the
                    // pace asked, along the side as found.
                    let first = h.jet.d1 * speed + h.along * s1.dot(h.along);
                    add_target(&rows[0], first, held_weight);
                    let bend = h.bend;
                    // (How far the way across leans along the side, per
                    // unit: what the face's form makes of it.)
                    let lean = s1.dot(h.along);
                    let form = bend * speed * speed
                        + 2.0 * speed * lean * h.twist
                        + lean * lean * h.lengthwise;
                    if order >= 2 {
                        // The second: its part along the face's normal the
                        // face's second fundamental form of the way across
                        // (the face's normal curvature that way, times the
                        // pace squared); its other parts as found.
                        let second = s2 - normal * s2.dot(normal) + normal * form;
                        add_target(&rows[1], second, held_weight);
                    }
                    if order >= 3 {
                        let rate = h.rate;
                        let quicken = s1.dot(s2) / s1.length().max(1e-12);
                        let third = s3 - normal * s3.dot(normal)
                            + normal
                                * (rate * speed * speed * speed + 3.0 * speed * quicken * bend);
                        add_target(&rows[2], third, held_weight);
                    }
                }
                control = solved(&l, r, cells);
                if last && round + 1 < rounds {
                    for (k, (_, p)) in through.iter().enumerate() {
                        missed[k] += *p - value(&control, &through_rows[k]);
                    }
                }
            }
        }
        let points: Vec<Point3> = control
            .iter()
            .map(|c| centre + Point3::new(c[0], c[1], c[2]) * unit)
            .collect();
        let surface = NurbsSurface::new(
            degree,
            degree,
            knots.clone(),
            knots,
            count,
            count,
            points,
            None,
        )?;
        let worst = through
            .iter()
            .map(|(x, p)| surface.point_at(x.x, x.y).distance(centre + *p * unit))
            .fold(0.0_f64, f64::max);
        if best.as_ref().is_none_or(|(w, _)| worst < *w) {
            best = Some((worst, surface));
        }
        if worst <= size * 2e-7 {
            break;
        }
    }
    Ok(best.context("the patch could not be solved for")?.1)
}

/// The face of `surface` within the polygon, its sides the hole's sides
/// (each along the polygon's side in (u, v), by the side's own
/// parameter), as a sheet; how far the surface strays from the sides is
/// its tolerance.
fn face_over(
    patch: &Patch<'_, '_>,
    surface: Arc<NurbsSurface>,
    id: &str,
    size: f64,
) -> anyhow::Result<Solid> {
    let n = patch.n();
    let corners = &patch.corners;
    let mut worst = 0.0_f64;
    let mut sheet = Solid::default();
    let mut walk = Vec::new();
    let count: usize = patch.chains.iter().map(Vec::len).sum();
    let mut at = 0;
    for i in 0..n {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        for piece in &patch.chains[i] {
            let (from, to) = (a + (b - a) * piece.from, a + (b - a) * piece.to);
            let (k, flipped) = (piece.k, piece.flipped);
            let (lo, hi) = patch.sides[k].range;
            let (start, stop) = if flipped { (to, from) } else { (from, to) };
            let pcurve = Curve2::new(1, vec![lo, lo, hi, hi], vec![start, stop], None)?;
            for m in 0..=64 {
                let t = lo + (hi - lo) * f64::from(m) / 64.0;
                let uv = pcurve.point_at(t);
                let off = surface
                    .point_at(uv.x, uv.y)
                    .distance(patch.sides[k].curve.point_at(t));
                worst = worst.max(off);
            }
            sheet.vertices.push(Vertex {
                point: patch.sides[k].curve.point_at(if flipped { hi } else { lo }),
                tolerance: 0.0,
                name: None,
            });
            let (here, next) = (at, (at + 1) % count);
            sheet.edges.push(Edge {
                curve: patch.sides[k].curve.clone(),
                range: (lo, hi),
                ends: if flipped { [next, here] } else { [here, next] },
                tolerance: 0.0,
                name: patch.sides[k].name.clone(),
                also: Vec::new(),
                smooth: false,
            });
            walk.push(Use {
                walk: Walk::Edge {
                    edge: at,
                    reversed: flipped,
                },
                pcurve: Arc::new(pcurve),
            });
            at += 1;
        }
    }
    let tolerance = (worst * 1.5).max(size * 1e-9);
    for v in &mut sheet.vertices {
        v.tolerance = tolerance * 2.0;
    }
    for e in &mut sheet.edges {
        e.tolerance = tolerance;
    }
    sheet.faces.push(Face {
        surface,
        outward: true,
        loops: vec![walk],
        tolerance,
        name: Some(format!("{id}/face")),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    Ok(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: Point3, b: Point3) -> Arc<Curve3> {
        Arc::new(Curve3::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![a, b], None).unwrap())
    }

    #[test]
    fn a_free_triangle_and_pentagon_run_through_their_sides() {
        for n in [3, 5] {
            let corner = |i: usize| {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                Point3::new(
                    libm::cos(a),
                    libm::sin(a),
                    if i.is_multiple_of(2) { 0.2 } else { -0.1 },
                )
            };
            let sides: Vec<Ribbon<'_>> = (0..n)
                .map(|i| Ribbon::free(line(corner(i), corner((i + 1) % n)), (0.0, 1.0), None))
                .collect();
            let sheet = patched(&sides, "p").unwrap();
            // One face, its sides its edges, on it within a few millionths
            // of its size (a fit across the polygon's slanted sides).
            assert_eq!(sheet.faces.len(), 1);
            assert_eq!(sheet.edges.len(), n);
            assert!(
                sheet.faces[0].tolerance < 1e-5,
                "{}",
                sheet.faces[0].tolerance
            );
        }
    }

    #[test]
    fn a_patch_leaves_its_sides_as_the_faces_beside_do() {
        // A square hole in the plane z = 0, its sides held tangent to
        // walls that lean out by 45° (each going on up and out): the
        // patch leaves each side up at 45°.
        let c = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.0, 0.0, 0.0),
            Point3::new(1.0, 1.0, 0.0),
            Point3::new(0.0, 1.0, 0.0),
        ];
        let inward = [Point3::Y, -Point3::X, -Point3::Y, Point3::X];
        let jets: Vec<Box<dyn Fn(f64) -> Jet>> = (0..4)
            .map(|i| {
                let (a, b, w) = (c[i], c[(i + 1) % 4], inward[i]);
                let f: Box<dyn Fn(f64) -> Jet> = Box::new(move |t: f64| {
                    Jet::straight(a + (b - a) * t, (w + Point3::Z).normalize())
                });
                f
            })
            .collect();
        let sides: Vec<Ribbon<'_>> = (0..4)
            .map(|i| Ribbon {
                across: Some((&*jets[i], 1)),
                ..Ribbon::free(line(c[i], c[(i + 1) % 4]), (0.0, 1.0), None)
            })
            .collect();
        let sheet = patched(&sides, "p").unwrap();
        assert_eq!(sheet.faces.len(), 1);
        let s = &sheet.faces[0].surface;
        // Halfway along the bottom side, the patch's way across it.
        let (_, _, dv) = s.derivatives_at(0.5, 0.0);
        let angle = dv.normalize().dot((Point3::Y + Point3::Z).normalize());
        assert!(angle > 0.9999, "{angle}");
        // It domes up in the middle, as a plate held so does (a cubic
        // across, leaving at 45° and coming back, rises a quarter of the
        // way; held all around, less), its highest there.
        let top = s.point_at(0.5, 0.5).z;
        assert!(top > 0.12 && top < 0.26, "{top}");
        for (u, v) in [(0.3, 0.5), (0.5, 0.3), (0.25, 0.25)] {
            assert!(s.point_at(u, v).z < top);
        }
    }

    #[test]
    fn basis_derivatives_are_the_basis_functions_rates() {
        let knots = [
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.5, 0.7, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
        ];
        for t in [0.05, 0.31, 0.52, 0.99] {
            let (first, d) = ders(5, &knots, t, 3);
            let h = 1e-5;
            for k in 1..=3 {
                let (f1, a) = ders(5, &knots, t + h, k - 1);
                let (f0, b) = ders(5, &knots, t - h, k - 1);
                assert_eq!((f0, f1), (first, first));
                for j in 0..6 {
                    let slope = (a[k - 1][j] - b[k - 1][j]) / (2.0 * h);
                    assert!(
                        (slope - d[k][j]).abs() < 1e-4 * (1.0 + d[k][j].abs()),
                        "{t} {k} {j}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_long_narrow_hole_is_filled_without_a_bump() {
        // A sliver 20 long and 3 wide whose two long sides bow up
        // together (each a quarter of a circle's arc, rising 1): the patch
        // runs between them as a soap film does — nowhere above the
        // highest of its sides, nowhere bent much more than they are.
        let arc = |y: f64| {
            let points = [
                Point3::new(0.0, 0.0, 0.0),
                Point3::new(10.0, y * 0.5, 1.0),
                Point3::new(20.0, y, 0.0),
            ];
            Arc::new(
                Curve3::new(2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], points.to_vec(), None).unwrap(),
            )
        };
        let short = line(Point3::new(20.0, 3.0, 0.0), Point3::new(20.0, 0.0, 0.0));
        let sides = [
            Ribbon::free(arc(0.0), (0.0, 1.0), None),
            Ribbon::free(short, (0.0, 1.0), None),
            Ribbon::free(arc(3.0), (0.0, 1.0), None),
        ];
        let sheet = patched(&sides, "p").unwrap();
        let face = &sheet.faces[0];
        assert!(face.tolerance < 1e-4, "{}", face.tolerance);
        let s = &face.surface;
        // Over the face: the points inside the sides, by their pcurves.
        let ring: Vec<Point2> = face.loops[0]
            .iter()
            .flat_map(|u| {
                let (a, b) = u.pcurve.domain();
                (0..40).map(move |k| u.pcurve.point_at(a + (b - a) * f64::from(k) / 40.0))
            })
            .collect();
        let inside = |x: Point2| {
            let mut c = false;
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                if (a.y > x.y) != (b.y > x.y) && x.x < a.x + (x.y - a.y) / (b.y - a.y) * (b.x - a.x)
                {
                    c = !c;
                }
            }
            c
        };
        let mut highest = f64::MIN;
        for i in 0..=100 {
            for j in 0..=100 {
                let x = Point2::new(f64::from(i) / 100.0, f64::from(j) / 100.0);
                if inside(x) {
                    highest = highest.max(s.point_at(x.x, x.y).z);
                }
            }
        }
        // (The sides' own highest is 0.5: the middle control point of a
        // quadratic is twice as high as the curve.)
        assert!(highest < 0.5 + 1e-3, "{highest}");
    }
}
