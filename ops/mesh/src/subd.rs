//! Subdivision: the smooth surface a mesh controls. One step of
//! Catmull and Clark's rule makes a finer mesh of quads; the surface
//! the steps go towards is given as one bicubic patch for each quad
//! (after Loop and Schaefer): the very surface where four quads meet
//! at every corner, and close to it around the points where they do
//! not.
//!
//! Creased edges and the rim of an open mesh stay sharp: along them
//! the surface ends in the curve their points control, and a point
//! where more than two of them meet is a corner. An edge creased less
//! than all the way (after DeRose, Kass and Truong) stays sharp for the
//! first steps only and is smooth from then on: it ends in a round, the
//! narrower the more it is creased.

use std::collections::{BTreeMap, BTreeSet};

use workpiece_core::math::Point3;

use crate::face::Face;
use crate::poly::{Edge, Poly, edge};

/// The largest weight short of a sharp edge: three steps of subdivision
/// stay sharp, and the round is an eighth as wide as with no crease.
/// (Narrower ones take many small faces, and are soon bent more tightly
/// than a wall inside them is thick.)
const MOST: f64 = 1.0 - 1.0 / 8.0;
/// The weight from which an edge is as good as sharp, and is.
const SHARP: f64 = 0.985;

/// `poly` with its creases as the surface is made with them: sharp, or
/// with no narrower a round than is worth its faces.
#[must_use]
pub fn settled(poly: &Poly) -> Poly {
    let mut made = poly.clone();
    for weight in made.creases.values_mut() {
        *weight = if *weight >= SHARP {
            1.0
        } else {
            weight.clamp(0.0, MOST)
        };
    }
    made
}

/// How many steps of subdivision an edge creased by `weight` stays sharp
/// for: each takes half of what is left of the round.
fn steps(weight: f64) -> f64 {
    if weight >= 1.0 {
        f64::INFINITY
    } else {
        -libm::log2(1.0 - weight.max(0.0))
    }
}

/// What a point is to the surface.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// The surface is smooth around it.
    Smooth,
    /// A crease runs through it, from the one of these points to the
    /// other.
    Crease(usize, usize),
    /// It is a corner: the surface goes through it.
    Corner,
}

fn kind_of(far: &[usize]) -> Kind {
    match far[..] {
        [] | [_] => Kind::Smooth,
        [a, b] => Kind::Crease(a, b),
        _ => Kind::Corner,
    }
}

/// The edges of a mesh that are sharp, or stay so for some steps, and
/// how many; and the ones at each point.
struct Sharp {
    edges: BTreeMap<Edge, f64>,
    at: Vec<Vec<(usize, f64)>>,
}

impl Sharp {
    fn of(poly: &Poly) -> Self {
        let edges: BTreeMap<Edge, f64> = poly
            .edges()
            .iter()
            .filter_map(|(&e, sides)| {
                let steps = match sides.len() {
                    2 => steps(poly.creases.get(&e).copied().unwrap_or(0.0)),
                    _ => f64::INFINITY,
                };
                (steps > 0.0).then_some((e, steps))
            })
            .collect();
        let mut at = vec![Vec::new(); poly.points.len()];
        for (&(a, b), &steps) in &edges {
            at[a].push((b, steps));
            at[b].push((a, steps));
        }
        Self { edges, at }
    }

    /// What point `v` is by its edges sharp for more than `least` steps.
    fn kind(&self, v: usize, least: f64) -> Kind {
        let far: Vec<usize> = self.at[v]
            .iter()
            .filter(|(_, steps)| *steps > least)
            .map(|(far, _)| *far)
            .collect();
        kind_of(&far)
    }

    /// What each point is by the edges that are sharp for good.
    fn kinds(&self) -> Vec<Kind> {
        (0..self.at.len()).map(|v| self.kind(v, f64::MAX)).collect()
    }

    /// Whether edge `e` is sharp for good.
    fn for_good(&self, e: &Edge) -> bool {
        self.edges.get(e) == Some(&f64::INFINITY)
    }
}

/// The points of `poly` at which an edge ends that stays sharp for some
/// steps only.
pub fn passing(poly: &Poly) -> Vec<bool> {
    let sharp = Sharp::of(poly);
    sharp
        .at
        .iter()
        .map(|at| at.iter().any(|(_, steps)| steps.is_finite()))
        .collect()
}

/// How many times faces are cut in four towards a point that is not plain
/// (see [`regular`]): around it the surface is only come close to.
const CLOSER: usize = 1;
/// The same towards the end of a sharp crease, where it runs out into the
/// smooth surface, and where creases meet.
const CLOSER_END: usize = 2;
/// The same where a sharp crease has more than two faces to a side.
const CLOSER_WIDE: usize = 5;

/// How many times the faces at each point of `poly` are worth cutting in
/// four, where it is not plain, for the patches to run on smoothly.
pub fn closer(poly: &Poly) -> Vec<usize> {
    let sharp = Sharp::of(poly);
    let kinds = sharp.kinds();
    let creased = |v: usize| {
        let mut at = sharp.at[v].iter();
        at.any(|(w, steps)| steps.is_infinite() && poly.creases.contains_key(&edge(v, *w)))
    };
    let mut made: Vec<usize> = (0..poly.points.len())
        .map(|v| match kinds[v] {
            Kind::Smooth if creased(v) => CLOSER_END,
            _ => CLOSER,
        })
        .collect();
    for (v, _) in fans(poly, &sharp, &kinds) {
        if kinds[v] == Kind::Corner && creased(v) {
            made[v] = CLOSER_END;
        }
    }
    for (v, _) in wide(poly, &sharp).into_keys() {
        made[v] = CLOSER_WIDE;
    }
    made
}

/// One step of subdivision: every face cut in quads about a new point
/// in its middle and one on each of its edges, all moved towards the
/// smooth surface.
pub fn refined(poly: &Poly) -> Poly {
    refined_with(poly).0
}

/// [`refined`], and the new point on each edge: the old points keep
/// their places among the new, and the faces made of face `f` (a
/// quad) are the four from `4 f` on, each at the corner of its
/// number.
pub fn refined_with(poly: &Poly) -> (Poly, BTreeMap<Edge, usize>) {
    let sides = poly.edges();
    let sharp = Sharp::of(poly);
    let n = poly.points.len();
    let mut made = Poly::default();
    // The old points first (those of no face stay as they are), then
    // a point for each face, then one for each edge.
    let face_point = |f: usize| n + f;
    let centers: Vec<Point3> = (0..poly.faces.len()).map(|f| poly.center(f)).collect();
    let mut edge_point: BTreeMap<Edge, usize> = BTreeMap::new();
    let mut edge_points = Vec::new();
    let wide = wide(poly, &sharp);
    for (k, (&(a, b), beside)) in sides.iter().enumerate() {
        let middle = (poly.points[a] + poly.points[b]) / 2.0;
        let steps = sharp.edges.get(&(a, b)).copied().unwrap_or(0.0);
        let at = if steps >= 1.0 {
            middle
        } else {
            let faces: Point3 = beside.iter().map(|s| centers[s.face]).sum();
            // (Drawn in towards a point with many faces to one side of a
            // crease, by how many: else the surface flattens out about it
            // the more slowly the more there are.)
            let drawn = |v: usize, w: usize| {
                let by = wide.get(&(v, w)).map_or(0.0, |&faces| {
                    libm::cos(std::f64::consts::PI / faces as f64) / 4.0
                });
                (poly.points[v] - poly.points[w]) * by
            };
            let smooth = (middle + faces / 2.0) / 2.0 + drawn(a, b) + drawn(b, a);
            smooth.lerp(middle, steps)
        };
        edge_point.insert((a, b), n + poly.faces.len() + k);
        edge_points.push(at);
    }
    let beside = poly.beside();
    let at = poly.faces_at();
    for v in 0..n {
        let p = poly.points[v];
        let by = |kind: Kind| match kind {
            Kind::Corner => p,
            Kind::Crease(a, b) => (poly.points[a] + 6.0 * p + poly.points[b]) / 8.0,
            Kind::Smooth => {
                let count = beside[v].len() as f64;
                let faces = at[v].iter().map(|&f| centers[f]).sum::<Point3>() / at[v].len() as f64;
                let edges = beside[v]
                    .iter()
                    .map(|&w| (p + poly.points[w]) / 2.0)
                    .sum::<Point3>()
                    / count;
                (faces + 2.0 * edges + (count - 3.0) * p) / count
            }
        };
        let moved = if at[v].is_empty() {
            p
        } else {
            // (Where some of its edges are sharp for the last part of a
            // step: that part of the way from what it is without them.)
            let (now, then) = (sharp.kind(v, 0.0), sharp.kind(v, 1.0));
            if now == then {
                by(now)
            } else {
                let last: Vec<f64> = sharp.at[v]
                    .iter()
                    .map(|(_, steps)| *steps)
                    .filter(|steps| *steps <= 1.0)
                    .collect();
                let part = last.iter().sum::<f64>() / last.len().max(1) as f64;
                by(then).lerp(by(now), part)
            }
        };
        made.points.push(moved);
    }
    made.points.extend(centers);
    made.points.extend(edge_points);
    for (f, ring) in poly.faces.iter().enumerate() {
        let m = ring.len();
        for k in 0..m {
            let (prev, v, next) = (ring[(k + m - 1) % m], ring[k], ring[(k + 1) % m]);
            let quarter = vec![
                v,
                edge_point[&edge(v, next)],
                face_point(f),
                edge_point[&edge(prev, v)],
            ];
            made.faces.push(Face::new(quarter, ring.called.piece(k)));
        }
    }
    // (With a step less to stay sharp for: twice as far from sharp. Kept
    // at none too: where the crease was still shows.)
    for (&(a, b), &weight) in &poly.creases {
        if let Some(&middle) = edge_point.get(&(a, b)) {
            let left = (2.0 * weight - 1.0).max(0.0);
            made.creases.insert(edge(a, middle), left);
            made.creases.insert(edge(middle, b), left);
        }
    }
    (made, edge_point)
}

/// Whether the surface around each point of `poly` is the plain
/// bicubic one: four quads meet there and no crease, or it is on a
/// sharp crease (or the rim) that runs straight through, two quads on
/// each side of it. Around the other points the patches only come close to
/// the surface.
pub fn regular(poly: &Poly) -> Vec<bool> {
    let sharp = Sharp::of(poly);
    let kinds = sharp.kinds();
    let beside = poly.beside();
    let at = poly.faces_at();
    // (Nor beside a point towards which the edges are drawn in.)
    let drawn: BTreeSet<usize> = wide(poly, &sharp).keys().map(|(_, w)| *w).collect();
    (0..poly.points.len())
        .map(|v| match kinds[v] {
            _ if drawn.contains(&v) => false,
            _ if sharp.at[v].iter().any(|(_, steps)| steps.is_finite()) => false,
            // (Nor does a crease end there.)
            Kind::Smooth => beside[v].len() == 4 && at[v].len() == 4 && sharp.at[v].is_empty(),
            Kind::Corner => false,
            Kind::Crease(a, b) => {
                let rim = beside[v].len() == 3 && at[v].len() == 2;
                let shared = at[v].iter().any(|&f| {
                    let ring = &poly.faces[f];
                    ring.contains(&a) && ring.contains(&b)
                });
                rim || (beside[v].len() == 4 && at[v].len() == 4 && !shared)
            }
        })
        .collect()
}

/// The surface of a mesh of quads, as the control points of a bicubic
/// Bézier patch for each face.
#[derive(Debug, Clone, Default)]
pub struct Patches {
    /// Where the surface is at each point of the mesh.
    pub corners: Vec<Point3>,
    /// The control point of each edge next to its one end: by that
    /// end and the other.
    pub along: BTreeMap<(usize, usize), Point3>,
    /// The four control points inside each face: the one near each of
    /// its corners, in their order.
    pub inside: Vec<[Point3; 4]>,
}

impl Patches {
    /// The control points of the patch of the face around `ring`, four
    /// by four: the first index along from its first corner to its
    /// second, the second from its first to its last.
    pub fn grid(&self, f: usize, ring: &[usize]) -> [[Point3; 4]; 4] {
        let [v0, v1, v2, v3] = [ring[0], ring[1], ring[2], ring[3]];
        let c = |v: usize| self.corners[v];
        let e = |a: usize, b: usize| self.along[&(a, b)];
        let i = self.inside[f];
        [
            [c(v0), e(v0, v3), e(v3, v0), c(v3)],
            [e(v0, v1), i[0], i[3], e(v3, v2)],
            [e(v1, v0), i[1], i[2], e(v2, v3)],
            [c(v1), e(v1, v2), e(v2, v1), c(v2)],
        ]
    }
}

/// The faces at each point on a crease or a rim of `poly`, those between
/// two of its sharp edges together: each by the points next to it in the
/// face, after it and before it. Of those with an edge between them only.
fn fans(poly: &Poly, sharp: &Sharp, kinds: &[Kind]) -> Vec<(usize, Vec<(usize, usize)>)> {
    let mut at: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
    for ring in &poly.faces {
        for (k, &v) in ring.iter().enumerate() {
            if kinds[v] != Kind::Smooth {
                let n = ring.len();
                let beside = (ring[(k + 1) % n], ring[(k + n - 1) % n]);
                at.entry(v).or_default().push(beside);
            }
        }
    }
    let mut fans = Vec::new();
    for (v, mut left) in at {
        while let Some(start) = left.pop() {
            let mut fan = vec![start];
            let mut k = 0;
            while let Some(&(a, b)) = fan.get(k) {
                let shares = |f: &(usize, usize)| {
                    [a, b]
                        .into_iter()
                        .any(|w| (f.0 == w || f.1 == w) && !sharp.for_good(&edge(v, w)))
                };
                let (more, rest) = left.into_iter().partition(shares);
                left = rest;
                fan.extend::<Vec<_>>(more);
                k += 1;
            }
            if fan.len() > 1 {
                fans.push((v, fan));
            }
        }
    }
    fans
}

/// The edges from a point on a crease that is sharp for good to one beside
/// it, where more than two faces are to that side of the crease: how many.
fn wide(poly: &Poly, sharp: &Sharp) -> BTreeMap<(usize, usize), usize> {
    let kinds = sharp.kinds();
    let mut wide = BTreeMap::new();
    for (v, fan) in fans(poly, sharp, &kinds) {
        let creased = matches!(kinds[v], Kind::Crease(a, b)
            if [a, b].iter().any(|w| poly.creases.contains_key(&edge(v, *w))));
        if creased && fan.len() > 2 {
            for (next, prev) in &fan {
                for w in [*next, *prev] {
                    if !sharp.for_good(&edge(v, w)) {
                        wide.insert((v, w), fan.len());
                    }
                }
            }
        }
    }
    wide
}

/// The patches of `poly`, whose faces are all quads. (Edges that stay
/// sharp for some steps only count as smooth: see [`passing`].)
pub fn patches(poly: &Poly) -> Patches {
    let sharp = Sharp::of(poly);
    let kinds = sharp.kinds();
    let beside = poly.beside();
    let n = poly.points.len();
    let at = |v: usize| poly.points[v];
    // Around each point: the points across the faces at it from it.
    let mut across = vec![Point3::ZERO; n];
    // For each edge from a point: twice the points beside it in the
    // two faces along the edge, and the points across those.
    let mut wings: BTreeMap<(usize, usize), Point3> = BTreeMap::new();
    for ring in &poly.faces {
        for k in 0..4 {
            let (v, next, far, prev) = (
                ring[k],
                ring[(k + 1) % 4],
                ring[(k + 2) % 4],
                ring[(k + 3) % 4],
            );
            across[v] += at(far);
            *wings.entry((v, next)).or_default() += 2.0 * at(prev) + at(far);
            *wings.entry((v, prev)).or_default() += 2.0 * at(next) + at(far);
        }
    }
    let mut made = Patches::default();
    for v in 0..n {
        let corner = match kinds[v] {
            Kind::Corner => at(v),
            Kind::Crease(a, b) => (at(a) + 4.0 * at(v) + at(b)) / 6.0,
            Kind::Smooth => {
                let count = beside[v].len() as f64;
                if count == 0.0 {
                    at(v)
                } else {
                    let around: Point3 = beside[v].iter().map(|&w| at(w)).sum();
                    (count * count * at(v) + 4.0 * around + across[v]) / (count * (count + 5.0))
                }
            }
        };
        made.corners.push(corner);
    }
    // How many edges meet at a point, as the rules count them for the
    // face or the edge there (each by the point after it): at a crease or a
    // corner the surface is as beside a regular rim; but a side of a crease
    // with more faces than that is half of a turn of twice as many.
    let fans = fans(poly, &sharp, &kinds);
    let mut turns: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for (v, fan) in &fans {
        if fan.len() > 2 && matches!(kinds[*v], Kind::Crease(..)) {
            for (next, _) in fan {
                turns.insert((*v, *next), 2.0 * fan.len() as f64);
            }
        }
    }
    let count = |v: usize, next: usize| match kinds[v] {
        Kind::Smooth => beside[v].len() as f64,
        _ => turns.get(&(v, next)).copied().unwrap_or(4.0),
    };
    for v in 0..n {
        for &w in &beside[v] {
            let sharp_here = sharp.for_good(&edge(v, w)) && kinds[v] != Kind::Smooth;
            let point = if sharp_here {
                (2.0 * at(v) + at(w)) / 3.0
            } else {
                let c = count(v, w);
                let wing = wings.get(&(v, w)).copied().unwrap_or_default();
                (2.0 * c * at(v) + 4.0 * at(w) + wing) / (2.0 * c + 10.0)
            };
            made.along.insert((v, w), point);
        }
    }
    // Around a smooth point where not four edges meet, the control
    // points beside it are brought into one plane with it: the
    // patches around it then lie against one plane there.
    for v in 0..n {
        if kinds[v] != Kind::Smooth || beside[v].len() == 4 || beside[v].len() < 3 {
            continue;
        }
        let corner = made.corners[v];
        // (The normal: of the fan of the control points, in the order
        // the faces go around.)
        let mut normal = Point3::ZERO;
        for ring in &poly.faces {
            if let Some(k) = ring.iter().position(|&x| x == v) {
                let (next, prev) = (ring[(k + 1) % 4], ring[(k + 3) % 4]);
                normal += (made.along[&(v, next)] - corner).cross(made.along[&(v, prev)] - corner);
            }
        }
        let Some(normal) = normal.try_normalize() else {
            continue;
        };
        for &w in &beside[v] {
            if let Some(p) = made.along.get_mut(&(v, w)) {
                *p -= normal * (*p - corner).dot(normal);
            }
        }
    }
    // On a crease or a rim the same, on each side of it by itself: the
    // plane goes through the crease's own line there.
    for (v, fan) in fans {
        let corner = made.corners[v];
        let off = |w: usize| made.along[&(v, w)] - corner;
        let around: Point3 = fan.iter().map(|&(a, b)| off(a).cross(off(b))).sum();
        // (The edges between two of its faces, and those it ends at.)
        let first: BTreeSet<usize> = fan.iter().map(|f| f.0).collect();
        let last: BTreeSet<usize> = fan.iter().map(|f| f.1).collect();
        let rims: Vec<Point3> = first.symmetric_difference(&last).map(|&w| off(w)).collect();
        let [a, b] = rims[..] else { continue };
        let normal = match kinds[v] {
            Kind::Crease(..) => (a - b)
                .try_normalize()
                .and_then(|along| around.reject_from_normalized(along).try_normalize()),
            // (At a corner through both its creases there, where those
            // say a plane.)
            _ => {
                let normal = a.cross(b);
                let normal = normal * normal.dot(around).signum();
                let flat = normal.length() > 0.1 * a.length() * b.length();
                normal.try_normalize().filter(|_| flat)
            }
        };
        let Some(normal) = normal else { continue };
        for w in first.intersection(&last) {
            if let Some(p) = made.along.get_mut(&(v, *w)) {
                *p -= normal * (*p - corner).dot(normal);
            }
        }
    }
    for ring in &poly.faces {
        let mut inside = [Point3::ZERO; 4];
        for (k, point) in inside.iter_mut().enumerate() {
            let (v, next, far, prev) = (
                ring[k],
                ring[(k + 1) % 4],
                ring[(k + 2) % 4],
                ring[(k + 3) % 4],
            );
            let c = count(v, next);
            *point = (c * at(v) + 2.0 * at(next) + 2.0 * at(prev) + at(far)) / (c + 5.0);
        }
        made.inside.push(inside);
    }
    made
}

/// The point of the bicubic Bézier patch `grid` at (`u`, `v`).
pub fn point_on(grid: &[[Point3; 4]; 4], u: f64, v: f64) -> Point3 {
    let basis = |t: f64| {
        let s = 1.0 - t;
        [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t]
    };
    let (bu, bv) = (basis(u), basis(v));
    let mut p = Point3::ZERO;
    for i in 0..4 {
        for j in 0..4 {
            p += grid[i][j] * bu[i] * bv[j];
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prims::Primitive;

    #[test]
    fn a_step_makes_quads_and_keeps_a_closed_mesh_closed() {
        let cone = Primitive::Cone.mesh(2.0, 6, Point3::ZERO);
        let finer = refined(&cone);
        assert!(finer.faces.iter().all(|ring| ring.len() == 4));
        assert!(finer.edges().values().all(|s| s.len() == 2));
        // 6 triangles and a hexagon: 3 quads of each triangle, 6 of
        // the hexagon.
        assert_eq!(finer.faces.len(), 6 * 3 + 6);
    }

    #[test]
    fn the_patches_of_a_flat_grid_are_flat_and_end_at_its_rim() {
        let grid = Primitive::Plane.mesh(4.0, 4, Point3::ZERO);
        let patches = patches(&grid);
        // The corners of the grid are no corners of the surface: its
        // rim is the smooth curve the rim's points control.
        for (f, ring) in grid.faces.iter().enumerate() {
            let patch = patches.grid(f, ring);
            for (u, v) in [(0.0, 0.0), (0.3, 0.8), (1.0, 1.0)] {
                assert!(point_on(&patch, u, v).z.abs() < 1e-12);
            }
        }
        // In the middle the surface is where the mesh is.
        let middle = grid.points.iter().position(|p| p.length() < 1e-12).unwrap();
        assert!(patches.corners[middle].length() < 1e-12);
    }

    #[test]
    fn patches_beside_each_other_share_their_sides() {
        let ball = refined(&Primitive::Box.mesh(2.0, 1, Point3::ZERO));
        let patches = patches(&ball);
        for (f, ring) in ball.faces.iter().enumerate() {
            let patch = patches.grid(f, ring);
            // The side from the first corner to the second is the
            // curve of that edge, whichever face asks.
            let on_side = point_on(&patch, 0.25, 0.0);
            let (a, b) = (ring[0], ring[1]);
            let curve = [
                patches.corners[a],
                patches.along[&(a, b)],
                patches.along[&(b, a)],
                patches.corners[b],
            ];
            let t: f64 = 0.25;
            let s = 1.0 - t;
            let on_curve = curve[0] * s * s * s
                + curve[1] * 3.0 * s * s * t
                + curve[2] * 3.0 * s * t * t
                + curve[3] * t * t * t;
            assert!(on_side.distance(on_curve) < 1e-12);
        }
        // A box goes towards something round: every point of the
        // surface about as far from the middle.
        let far: Vec<f64> = patches.corners.iter().map(|p| p.length()).collect();
        let (least, most) = far
            .iter()
            .fold((f64::MAX, 0.0_f64), |(lo, hi), &d| (lo.min(d), hi.max(d)));
        assert!(most / least < 1.25, "{least} to {most}");
    }
}
