//! Sampling faces into triangles, for drawing and picking.
//!
//! A face is the region its loops' pcurves bound in (u, v): that region
//! is cut into triangles (ear by ear, holes joined to the outline first),
//! and the triangles are cut again along a grid, a fixed number of steps
//! per knot span where the surface curves, so they follow it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use workpiece_core::keep::{Keep, held};
use workpiece_core::math::angle_between;

use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::nurbs::SEGMENTS_PER_SPAN;
use workpiece_core::world::topo::{BodyId, CoedgeKind, FaceId, NurbsSurface, Orientation, Topo};

/// The parameters to sample a direction of `surface` at (`along_v`: its
/// v, else its u): every distinct knot, and between two of them as many
/// evenly spaced ones as the surface turns there — a step for every
/// 192nd of a turn, and never more than [`FINEST`] to a span (a circle
/// of four spans gets 96). That is finer than outlines need: the light mirrored in a face
/// (and the stripes of a zebra analysis) follows the normals, which run
/// straight between the corners. (A sweep along a helix has dozens of
/// spans to a turn: a few steps in each are as round as many in a
/// quarter circle's.)
/// The most steps a knot span is sampled in.
const FINEST: usize = 2 * SEGMENTS_PER_SPAN;
/// How far, at most, a facet of a small round lies from it, in mm (a
/// larger one is sampled as finely as [`FINEST`] says anyway).
const ROUND: f64 = 0.002;
/// The most a step turns a round by, in radians, whatever its size (4°):
/// finer than its facets need to look round, so that the stripes of a
/// zebra analysis run smoothly across it.
const ZEBRA_STEP: f64 = 4.0 * std::f64::consts::PI / 180.0;
/// How many steps, at least, the size of a part is sampled in: no step
/// on a face that bends is longer than that share of it. (Of the part,
/// not of the face: a hood's one panel gets them all, each of the
/// hundreds of small faces a free form is made of a few.)
const LONGEST_STEPS: usize = 120;
/// The fewest steps a direction that bends is sampled in from side to
/// side, shared among its spans (each gets one at least), of a face as
/// large as its part; a smaller one gets as many fewer.
const GENTLEST: usize = 48;

#[cfg(test)]
fn samples(surface: &NurbsSurface, along_v: bool) -> Vec<f64> {
    samples_by(surface, along_v, 1, 1, 0.0)
}

/// As [`samples`], `coarse` times as few steps where the surface turns
/// (two to a span at least), on a part of size `part` (0: the face is
/// all of it).
fn samples_by(
    surface: &NurbsSurface,
    along_v: bool,
    coarse: usize,
    fine: usize,
    part: f64,
) -> Vec<f64> {
    let coarse = coarse.max(1);
    let fine = fine.max(1);
    let finest = (FINEST * fine / coarse).max(2);
    let gentlest = (GENTLEST * fine / coarse).max(4);
    let (du, dv) = surface.degrees();
    let (ku, kv) = surface.knots();
    let (degree, knots, across_degree, across) = if along_v {
        (dv, kv, du, ku)
    } else {
        (du, ku, dv, kv)
    };
    let mut distinct: Vec<f64> = knots[degree..knots.len() - degree].to_vec();
    distinct.dedup();
    // Where across the surface the turning is looked at: a few places
    // from side to side.
    let (a0, a1) = (
        across[across_degree],
        across[across.len() - across_degree - 1],
    );
    let places = [0.02, 0.26, 0.5, 0.74, 0.98].map(|f| a0 + (a1 - a0) * f);
    let way = |t: f64, other: f64| {
        let (_, d_u, d_v) = if along_v {
            surface.derivatives_at(other, t)
        } else {
            surface.derivatives_at(t, other)
        };
        if along_v { d_v } else { d_u }
    };
    // (The normal there: `∂u × ∂v`.)
    let normal = |t: f64, other: f64| {
        let (_, d_u, d_v) = if along_v {
            surface.derivatives_at(other, t)
        } else {
            surface.derivatives_at(t, other)
        };
        d_u.cross(d_v)
    };
    // How large the face is: its control points' box's diagonal.
    let longest = {
        let points = surface.control_points();
        let (mut lo, mut hi) = (points[0], points[0]);
        for p in points {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        lo.distance(hi)
    };
    let part = part.max(longest);
    // How much of the part the face is.
    let share = if part > 0.0 { longest / part } else { 1.0 };
    let mut out = Vec::new();
    for pair in distinct.windows(2) {
        // How much the surface turns along the span: its lines across
        // it bend, or — where they run straight, as a ruled face's do —
        // its normal turns about them (a blade twisted between two
        // straight sections, a saddle: else sampled at its corners only,
        // as if flat).
        let (mut bends, mut twists, mut long) = (0.0_f64, 0.0_f64, 0.0_f64);
        for other in places {
            let point = |t: f64| {
                if along_v {
                    surface.point_at(other, t)
                } else {
                    surface.point_at(t, other)
                }
            };
            let run: f64 = [0.0, 0.25, 0.5, 0.75, 1.0]
                .map(|f| point(pair[0] + (pair[1] - pair[0]) * f))
                .windows(2)
                .map(|w| w[0].distance(w[1]))
                .sum();
            if run.is_finite() {
                long = long.max(run);
            }
            let along = |at: &dyn Fn(f64) -> Point3| -> f64 {
                let ways =
                    [0.001, 0.25, 0.5, 0.75, 0.999].map(|f| at(pair[0] + (pair[1] - pair[0]) * f));
                ways.windows(2).map(|w| angle_between(w[0], w[1])).sum()
            };
            let bent = if degree <= 1 {
                0.0
            } else {
                along(&|t| way(t, other))
            };
            let twisted = along(&|t| normal(t, other));
            if bent.is_finite() {
                bends = bends.max(bent);
            }
            if twisted.is_finite() {
                twists = twists.max(twisted);
            }
        }
        // A span that bends at all gets a few steps however little:
        // mirrored stripes show every corner of a nearly flat face.
        // (Below a thousandth of a radian the turning is the rounding of
        // a flat face's angles.) One that only twists gets a step for
        // each 192nd of a turn its normal turns.
        let step = std::f64::consts::TAU / (8 * finest) as f64;
        // (Coarsely: as many as it turns, one at least.)
        let least = if coarse > 1 {
            1
        } else {
            let whole = gentlest as f64 * share;
            ((whole / (distinct.len() - 1) as f64).ceil() as usize).max(1)
        };
        let per_span = if bends > 1e-3 {
            ((bends.max(twists) / step).ceil() as usize).clamp(least, finest.max(least))
        } else if twists > 1e-3 {
            ((twists / step).ceil() as usize).clamp(if coarse > 1 { 1 } else { 2 }, finest)
        } else {
            1
        };
        // (A small round — a fillet of half a millimetre — needs few
        // steps to be within a few microns of round however much it
        // turns: no more than that, but a step to each few degrees it
        // turns at least, or the stripes of a zebra analysis show its
        // facets.)
        let per_span = if bends > 1e-3 && long > 0.0 {
            let radius = long / bends;
            let round = ROUND / (fine * fine) as f64;
            let step = 2.0 * libm::acos(1.0 - (round / radius).min(1.0));
            let enough = (bends / step.max(1e-6)).ceil() as usize;
            let mirrored = (bends * fine as f64 / ZEBRA_STEP).ceil() as usize;
            per_span.min(enough.max(mirrored).max(least.min(2)))
        } else {
            per_span
        };
        // No step longer than a share of the part (a long gentle span in
        // few steps has long thin triangles, and the light mirrored in
        // them breaks at each one's sides). Coarsely, as many fewer.
        let per_span = if bends > 1e-3 && part > 0.0 && long > 0.0 {
            let most = (long / (part / (LONGEST_STEPS * fine) as f64)).ceil() as usize / coarse;
            per_span.max(most.min(finest))
        } else {
            per_span
        };
        for k in 0..per_span {
            out.push(pair[0] + (pair[1] - pair[0]) * k as f64 / per_span as f64);
        }
    }
    if let Some(&last) = distinct.last() {
        out.push(last);
    }
    out
}

/// A sampled face: grid triangles with a normal at each corner.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FaceMesh {
    /// The triangles' corners, and the unit normal at each.
    pub triangles: Vec<([Point3; 3], [Point3; 3])>,
}

/// The unit normal `∂u × ∂v` of `surface` at (u, v), by central
/// differences; at a collapsed point (a pole) it is taken a little way in.
pub fn normal(surface: &NurbsSurface, u: f64, v: f64) -> Point3 {
    Normals::of(surface).at(u, v)
}

/// The normals of a surface: what [`normal`] works out of the whole
/// surface, worked out once for all the points asked for (a thread's
/// face has tens of thousands of control points and as many corners).
pub struct Normals<'a> {
    surface: &'a NurbsSurface,
    /// Differences shorter than this are rounding noise: the surface
    /// collapses there. (A real one is about 2e-5 of the surface's size.)
    noise: f64,
}

impl<'a> Normals<'a> {
    /// Those of `surface`.
    pub fn of(surface: &'a NurbsSurface) -> Self {
        let (lo, hi) = surface
            .control_points()
            .iter()
            .fold((Point3::INFINITY, Point3::NEG_INFINITY), |(lo, hi), &p| {
                (lo.min(p), hi.max(p))
            });
        Self {
            surface,
            noise: (hi - lo).length() * 1e-10,
        }
    }

    /// The unit normal at (u, v).
    pub fn at(&self, u: f64, v: f64) -> Point3 {
        let surface = self.surface;
        let ((u0, u1), (v0, v1)) = surface.domain();
        let (hu, hv) = ((u1 - u0) * 1e-5, (v1 - v0) * 1e-5);
        let at = |u: f64, v: f64| surface.point_at(u.clamp(u0, u1), v.clamp(v0, v1));
        let n = |u: f64, v: f64| {
            let du = at(u + hu, v) - at(u - hu, v);
            let dv = at(u, v + hv) - at(u, v - hv);
            if du.length() <= self.noise || dv.length() <= self.noise {
                return None;
            }
            du.cross(dv).try_normalize()
        };
        let inward = |x: f64, lo: f64, hi: f64| x + (0.5 * (lo + hi) - x) * 1e-3;
        n(u, v)
            .or_else(|| n(inward(u, u0, u1), inward(v, v0, v1)))
            .unwrap_or(Point3::Z)
    }
}

/// Whether `p` is inside the polygons, by the even-odd rule.
fn inside(polygons: &[Vec<Point2>], p: Point2) -> bool {
    let mut crossings = 0;
    for polygon in polygons {
        for (k, &a) in polygon.iter().enumerate() {
            let b = polygon[(k + 1) % polygon.len()];
            if (a.y > p.y) != (b.y > p.y) {
                let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
                if x > p.x {
                    crossings += 1;
                }
            }
        }
    }
    crossings % 2 == 1
}

/// The loops of `face` as polygons in (u, v), from their sampled pcurves.
/// Coedges without a pcurve leave their loop out.
fn loop_polygons(topo: &Topo, face: FaceId) -> Vec<Vec<Point2>> {
    loop_polygons_by(topo, face, false)
}

/// As [`loop_polygons`]; `round`: with the points a run that is
/// straight in the face's parameters needs where the surface carries it
/// round (an arc about the centre of a flat face whose parameters run
/// round it: a line in them, and a chord if only its ends are kept).
fn loop_polygons_by(topo: &Topo, face: FaceId, round: bool) -> Vec<Vec<Point2>> {
    let Some(face) = topo.face(face) else {
        return Vec::new();
    };
    let surface = topo.surface(face.surface);
    face.loops
        .iter()
        .filter_map(|&l| {
            let mut polygon: Vec<Point2> = Vec::new();
            for &c in &topo.loop_(l)?.coedges {
                let coedge = topo.coedge(c)?;
                let pcurve = topo.pcurve(coedge.pcurve?)?;
                let (t0, t1) = topo.coedge_range(coedge);
                // Pcurves run along the edge; walk them the loop's way.
                let reversed = matches!(
                    coedge.kind,
                    CoedgeKind::Edge {
                        orientation: Orientation::Reversed,
                        ..
                    }
                );
                let mut points = pcurve.polyline(t0, t1);
                if round {
                    let steps = FINEST * 4;
                    points = points
                        .windows(2)
                        .flat_map(|w| {
                            (0..steps).map(move |k| w[0].lerp(w[1], k as f64 / steps as f64))
                        })
                        .chain(points.last().copied())
                        .collect();
                }
                if let Some(surface) = surface {
                    points = thinned(points, surface);
                }
                if reversed {
                    points.reverse();
                }
                // Each coedge ends where the next starts.
                points.pop();
                polygon.extend(points);
            }
            polygon.dedup_by(|b, a| a.distance_squared(*b) == 0.0);
            let polygon = if round {
                polygon
            } else {
                straightened(polygon)
            };
            (polygon.len() >= 3).then_some(polygon)
        })
        .collect()
}

/// `points` (a run along a face, in its parameters) with only the ones
/// it needs to stay within [`ROUND`] of the run on the surface: a small
/// hole's rim comes sampled in thousands, and each sample is a corner
/// the face's triangles fan out from.
fn thinned(points: Vec<Point2>, surface: &NurbsSurface) -> Vec<Point2> {
    let n = points.len();
    if n <= 3 {
        return points;
    }
    let at: Vec<Point3> = points.iter().map(|p| surface.point_at(p.x, p.y)).collect();
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (pa, pb) = (at[a], at[b]);
        let d = pb - pa;
        let len2 = d.length_squared();
        let mut worst = (0.0f64, a);
        for (k, p) in at.iter().enumerate().take(b).skip(a + 1) {
            let v = *p - pa;
            let off = if len2 > 0.0 {
                (v - d * (v.dot(d) / len2).clamp(0.0, 1.0)).length()
            } else {
                v.length()
            };
            if off > worst.0 {
                worst = (off, k);
            }
        }
        if worst.0 > ROUND {
            keep[worst.1] = true;
            stack.push((a, worst.1));
            stack.push((worst.1, b));
        }
    }
    points
        .into_iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(p))
        .collect()
}

/// `polygon` without the corners that lie on the straight line between
/// their neighbours: a curve that is straight in (u, v) — the edges of a
/// thread's flank, hundreds of thousands of samples long — bounds the
/// same region as its two ends, and the grid cuts it where the surface
/// bends.
fn straightened(polygon: Vec<Point2>) -> Vec<Point2> {
    let n = polygon.len();
    if n < 4 {
        return polygon;
    }
    let (lo, hi) = polygon
        .iter()
        .fold((polygon[0], polygon[0]), |(lo, hi), &p| {
            (lo.min(p), hi.max(p))
        });
    let slack = (hi - lo).length() * 1e-7;
    let mut out: Vec<Point2> = Vec::with_capacity(n);
    for k in 0..n {
        let (b, c) = (polygon[k], polygon[(k + 1) % n]);
        let a = out.last().copied().unwrap_or(polygon[n - 1]);
        let along = c - a;
        // Between its neighbours, and on their line.
        let straight =
            (b - a).perp_dot(along).abs() <= slack * along.length() && (b - a).dot(c - b) > 0.0;
        if !straight {
            out.push(b);
        }
    }
    out
}

/// Twice the signed area of `polygon`: positive when counter-clockwise.
fn area2(polygon: &[Point2]) -> f64 {
    let n = polygon.len();
    (0..n)
        .map(|k| polygon[k].perp_dot(polygon[(k + 1) % n]))
        .sum()
}

/// Whether the open segments `a`–`b` and `c`–`d` cross.
fn crosses(a: Point2, b: Point2, c: Point2, d: Point2) -> bool {
    let side = |p: Point2, q: Point2, r: Point2| (q - p).perp_dot(r - p);
    let (d1, d2) = (side(a, b, c), side(a, b, d));
    let (d3, d4) = (side(c, d, a), side(c, d, b));
    (d1 > 0.0) != (d2 > 0.0)
        && (d3 > 0.0) != (d4 > 0.0)
        && d1 != 0.0
        && d2 != 0.0
        && d3 != 0.0
        && d4 != 0.0
}

/// The corners of a polygon by where they are: a grid over its extent.
struct Grid {
    low: Point2,
    /// Cells per unit along each axis.
    per: Point2,
    counts: [usize; 2],
    cells: Vec<Vec<usize>>,
}

impl Grid {
    fn new(polygon: &[Point2]) -> Self {
        let mut low = Point2::splat(f64::INFINITY);
        let mut high = Point2::splat(f64::NEG_INFINITY);
        for &p in polygon {
            low = low.min(p);
            high = high.max(p);
        }
        let size = (high - low).max(Point2::splat(1e-12));
        // About one corner to a cell, the cells as square as the
        // extent allows.
        let n = polygon.len().max(1) as f64;
        let across = (n * size.x / size.y).sqrt().clamp(1.0, n).round();
        let counts = [across as usize, (n / across).ceil().max(1.0) as usize];
        let per = Point2::new(counts[0] as f64 / size.x, counts[1] as f64 / size.y);
        let mut grid = Self {
            low,
            per,
            counts,
            cells: vec![Vec::new(); counts[0] * counts[1]],
        };
        for (i, &p) in polygon.iter().enumerate() {
            let [x, y] = grid.cell(p);
            grid.cells[y * counts[0] + x].push(i);
        }
        grid
    }

    fn cell(&self, p: Point2) -> [usize; 2] {
        let at = (p - self.low) * self.per;
        [
            (at.x.max(0.0) as usize).min(self.counts[0] - 1),
            (at.y.max(0.0) as usize).min(self.counts[1] - 1),
        ]
    }

    /// Whether `wanted` takes a corner of the cells the triangle lies
    /// over.
    fn any_in(&self, a: Point2, b: Point2, c: Point2, wanted: &dyn Fn(usize) -> bool) -> bool {
        let [x0, y0] = self.cell(a.min(b).min(c));
        let [x1, y1] = self.cell(a.max(b).max(c));
        (y0..=y1).any(|y| {
            (x0..=x1).any(|x| {
                self.cells[y * self.counts[0] + x]
                    .iter()
                    .any(|&i| wanted(i))
            })
        })
    }
}

/// Cuts a counter-clockwise polygon without holes (but maybe with the
/// doubled edges of bridges to former holes) into triangles, ear by ear.
///
/// The corners are kept as a ring; only the corners that turn inwards
/// can lie in an ear, so only they are looked at; and the search for
/// the next ear goes on around the ring from where the last was cut. A long outline (a
/// thread's flank has thousands of corners) is cut in about as many
/// steps as it has corners times those that turn inwards.
fn ears(polygon: &[Point2]) -> Vec<[Point2; 3]> {
    let n = polygon.len();
    let mut out = Vec::new();
    if n < 3 {
        return out;
    }
    let mut before: Vec<usize> = (0..n).map(|k| (k + n - 1) % n).collect();
    let mut after: Vec<usize> = (0..n).map(|k| (k + 1) % n).collect();
    let turn = |before: &[usize], after: &[usize], k: usize| {
        let (a, b, c) = (polygon[before[k]], polygon[k], polygon[after[k]]);
        (b - a).perp_dot(c - b)
    };
    // The corners that do not turn outwards, among those left.
    let mut inward: Vec<bool> = (0..n).map(|k| turn(&before, &after, k) <= 0.0).collect();
    // Every corner in a grid of about as many cells as there are
    // corners: an ear is checked against the corners of the cells it
    // lies over, not against all (a thread's face has tens of thousands,
    // and its ears are small).
    let grid = Grid::new(polygon);
    let mut left = n;
    let mut at = 0;
    let mut tried = 0;
    while left > 3 {
        let (a, b, c) = (polygon[before[at]], polygon[at], polygon[after[at]]);
        let ear = !inward[at]
            // No other corner that turns inwards inside it.
            && !grid.any_in(a, b, c, &|i| {
                let p = polygon[i];
                inward[i]
                    && p != a
                    && p != b
                    && p != c
                    && (b - a).perp_dot(p - a) >= 0.0
                    && (c - b).perp_dot(p - b) >= 0.0
                    && (a - c).perp_dot(p - c) >= 0.0
            });
        let cut = if ear {
            at
        } else if tried >= left {
            // Without an ear (rounding), the flattest corner goes.
            let mut flattest = (f64::INFINITY, at);
            let mut k = at;
            for _ in 0..left {
                let flat = turn(&before, &after, k).abs();
                if flat < flattest.0 {
                    flattest = (flat, k);
                }
                k = after[k];
            }
            flattest.1
        } else {
            tried += 1;
            at = after[at];
            continue;
        };
        let (p, q) = (before[cut], after[cut]);
        if turn(&before, &after, cut) > 0.0 {
            out.push([polygon[p], polygon[cut], polygon[q]]);
        }
        after[p] = q;
        before[q] = p;
        inward[cut] = false;
        left -= 1;
        for k in [p, q] {
            inward[k] = turn(&before, &after, k) <= 0.0;
        }
        // On from the corner after the next: ears cut one beside the
        // other fan out from one corner into slivers as long as the
        // outline, each to be cut again at every step of the grid.
        at = after[q];
        tried = 0;
    }
    let (a, b, c) = (before[at], at, after[at]);
    out.push([polygon[a], polygon[b], polygon[c]]);
    out
}

/// Whether the corner `b` of a counter-clockwise outline, between `a` and
/// `c`, sees `p` on the side of its material. Where a bridge ends, the
/// outline has the corner twice, and each copy sees another side.
fn sees(a: Point2, b: Point2, c: Point2, p: Point2) -> bool {
    let (before, after) = ((b - a).perp_dot(p - b), (c - b).perp_dot(p - b));
    let turn = (b - a).perp_dot(c - b);
    if turn > 0.0 || (turn == 0.0 && (b - a).dot(c - b) > 0.0) {
        before > 0.0 && after > 0.0
    } else {
        before > 0.0 || after > 0.0
    }
}

/// Whether `p` lies on the open segment `a`–`b`, or as good as on it.
fn touches(a: Point2, b: Point2, p: Point2) -> bool {
    let along = b - a;
    let length = along.length();
    let t = (p - a).dot(along);
    let near = 1e-9 * length;
    p != a
        && p != b
        && t > 0.0
        && t < length * length
        && along.perp_dot(p - a).abs() <= near * length
}

/// Cuts the region the rings bound (by the even-odd rule) into triangles,
/// counter-clockwise: triangles that cover just that region. (Checked by
/// their area: where rounding led the cut astray, it is made again with
/// the rings turned a little, and the best is taken.)
fn triangulate(rings: &[Vec<Point2>]) -> Vec<[Point2; 3]> {
    let wanted: f64 = (0..rings.len())
        .map(|i| {
            let around = (0..rings.len())
                .filter(|&j| j != i && inside(std::slice::from_ref(&rings[j]), rings[i][0]))
                .count();
            area2(&rings[i]).abs() * if around % 2 == 1 { -1.0 } else { 1.0 }
        })
        .sum();
    let whole: f64 = rings.iter().map(|ring| area2(ring).abs()).sum();
    let mut best: Option<(f64, Vec<[Point2; 3]>)> = None;
    for turn in [0.0f64, 0.41, 1.13, 2.3] {
        let (sin, cos) = libm::sincos(turn);
        let turned =
            |p: Point2, sin: f64| Point2::new(p.x * cos - p.y * sin, p.x * sin + p.y * cos);
        let triangles = if turn == 0.0 {
            cut_open(rings)
        } else {
            let rings: Vec<Vec<Point2>> = rings
                .iter()
                .map(|ring| ring.iter().map(|p| turned(*p, sin)).collect())
                .collect();
            cut_open(&rings)
                .into_iter()
                .map(|t| t.map(|p| turned(p, -sin)))
                .collect()
        };
        let area: f64 = triangles
            .iter()
            .map(|[a, b, c]| (*b - *a).perp_dot(*c - *a))
            .sum();
        let off = (area - wanted).abs();
        if best.as_ref().is_none_or(|(least, _)| off < *least) {
            best = Some((off, triangles));
        }
        if off <= 1e-9 * whole {
            break;
        }
    }
    best.map_or_else(Vec::new, |(_, triangles)| triangles)
}

/// The rings cut into triangles: each hole joined to the outline round it,
/// and the outline cut ear by ear.
fn cut_open(rings: &[Vec<Point2>]) -> Vec<[Point2; 3]> {
    // A ring inside an even number of others bounds material from
    // outside; inside an odd number, it is a hole of the smallest
    // around it.
    let depth: Vec<Vec<usize>> = (0..rings.len())
        .map(|i| {
            (0..rings.len())
                .filter(|&j| j != i && inside(std::slice::from_ref(&rings[j]), rings[i][0]))
                .collect()
        })
        .collect();
    let mut out = Vec::new();
    for (i, ring) in rings.iter().enumerate() {
        if depth[i].len() % 2 == 1 {
            continue;
        }
        let mut outer = ring.clone();
        if area2(&outer) < 0.0 {
            outer.reverse();
        }
        let mut holes: Vec<Vec<Point2>> = (0..rings.len())
            .filter(|&j| depth[j].len() == depth[i].len() + 1 && depth[j].contains(&i))
            .map(|j| {
                let mut hole = rings[j].clone();
                if area2(&hole) > 0.0 {
                    hole.reverse();
                }
                hole
            })
            .collect();
        // Each hole is joined to the outline by a bridge: there and back
        // along one segment that crosses nothing. Rightmost holes first.
        let rightmost = |hole: &Vec<Point2>| hole.iter().map(|p| p.x).fold(f64::MIN, f64::max);
        holes.sort_by(|a, b| rightmost(b).total_cmp(&rightmost(a)));
        for h in 0..holes.len() {
            let hole = &holes[h];
            let start = (0..hole.len())
                .max_by(|&a, &b| hole[a].x.total_cmp(&hole[b].x))
                .unwrap_or(0);
            let from = hole[start];
            let blocked = |to: Point2| {
                let ring_blocks = |ring: &[Point2]| {
                    (0..ring.len()).any(|k| {
                        crosses(from, to, ring[k], ring[(k + 1) % ring.len()])
                            || touches(from, to, ring[k])
                    })
                };
                ring_blocks(&outer) || holes[h..].iter().any(|r| ring_blocks(r))
            };
            let mut order: Vec<usize> = (0..outer.len()).collect();
            order.sort_by(|&a, &b| {
                outer[a]
                    .distance_squared(from)
                    .total_cmp(&outer[b].distance_squared(from))
            });
            let to = order
                .iter()
                .copied()
                .find(|&k| {
                    let n = outer.len();
                    sees(outer[(k + n - 1) % n], outer[k], outer[(k + 1) % n], from)
                        && !blocked(outer[k])
                })
                .unwrap_or(order[0]);
            let mut joined = outer[..=to].to_vec();
            joined.extend((0..=hole.len()).map(|k| hole[(start + k) % hole.len()]));
            joined.extend_from_slice(&outer[to..]);
            outer = joined;
        }
        out.extend(ears(&outer));
    }
    out
}

/// The part of the convex polygon `polygon` where `axis` (0 for u, 1 for
/// v) is at least `lo` and at most `hi`.
fn strip(polygon: &[Point2], axis: usize, lo: f64, hi: f64) -> Vec<Point2> {
    let clip = |polygon: &[Point2], bound: f64, keep_above: bool| {
        let mut out = Vec::new();
        for (k, &a) in polygon.iter().enumerate() {
            let b = polygon[(k + 1) % polygon.len()];
            let (xa, xb) = (a[axis], b[axis]);
            let (ia, ib) = (
                (xa >= bound) == keep_above || xa == bound,
                (xb >= bound) == keep_above || xb == bound,
            );
            if ia {
                out.push(a);
            }
            if ia != ib {
                out.push(a + (b - a) * ((bound - xa) / (xb - xa)));
            }
        }
        out
    };
    clip(&clip(polygon, lo, true), hi, false)
}

/// Cuts `triangles` along the lines where `axis` takes one of `values`
/// (ascending), so no triangle spans more than one step.
fn slice(triangles: Vec<[Point2; 3]>, axis: usize, values: &[f64]) -> Vec<[Point2; 3]> {
    if values.len() <= 2 {
        return triangles;
    }
    let mut out = Vec::new();
    for triangle in triangles {
        let lo = triangle.iter().map(|p| p[axis]).fold(f64::MAX, f64::min);
        let hi = triangle.iter().map(|p| p[axis]).fold(f64::MIN, f64::max);
        // (Only the steps the triangle reaches into.)
        let first = values.partition_point(|v| *v <= lo).saturating_sub(1);
        for pair in values[first..].windows(2) {
            if pair[0] >= hi {
                break;
            }
            if pair[1] <= lo {
                continue;
            }
            let piece = strip(&triangle, axis, pair[0], pair[1]);
            for k in 1..piece.len().saturating_sub(1) {
                out.push([piece[0], piece[k], piece[k + 1]]);
            }
        }
    }
    out
}

/// The faces of a topology, to sample: each as finely as it needs on a
/// part of that size, and made once — kept by what the face is made of,
/// so the same face in another world (the bodies a step did not touch,
/// an imported model while a fillet beside it is edited) is not sampled
/// again.
#[derive(Debug, Clone, Copy)]
pub struct Faces<'a> {
    topo: &'a Topo,
    /// The size of the part: a power of two at most as large as it is.
    /// (So that a face is as it was after a change that makes the part a
    /// little larger or smaller.)
    size: i32,
}

impl<'a> Faces<'a> {
    /// Those of `topo`. (Looks at all of it, to know its size: made once
    /// for all the faces that are asked for.)
    pub fn of(topo: &'a Topo) -> Self {
        let (mut lo, mut hi) = (
            Point3::splat(f64::INFINITY),
            Point3::splat(f64::NEG_INFINITY),
        );
        let mut take = |p: Point3| {
            lo = lo.min(p);
            hi = hi.max(p);
        };
        for (_, vertex) in topo.vertices().iter() {
            take(vertex.point);
        }
        for (_, edge) in topo.edges().iter() {
            if let Some(curve) = topo.curve(edge.curve) {
                take(curve.point_at((edge.t0 + edge.t1) / 2.0));
            }
        }
        let size = lo.distance(hi);
        let size = if size.is_finite() && size > 0.0 {
            libm::floor(libm::log2(size)) as i32
        } else {
            i32::MIN
        };
        Self { topo, size }
    }

    /// The mesh of the face `id`.
    pub fn face(&self, id: FaceId) -> Option<Arc<FaceMesh>> {
        self.kept(id, 1, 1)
    }

    /// As [`face`](Self::face), `fine` times as finely where it bends (1
    /// as usual; more for a zebra analysis looked at closely, whose
    /// stripes follow the normals from corner to corner of each
    /// triangle).
    pub fn fine(&self, id: FaceId, fine: usize) -> Option<Arc<FaceMesh>> {
        self.kept(id, 1, fine)
    }

    /// As [`face`](Self::face), `coarse` times as coarsely where it
    /// turns: for a picture of so many faces — a whole machine — that
    /// the fine triangles of all of them would not fit in memory.
    pub fn coarse(&self, id: FaceId, coarse: usize) -> Option<Arc<FaceMesh>> {
        self.kept(id, coarse, 1)
    }

    /// The face's mesh, `coarse` times as coarse and `fine` times as
    /// fine, made once.
    fn kept(&self, id: FaceId, coarse: usize, fine: usize) -> Option<Arc<FaceMesh>> {
        // (No more than some millions of triangles are held: each is 144
        // bytes, and a big assembly's drawing holds as many again of its
        // own.)
        static KEPT: Mutex<Option<Keep<u128, FaceMesh>>> = Mutex::new(None);
        const MOST: usize = 5_000_000;
        let (coarse, fine) = (coarse.max(1), fine.max(1));
        let size = u128::from(self.size.cast_unsigned()) << 32;
        let key =
            made_of(self.topo, id)? ^ ((coarse as u128 - 1) | ((fine as u128 - 1) << 16) | size);
        {
            let mut kept = held(&KEPT);
            if let Some(mesh) = kept.get_or_insert_default().get(&key) {
                return Some(mesh);
            }
        }
        let part = if self.size == i32::MIN {
            0.0
        } else {
            libm::exp2(f64::from(self.size))
        };
        let mesh = Arc::new(sample(self.topo, id, (coarse, fine), part)?);
        let mut kept = held(&KEPT);
        let weight = mesh.triangles.len();
        Some(kept.get_or_insert_default().put(key, mesh, weight, MOST))
    }
}

/// The mesh of the one face `id` of `topo`. (Of many of them:
/// [`Faces::of`] it once.)
pub fn face(topo: &Topo, id: FaceId) -> Option<Arc<FaceMesh>> {
    Faces::of(topo).face(id)
}

/// What `face` of `topo` is made of, hashed: its surface and the curves
/// of its loops, with the stretch of each that is walked and which way.
fn made_of(topo: &Topo, id: FaceId) -> Option<u128> {
    use std::hash::{Hash, Hasher};
    let face = topo.face(id)?;
    let surface = topo.surface(face.surface)?;
    let hash = |seed: u8| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        seed.hash(&mut h);
        let floats = |h: &mut std::collections::hash_map::DefaultHasher, xs: &[f64]| {
            xs.len().hash(h);
            for x in xs {
                x.to_bits().hash(h);
            }
        };
        surface.degrees().hash(&mut h);
        surface.counts().hash(&mut h);
        let (ku, kv) = surface.knots();
        floats(&mut h, ku);
        floats(&mut h, kv);
        floats(&mut h, surface.weights());
        for p in surface.control_points() {
            floats(&mut h, &p.to_array());
        }
        for &l in &face.loops {
            let Some(lp) = topo.loop_(l) else {
                continue;
            };
            lp.coedges.len().hash(&mut h);
            for &c in &lp.coedges {
                let Some(coedge) = topo.coedge(c) else {
                    continue;
                };
                let (t0, t1) = topo.coedge_range(coedge);
                floats(&mut h, &[t0, t1]);
                matches!(
                    coedge.kind,
                    CoedgeKind::Edge {
                        orientation: Orientation::Reversed,
                        ..
                    }
                )
                .hash(&mut h);
                if let Some(pcurve) = coedge.pcurve.and_then(|p| topo.pcurve(p)) {
                    pcurve.degree().hash(&mut h);
                    floats(&mut h, pcurve.knots());
                    floats(&mut h, pcurve.weights());
                    for p in pcurve.control_points() {
                        floats(&mut h, &p.to_array());
                    }
                }
            }
        }
        h.finish()
    };
    Some((u128::from(hash(1)) << 64) | u128::from(hash(2)))
}

fn sample(topo: &Topo, id: FaceId, (coarse, fine): (usize, usize), part: f64) -> Option<FaceMesh> {
    let face = topo.face(id)?;
    let surface = topo.surface(face.surface)?;
    let (us, vs) = (
        samples_by(surface, false, coarse, fine, part),
        samples_by(surface, true, coarse, fine, part),
    );
    let mut rings = loop_polygons(topo, id);
    if rings.is_empty() {
        let ((u0, u1), (v0, v1)) = surface.domain();
        rings.push(vec![
            Point2::new(u0, v0),
            Point2::new(u1, v0),
            Point2::new(u1, v1),
            Point2::new(u0, v1),
        ]);
    }
    let normals_of = Normals::of(surface);
    // A flat face is cut into triangles where it lies, not on its
    // parameters' grid: its outline's points are all it needs, however
    // its parameters run (a ring's round its centre). (On the grid, a
    // flat ring with holes in it came to half a million triangles.)
    if let Some(mesh) = flat_face(surface, &normals_of, &rings) {
        // (One whose parameters are not straight across it — a turned
        // part's end, round its axis — has arcs that are lines in them:
        // its outline with the points those need.)
        if surface.degrees() != (1, 1) {
            let round = loop_polygons_by(topo, id, true);
            if let Some(mesh) = flat_face(surface, &normals_of, &round) {
                return Some(mesh);
            }
        }
        return Some(mesh);
    }
    // (Triangles as near even as they can be, in the surface's own
    // lengths: ears cut one after another are long slivers across the
    // face, and the grid cuts each of those again at every step.)
    let ((u0, u1), (v0, v1)) = surface.domain();
    let (_, d_u, d_v) = surface.derivatives_at((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let scale = Point2::new(d_u.length().max(1e-9), d_v.length().max(1e-9));
    let even = flipped(triangulate(&rings), scale);
    let flat = slice(slice(even, 0, &us), 1, &vs);
    let mut triangles = Vec::new();
    // A corner of the grid is a corner of some six triangles: where it
    // is and its normal are worked out once.
    let mut corners_at: HashMap<[u64; 2], (Point3, Point3)> = HashMap::new();
    let mut corner = |c: Point2| {
        *corners_at
            .entry([c.x.to_bits(), c.y.to_bits()])
            .or_insert_with(|| (surface.point_at(c.x, c.y), normals_of.at(c.x, c.y)))
    };
    for corners in flat {
        workpiece_core::cancel::checkpoint();
        let at = corners.map(&mut corner);
        let positions = at.map(|c| c.0);
        let [a, b, c] = positions;
        if (b - a).cross(c - a).length_squared() <= f64::EPSILON * f64::EPSILON {
            continue;
        }
        triangles.push((positions, at.map(|c| c.1)));
    }
    Some(FaceMesh { triangles })
}

/// `triangles` (of one polygon) with the edges between them flipped
/// until none has a corner of its neighbour inside its circle (where its
/// corners are measured `scale` apart: a step of a parameter, how long it
/// runs on the surface): Delaunay's, the outline kept.
fn flipped(mut triangles: Vec<[Point2; 3]>, scale: Point2) -> Vec<[Point2; 3]> {
    use std::collections::HashMap;
    let key = |p: Point2| [p.x.to_bits(), p.y.to_bits()];
    let at = |p: Point2| Point2::new(p.x * scale.x, p.y * scale.y);
    // Each edge, by its corners in order: the triangle it is of (each
    // triangle's edges run around it the same way).
    let mut edges: HashMap<([u64; 2], [u64; 2]), usize> =
        HashMap::with_capacity(triangles.len() * 3);
    for (k, t) in triangles.iter().enumerate() {
        for e in 0..3 {
            edges.insert((key(t[e]), key(t[(e + 1) % 3])), k);
        }
    }
    let in_circle = |a: Point2, b: Point2, c: Point2, d: Point2| {
        let (a, b, c) = (at(a) - at(d), at(b) - at(d), at(c) - at(d));
        let det = (a.x * a.x + a.y * a.y) * b.perp_dot(c) - (b.x * b.x + b.y * b.y) * a.perp_dot(c)
            + (c.x * c.x + c.y * c.y) * a.perp_dot(b);
        let size = a
            .length_squared()
            .max(b.length_squared())
            .max(c.length_squared());
        det > 1e-12 * size * size
    };
    let mut queue: Vec<usize> = (0..triangles.len()).collect();
    let mut rounds = 0;
    while let Some(k) = queue.pop() {
        rounds += 1;
        if rounds > 400 * triangles.len() + 10_000 {
            break;
        }
        for e in 0..3 {
            let t = triangles[k];
            let (a, b, c) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            // (The neighbour across a–b runs it b–a.)
            let Some(&j) = edges.get(&(key(b), key(a))) else {
                continue;
            };
            if j == k {
                continue;
            }
            let u = triangles[j];
            let Some(d) = u
                .iter()
                .copied()
                .find(|p| key(*p) != key(a) && key(*p) != key(b))
            else {
                continue;
            };
            // (Ccw: the triangles' own turn, whichever it is.)
            let turn = (b - a).perp_dot(c - a).signum();
            if turn == 0.0
                || !in_circle(
                    if turn > 0.0 { a } else { b },
                    if turn > 0.0 { b } else { a },
                    c,
                    d,
                )
            {
                continue;
            }
            // (Only where the four make a convex corner both ways.)
            let side = |p: Point2, q: Point2, r: Point2| (q - p).perp_dot(r - p) * turn;
            if side(c, d, a) >= 0.0 || side(c, d, b) <= 0.0 {
                continue;
            }
            for t in [triangles[k], triangles[j]] {
                for e in 0..3 {
                    edges.remove(&(key(t[e]), key(t[(e + 1) % 3])));
                }
            }
            triangles[k] = [a, d, c];
            triangles[j] = [d, b, c];
            for (n, t) in [(k, triangles[k]), (j, triangles[j])] {
                for e in 0..3 {
                    edges.insert((key(t[e]), key(t[(e + 1) % 3])), n);
                }
            }
            queue.push(k);
            queue.push(j);
            break;
        }
    }
    triangles
}

/// A flat face's triangles, cut in its own plane from its outline
/// `rings` (in its parameters): none, for a face that is not flat.
fn flat_face(
    surface: &NurbsSurface,
    normals_of: &Normals<'_>,
    rings: &[Vec<Point2>],
) -> Option<FaceMesh> {
    let ((u0, u1), (v0, v1)) = surface.domain();
    let at = |f: f64, g: f64| (u0 + (u1 - u0) * f, v0 + (v1 - v0) * g);
    let (um, vm) = at(0.37, 0.41);
    let n = normals_of.at(um, vm).normalize_or_zero();
    if n == Point3::ZERO {
        return None;
    }
    let o = surface.point_at(um, vm);
    let (lo, hi) = surface.control_points().iter().fold(
        (
            Point3::splat(f64::INFINITY),
            Point3::splat(f64::NEG_INFINITY),
        ),
        |(lo, hi), p| (lo.min(*p), hi.max(*p)),
    );
    let size = (hi - lo).length().max(1e-9);
    // (Flat: every control point on its plane, the normal the same
    // everywhere it is defined.)
    if surface
        .control_points()
        .iter()
        .any(|p| (*p - o).dot(n).abs() > 1e-9 * size.max(1.0))
    {
        return None;
    }
    for f in [0.05, 0.3, 0.6, 0.95] {
        for g in [0.05, 0.3, 0.6, 0.95] {
            let (u, v) = at(f, g);
            let m = normals_of.at(u, v).normalize_or_zero();
            if m != Point3::ZERO && m.dot(n) < 1.0 - 1e-9 {
                return None;
            }
        }
    }
    let e1 = n.any_orthonormal_vector();
    let e2 = n.cross(e1);
    // (Where the parameters collapse — a disc's middle, its pole — many
    // of them are one point: it is kept once.)
    let close = 1e-9 * size.max(1.0);
    let flat: Vec<Vec<Point2>> = rings
        .iter()
        .map(|ring| {
            let mut out: Vec<Point2> = Vec::with_capacity(ring.len());
            for q in ring {
                let p = surface.point_at(q.x, q.y) - o;
                let q = Point2::new(p.dot(e1), p.dot(e2));
                if out
                    .last()
                    .is_none_or(|l: &Point2| (*l - q).length() > close)
                {
                    out.push(q);
                }
            }
            while out.len() > 1 && (out[0] - out[out.len() - 1]).length() <= close {
                out.pop();
            }
            out
        })
        .filter(|ring| ring.len() >= 3)
        .collect();
    if flat.is_empty() {
        return None;
    }
    let triangles: Vec<_> = triangulate(&flat)
        .into_iter()
        .filter_map(|t| {
            let positions = t.map(|q| o + e1 * q.x + e2 * q.y);
            let [a, b, c] = positions;
            ((b - a).cross(c - a).length_squared() > f64::EPSILON * f64::EPSILON)
                .then_some((positions, [n; 3]))
        })
        .collect();
    (!triangles.is_empty()).then_some(FaceMesh { triangles })
}

/// The volume the sampled faces of `body` enclose: as exact as its
/// triangles are flat.
pub fn volume(topo: &Topo, body: BodyId) -> f64 {
    let Some(source) = topo.body(body) else {
        return 0.0;
    };
    let uses = source
        .lumps
        .iter()
        .filter_map(|&l| topo.lump(l))
        .flat_map(|l| &l.shells)
        .filter_map(|&s| topo.shell(s))
        .flat_map(|s| &s.faces);
    let faces = Faces::of(topo);
    let mut total = 0.0;
    for face_use in uses {
        let Some(mesh) = faces.face(face_use.face) else {
            continue;
        };
        let sign = match face_use.orientation {
            Orientation::Forward => 1.0,
            Orientation::Reversed => -1.0,
        };
        for ([a, b, c], _) in mesh.triangles.iter().copied() {
            total += sign * a.dot(b.cross(c)) / 6.0;
        }
    }
    total
}

/// The solid bodies of `topo`, each by name with its sampled faces'
/// triangles, wound to face out of it.
pub(crate) fn solids(topo: &Topo) -> Vec<(String, Vec<[Point3; 3]>)> {
    let faces = Faces::of(topo);
    let mut all = Vec::new();
    for (id, body) in topo.bodies().iter() {
        if body.kind != workpiece_core::world::topo::BodyKind::Solid {
            continue;
        }
        let mut triangles = Vec::new();
        let uses = body
            .lumps
            .iter()
            .filter_map(|&l| topo.lump(l))
            .flat_map(|l| &l.shells)
            .filter_map(|&s| topo.shell(s))
            .flat_map(|s| &s.faces);
        for face_use in uses {
            let Some(mesh) = faces.face(face_use.face) else {
                continue;
            };
            let forward = matches!(face_use.orientation, Orientation::Forward);
            for ([a, b, c], _) in mesh.triangles.iter().copied() {
                triangles.push(if forward { [a, b, c] } else { [a, c, b] });
            }
        }
        all.push((topo.name_of(id).unwrap_or("body").to_owned(), triangles));
    }
    all
}

/// The check sum a zip file wants of `bytes`.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (!(crc & 1)).wrapping_add(1));
        }
    }
    !crc
}

/// A zip file of `files` (each a name and its bytes), stored as they
/// are.
pub(crate) fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut directory: Vec<u8> = Vec::new();
    for (name, bytes) in files {
        let (at, sum, size) = (out.len() as u32, crc32(bytes), bytes.len() as u32);
        // Version, flags, method (stored), time, date; then the sums.
        let mut about: Vec<u8> = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
        about.extend(sum.to_le_bytes());
        about.extend(size.to_le_bytes());
        about.extend(size.to_le_bytes());
        about.extend((name.len() as u16).to_le_bytes());
        about.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&about);
        out.extend(name.as_bytes());
        out.extend(bytes);
        directory.extend(b"PK\x01\x02");
        directory.extend([20, 0]);
        directory.extend(&about);
        directory.extend([0_u8; 10]);
        directory.extend(at.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let (at, size) = (out.len() as u32, directory.len() as u32);
    out.extend(directory);
    out.extend(b"PK\x05\x06");
    out.extend([0_u8; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// The solid bodies of `topo` as a 3MF file, its numbers in `unit`: each an
/// object of its own, a mesh of its sampled faces' triangles sharing
/// their corners.
pub fn three_mf(topo: &Topo, unit: workpiece_core::Unit) -> Vec<u8> {
    use std::fmt::Write;
    let unit = match unit {
        workpiece_core::Unit::Millimetre => "millimeter",
        workpiece_core::Unit::Centimetre => "centimeter",
        workpiece_core::Unit::Metre => "meter",
        workpiece_core::Unit::Inch => "inch",
    };
    let mut model = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"{unit}\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n <resources>\n",
    );
    let bodies = solids(topo);
    for (k, (name, triangles)) in bodies.iter().enumerate() {
        // Corners that are one place are one vertex: by their numbers
        // as they are written.
        let mut index = std::collections::HashMap::new();
        let mut vertices = String::new();
        let mut faces = String::new();
        for triangle in triangles {
            let ids = triangle.map(|p| {
                let key = format!("x=\"{:.6}\" y=\"{:.6}\" z=\"{:.6}\"", p.x, p.y, p.z);
                let next = index.len();
                *index.entry(key.clone()).or_insert_with(|| {
                    let _ = writeln!(vertices, "     <vertex {key}/>");
                    next
                })
            });
            if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
                let _ = writeln!(
                    faces,
                    "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>",
                    ids[0], ids[1], ids[2]
                );
            }
        }
        let name = name
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;");
        let _ = write!(
            model,
            "  <object id=\"{}\" type=\"model\" name=\"{name}\">\n   <mesh>\n    <vertices>\n{vertices}    </vertices>\n    <triangles>\n{faces}    </triangles>\n   </mesh>\n  </object>\n",
            k + 1
        );
    }
    model.push_str(" </resources>\n <build>\n");
    for k in 0..bodies.len() {
        let _ = writeln!(model, "  <item objectid=\"{}\"/>", k + 1);
    }
    model.push_str(" </build>\n</model>\n");
    let types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>\n";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>\n";
    zip(&[
        ("[Content_Types].xml", types.into()),
        ("_rels/.rels", rels.into()),
        ("3D/3dmodel.model", model.into_bytes()),
    ])
}

/// The solid bodies of `topo` as a binary STL file: their sampled
/// faces' triangles, each wound to face out of its body.
pub fn stl(topo: &Topo) -> Vec<u8> {
    let triangles: Vec<[Point3; 3]> = solids(topo).into_iter().flat_map(|(_, t)| t).collect();
    let mut out = vec![0_u8; 80];
    out[..13].copy_from_slice(b"workpiece stl");
    out.extend((triangles.len() as u32).to_le_bytes());
    for [a, b, c] in triangles {
        let normal = (b - a).cross(c - a).normalize_or_zero();
        for p in [normal, a, b, c] {
            for x in p.to_array() {
                out.extend((x as f32).to_le_bytes());
            }
        }
        out.extend(0_u16.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {

    #[test]
    fn ears_are_flipped_to_even_triangles() {
        // A long strip with many corners along both long sides: ears cut
        // one after another fan across it; flipped, each triangle spans
        // a short stretch.
        let mut ring = Vec::new();
        for k in 0..=100 {
            ring.push(Point2::new(k as f64, 0.0));
        }
        for k in (0..=100).rev() {
            ring.push(Point2::new(k as f64 + 0.5, 1.0));
        }
        let ears = triangulate(&[ring]);
        let span = |ts: &[[Point2; 3]]| {
            ts.iter()
                .map(|t| {
                    t.iter().map(|p| p.x).fold(f64::MIN, f64::max)
                        - t.iter().map(|p| p.x).fold(f64::MAX, f64::min)
                })
                .fold(0.0, f64::max)
        };
        let even = flipped(ears.clone(), Point2::ONE);
        assert_eq!(even.len(), ears.len());
        assert!(
            span(&even) < 2.0,
            "widest {} (ears {})",
            span(&even),
            span(&ears)
        );
    }

    use super::*;

    #[test]
    fn a_small_face_of_a_large_part_is_drawn_in_few_steps() -> anyhow::Result<()> {
        // A gently bent sheet of 100 mm (a rise of 2): on its own, and
        // one of the many such faces a free form of 3 m is made of.
        let mut points = Vec::new();
        for (x, z) in [(0.0, 0.0), (50.0, 4.0), (100.0, 0.0)] {
            for y in [0.0, 100.0] {
                points.push(Point3::new(x, y, z));
            }
        }
        let surface = NurbsSurface::new(
            2,
            1,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![0.0, 0.0, 1.0, 1.0],
            3,
            2,
            points,
            None,
        )?;
        let steps = |part: f64| samples_by(&surface, false, 1, 1, part).len() - 1;
        assert!(steps(0.0) >= FINEST, "{}", steps(0.0));
        assert!(
            (2..=FINEST / 2).contains(&steps(3000.0)),
            "{}",
            steps(3000.0)
        );
        // (A part no larger than the face changes nothing.)
        assert_eq!(steps(0.0), steps(100.0));
        Ok(())
    }

    #[test]
    fn samples_cover_each_span_as_it_turns() -> anyhow::Result<()> {
        // Half a cylinder: two quarter turns around, straight along. (As
        // big as a part's: a small round needs fewer steps, see `ROUND`.)
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let around = [
            (1.0, 0.0, 1.0),
            (1.0, 1.0, w),
            (0.0, 1.0, 1.0),
            (-1.0, 1.0, w),
            (-1.0, 0.0, 1.0),
        ];
        let (mut points, mut weights) = (Vec::new(), Vec::new());
        for (x, y, weight) in around {
            for z in [0.0, 2.0] {
                points.push(Point3::new(50.0 * x, 50.0 * y, z));
                weights.push(weight);
            }
        }
        let surface = NurbsSurface::new(
            2,
            1,
            vec![0.0, 0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.0],
            vec![0.0, 0.0, 1.0, 1.0],
            5,
            2,
            points,
            Some(weights),
        )?;
        assert_eq!(samples(&surface, true), [0.0, 1.0]);
        let round = samples(&surface, false);
        assert_eq!(round.len(), 2 * FINEST + 1);
        assert_eq!(round.first(), Some(&0.0));
        assert_eq!(round.last(), Some(&1.0));
        // A blade twisted 40° between two straight sections (a bilinear
        // patch: its lines both ways run straight) is sampled across and
        // along as its normal turns — not at its corners only, as if
        // flat, which drew its outline wrong (the axial fan's blades).
        let (c, s) = (libm::cos(40f64.to_radians()), libm::sin(40f64.to_radians()));
        let twisted = NurbsSurface::new(
            1,
            1,
            vec![0.0, 0.0, 1.0, 1.0],
            vec![0.0, 0.0, 1.0, 1.0],
            2,
            2,
            vec![
                Point3::new(-1.0, 0.0, 0.0),
                Point3::new(-c, -s, 4.0),
                Point3::new(1.0, 0.0, 0.0),
                Point3::new(c, s, 4.0),
            ],
            None,
        )?;
        for along_v in [false, true] {
            let steps = samples(&twisted, along_v).len() - 1;
            assert!((2..=FINEST).contains(&steps), "{steps} steps");
        }
        // A flat patch is still its corners.
        let flat = NurbsSurface::new(
            1,
            1,
            vec![0.0, 0.0, 1.0, 1.0],
            vec![0.0, 0.0, 1.0, 1.0],
            2,
            2,
            [[-1.0, 0.0], [-1.0, 4.0], [1.0, 0.0], [1.0, 4.0]]
                .map(|[x, z]| Point3::new(x, 0.0, z))
                .to_vec(),
            None,
        )?;
        assert_eq!(samples(&flat, false), [0.0, 1.0]);
        assert_eq!(samples(&flat, true), [0.0, 1.0]);
        Ok(())
    }

    #[test]
    fn regions_with_holes_are_cut_into_triangles_of_their_area() {
        let square = |lo: f64, hi: f64| {
            vec![
                Point2::new(lo, lo),
                Point2::new(hi, lo),
                Point2::new(hi, hi),
                Point2::new(lo, hi),
            ]
        };
        let area = |triangles: &[[Point2; 3]]| -> f64 {
            triangles
                .iter()
                .map(|[a, b, c]| (*b - *a).perp_dot(*c - *a) / 2.0)
                .sum()
        };
        // A square with two holes, one of them the other way around.
        let mut second = square(0.6, 0.8);
        second.reverse();
        let rings = [square(0.0, 1.0), square(0.2, 0.4), second];
        let triangles = triangulate(&rings);
        assert!((area(&triangles) - (1.0 - 0.04 - 0.04)).abs() < 1e-12);
        // A rounded plate with a window and a small round hole on the
        // window's middle line: two bridges that end at one corner, each on
        // its own side (the hole was filled, and a corner of the window).
        let arc = |x: f64, y: f64, r: f64, from: f64, to: f64, n: usize| {
            (0..n).map(move |k| {
                let t = from + (to - from) * k as f64 / n as f64;
                Point2::new(x + r * libm::cos(t), y + r * libm::sin(t))
            })
        };
        use std::f64::consts::{FRAC_PI_2, PI, TAU};
        for high in [36.0, 50.0, 60.0, 72.0] {
            for dot in [-14.75, -20.0, 20.0] {
                let (w, h) = (25.0, high / 2.0 - 5.0);
                let mut plate: Vec<Point2> = Vec::new();
                for (k, (x, y)) in [(w, h), (-w, h), (-w, -h), (w, -h)].into_iter().enumerate() {
                    let from = FRAC_PI_2 * k as f64;
                    plate.extend(arc(x - 9.0, y, 5.0, from, from + FRAC_PI_2, 12));
                    plate.push(Point2::new(
                        x - 9.0 + 5.0 * libm::cos(from + FRAC_PI_2),
                        y + 5.0 * libm::sin(from + FRAC_PI_2),
                    ));
                }
                let window = vec![
                    Point2::new(-12.3, -6.8),
                    Point2::new(17.3, -6.8),
                    Point2::new(17.3, 6.8),
                    Point2::new(-12.3, 6.8),
                ];
                let hole: Vec<Point2> = arc(dot, 0.0, 1.0, PI, PI + TAU, 24).collect();
                let rings = [plate, window, hole];
                let [a, b, c] = [0, 1, 2].map(|k| area2(&rings[k]).abs() / 2.0);
                let triangles = cut_open(&rings);
                assert!(
                    (area(&triangles) - (a - b - c)).abs() < 1e-9,
                    "{high} high, the hole at {dot}: {} for {}",
                    area(&triangles),
                    a - b - c
                );
            }
        }
        let triangles = triangulate(&rings);
        // Cutting along a grid keeps the area and the turning sense.
        let cut = slice(triangles, 0, &[0.0, 0.25, 0.5, 0.75, 1.0]);
        assert!((area(&cut) - 0.92).abs() < 1e-12);
        assert!(
            cut.iter()
                .all(|[a, b, c]| (*b - *a).perp_dot(*c - *a) > 0.0)
        );
        assert!(cut.iter().all(|t| {
            let lo = t.iter().map(|p| p.x).fold(f64::MAX, f64::min);
            let hi = t.iter().map(|p| p.x).fold(f64::MIN, f64::max);
            hi - lo <= 0.25 + 1e-12
        }));
    }

    #[test]
    fn even_odd_trims_holes() {
        let square = |lo: f64, hi: f64| {
            vec![
                Point2::new(lo, lo),
                Point2::new(hi, lo),
                Point2::new(hi, hi),
                Point2::new(lo, hi),
            ]
        };
        let polygons = [square(0.0, 1.0), square(0.4, 0.6)];
        assert!(inside(&polygons, Point2::new(0.2, 0.2)));
        assert!(!inside(&polygons, Point2::new(0.5, 0.5)));
        assert!(!inside(&polygons, Point2::new(1.5, 0.5)));
    }

    #[test]
    fn zip_files_hold_what_is_put_in_them() {
        // (The check sum of "123456789" is the one everybody quotes.)
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let file = zip(&[("a.txt", b"hello".to_vec()), ("b/c.txt", b"more".to_vec())]);
        assert!(file.starts_with(b"PK\x03\x04"));
        // Its end tells of two files and where their directory is.
        let end = &file[file.len() - 22..];
        assert_eq!(&end[..4], b"PK\x05\x06");
        assert_eq!(u16::from_le_bytes([end[10], end[11]]), 2);
        let at = u32::from_le_bytes([end[16], end[17], end[18], end[19]]) as usize;
        assert_eq!(&file[at..at + 4], b"PK\x01\x02");
        let model = three_mf(&Topo::new(), workpiece_core::Unit::Inch);
        assert!(model.windows(16).any(|w| w == b"3D/3dmodel.model"));
    }
}
