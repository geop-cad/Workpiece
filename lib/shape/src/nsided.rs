//! A patch over a hole of any number of sides that runs through the
//! sides exactly and leaves each as the face beside it does: free (G0),
//! tangent (G1), with its curvature (G2) or with the rate its curvature
//! changes too (G3).
//!
//! The method: a ribbon-based generalized Coons patch (after Várady,
//! Salvi and Rockwood) over a domain polygon shaped like the hole. The
//! polygon's sides are as long as the hole's, its corners as wide as the
//! hole's (closed up as little apart from those as it can be); each
//! point of it has its Wachspress (barycentric) coordinates, and from
//! those each side has a parameter along it and a distance from it. Each
//! side carries a ribbon: the side, and how the patch goes on across it
//! — as the face beside it does, to the order asked, or, for a free
//! side, as a Coons patch does: from the way the side before arrives at
//! its start to the way the side after leaves its end. So at each corner
//! the ribbons of its two sides agree, and the blend of them — each by
//! the distances from the others, to the power of one more than the
//! order — runs through the sides exactly and leaves each to its order.
//! The patch is fitted as plain NURBS: for four sides one surface over
//! the square; for others one surface over the polygon's box, fitted to
//! the patch everywhere within the polygon (along its sides most
//! closely), trimmed by the polygon's sides — the sides themselves its
//! edges.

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
    /// How far into the hole the side's way reaches, as a share of its
    /// natural reach (1): less, the patch turns sooner; more, it keeps
    /// to the face's way longer.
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

/// The patch over the sides: where each point of the polygon (in
/// [0, 1]²) goes.
struct Patch<'a, 'b> {
    sides: &'b [Ribbon<'a>],
    /// Each side of the polygon: the sides of the hole that run on into
    /// each other smoothly along it, one after the other.
    chains: Vec<Vec<Piece>>,
    /// The polygon's corners, in the surface's parameters: side i runs
    /// from corner i to i + 1.
    corners: Vec<Point2>,
    /// The polygon the ribbons are blended over (shaped like the hole);
    /// a point of `corners` is blended where its Wachspress coordinates
    /// put it in this one.
    blend: Vec<Point2>,
    /// What the distances are raised to.
    power: i32,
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

    /// Side i's ribbon at `s`, `d` across (both in the polygon's
    /// parameters: across a side, one unit of `d` goes as far as the
    /// sides beside it, walked from end to end). Where two sides of the
    /// hole meet along it, each's way across is eased into the other's
    /// (their faces need not agree there).
    fn ribbon(&self, i: usize, s: f64, d: f64) -> Point3 {
        let (p, _) = self.side(i, s);
        let chain = &self.chains[i];
        let j = chain
            .iter()
            .position(|q| s <= q.to)
            .unwrap_or(chain.len() - 1);
        let own = |j: usize, s: f64| {
            let q = chain[j];
            self.across(i, q, s.clamp(q.from, q.to), d)
        };
        // Each piece's way across, by a weight that eases in and out
        // over a fixed stretch about its ends (not at the polygon side's
        // ends): a short piece between two others is mostly theirs.
        let reach = 0.12;
        let ease = |x: f64| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        let last = chain.len() - 1;
        let mut total = 0.0;
        let mut offset = Point3::ZERO;
        for (k, q) in chain.iter().enumerate() {
            let rise = if k == 0 {
                1.0
            } else {
                ease((s - (q.from - reach)) / (2.0 * reach))
            };
            let fall = if k == last {
                1.0
            } else {
                ease(((q.to + reach) - s) / (2.0 * reach))
            };
            let w = rise * fall;
            if w > 0.0 {
                offset += own(k, s) * w;
                total += w;
            }
        }
        let offset = if total > 0.0 {
            offset / total
        } else {
            own(j, s)
        };
        p + offset
    }

    /// How far piece `q` of side i takes the ribbon across from the side
    /// at `s`, `d` across.
    fn across(&self, i: usize, q: Piece, s: f64, d: f64) -> Point3 {
        let n = self.n();
        let k = q.k;
        let local = ((s - q.from) / (q.to - q.from)).clamp(0.0, 1.0);
        let (a, b) = self.sides[k].range;
        let t = if q.flipped {
            b - (b - a) * local
        } else {
            a + (b - a) * local
        };
        // How the sides beside it leave its ends, into the hole: the
        // way the patch goes on across it there (a Coons patch's).
        let (_, before) = self.side((i + n - 1) % n, 1.0);
        let (_, after) = self.side((i + 1) % n, 0.0);
        let (into0, into1) = (-before, after);
        let strength = self.sides[k].strength.max(1e-3);
        match &self.sides[k].across {
            Some((jet, order)) => {
                // As the face beside it goes on: its jet, by arc length,
                // as far as the sides beside it reach at its ends.
                let j = jet(t);
                let w = (into0.length() * (1.0 - s) + into1.length() * s) * strength * d;
                let mut x = j.d1 * w;
                if *order >= 2 {
                    x += j.d2 * (w * w / 2.0);
                }
                if *order >= 3 {
                    x += j.d3 * (w * w * w / 6.0);
                }
                x
            }
            None => (into0 * (1.0 - s) + into1 * s) * (strength * d),
        }
    }

    /// Where the polygon's point `x` goes: by its Wachspress
    /// coordinates in the surface's polygon, the point of the blend's
    /// polygon with the same, and the blend there.
    fn at(&self, x: Point2) -> Point3 {
        let n = self.n();
        let Some(mut lambda) = wachspress(&self.corners, x) else {
            // A corner of the polygon: the corner of the hole.
            let k = (0..n)
                .min_by(|a, b| {
                    self.corners[*a]
                        .distance(x)
                        .total_cmp(&self.corners[*b].distance(x))
                })
                .unwrap_or(0);
            return self.side(k, 0.0).0;
        };
        if self.blend != self.corners {
            let y: Point2 = (0..n).map(|k| self.blend[k] * lambda[k]).sum();
            match wachspress(&self.blend, y) {
                Some(l) => lambda = l,
                None => {
                    let k = (0..n)
                        .max_by(|a, b| lambda[*a].total_cmp(&lambda[*b]))
                        .unwrap_or(0);
                    return self.side(k, 0.0).0;
                }
            }
        }
        // Each side's place along it and distance from it.
        let (mut along, mut from) = (vec![0.0; n], vec![0.0; n]);
        for j in 0..n {
            let (a, b) = (lambda[j], lambda[(j + 1) % n]);
            along[j] = if a + b > 0.0 { b / (a + b) } else { 0.5 };
            from[j] = (1.0 - a - b).max(0.0);
        }
        // Kato's blend: each side by the others' distances.
        let weights: Vec<f64> = (0..n)
            .map(|j| {
                (0..n)
                    .filter(|k| *k != j)
                    .map(|k| from[k].powi(self.power))
                    .product()
            })
            .collect();
        let total: f64 = weights.iter().sum();
        if total <= 0.0 {
            let k = (0..n)
                .min_by(|a, b| {
                    self.corners[*a]
                        .distance(x)
                        .total_cmp(&self.corners[*b].distance(x))
                })
                .unwrap_or(0);
            return self.side(k, 0.0).0;
        }
        let mut out = Point3::ZERO;
        for j in 0..n {
            if weights[j] > 0.0 {
                out += self.ribbon(j, along[j], from[j]) * (weights[j] / total);
            }
        }
        out
    }
}

/// The patch over the hole `sides` go around (see the module): a sheet
/// of one face, `{id}/face`, each side an edge of it. For four sides the
/// face is a whole surface over the square; for others, a surface over
/// the polygon's square trimmed by the polygon.
pub fn patched(sides: &[Ribbon<'_>], id: &str) -> anyhow::Result<Solid> {
    ensure!(sides.len() >= 2, "a patch has two sides or more");
    let (order, size) = around(sides)?;
    let chains = chained(sides, &order);
    let n = chains.len();
    let blend: Vec<Point2> = if n == 4 {
        vec![
            Point2::new(0.0, 0.0),
            Point2::new(1.0, 0.0),
            Point2::new(1.0, 1.0),
            Point2::new(0.0, 1.0),
        ]
    } else {
        shaped(&Patch {
            sides,
            chains: chains.clone(),
            corners: Vec::new(),
            blend: Vec::new(),
            power: 2,
        })
    };
    // The surface's parameters over a polygon between that and a
    // regular one: a side much shorter than the others has room to be
    // fitted along. (A triangle's, shaped as it is: any triangle maps
    // onto any other evenly.)
    let corners = if n == 3 || n == 4 {
        blend.clone()
    } else {
        evened(&blend)
    };
    let most = sides
        .iter()
        .filter_map(|s| s.across.as_ref().map(|(_, o)| *o))
        .max()
        .unwrap_or(1);
    let patch = Patch {
        sides,
        chains,
        corners,
        blend,
        power: i32::try_from(most).unwrap_or(1) + 1,
    };
    let within = size * 1e-7;
    let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    // Fitted over a four-sided piece of the polygon (bilinearly).
    let fitted = |quad: [Point2; 4]| -> anyhow::Result<NurbsSurface> {
        let to = |u: f64, v: f64| {
            quad[0] * ((1.0 - u) * (1.0 - v))
                + quad[1] * (u * (1.0 - v))
                + quad[2] * (u * v)
                + quad[3] * ((1.0 - u) * v)
        };
        let f = |u: f64, v: f64| patch.at(to(u, v));
        let start: Vec<Point3> = (0..4)
            .flat_map(|i| (0..4).map(move |j| (i, j)))
            .map(|(i, j)| f(i as f64 / 3.0, j as f64 / 3.0))
            .collect();
        let _ = start;
        // (With a few knots at most: a patch that is not smooth enough
        // at its corners is not got closer by many more.)
        let fit = crate::fit::surface(
            (3, 3),
            (knots.clone(), knots.clone()),
            &|_, _| 1.0,
            &f,
            within,
            64,
        )?;
        ensure!(
            fit.off <= within * 16.0,
            "the patch is not fitted closely enough so"
        );
        Ok::<_, anyhow::Error>(fit.surface)
    };
    if n == 4 {
        // (Where the sides' ways do not agree at a corner, the patch is
        // not smooth enough there to be fitted so closely: then by least
        // squares, as closely as it goes.)
        let surface = match fitted([
            patch.corners[0],
            patch.corners[1],
            patch.corners[2],
            patch.corners[3],
        ]) {
            Ok(surface) => surface,
            Err(_) => over_polygon(&patch, size)?,
        };
        return face_over(&patch, Arc::new(surface), id, size);
    }
    // Of more or fewer: one surface over the polygon's square, fitted to
    // the patch within the polygon (and smooth outside it), trimmed by
    // the polygon's sides.
    let surface = Arc::new(over_polygon(&patch, size)?);
    face_over(&patch, surface, id, size)
}

/// Wachspress coordinates of `x` in the convex polygon `corners` (one a
/// corner; corner k between sides k − 1 and k): by the distances from
/// the other sides, and by how wide the corner is (twice the area of the
/// triangle of it and its sides' other ends, over the product of its
/// sides' lengths). None at a corner.
fn wachspress(corners: &[Point2], x: Point2) -> Option<Vec<f64>> {
    let n = corners.len();
    let dist: Vec<f64> = (0..n)
        .map(|j| {
            let (a, b) = (corners[j], corners[(j + 1) % n]);
            let along = b - a;
            let left = Point2::new(-along.y, along.x) / along.length();
            ((x - a).dot(left)).max(0.0)
        })
        .collect();
    let mut lambda: Vec<f64> = (0..n)
        .map(|k| {
            let (a, c, b) = (corners[(k + n - 1) % n], corners[k], corners[(k + 1) % n]);
            let wide = (a - c).perp_dot(b - c).abs() / ((a - c).length() * (b - c).length());
            wide * (0..n)
                .filter(|m| *m != (k + n - 1) % n && *m != k)
                .map(|m| dist[m])
                .product::<f64>()
        })
        .collect();
    let sum: f64 = lambda.iter().sum();
    if sum <= 0.0 {
        return None;
    }
    for l in &mut lambda {
        *l /= sum;
    }
    Some(lambda)
}

/// A polygon halfway between `shaped` and the regular one of as many
/// corners (each corner halfway between), laid in the square as `shaped`
/// is; `shaped` itself where that would not be convex.
fn evened(shaped: &[Point2]) -> Vec<Point2> {
    let n = shaped.len();
    // The regular polygon turned so its first side runs as `shaped`'s.
    let way = shaped[1] - shaped[0];
    let start = libm::atan2(way.y, way.x);
    let regular: Vec<Point2> = (0..n)
        .map(|i| {
            let a = start - std::f64::consts::FRAC_PI_2 - std::f64::consts::PI / n as f64
                + std::f64::consts::TAU * i as f64 / n as f64;
            Point2::new(libm::cos(a), libm::sin(a))
        })
        .collect();
    let fit = |p: &[Point2]| -> Vec<Point2> {
        let (mut lo, mut hi) = (p[0], p[0]);
        for c in p {
            lo = lo.min(*c);
            hi = hi.max(*c);
        }
        let span = (hi - lo).max(Point2::splat(1e-12));
        p.iter()
            .map(|c| {
                Point2::new(
                    0.1 + 0.8 * (c.x - lo.x) / span.x,
                    0.1 + 0.8 * (c.y - lo.y) / span.y,
                )
            })
            .collect()
    };
    let regular = fit(&regular);
    let mixed: Vec<Point2> = (0..n).map(|k| (shaped[k] + regular[k]) * 0.5).collect();
    let mixed = fit(&mixed);
    let convex = (0..n).all(|k| {
        let (a, c, b) = (mixed[(k + n - 1) % n], mixed[k], mixed[(k + 1) % n]);
        (c - a).perp_dot(b - c) > 1e-9
    });
    if convex { mixed } else { shaped.to_vec() }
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

/// The domain polygon of a hole of other than four sides: its sides as
/// long as the hole's, its corners as wide as the hole's, the two made
/// to close it as little apart as they can be; laid in the square with
/// room around it (the surface goes on a little past each side, as a
/// blend beside it needs), stretched to fill it each way (which moves
/// no point's Wachspress coordinates). A regular polygon where the hole
/// gives no fit one.
fn shaped(patch: &Patch<'_, '_>) -> Vec<Point2> {
    let n = patch.n();
    let regular = || -> Vec<Point2> {
        (0..n)
            .map(|i| {
                let a = -std::f64::consts::FRAC_PI_2 - std::f64::consts::PI / n as f64
                    + std::f64::consts::TAU * i as f64 / n as f64;
                Point2::new(0.5 + 0.4 * libm::cos(a), 0.5 + 0.4 * libm::sin(a))
            })
            .collect()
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
    placed
}

/// The B-spline basis functions not zero at `t` (the first's index),
/// with their first and second derivatives (by differences within the
/// span, where they are polynomials).
fn basis_with_derivatives(
    degree: usize,
    knots: &[f64],
    t: f64,
) -> (usize, Vec<f64>, Vec<f64>, Vec<f64>) {
    let (first, b) = crate::fit::basis(degree, knots, t);
    let h = 1e-4 * (knots[knots.len() - 1] - knots[0]);
    let (f1, bp) = crate::fit::basis(degree, knots, t + h);
    let (f2, bm) = crate::fit::basis(degree, knots, t - h);
    if f1 != first || f2 != first {
        return (first, b.clone(), vec![0.0; b.len()], vec![0.0; b.len()]);
    }
    let d1 = (0..b.len()).map(|k| (bp[k] - bm[k]) / (2.0 * h)).collect();
    let d2 = (0..b.len())
        .map(|k| (bp[k] - 2.0 * b[k] + bm[k]) / (h * h))
        .collect();
    (first, b, d1, d2)
}

/// The patch's second derivatives at `x` in the polygon (∂uu, ∂uv,
/// ∂vv), by differences; none near its sides or outside it.
fn bends(patch: &Patch<'_, '_>, x: Point2) -> Option<[Point3; 3]> {
    let h = 2e-3;
    let n = patch.n();
    let within = (0..n).all(|j| {
        let (a, b) = (patch.corners[j], patch.corners[(j + 1) % n]);
        let along = b - a;
        (x - a).perp_dot(along) / along.length() <= -2.5 * h
    });
    if !within {
        return None;
    }
    let at = |du: f64, dv: f64| patch.at(Point2::new(x.x + du, x.y + dv));
    let c = at(0.0, 0.0);
    let uu = (at(h, 0.0) - c * 2.0 + at(-h, 0.0)) / (h * h);
    let vv = (at(0.0, h) - c * 2.0 + at(0.0, -h)) / (h * h);
    let uv = (at(h, h) - at(h, -h) - at(-h, h) + at(-h, -h)) / (4.0 * h * h);
    Some([uu, uv, vv])
}

/// Solves the normal equations `m x = r` (`m` symmetric, positive
/// definite, `n` by `n`) for three right-hand sides at once, by
/// Cholesky's factors.
fn cholesky(mut m: Vec<f64>, mut r: Vec<[f64; 3]>, n: usize) -> anyhow::Result<Vec<[f64; 3]>> {
    for j in 0..n {
        let mut d = m[j * n + j];
        for k in 0..j {
            d -= m[j * n + k] * m[j * n + k];
        }
        ensure!(d > 0.0, "the patch could not be fitted");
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
    for i in 0..n {
        for c in 0..3 {
            let mut x = r[i][c];
            for k in 0..i {
                x -= m[i * n + k] * r[k][c];
            }
            r[i][c] = x / m[i * n + i];
        }
    }
    for i in (0..n).rev() {
        for c in 0..3 {
            let mut x = r[i][c];
            for k in i + 1..n {
                x -= m[k * n + i] * r[k][c];
            }
            r[i][c] = x / m[i * n + i];
        }
    }
    Ok(r)
}

/// A bicubic surface over [0, 1]² through the patch within the polygon:
/// by least squares, through its points inside and (weighed more) along
/// its sides, as little bent as it can be elsewhere; with more knots
/// while it strays from the sides by more than a ten-millionth of
/// `size`.
fn over_polygon(patch: &Patch<'_, '_>, size: f64) -> anyhow::Result<NurbsSurface> {
    let n = patch.n();
    let inside = |x: Point2| {
        (0..n).all(|j| {
            let (a, b) = (patch.corners[j], patch.corners[(j + 1) % n]);
            let along = b - a;
            (x - a).perp_dot(along) <= 1e-12
        })
    };
    // The places fitted, and the points there: inside, on a grid; along
    // the sides, closer.
    let mut places: Vec<(Point2, Point3, f64)> = Vec::new();
    let grid = 140;
    for i in 0..=grid {
        for j in 0..=grid {
            let x = Point2::new(i as f64 / grid as f64, j as f64 / grid as f64);
            if inside(x) {
                places.push((x, patch.at(x), 1.0));
            }
        }
    }
    for side in 0..n {
        let (a, b) = (patch.corners[side], patch.corners[(side + 1) % n]);
        let along = b - a;
        let inward = Point2::new(-along.y, along.x) / along.length();
        for k in 0..=160 {
            let s = f64::from(k) / 160.0;
            places.push((a + along * s, patch.side(side, s).0, 2000.0));
            // (A little within too, closely: how it leaves the side; not
            // right at the corners, where the blend is not defined.)
            if !(0.02..=0.98).contains(&s) {
                continue;
            }
            // (Held more closely where the side is to be left as a face
            // beside it leaves it.)
            let (piece, _) = patch.t(side, s);
            let held = if patch.sides[piece.k].across.is_some() {
                200.0
            } else {
                60.0
            };
            for depth in [0.003, 0.01, 0.025] {
                let x = a + along * s + inward * depth;
                if inside(x) {
                    places.push((x, patch.at(x), held));
                }
            }
        }
    }
    // The patch's bends, once, at points through the square (fitted to
    // at any number of knots).
    let middle = patch.corners.iter().copied().sum::<Point2>() / n as f64;
    let q = 96;
    let mut bent: Vec<(Point2, [Point3; 3], f64)> = Vec::with_capacity(q * q);
    for qi in 0..q {
        for qj in 0..q {
            let x = Point2::new((qi as f64 + 0.5) / q as f64, (qj as f64 + 0.5) / q as f64);
            // (By a side, as a little further in: the patch's bends
            // change slowly.)
            let near = || {
                (1..=12).find_map(|k| {
                    if !inside(x) {
                        return None;
                    }
                    bends(patch, x + (middle - x) * (0.008 * f64::from(k)))
                })
            };
            // (Borrowed from further in, lightly: by a side, how the
            // patch leaves it counts most.)
            match bends(patch, x) {
                Some(b) => bent.push((x, b, 1.0)),
                None => match near() {
                    Some(b) => bent.push((x, b, 0.3)),
                    None => bent.push((x, [Point3::ZERO; 3], 0.1)),
                },
            }
        }
    }
    let mut best: Option<(f64, NurbsSurface)> = None;
    for spans in [4usize, 6, 9, 13, 18, 24, 32] {
        let degree = 3;
        let mut knots = vec![0.0; degree + 1];
        knots.extend((1..spans).map(|k| k as f64 / spans as f64));
        knots.extend(vec![1.0; degree + 1]);
        let count = spans + degree;
        let cells = count * count;
        let index = |i: usize, j: usize| i * count + j;
        let mut m = vec![0.0; cells * cells];
        let mut r = vec![[0.0; 3]; cells];
        let mut add = |row: &[(usize, f64)], value: Point3| {
            for &(a, x) in row {
                for &(b, y) in row {
                    m[a * cells + b] += x * y;
                }
                r[a][0] += x * value.x;
                r[a][1] += x * value.y;
                r[a][2] += x * value.z;
            }
        };
        for (x, point, weight) in &places {
            let (iu, bu) = crate::fit::basis(degree, &knots, x.x);
            let (iv, bv) = crate::fit::basis(degree, &knots, x.y);
            let mut row = Vec::with_capacity(16);
            for (a, wu) in bu.iter().enumerate() {
                for (b, wv) in bv.iter().enumerate() {
                    row.push((index(iu + a, iv + b), wu * wv * weight));
                }
            }
            add(&row, *point * *weight);
        }
        // Bent as the patch is (Sobolev): at points through each span,
        // the surface's second derivatives the patch's — each as how far
        // it turns over a span, so a ripple from span to span costs as
        // much as being that far off. Outside the polygon, as little bent
        // as it can be (a thin plate), lightly.
        for &(x, wanted, weight) in &bent {
            {
                let (iu, bu, bu1, bu2) = basis_with_derivatives(degree, &knots, x.x);
                let (iv, bv, bv1, bv2) = basis_with_derivatives(degree, &knots, x.y);
                let unit = 1.0 / (spans * spans) as f64 * weight;
                for (which, value) in wanted.iter().enumerate() {
                    let mut row = Vec::with_capacity(16);
                    for a in 0..=degree {
                        for b in 0..=degree {
                            let c = match which {
                                0 => bu2[a] * bv[b],
                                1 => bu1[a] * bv1[b] * std::f64::consts::SQRT_2,
                                _ => bu[a] * bv2[b],
                            };
                            row.push((index(iu + a, iv + b), c * unit));
                        }
                    }
                    let scale = if which == 1 {
                        std::f64::consts::SQRT_2
                    } else {
                        1.0
                    };
                    add(&row, *value * (unit * scale));
                }
            }
        }
        let control = cholesky(m, r, cells)?;
        let points: Vec<Point3> = control
            .iter()
            .map(|c| Point3::new(c[0], c[1], c[2]))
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
        let mut worst = 0.0_f64;
        for side in 0..n {
            let (a, b) = (patch.corners[side], patch.corners[(side + 1) % n]);
            for k in 0..=97 {
                let s = f64::from(k) / 97.0;
                let x = a + (b - a) * s;
                worst = worst.max(surface.point_at(x.x, x.y).distance(patch.side(side, s).0));
            }
        }
        if best.as_ref().is_none_or(|(w, _)| worst < *w) {
            best = Some((worst, surface));
        }
        if worst <= size * 1e-7 {
            break;
        }
    }
    Ok(best.context("the patch could not be fitted")?.1)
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
        // It bulges up in the middle.
        assert!(s.point_at(0.5, 0.5).z > 0.2);
    }
}
