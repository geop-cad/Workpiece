//! The walls of a body moved into it as one sheet, and what of the
//! sheet passes through itself taken off: the inside of a shell where
//! its walls bend more tightly than they are thick.
//!
//! A face moved in by `d` is every point `d` straight in from it. That
//! point is on the inside of the wall only while no other point of the
//! walls is nearer to it than `d`: past a round of a smaller radius, or
//! an outside edge, or where two walls come close, the moved faces go
//! through each other, and what of them lies beyond is no part of the
//! inside. Where they go through each other is a *crease*: the points
//! `d` in from two places of the walls at once — its two *feet*.
//!
//! * The sheet ([`Sheet::of`]): every wall moved in, one with the next
//!   along the edges they run on smoothly into each other at; run on
//!   straight to where it meets the next inside an inside edge, and past
//!   the edges of an opening. The openings are of it too, where they are:
//!   the inside of the walls ends in a crease with them as with a wall.
//! * The creases ([`Sheet::creases`]): found on a grid over every face,
//!   and followed foot by foot — over the edges of the sheet from face to
//!   face — to where they end: at a third place as near, where they fade
//!   out (the two feet come together, at a round just as tight as the
//!   wall is thick), or where they come back to.
//! * What is left ([`Sheet::trimmed`]): of every face the part the
//!   creases bound, and the creases as its edges; and of an opening
//!   what the walls leave of it.
//!
//! Where a wall runs on smoothly into an opening it ends square to itself:
//! a strip across it there, from the edge to where the wall is moved to, is
//! of the sheet too.
//!
//! What is made is measured before it is handed back: no point of it is
//! nearer to a wall than the wall is thick. What this is not for (an edge that is an outside one
//! along a part of it and an inside one along another, strips inside two
//! inside edges that lie on each other: a rib, see [`crate::ribs`]) is
//! refused.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

use anyhow::{Context, bail, ensure};
use workpiece_boolean::Solid;
use workpiece_boolean::geometry::foot;
use workpiece_boolean::model::{Edge, Face, Use, Vertex, Walk};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface, Topo};

/// How far apart the normals of two walls along an edge may be for the
/// moved walls to stay one there (radians).
const SLIGHT: f64 = 0.1;

/// The least angle between the walls at the two feet of a crease
/// (radians): with less, the two are one smooth wall — what they pass
/// each other by is then a hundred-thousandth of the wall's thickness.
const FADED: f64 = 0.009;

/// The same where the two have an outside edge between them: one that runs
/// out into a smooth wall is followed as far as it can be told.
const OUTSIDE: f64 = 0.002;

/// How near to a rim a place is on it, as a share of the walls' thickness.
const ON_RIM: f64 = 5e-3;

/// How far a wall may turn into an opening beside it (radians) for it to
/// end there square to itself.
const BLUNT: f64 = 1.2;

/// How closely the sheet is looked at, as a share of the walls' thickness:
/// first, and where that is not enough.
const FINE: [f64; 2] = [0.34, 0.15];

/// What an edge of the sheet is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rim {
    /// Between two faces of the sheet (or a face and itself, a seam).
    Shared,
    /// An end of a face, which has to lie past a crease: an outside
    /// edge, or where a strip run on past an opening ends.
    End,
    /// A point the face comes to, and still does moved in.
    Point,
}

/// A step around a face of the sheet.
#[derive(Clone)]
struct Step {
    edge: usize,
    reversed: bool,
    pcurve: Arc<Curve2>,
}

/// An edge of the sheet.
struct SheetEdge {
    curve: Arc<Curve3>,
    range: (f64, f64),
    rim: Rim,
    /// The faces along it: the face, and its curve there.
    uses: Vec<(usize, Arc<Curve2>)>,
    /// The edge of the solid it is, around an opening.
    own: Option<usize>,
}

/// A face of the sheet.
struct Cell {
    /// The surface moved in.
    moved: Arc<NurbsSurface>,
    /// The wall it is moved in from: none for a strip that only runs a
    /// face on inside an inside edge.
    wall: Option<Arc<NurbsSurface>>,
    outward: bool,
    loops: Vec<Vec<Step>>,
    /// The face of the solid it is of, and for a strip run on past an
    /// edge that edge and how far.
    of: usize,
    strip: Option<(usize, f64)>,
    /// Whether it is the end of a wall at an opening, square to the wall.
    end: bool,
    /// Whether it is an opening: where it is, and no wall.
    door: bool,
    tolerance: f64,
    /// Its outline in (u, v), each stretch with the edge and where on it
    /// it starts and ends; and that of the wall it is moved in from.
    outline: Vec<Stretch>,
    bounds: Vec<Vec<Point2>>,
}

/// A straight stretch of an outline.
#[derive(Clone, Copy)]
struct Stretch {
    a: Point2,
    b: Point2,
    step: (usize, usize),
    t: (f64, f64),
}

/// A place on the sheet.
#[derive(Debug, Clone, Copy)]
struct Foot {
    cell: usize,
    uv: Point2,
}

/// Where a crease is: its two feet, and the point `d` in from both.
#[derive(Debug, Clone, Copy)]
struct Spot {
    feet: [Foot; 2],
    at: Point3,
}

/// How a stretch of a crease ends.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    /// Where one of its feet goes over an edge of the sheet, at that
    /// parameter of it.
    Over(usize, f64),
    /// Where its feet come together.
    Faded,
    /// It came to where one of the two walls moved in folds over, away from
    /// the other's place: no side of the inside, all along.
    Folded,
    /// At a third place of the walls as near.
    Third,
    /// At a corner of the sheet: that end (0 or 1) of that edge of it.
    Corner(usize, usize),
    /// Where it started.
    Around,
}

/// A stretch of a crease with its feet on the same two faces all along.
struct Arc2 {
    spots: Vec<Spot>,
    ends: [End; 2],
}

/// Things by the cube of space they are in.
type Cells<T> = HashMap<(i32, i32, i32), T, BuildHasherDefault<Quick>>;

/// A quick hash of three whole numbers: cubes are looked up by the hundred
/// for every place.
#[derive(Default)]
struct Quick(u64);

impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_i32(i32::from(*b));
        }
    }

    fn write_i32(&mut self, k: i32) {
        let k = u64::from(k.cast_unsigned());
        self.0 = (self.0.rotate_left(21) ^ k).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

/// A place the walls are looked at.
struct Sample {
    at: Point3,
    /// The wall's normal there.
    normal: Point3,
    foot: Foot,
}

struct Sheet<'a> {
    solid: &'a Solid,
    d: f64,
    within: f64,
    cells: Vec<Cell>,
    edges: Vec<SheetEdge>,
    samples: Cells<Vec<Sample>>,
    /// The places of the openings, as those of the walls.
    doors: Cells<Vec<Sample>>,
    /// Where an opening may be near: cubes four times as wide.
    by_doors: HashSet<(i32, i32, i32), BuildHasherDefault<Quick>>,
    /// The two strips inside each inside edge; and where those edges are,
    /// each place with its pair and the parameter along it.
    folds: Vec<[usize; 2]>,
    folded: Cells<Vec<(usize, f64)>>,
    /// The outside edges: the two faces, and what each has of the edge.
    outside: Vec<([usize; 2], [usize; 2])>,
    /// The rims the walls end at square to themselves, in short pieces: the
    /// walls are as near there as they are thick, but no nearer to what is
    /// beside them.
    rims: Cells<Vec<[Point3; 2]>>,
    /// The least angle at which two faces beside each other make a
    /// crease, where they do not quite run on smoothly.
    slight: BTreeMap<(usize, usize), f64>,
    /// How closely the sheet is looked at, as a share of `d`.
    fine: f64,
}

/// The shell of `solid` with walls `d` thick inside it, open through its
/// faces `open`: its walls moved in as one sheet, trimmed where that
/// goes through itself.
pub(crate) fn hollowed(solid: &Solid, d: f64, open: &[usize]) -> anyhow::Result<Solid> {
    let mut why = None;
    // (A crease shorter than the grid is wide is missed, and what is
    // made found wanting: looked at more closely then.)
    for fine in FINE {
        let made = Sheet::of(solid, d, open, fine).and_then(|sheet| sheet.trimmed());
        match made {
            Ok(made) => return Ok(made),
            Err(e) => why = why.or(Some(e)),
        }
    }
    Err(why.expect("it was tried"))
}

/// What `of` says of each of `n` things, in their order: shared out over
/// the processors there are.
pub(crate) fn each<T: Send>(n: usize, of: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = if workpiece_core::HAS_THREADS {
        workpiece_core::threads().min(n)
    } else {
        1
    };
    if threads < 2 {
        return (0..n).map(of).collect();
    }
    // (Every so many-th to each: what is hard lies together.)
    let mut lots: Vec<std::vec::IntoIter<T>> = std::thread::scope(|scope| {
        let of = &of;
        let work: Vec<_> = (0..threads)
            .map(|k| {
                scope.spawn(move || {
                    (k..n)
                        .step_by(threads)
                        .map(of)
                        .collect::<Vec<T>>()
                        .into_iter()
                })
            })
            .collect();
        let done = work.into_iter().map(|w| w.join());
        done.map(|w| w.unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    (0..n).filter_map(|i| lots[i % threads].next()).collect()
}

/// The normal out of the body of `surface` at `uv`.
pub(crate) fn out_of(surface: &NurbsSurface, outward: bool, uv: Point2) -> Point3 {
    let n = surface.normal_at(uv);
    if outward { n } else { -n }
}

/// How far off a row of points is from what it stands for at a parameter:
/// that first.
type Apart<'a> = dyn Fn(f64, &[Point3], &[Point3]) -> f64 + 'a;

/// Curves over one row of knots, through what `at` says at each
/// parameter of `range`: to within `within`, or as near as it comes if
/// that is within `loose`.
fn fitted(
    range: (f64, f64),
    breaks: &[f64],
    at: &mut dyn FnMut(f64) -> anyhow::Result<Vec<Point3>>,
    apart: &Apart<'_>,
    (within, loose): (f64, f64),
) -> anyhow::Result<Vec<Curve3>> {
    let degree = 3;
    let slack = (range.1 - range.0) * 1e-6;
    let mut knots = vec![range.0; degree + 1];
    for &k in breaks {
        if k > knots[knots.len() - 1] + slack && k < range.1 - slack {
            knots.push(k);
        }
    }
    knots.extend(std::iter::repeat_n(range.1, degree + 1));
    let points = |h: &[crate::fit::H]| h.iter().map(crate::fit::point).collect::<Vec<_>>();
    let how = crate::fit::How {
        degree,
        range,
        looked: &[0.29, 0.71],
        apart: &|t, truth, made| apart(t, &points(truth), &points(made)),
        within,
        passes: 9,
        most: 500,
        kinks: true,
        settles: true,
    };
    let mut section = |t: f64| {
        Ok(at(t)?
            .iter()
            .map(|p| [p.x, p.y, p.z, 1.0])
            .collect::<Vec<_>>())
    };
    let made = crate::fit::sections(&how, knots, &mut section)?;
    ensure!(
        made.off <= loose,
        "a curve inside the walls could not be fitted closely enough ({:.2e} off)",
        made.off
    );
    (0..made.control[0].len())
        .map(|k| {
            let row = made
                .control
                .iter()
                .map(|r| crate::fit::point(&r[k]))
                .collect();
            Ok(Curve3::new(degree, made.knots.clone(), row, None)?)
        })
        .collect()
}

/// Where to break the curve `pcurve` of `surface` from `a` to `b` into
/// straight stretches, none farther than `off` from it in space.
fn laid_out(surface: &NurbsSurface, pcurve: &Curve2, (a, b): (f64, f64), off: f64) -> Vec<f64> {
    if pcurve.degree() == 1 && pcurve.control_points().len() == 2 {
        return vec![a, b];
    }
    let n = 32.max(pcurve.knots().len());
    let mut all = vec![a];
    for k in 0..n {
        let t = |k: usize| a + (b - a) * k as f64 / n as f64;
        let (from, to) = (t(k), t(k + 1));
        let mut parts = 1;
        while parts < 64 {
            let far = (0..parts).any(|i| {
                let at = |x: f64| {
                    pcurve.point_at(from + (to - from) * (i as f64 + x) / f64::from(parts as u32))
                };
                let on = |uv: Point2| reaching(surface, uv).0;
                on(at(0.5)).distance(on((at(0.0) + at(1.0)) / 2.0)) > off
            });
            if !far {
                break;
            }
            parts *= 2;
        }
        all.extend((1..=parts).map(|i| from + (to - from) * i as f64 / parts as f64));
    }
    all
}

/// How far apart two rows of points are, at most.
fn farthest(_: f64, a: &[Point3], b: &[Point3]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| a.distance(*b))
        .fold(0.0, f64::max)
}

/// The knots inside `range` of a curve, each once.
fn breaks_of(curve: &Curve3, range: (f64, f64)) -> Vec<f64> {
    let mut all: Vec<f64> = curve
        .knots()
        .iter()
        .copied()
        .filter(|k| *k > range.0 && *k < range.1)
        .collect();
    all.dedup();
    all
}

/// The ruled surface between two curves over the same knots, straight in
/// v from the one (0) to the other (1).
fn ruled(a: &Curve3, b: &Curve3) -> anyhow::Result<NurbsSurface> {
    let points = a.control_points().iter().zip(b.control_points());
    Ok(NurbsSurface::new(
        a.degree(),
        1,
        a.knots().to_vec(),
        vec![0.0, 0.0, 1.0, 1.0],
        a.control_points().len(),
        2,
        points.flat_map(|(a, b)| [*a, *b]).collect(),
        None,
    )?)
}

fn line2(range: (f64, f64), a: Point2, b: Point2) -> anyhow::Result<Arc<Curve2>> {
    let knots = vec![range.0, range.0, range.1, range.1];
    Ok(Arc::new(Curve2::new(1, knots, vec![a, b], None)?))
}

/// The `N` unknowns of as many equations, `rows` each with its right
/// side last: `None` where they are not enough to tell.
fn solved<const N: usize, const M: usize>(mut rows: [[f64; M]; N]) -> Option<[f64; N]> {
    for k in 0..N {
        let most = (k..N).max_by(|&a, &b| rows[a][k].abs().total_cmp(&rows[b][k].abs()))?;
        rows.swap(k, most);
        let pivot = rows[k][k];
        if pivot.abs() <= 1e-300 {
            return None;
        }
        let own = rows[k];
        for (_, row) in rows.iter_mut().enumerate().filter(|(r, _)| *r != k) {
            let by = row[k] / pivot;
            for (x, y) in row.iter_mut().zip(own).skip(k) {
                *x -= y * by;
            }
        }
    }
    let x = std::array::from_fn(|k| rows[k][N] / rows[k][k]);
    x.iter().all(|v: &f64| v.is_finite()).then_some(x)
}

/// Whether `p` is within outlines `around`.
pub(crate) fn inside(p: Point2, around: &[Vec<Point2>]) -> bool {
    let mut within = false;
    for ring in around {
        for (k, a) in ring.iter().enumerate() {
            let b = ring[(k + 1) % ring.len()];
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                within = !within;
            }
        }
    }
    within
}

/// Where a point is on `surface` past its (u, v) too, straight on.
fn reaching(surface: &NurbsSurface, uv: Point2) -> (Point3, Point3, Point3) {
    let ((u0, u1), (v0, v1)) = surface.domain();
    let on = Point2::new(uv.x.clamp(u0, u1), uv.y.clamp(v0, v1));
    let (p, du, dv) = surface.derivatives_at(on.x, on.y);
    let past = uv - on;
    (p + du * past.x + dv * past.y, du, dv)
}

/// How a wall goes past one of its edges.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// On into the face beside it.
    On,
    /// It ends (an outside edge).
    Ends,
    /// Straight on to where the next wall comes, inside an inside edge.
    Mitred,
    /// Straight on past an opening.
    Past,
    /// It ends square to itself, at an opening it runs on into smoothly.
    Square,
    /// On into another opening.
    Door,
    /// Nowhere: it comes to a point there.
    Point,
}

/// The walls of a body as they run on past its openings.
struct Ons<'a> {
    solid: &'a Solid,
    d: f64,
    beside: &'a [Vec<(usize, usize, usize)>],
    ways: &'a [Way],
    /// The surface of each wall, as far as it is used.
    walls: BTreeMap<usize, Arc<NurbsSurface>>,
    /// How far each edge runs on past its two ends, in its parameter.
    past: Vec<[f64; 2]>,
}

/// A step around a face of the solid: the face, the loop, the step.
type Spot3 = (usize, usize, usize);

impl Ons<'_> {
    fn step(&self, u: Spot3) -> &Use {
        &self.solid.faces[u.0].loops[u.1][u.2]
    }

    fn edge_of(&self, u: Spot3) -> (usize, bool) {
        match self.step(u).walk {
            Walk::Edge { edge, reversed } => (edge, reversed),
            Walk::Pole { .. } => unreachable!("a point is no edge"),
        }
    }

    fn way(&self, u: Spot3) -> Way {
        match self.step(u).walk {
            Walk::Edge { edge, .. } => self.ways[edge],
            Walk::Pole { .. } => Way::Point,
        }
    }

    fn range(&self, e: usize) -> (f64, f64) {
        let (t0, t1) = self.solid.edges[e].range;
        (t0 - self.past[e][0], t1 + self.past[e][1])
    }

    /// Where on its face the edge of `u` is at `t`: past its ends,
    /// straight on.
    fn under(&self, u: Spot3, t: f64) -> Point2 {
        let (t0, t1) = self.solid.edges[self.edge_of(u).0].range;
        let on = t.clamp(t0, t1);
        let (uv, by) = self.step(u).pcurve.derivative_at(on);
        uv + by * (t - on)
    }

    fn normal(&self, u: Spot3, t: f64) -> Point3 {
        let face = &self.solid.faces[u.0];
        let surface = self.walls.get(&u.0).unwrap_or(&face.surface);
        let ((u0, u1), (v0, v1)) = surface.domain();
        let uv = self.under(u, t);
        let uv = Point2::new(uv.x.clamp(u0, u1), uv.y.clamp(v0, v1));
        out_of(surface, face.outward, uv)
    }

    /// Where edge `e` is at `t`: past its ends, on the walls beside it.
    fn point(&self, e: usize, t: f64) -> Point3 {
        let edge = &self.solid.edges[e];
        let on = t.clamp(edge.range.0, edge.range.1);
        if on == t {
            return edge.point(t);
        }
        let on_walls = |t: f64| {
            let all = self.beside[e].iter();
            let all = all.map(|u| reaching(&self.walls[&u.0], self.under(*u, t)).0);
            all.sum::<Point3>() / self.beside[e].len() as f64
        };
        edge.point(on) + on_walls(t) - on_walls(on)
    }

    fn along(&self, e: usize, t: f64) -> Point3 {
        let edge = &self.solid.edges[e];
        edge.curve
            .derivative_at(t.clamp(edge.range.0, edge.range.1))
            .1
    }

    /// The normal of the face on the other side of a step.
    fn facing(&self, u: Spot3, t: f64) -> Point3 {
        let other = self.beside[self.edge_of(u).0].iter().find(|o| **o != u);
        self.normal(*other.expect("an edge has two sides"), t)
    }

    /// The way straight on from the face of `u` across it at `t`, and the
    /// way it goes there.
    fn across(&self, u: Spot3, t: f64) -> (Point3, Point3) {
        let (e, reversed) = self.edge_of(u);
        let on = self.along(e, t).normalize_or_zero();
        let on = if reversed { -on } else { on };
        let face = &self.solid.faces[u.0];
        let n = self.normal(u, t);
        let own = if face.outward { n } else { -n };
        (on.cross(own).normalize_or_zero(), on)
    }

    /// How far the wall of `u` runs on across it at `t`: past an opening
    /// to where it comes out at its surface moved in, and a little more
    /// (at a right angle or less, it does so before its end); inside an
    /// inside edge to where the wall beside comes.
    fn reach(&self, u: Spot3, t: f64) -> Point3 {
        let n = self.normal(u, t);
        let m = self.facing(u, t);
        match self.way(u) {
            Way::Past => {
                let turn = libm::acos(n.dot(m).clamp(-1.0, 1.0));
                let past = (std::f64::consts::FRAC_PI_2 - turn).max(0.0);
                self.across(u, t).0 * (self.d * (libm::tan(past) * 1.05 + 0.3))
            }
            Way::Square => n * self.d,
            Way::Mitred => n * self.d - (n + m) * (self.d / (1.0 + n.dot(m))),
            Way::On | Way::Ends | Way::Door | Way::Point => Point3::ZERO,
        }
    }

    /// At the start of step `s` of a loop of wall `f`, beside an opening:
    /// where the wall runs on to, from there.
    fn corner_to(&self, f: usize, l: usize, s: usize) -> Point3 {
        let ring = &self.solid.faces[f].loops[l];
        let n = ring.len();
        let (before, after) = ((f, l, (s + n - 1) % n), (f, l, s));
        let start = |u: Spot3| self.solid.span(self.step(u)).0;
        let end = |u: Spot3| self.solid.span(self.step(u)).1;
        let is_past = |u: Spot3| self.way(u) == Way::Past;
        match (is_past(before), is_past(after)) {
            (false, false) => Point3::ZERO,
            (true, true) => {
                // To where the two ends' lines meet, in the wall's plane.
                let (p, q) = (
                    self.reach(before, end(before)),
                    self.reach(after, start(after)),
                );
                let (a, b) = (p.length(), q.length());
                let c = (p / a).dot(q / b);
                let den = 1.0 - c * c;
                if den < 1e-4 {
                    return (p + q) / 2.0;
                }
                p / a * ((a - b * c) / den) + q / b * ((b - a * c) / den)
            }
            (one, _) => {
                // Along the edge that ends there, straight on.
                let (reach, on) = if one {
                    (
                        self.reach(before, end(before)),
                        -self.across(after, start(after)).1,
                    )
                } else {
                    (
                        self.reach(after, start(after)),
                        self.across(before, end(before)).1,
                    )
                };
                let far = reach.length();
                let ahead = on.dot(reach / far);
                if ahead > 0.15 {
                    on * (far / ahead)
                } else {
                    reach
                }
            }
        }
    }

    /// How far the edges run on that end at an opening's edge.
    fn lengthen(&mut self) {
        for &f in self.walls.keys().copied().collect::<Vec<_>>().iter() {
            for l in 0..self.solid.faces[f].loops.len() {
                let n = self.solid.faces[f].loops[l].len();
                for s in 0..n {
                    let to = self.corner_to(f, l, s).length();
                    if to == 0.0 {
                        continue;
                    }
                    for (u, last) in [((f, l, (s + n - 1) % n), true), ((f, l, s), false)] {
                        if !matches!(self.way(u), Way::On | Way::Mitred) {
                            continue;
                        }
                        let (e, reversed) = self.edge_of(u);
                        let end = usize::from(last != reversed);
                        let range = self.solid.edges[e].range;
                        let t = if end == 1 { range.1 } else { range.0 };
                        let pace = self.along(e, t).length();
                        self.past[e][end] = self.past[e][end].max(to / pace);
                    }
                }
            }
        }
    }

    /// Where in its (u, v) wall `f` runs on to at the start of a step.
    fn corner(&self, f: usize, l: usize, s: usize) -> Point2 {
        let n = self.solid.faces[f].loops[l].len();
        for (u, last) in [((f, l, (s + n - 1) % n), true), ((f, l, s), false)] {
            if matches!(self.way(u), Way::On | Way::Mitred) {
                let (e, reversed) = self.edge_of(u);
                let range = self.range(e);
                return self.under(u, if last == reversed { range.0 } else { range.1 });
            }
        }
        let u = (f, l, s);
        let at = self.under(u, self.solid.span(self.step(u)).0);
        at + self.pulled(f, at, self.corner_to(f, l, s))
    }

    /// The way in (u, v) that goes `by` in space.
    fn pulled(&self, f: usize, at: Point2, by: Point3) -> Point2 {
        let (_, du, dv) = reaching(&self.walls[&f], at);
        level(du, dv, by)
    }

    /// The outline of wall `f` past the opening it ends at along `u`, over
    /// the edge's parameters.
    fn beyond(&self, u: Spot3) -> anyhow::Result<Arc<Curve2>> {
        const N: usize = 48;
        let (f, l, s) = u;
        let (e, reversed) = self.edge_of(u);
        let (t0, t1) = self.solid.edges[e].range;
        let n = self.solid.faces[f].loops[l].len();
        let mut ends = [self.corner(f, l, s), self.corner(f, l, (s + 1) % n)];
        if reversed {
            ends.reverse();
        }
        let at = |t: f64| {
            let uv = self.under(u, t);
            uv + self.pulled(f, uv, self.reach(u, t))
        };
        let more = [ends[0] - at(t0), ends[1] - at(t1)];
        let share = |k: usize| k as f64 / N as f64;
        let points = (0..=N)
            .map(|k| {
                let x = share(k);
                at(t0 + (t1 - t0) * x) + more[0] * (1.0 - x) + more[1] * x
            })
            .collect();
        let mut knots = vec![t0];
        knots.extend((0..=N).map(|k| t0 + (t1 - t0) * share(k)));
        knots.push(t1);
        Ok(Arc::new(Curve2::new(1, knots, points, None)?))
    }

    /// The curve of `u` in its face, as far as its edge runs on.
    fn lengthened(&self, u: Spot3, within: f64) -> anyhow::Result<Arc<Curve2>> {
        let e = self.edge_of(u).0;
        let own = &self.step(u).pcurve;
        if self.past[e] == [0.0; 2] {
            return Ok(own.clone());
        }
        let range = self.range(e);
        let (a, b) = (self.under(u, range.0), self.under(u, range.1));
        if own.degree() == 1 && own.control_points().len() == 2 {
            return line2(range, a, b);
        }
        let edge = &self.solid.edges[e];
        let mut breaks = vec![edge.range.0];
        let inner = own.knots().iter().copied();
        breaks.extend(inner.filter(|k| *k > edge.range.0 && *k < edge.range.1));
        breaks.push(edge.range.1);
        breaks.dedup();
        let surface = &self.walls[&u.0];
        let mut at = |t: f64| {
            let uv = self.under(u, t);
            Ok(vec![Point3::new(uv.x, uv.y, 0.0)])
        };
        let apart = |_: f64, a: &[Point3], b: &[Point3]| {
            let on = |p: Point3| reaching(surface, Point2::new(p.x, p.y)).0;
            on(a[0]).distance(on(b[0]))
        };
        let made = fitted(range, &breaks, &mut at, &apart, (within, self.d * 1e-3))?.remove(0);
        let points = made
            .control_points()
            .iter()
            .map(|p| Point2::new(p.x, p.y))
            .collect();
        Ok(Arc::new(Curve2::new(
            made.degree(),
            made.knots().to_vec(),
            points,
            None,
        )?))
    }

    /// The surface of wall `f`, as far as the wall runs on.
    fn wider(&self, f: usize) -> anyhow::Result<Arc<NurbsSurface>> {
        let surface = &self.walls[&f];
        let ((u0, u1), (v0, v1)) = surface.domain();
        let (mut lo, mut hi) = (Point2::new(u0, v0), Point2::new(u1, v1));
        for (l, ring) in self.solid.faces[f].loops.iter().enumerate() {
            for s in 0..ring.len() {
                let u = (f, l, s);
                if self.way(u) == Way::Point {
                    continue;
                }
                let e = self.edge_of(u).0;
                let mut all = Vec::new();
                if self.way(u) == Way::Past {
                    let outer = self.beyond(u)?;
                    all.extend(outer.control_points().iter().copied());
                }
                let range = self.range(e);
                all.extend([self.under(u, range.0), self.under(u, range.1)]);
                for p in all {
                    (lo, hi) = (lo.min(p), hi.max(p));
                }
            }
        }
        let mut wide = surface.as_ref().clone();
        let slack = (u1 - u0).max(v1 - v0) * 1e-9;
        for (v, low, to, end) in [
            (false, true, lo.x, u0),
            (false, false, hi.x, u1),
            (true, true, lo.y, v0),
            (true, false, hi.y, v1),
        ] {
            if (to - end).abs() > slack {
                // (A little more, for the way there not being quite the
                // surface's own.)
                let to = to + (to - end) * 0.1;
                wide = crate::thick::run_on_surface(&wide, v, low, to)?;
            }
        }
        Ok(Arc::new(wide))
    }
}

/// The step in (u, v) that goes `by` along the surface with `du`, `dv`.
fn level(du: Point3, dv: Point3, by: Point3) -> Point2 {
    let (e, g, m) = (du.dot(du), dv.dot(dv), du.dot(dv));
    let (a, b) = (by.dot(du), by.dot(dv));
    let det = e * g - m * m;
    if det <= e * g * 1e-6 {
        return Point2::ZERO;
    }
    Point2::new((a * g - b * m) / det, (b * e - a * m) / det)
}

impl<'a> Sheet<'a> {
    /// The walls of `solid` — its faces but `open` — moved in by `d`.
    #[allow(clippy::too_many_lines)]
    fn of(solid: &'a Solid, d: f64, open: &[usize], fine: f64) -> anyhow::Result<Self> {
        let size = {
            let (lo, hi) = solid.extent();
            (hi - lo).length()
        };
        let within = (size * 1e-7).min(d * 1e-4);
        let loose = (d * 1e-3).max(solid.tolerance() * 2.0);
        // (Where a crease fades out, its two walls all but run along each
        // other: how closely they are fitted tells how far it can be
        // followed. Looked at more closely, they are made so too.)
        let close = if fine < FINE[0] { within * 0.2 } else { within };
        let wall = |f: usize| !open.contains(&f);
        // The uses of every edge.
        let mut beside: Vec<Vec<(usize, usize, usize)>> = vec![Vec::new(); solid.edges.len()];
        for (f, face) in solid.faces.iter().enumerate() {
            for (l, ring) in face.loops.iter().enumerate() {
                for (s, step) in ring.iter().enumerate() {
                    match step.walk {
                        Walk::Edge { edge, .. } => beside[edge].push((f, l, s)),
                        Walk::Pole { .. } => {}
                    }
                }
            }
        }
        let pc = |(f, l, s): (usize, usize, usize)| &solid.faces[f].loops[l][s].pcurve;
        let normal = |u: (usize, usize, usize), t: f64| {
            let face = &solid.faces[u.0];
            out_of(&face.surface, face.outward, pc(u).point_at(t))
        };
        // Which way each wall goes past each edge.
        let mut ways: Vec<Way> = vec![Way::Ends; solid.edges.len()];
        let mut lean: Vec<f64> = vec![0.0; solid.edges.len()];
        for (e, uses) in beside.iter().enumerate() {
            let &[a, b] = &uses[..] else {
                bail!("an edge of the body is not between two faces");
            };
            if !wall(a.0) && !wall(b.0) {
                ways[e] = Way::Door;
                continue;
            }
            let edge = &solid.edges[e];
            let (t0, t1) = edge.range;
            let (mut least, mut most) = (f64::INFINITY, f64::NEG_INFINITY);
            for k in 0..=16 {
                let t = t0 + (t1 - t0) * f64::from(k) / 16.0;
                let (na, nb) = (normal(a, t), normal(b, t));
                let step = &solid.faces[a.0].loops[a.1][a.2];
                let on = edge.curve.derivative_at(t).1;
                let reversed = matches!(step.walk, Walk::Edge { reversed: true, .. });
                let on = if reversed { -on } else { on };
                // (The face lies to the left of its walk seen from its
                // own normal's side.)
                let on = if solid.faces[a.0].outward { on } else { -on };
                let turn = libm::atan2(na.cross(nb).dot(on.normalize_or_zero()), na.dot(nb));
                // (More than nothing: an outside edge.)
                least = least.min(turn);
                most = most.max(turn);
            }
            lean[e] = least.abs().max(most.abs());
            ways[e] = if wall(a.0) && wall(b.0) {
                if lean[e] <= SLIGHT || (least > -FADED && least < SLIGHT && most < 0.6) {
                    Way::On
                } else if least > -FADED {
                    // (All along, or fading out toward an end of it: where
                    // two rounds meet in a mitre.)
                    Way::Ends
                } else if most < 0.0 && least > -2.6 {
                    Way::Mitred
                } else {
                    bail!(
                        "the edge {:?} is an outside edge along one part of it and an inside \
                         edge along another",
                        edge.name.as_deref().unwrap_or("of the body")
                    );
                }
            } else {
                ensure!(
                    least > 0.17 || (most < BLUNT && least > -BLUNT),
                    "the walls run on into the opening at the edge {:?}, not across it",
                    edge.name.as_deref().unwrap_or("of the body")
                );
                if least > 0.17 { Way::Past } else { Way::Square }
            };
        }
        // (Along one rim all of one kind, where it can be: from the one to
        // the other the wall's end would make a step.)
        let at_rim = |e: usize| beside[e].iter().find(|u| wall(u.0)).map(|u| u.0);
        let runs_on = |a: usize, b: usize| {
            a == b
                || (0..ways.len()).any(|e| {
                    let of: Vec<usize> = beside[e].iter().map(|u| u.0).collect();
                    lean[e] <= SLIGHT && of.contains(&a) && of.contains(&b)
                })
        };
        let mut queue: Vec<usize> = (0..ways.len())
            .filter(|&e| ways[e] == Way::Square)
            .collect();
        let mut square = queue.clone();
        while let Some(e) = queue.pop() {
            for g in 0..ways.len() {
                let meet = solid.edges[g]
                    .ends
                    .iter()
                    .any(|v| solid.edges[e].ends.contains(v));
                if ways[g] != Way::Past || !meet || square.contains(&g) {
                    continue;
                }
                let (Some(a), Some(b)) = (at_rim(e), at_rim(g)) else {
                    continue;
                };
                if runs_on(a, b) && lean[g] < BLUNT {
                    square.push(g);
                    queue.push(g);
                }
            }
        }
        for e in square {
            ways[e] = Way::Square;
        }
        for (f, face) in solid.faces.iter().enumerate().filter(|(f, _)| wall(*f)) {
            for ring in &face.loops {
                let way = |step: &Use| match step.walk {
                    Walk::Edge { edge, .. } => Some((edge, ways[edge])),
                    Walk::Pole { .. } => None,
                };
                for (k, step) in ring.iter().enumerate() {
                    let next = way(&ring[(k + 1) % ring.len()]);
                    if let (Some((e, a)), Some((_, b))) = (way(step), next) {
                        ensure!(
                            !matches!((a, b), (Way::Square, Way::Past) | (Way::Past, Way::Square)),
                            "the wall {:?} runs on smoothly into one opening and ends at \
                             another beside it, at the edge {:?}",
                            solid.faces[f].name.as_deref().unwrap_or("of the body"),
                            solid.edges[e].name.as_deref().unwrap_or("of the body")
                        );
                    }
                }
            }
        }
        let mut sheet = Self {
            solid,
            d,
            within,
            cells: Vec::new(),
            edges: Vec::new(),
            samples: Cells::default(),
            doors: Cells::default(),
            by_doors: HashSet::default(),
            folds: Vec::new(),
            folded: Cells::default(),
            rims: Cells::default(),
            outside: Vec::new(),
            slight: BTreeMap::new(),
            fine,
        };
        // Where a wall runs on past an opening, the edges that end there
        // do too: how far, in each one's parameter, at either end.
        let mut on = Ons {
            solid,
            d,
            beside: &beside,
            ways: &ways,
            walls: BTreeMap::new(),
            past: vec![[0.0; 2]; solid.edges.len()],
        };
        for f in (0..solid.faces.len()).filter(|f| wall(*f)) {
            on.walls.insert(f, solid.faces[f].surface.clone());
        }
        on.lengthen();
        // The walls, run on as far as that takes, and moved.
        let mut cell_of: BTreeMap<usize, usize> = BTreeMap::new();
        workpiece_core::cancel::checkpoint();
        let all = each(solid.faces.len(), |f| -> anyhow::Result<_> {
            let face = &solid.faces[f];
            if !wall(f) {
                return Ok((face.surface.clone(), face.surface.as_ref().clone(), within));
            }
            let by = if face.outward { -d } else { d };
            let surface = on.wider(f)?;
            let mut near = close;
            loop {
                match crate::thick::offset_surface(&surface, &|_| by, near) {
                    Ok(moved) => return Ok((surface, moved, near)),
                    Err(_) if near < loose * 0.1 => near = (near * 10.0).min(loose * 0.1),
                    Err(e) => {
                        return Err(e).with_context(|| format!("moving the face {:?}", face.name));
                    }
                }
            }
        });
        for (f, made) in all.into_iter().enumerate() {
            let face = &solid.faces[f];
            let (surface, moved, near) = made?;
            on.walls.insert(f, surface.clone());
            cell_of.insert(f, sheet.cells.len());
            sheet.cells.push(Cell {
                moved: Arc::new(moved),
                wall: Some(surface),
                outward: face.outward,
                loops: face.loops.iter().map(|_| Vec::new()).collect(),
                of: f,
                strip: None,
                end: false,
                door: !wall(f),
                tolerance: face.tolerance.max(near),
                outline: Vec::new(),
                bounds: Vec::new(),
            });
        }
        // The edges they share: halfway between the two, moved in as far
        // as it takes to be `d` in from both.
        let mut made: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for (e, uses) in beside.iter().enumerate() {
            let edge = &solid.edges[e];
            let range = on.range(e);
            let mut breaks = breaks_of(&edge.curve, edge.range);
            if on.past[e][0] > 0.0 {
                breaks.insert(0, edge.range.0);
            }
            if on.past[e][1] > 0.0 {
                breaks.push(edge.range.1);
            }
            let push = |sheet: &mut Self, curve: Arc<Curve3>, range, rim, own| {
                sheet.edges.push(SheetEdge {
                    curve,
                    range,
                    rim,
                    uses: Vec::new(),
                    own,
                });
                sheet.edges.len() - 1
            };
            match ways[e] {
                Way::On => {
                    let &[a, b] = &uses[..] else { unreachable!() };
                    let cells = [a, b].map(|u| cell_of[&u.0]);
                    let mut at = |t: f64| {
                        let (na, nb) = (on.normal(a, t), on.normal(b, t));
                        let p = on.point(e, t);
                        let near = p - (na + nb) * (d / (1.0 + na.dot(nb)));
                        // (That is where the planes the two are level with
                        // meet; where they lean from each other so much
                        // that it can be told, where they do themselves.)
                        let feet = [
                            Foot {
                                cell: cells[0],
                                uv: on.under(a, t),
                            },
                            Foot {
                                cell: cells[1],
                                uv: on.under(b, t),
                            },
                        ];
                        let apart = na.cross(nb).length();
                        let met = (lean[e] > 0.03 && apart > 0.005)
                            .then(|| sheet.meet(feet, near, on.along(e, t).normalize_or_zero()))
                            .flatten()
                            .filter(|s| s.at.distance(near) < d * apart * 0.5);
                        // (Less and less so toward where the walls fold
                        // over: they meet anywhere there, or nowhere.)
                        let left = sheet.left(feet[0]).min(sheet.left(feet[1]));
                        let share = ((left - 0.05) / 0.2).clamp(0.0, 1.0);
                        let share = share * share * (3.0 - 2.0 * share);
                        Ok(vec![met.map_or(near, |s| near + (s.at - near) * share)])
                    };
                    // (Nothing of what is folded over is kept.)
                    let apart = |t: f64, x: &[Point3], y: &[Point3]| {
                        let left = |k: usize, u| {
                            sheet.left(Foot {
                                cell: cells[k],
                                uv: on.under(u, t),
                            })
                        };
                        let share = if left(0, a).min(left(1, b)) < 0.0 {
                            0.02
                        } else {
                            1.0
                        };
                        farthest(t, x, y) * share
                    };
                    let curve = fitted(range, &breaks, &mut at, &apart, (within, loose))?.remove(0);
                    let k = push(&mut sheet, Arc::new(curve), range, Rim::Shared, None);
                    made.insert((e, a.0), k);
                    made.insert((e, b.0), k);
                }
                Way::Door => {
                    let k = push(
                        &mut sheet,
                        edge.curve.clone(),
                        edge.range,
                        Rim::Shared,
                        Some(e),
                    );
                    for u in uses {
                        made.insert((e, u.0), k);
                    }
                }
                Way::Square | Way::Mitred => {
                    for &u in uses {
                        if !wall(u.0) {
                            let (curve, range) = (edge.curve.clone(), edge.range);
                            let k = push(&mut sheet, curve, range, Rim::Shared, Some(e));
                            made.insert((e, u.0), k);
                            continue;
                        }
                        let mut at = |t: f64| Ok(vec![on.point(e, t) - on.normal(u, t) * d]);
                        let curve =
                            fitted(range, &breaks, &mut at, &farthest, (within, loose))?.remove(0);
                        let k = push(&mut sheet, Arc::new(curve), range, Rim::Shared, None);
                        made.insert((e, u.0), k);
                    }
                }
                Way::Ends | Way::Past | Way::Point => {
                    // (Where a face ends short of a crease, or past one,
                    // nothing is made of its edge.)
                    for u in uses {
                        let own = (!wall(u.0)).then_some(e);
                        let k = push(&mut sheet, edge.curve.clone(), edge.range, Rim::End, own);
                        made.insert((e, u.0), k);
                    }
                }
            }
        }
        for (&f, &c) in &cell_of {
            for (l, ring) in solid.faces[f].loops.iter().enumerate() {
                for (s, step) in ring.iter().enumerate() {
                    let (e, reversed) = match step.walk {
                        Walk::Edge { edge, reversed } => (edge, reversed),
                        Walk::Pole { range, .. } => {
                            // (Moved in, a ball still comes to a point, and
                            // a cone does not: what of it is past its tip
                            // is past a crease.)
                            let surface = &sheet.cells[c].moved;
                            let at = |k: f64| {
                                let t = range.0 + (range.1 - range.0) * k;
                                reaching(surface, step.pcurve.point_at(t)).0
                            };
                            let (a, b) = (at(0.0), at(1.0));
                            let wide = [0.2, 0.4, 0.6, 0.8]
                                .map(|k| at(k).distance(a))
                                .into_iter()
                                .fold(a.distance(b), f64::max);
                            let point = wide <= within * 16.0;
                            sheet.edges.push(SheetEdge {
                                curve: Arc::new(Curve3::new(
                                    1,
                                    vec![range.0, range.0, range.1, range.1],
                                    vec![a, b],
                                    None,
                                )?),
                                range,
                                rim: if point { Rim::Point } else { Rim::End },
                                uses: vec![(c, step.pcurve.clone())],
                                own: None,
                            });
                            let edge = sheet.edges.len() - 1;
                            let pcurve = step.pcurve.clone();
                            sheet.cells[c].loops[l].push(Step {
                                edge,
                                reversed: false,
                                pcurve,
                            });
                            continue;
                        }
                    };
                    let own = made[&(e, f)];
                    let u = (f, l, s);
                    let range = sheet.edges[own].range;
                    let mut pcurve = step.pcurve.clone();
                    if ways[e] == Way::Past && wall(f) {
                        pcurve = on.beyond(u)?;
                    } else if ways[e] == Way::On && lean[e] > 1e-3 {
                        // (Where the walls do not quite run on smoothly,
                        // the edge has slid along them.)
                        let curve = &sheet.edges[own].curve;
                        let middle = (range.0 + range.1) / 2.0;
                        let surface = &sheet.cells[c].moved;
                        let near = foot(surface, curve.point_at(middle), on.under(u, middle)).0;
                        let slid = workpiece_boolean::geometry::pcurve(
                            surface,
                            curve,
                            range,
                            (middle, near),
                            within,
                        );
                        match slid.filter(|s| s.1 <= loose) {
                            Some((slid, _)) => pcurve = Arc::new(slid),
                            None => pcurve = on.lengthened(u, within)?,
                        }
                    } else if matches!(ways[e], Way::On | Way::Mitred | Way::Square) && wall(f) {
                        pcurve = on.lengthened(u, within)?;
                    }
                    // (An outside edge that ends at an opening: straight on
                    // to where the wall runs on to there.)
                    let ends = {
                        let (a, b) = (pcurve.point_at(range.0), pcurve.point_at(range.1));
                        if reversed { [b, a] } else { [a, b] }
                    };
                    let is_end = ways[e] == Way::Ends && wall(f);
                    let n = ring.len();
                    let rib = |sheet: &mut Self, from: Point2, to: Point2| {
                        let pcurve = line2((0.0, 1.0), from, to)?;
                        let surface = &sheet.cells[c].moved;
                        let at = |uv| reaching(surface, uv).0;
                        let (p, q) = (at(from), at(to));
                        if p.distance(q) <= within * 1e-3 {
                            return anyhow::Ok(());
                        }
                        sheet.edges.push(SheetEdge {
                            curve: Arc::new(Curve3::line(p, q)?),
                            range: (0.0, 1.0),
                            rim: Rim::End,
                            uses: vec![(c, pcurve.clone())],
                            own: None,
                        });
                        let edge = sheet.edges.len() - 1;
                        sheet.cells[c].loops[l].push(Step {
                            edge,
                            reversed: false,
                            pcurve,
                        });
                        Ok(())
                    };
                    let is_past = |s: usize| matches!(ring[s].walk, Walk::Edge { edge, .. } if ways[edge] == Way::Past);
                    if is_end && is_past((s + n - 1) % n) {
                        rib(&mut sheet, on.corner(f, l, s), ends[0])?;
                    }
                    sheet.edges[own].uses.push((c, pcurve.clone()));
                    sheet.cells[c].loops[l].push(Step {
                        edge: own,
                        reversed,
                        pcurve,
                    });
                    if is_end && is_past((s + 1) % n) {
                        rib(&mut sheet, ends[1], on.corner(f, l, (s + 1) % n))?;
                    }
                }
            }
        }
        sheet.run_on(&on, &made, &cell_of, loose)?;
        for (edge, _) in solid
            .edges
            .iter()
            .zip(&ways)
            .filter(|(_, w)| **w == Way::Square)
        {
            let (t0, t1) = edge.range;
            let long: f64 = (0..32)
                .map(|k| [k, k + 1].map(|k| edge.point(t0 + (t1 - t0) * f64::from(k) / 32.0)))
                .map(|[a, b]| a.distance(b))
                .sum();
            let n = ((long / (d * 0.1)).ceil() as usize).clamp(8, 20_000);
            let at = |k: usize| edge.point(t0 + (t1 - t0) * k as f64 / n as f64);
            for k in 0..n {
                let piece = [at(k), at(k + 1)];
                let key = sheet.key(piece[0]);
                sheet.rims.entry(key).or_default().push(piece);
            }
        }
        // How much two faces that share a corner may lean from each other
        // where they are to be one.
        for (e, way) in ways.iter().enumerate() {
            if *way != Way::On {
                continue;
            }
            let ends = solid.edges[e].ends;
            let around: Vec<usize> = cell_of
                .iter()
                .filter(|(f, _)| {
                    solid.faces[**f].loops.iter().flatten().any(|s| {
                        let (a, b) = solid.ends(s);
                        ends.contains(&a) || ends.contains(&b)
                    })
                })
                .map(|(_, c)| *c)
                .collect();
            for &a in &around {
                for &b in around.iter().filter(|b| **b != a) {
                    let most = sheet.slight.entry((a, b)).or_insert(0.0);
                    *most = most.max(lean[e] * 1.5);
                }
            }
        }
        // (But two that end at an outside edge between them make a crease all
        // along it, however slight that gets toward its end.)
        for (e, uses) in beside.iter().enumerate() {
            if let (Way::Ends, &[a, b]) = (ways[e], &uses[..]) {
                let [a, b] = [a, b].map(|u| cell_of[&u.0]);
                sheet.slight.insert((a, b), OUTSIDE - FADED);
                sheet.slight.insert((b, a), OUTSIDE - FADED);
                let made = uses.iter().map(|u| made[&(e, u.0)]).collect::<Vec<_>>();
                sheet.outside.push(([a, b], [made[0], made[1]]));
            }
        }
        for c in 0..sheet.cells.len() {
            sheet.outline(c);
        }
        sheet.look();
        Ok(sheet)
    }

    /// The strips the walls run on by inside an inside edge, to where the
    /// next wall comes.
    fn run_on(
        &mut self,
        on: &Ons<'_>,
        made: &BTreeMap<(usize, usize), usize>,
        cell_of: &BTreeMap<usize, usize>,
        loose: f64,
    ) -> anyhow::Result<()> {
        let (solid, d) = (self.solid, self.d);
        // How far past the end of the edge of `u` the line runs on that the
        // walls beside it meet on, as the face of `u` has it: and how much
        // that counts for against the other face (less: more), and whether
        // the strip goes on there into another.
        let end = |u: Spot3, last: bool| -> (u8, f64) {
            let ring = &solid.faces[u.0].loops[u.1];
            let n = ring.len();
            let (e, reversed) = on.edge_of(u);
            let range = on.range(e);
            let at_end = last != reversed;
            let t = if at_end { range.1 } else { range.0 };
            let own = on.reach(u, t);
            if on.past[e][usize::from(at_end)] > 0.0 {
                return (3, 0.0);
            }
            let next = (u.0, u.1, (if last { u.2 + 1 } else { u.2 + n - 1 }) % n);
            let span = solid.span(on.step(next));
            let nt = if last { span.0 } else { span.1 };
            let along = on.across(u, t).1 * if last { 1.0 } else { -1.0 };
            match on.way(next) {
                Way::Point => (3, 0.0),
                Way::Mitred if on.edge_of(next).0 == e => (0, 0.0),
                Way::Mitred => {
                    // Both run on: to where the two lines meet.
                    let other = on.reach(next, nt);
                    let (a, b) = (own.length(), other.length());
                    let c = (own / a).dot(other / b);
                    let den = 1.0 - c * c;
                    if den < 1e-4 {
                        return (0, ((other - own) / 2.0).dot(along));
                    }
                    let to = own / a * ((a - b * c) / den) + other / b * ((b - a * c) / den);
                    (0, (to - own).dot(along))
                }
                Way::On => {
                    let way = on.across(next, nt).1 * if last { -1.0 } else { 1.0 };
                    let ahead = way.dot(own.normalize_or_zero());
                    let to = if ahead > 0.2 {
                        way * (own.length() / ahead)
                    } else {
                        own
                    };
                    (1, (to - own).dot(along))
                }
                _ => {
                    // (An outside edge beside: far enough for the crease
                    // with the wall there to end on it.)
                    let (m, h) = (on.normal(next, nt), on.facing(next, nt));
                    let short = -d - (own - m * d).dot(h);
                    let pace = along.dot(h);
                    let more = if pace.abs() > 0.05 { short / pace } else { 0.0 };
                    (2, more.clamp(0.0, 8.0 * d) + 0.1 * d)
                }
            }
        };
        let mut mitres: BTreeMap<usize, usize> = BTreeMap::new();
        let mut ribs: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &f in cell_of.keys() {
            for (l, ring) in solid.faces[f].loops.iter().enumerate() {
                for s in 0..ring.len() {
                    let u = (f, l, s);
                    let square = on.way(u) == Way::Square;
                    if on.way(u) != Way::Mitred && !square || self.cells[cell_of[&f]].door {
                        continue;
                    }
                    let (e, reversed) = on.edge_of(u);
                    let edge = &solid.edges[e];
                    let (t0, t1) = on.range(e);
                    // At each end, as the face says that has more to say.
                    let other = *on.beside[e].iter().find(|o| **o != u).expect("two sides");
                    let turned = on.edge_of(other).1;
                    let mut more = [0.0; 2];
                    let mut free = [false; 2];
                    for k in 0..2 {
                        let own = end(u, (k == 1) != reversed);
                        if square {
                            // (Up to the opening's edge, as long as that is;
                            // and on into the end beside it, if one is.)
                            let last = (k == 1) != reversed;
                            let n = ring.len();
                            let next = (f, l, if last { (s + 1) % n } else { (s + n - 1) % n });
                            free[k] = own.0 > 1 && on.way(next) != Way::Square;
                            continue;
                        }
                        let theirs = end(other, (k == 1) != turned);
                        free[k] = own.0 > 1;
                        let far = match own.0.cmp(&theirs.0) {
                            std::cmp::Ordering::Less => own.1,
                            std::cmp::Ordering::Greater => theirs.1,
                            std::cmp::Ordering::Equal => own.1.max(theirs.1),
                        };
                        more[k] = if k == 1 { far } else { -far };
                    }
                    let to = |t: f64| {
                        let x = (t - t0) / (t1 - t0);
                        let way = on.along(e, t).normalize_or_zero();
                        on.reach(u, t) + way * (more[0] * (1.0 - x) + more[1] * x)
                    };
                    let mut at = |t: f64| {
                        let low = on.point(e, t) - on.normal(u, t) * d;
                        Ok(vec![low, low + to(t)])
                    };
                    let mut breaks = vec![edge.range.0];
                    breaks.extend(breaks_of(&edge.curve, edge.range));
                    breaks.push(edge.range.1);
                    let curves =
                        fitted((t0, t1), &breaks, &mut at, &farthest, (self.within, loose))?;
                    let moved = ruled(&curves[0], &curves[1])?;
                    let half = (t0 + t1) / 2.0;
                    let out = if square {
                        -on.across(u, half).0
                    } else {
                        on.normal(u, half)
                    };
                    let outward = moved.normal_at(Point2::new(half, 0.5)).dot(out) > 0.0;
                    let c = self.cells.len();
                    let uv = Point2::new;
                    let far_pc = line2((t0, t1), uv(t0, 1.0), uv(t1, 1.0))?;
                    let near_pc = line2((t0, t1), uv(t0, 0.0), uv(t1, 0.0))?;
                    let own = made[&(e, f)];
                    if square {
                        mitres.insert(e, made[&(e, other.0)]);
                    }
                    let far = *mitres.entry(e).or_insert_with(|| {
                        self.edges.push(SheetEdge {
                            curve: Arc::new(curves[1].clone()),
                            range: (t0, t1),
                            rim: Rim::Shared,
                            uses: Vec::new(),
                            own: None,
                        });
                        self.edges.len() - 1
                    });
                    self.edges[far].uses.push((c, far_pc.clone()));
                    self.edges[own].uses.push((c, near_pc.clone()));
                    // The ribs at its ends, each shared with the strip that
                    // ends at it from the other side.
                    let mut sides = Vec::new();
                    for (k, t) in [t0, t1].into_iter().enumerate() {
                        let (a, b) = (curves[0].point_at(t), curves[1].point_at(t));
                        let pcurve = line2((0.0, 1.0), uv(t, 0.0), uv(t, 1.0))?;
                        let near = (d * 0.12).max(loose * 2.0);
                        let all = ribs.entry(edge.ends[k]).or_default();
                        let shared = all.iter().copied().find(|&r| {
                            let rib = &self.edges[r];
                            !free[k]
                                && rib.uses.len() == 1
                                && rib.curve.point_at(0.0).distance(a) < near
                                && rib.curve.point_at(1.0).distance(b) < near
                        });
                        let rib = match shared {
                            Some(r) => {
                                self.edges[r].rim = Rim::Shared;
                                r
                            }
                            None => {
                                self.edges.push(SheetEdge {
                                    curve: Arc::new(Curve3::line(a, b)?),
                                    range: (0.0, 1.0),
                                    rim: Rim::End,
                                    uses: Vec::new(),
                                    own: None,
                                });
                                all.push(self.edges.len() - 1);
                                self.edges.len() - 1
                            }
                        };
                        self.edges[rib].uses.push((c, pcurve.clone()));
                        sides.push(Step {
                            edge: rib,
                            reversed: k == 0,
                            pcurve,
                        });
                    }
                    let one = sides.pop().expect("two");
                    let zero = sides.pop().expect("two");
                    self.cells.push(Cell {
                        moved: Arc::new(moved),
                        wall: None,
                        outward,
                        loops: vec![vec![
                            Step {
                                edge: own,
                                reversed: false,
                                pcurve: near_pc,
                            },
                            one,
                            Step {
                                edge: far,
                                reversed: true,
                                pcurve: far_pc,
                            },
                            zero,
                        ]],
                        of: f,
                        strip: Some((e, to(half).length())),
                        end: square,
                        door: false,
                        tolerance: self.within,
                        outline: Vec::new(),
                        bounds: Vec::new(),
                    });
                }
            }
        }
        Ok(())
    }

    /// Lays out face `c`'s outline in its (u, v).
    fn outline(&mut self, c: usize) {
        let mut all = Vec::new();
        let mut bounds = Vec::new();
        for (l, ring) in self.cells[c].loops.iter().enumerate() {
            let mut points = Vec::new();
            for (s, step) in ring.iter().enumerate() {
                let (a, b) = self.edges[step.edge].range;
                let (a, b) = if step.reversed { (b, a) } else { (a, b) };
                let stops = laid_out(self.surface(c), &step.pcurve, (a, b), self.d * 1e-3);
                for w in stops.windows(2) {
                    let (p, q) = (step.pcurve.point_at(w[0]), step.pcurve.point_at(w[1]));
                    points.push(p);
                    all.push(Stretch {
                        a: p,
                        b: q,
                        step: (l, s),
                        t: (w[0], w[1]),
                    });
                }
            }
            bounds.push(points);
        }
        self.cells[c].outline = all;
        self.cells[c].bounds = bounds;
    }

    /// The corners of the (u, v) face `c` is within.
    fn reach(&self, c: usize) -> (Point2, Point2) {
        let all = self.cells[c].bounds.iter().flatten();
        all.fold((Point2::INFINITY, Point2::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(*p), hi.max(*p))
        })
    }

    /// A grid over face `c`, its places about `step` apart, a little in
    /// from the rim: how many there are each way.
    fn grid(&self, c: usize, step: f64, most: usize) -> (usize, usize) {
        let (lo, hi) = self.reach(c);
        let surface = self.cells[c].wall.as_ref().unwrap_or(&self.cells[c].moved);
        let long = |u: bool| {
            (0..3)
                .map(|r| {
                    let across = (f64::from(r) + 0.5) / 3.0;
                    let at = |k: usize| {
                        let along = k as f64 / 24.0;
                        let share = if u {
                            Point2::new(along, across)
                        } else {
                            Point2::new(across, along)
                        };
                        let uv = lo + (hi - lo) * share;
                        reaching(surface, uv).0
                    };
                    (0..24).map(|k| at(k).distance(at(k + 1))).sum::<f64>()
                })
                .fold(0.0, f64::max)
        };
        let count = |l: f64| ((l / step).ceil() as usize).clamp(4, most);
        (count(long(true)), count(long(false)))
    }

    /// Lays out the places of the walls that what is moved in is held
    /// against.
    fn look(&mut self) {
        let mut pairs: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (c, cell) in self.cells.iter().enumerate() {
            if let Some((e, _)) = cell.strip {
                pairs.entry(e).or_default().push(c);
            }
        }
        self.folds = pairs
            .into_values()
            .filter_map(|p| p.try_into().ok())
            .collect();
        for fold in 0..self.folds.len() {
            let surface = self.cells[self.folds[fold][0]].moved.clone();
            let (t0, t1) = surface.domain().0;
            let long: f64 = (0..32)
                .map(|k| [k, k + 1].map(|k| t0 + (t1 - t0) * f64::from(k) / 32.0))
                .map(|[a, b]| surface.point_at(a, 0.0).distance(surface.point_at(b, 0.0)))
                .sum();
            let n = ((long / (self.d * 0.25)).ceil() as usize).clamp(4, 4000);
            for k in 0..=n {
                let t = t0 + (t1 - t0) * k as f64 / n as f64;
                let [q, _, m, _] = self.across_fold(fold, t);
                let deep = (q.distance(m) / (self.d * 0.5)).ceil().clamp(1.0, 40.0);
                let mut keys: Vec<_> = (0..=deep as usize)
                    .map(|i| self.key(q + (m - q) * (i as f64 / deep)))
                    .collect();
                keys.dedup();
                for key in keys {
                    self.folded.entry(key).or_default().push((fold, t));
                }
            }
        }
        for c in 0..self.cells.len() {
            let Some(wall) = self.cells[c].wall.clone() else {
                continue;
            };
            let (nu, nv) = self.grid(c, self.d * 0.27, 900);
            let (lo, hi) = self.reach(c);
            let bounds = &self.cells[c].bounds;
            let rows = each(nu, |i| {
                let places = (0..nv).map(|j| {
                    let share =
                        Point2::new((i as f64 + 0.5) / nu as f64, (j as f64 + 0.5) / nv as f64);
                    lo + (hi - lo) * share
                });
                let within = places.filter(|uv| inside(*uv, bounds));
                let samples = within.map(|uv| {
                    let foot = Foot { cell: c, uv };
                    Sample {
                        at: wall.point_at(uv.x, uv.y),
                        normal: self.normal(foot),
                        foot,
                    }
                });
                samples.collect::<Vec<_>>()
            });
            for sample in rows.into_iter().flatten() {
                let key = self.key(sample.at);
                let all = if self.cells[c].door {
                    let near = (0..27).map(|i| {
                        let wide = (key.0 >> 2, key.1 >> 2, key.2 >> 2);
                        (
                            wide.0 + i % 3 - 1,
                            wide.1 + i / 3 % 3 - 1,
                            wide.2 + i / 9 - 1,
                        )
                    });
                    self.by_doors.extend(near);
                    &mut self.doors
                } else {
                    &mut self.samples
                };
                all.entry(key).or_default().push(sample);
            }
        }
    }

    /// Whether nothing but the one smooth wall at `at` is anywhere near
    /// what of it is within `far` of there, moved in: then no crease is.
    fn clear(&self, at: Foot, far: f64) -> bool {
        // (Normals this far apart, as a cosine, are of another wall or of
        // one that bends as tightly as the walls are thick.)
        const ALIKE: f64 = 0.85;
        let cell = &self.cells[at.cell];
        if cell.door || cell.wall.is_none() {
            return false;
        }
        let n = self.normal(at);
        let p = reaching(&cell.moved, at.uv).0;
        let k = self.key(p);
        let reach = self.d + far;
        let wide = (reach * 2.0 / self.d).ceil() as i32;
        for x in -wide..=wide {
            for y in -wide..=wide {
                for z in -wide..=wide {
                    let key = (k.0 + x, k.1 + y, k.2 + z);
                    if self.doors.contains_key(&key) || self.folded.contains_key(&key) {
                        return false;
                    }
                    let all = self.samples.get(&key).into_iter().flatten();
                    if all
                        .into_iter()
                        .any(|s| s.normal.dot(n) < ALIKE && s.at.distance(p) < reach)
                    {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Whether `q`, a place of a wall or an opening, is on a rim the wall
    /// ends at square to itself, or nearer to one than `near`.
    fn by_rim(&self, q: Point3, near: f64) -> bool {
        if self.rims.is_empty() {
            return false;
        }
        let k = self.key(q);
        let wide = (near * 2.0 / self.d).ceil() as i32;
        let n = 2 * wide + 1;
        (0..n * n * n).any(|i| {
            let key = (
                k.0 + i % n - wide,
                k.1 + i / n % n - wide,
                k.2 + i / (n * n) - wide,
            );
            self.rims.get(&key).into_iter().flatten().any(|[a, b]| {
                let way = *b - *a;
                let l = (q - *a).dot(way) / way.length_squared().max(1e-300);
                (*a + way * l.clamp(0.0, 1.0)).distance(q) < near
            })
        })
    }

    fn key(&self, p: Point3) -> (i32, i32, i32) {
        let k = (p * (2.0 / self.d)).floor().as_ivec3();
        (k.x, k.y, k.z)
    }

    fn normal(&self, at: Foot) -> Point3 {
        let cell = &self.cells[at.cell];
        let surface = cell.wall.as_ref().unwrap_or(&cell.moved);
        let ((u0, u1), (v0, v1)) = surface.domain();
        let uv = Point2::new(at.uv.x.clamp(u0, u1), at.uv.y.clamp(v0, v1));
        out_of(surface, cell.outward, uv)
    }

    /// The least angle between the walls at two feet that makes a crease.
    fn faded(&self, a: usize, b: usize) -> f64 {
        let slight = |a: usize, b: usize| self.slight.get(&(a, b)).copied().unwrap_or(0.0);
        FADED + slight(a, b)
    }

    /// How far `p` is to the inside, by the wall or the opening at `at`:
    /// how much farther than `d` from the wall, how far in from the
    /// opening.
    fn within(&self, p: Point3, at: Foot) -> (Foot, f64) {
        let surface = self.surface(at.cell);
        let (uv, r) = foot(surface, p, at.uv);
        let at = Foot { cell: at.cell, uv };
        if self.cells[at.cell].door || self.cells[at.cell].wall.is_none() {
            (at, (surface.point_at(uv.x, uv.y) - p).dot(self.normal(at)))
        } else {
            (at, r - self.d)
        }
    }

    /// The opening `p` is out past, if it is past one that is none of
    /// `known`, and how far.
    fn past(&self, p: Point3, known: &[Foot]) -> Option<(Foot, f64)> {
        let k = self.key(p);
        if !self.by_doors.contains(&(k.0 >> 2, k.1 >> 2, k.2 >> 2)) {
            return None;
        }
        let mut best: Option<(f64, &Sample)> = None;
        for x in -4..=4 {
            for y in -4..=4 {
                for z in -4..=4 {
                    for s in self
                        .doors
                        .get(&(k.0 + x, k.1 + y, k.2 + z))
                        .into_iter()
                        .flatten()
                    {
                        let r = s.at.distance(p);
                        if best.is_none_or(|b| r < b.0) {
                            best = Some((r, s));
                        }
                    }
                }
            }
        }
        let (_, s) = best?;
        if known.iter().any(|f| f.cell == s.foot.cell) {
            return None;
        }
        let (at, far) = self.within(p, s.foot);
        (far < -self.within
            && !self.by_rim(reaching(self.surface(at.cell), at.uv).0, self.d * ON_RIM))
        .then_some((at, far))
    }

    /// The place of the walls nearer to `p` than `d`, or the opening `p`
    /// is out past, if there is one, that is none of `known` (places `p`
    /// is `d` in from): the nearest, and by how much ([`Self::within`]).
    fn inner(&self, p: Point3, known: &[Foot]) -> Option<(Foot, f64)> {
        let wall = self.nearer(p, known).map(|(at, r)| (at, r - self.d));
        wall.or_else(|| self.folded(p, known, self.within * 4.0 + self.d * 1e-6))
            .or_else(|| self.past(p, known))
    }

    /// The strip `p` is behind, if it is in the wall inside an inside edge
    /// by more than `least`, and that is none of `known`: past the ends of
    /// both walls, where neither is under it, but short of where the two
    /// meet moved in.
    fn folded(&self, p: Point3, known: &[Foot], least: f64) -> Option<(Foot, f64)> {
        if self.folds.is_empty() {
            return None;
        }
        let k = self.key(p);
        let mut near: BTreeMap<usize, Vec<(f64, f64)>> = BTreeMap::new();
        for x in -2..=2 {
            for y in -2..=2 {
                for z in -2..=2 {
                    let all = self.folded.get(&(k.0 + x, k.1 + y, k.2 + z));
                    for &(fold, t) in all.into_iter().flatten() {
                        let far = self.across_fold(fold, t)[0].distance(p);
                        near.entry(fold).or_default().push((far, t));
                    }
                }
            }
        }
        for (fold, mut from) in near {
            let pair = self.folds[fold];
            if known.iter().any(|f| pair.contains(&f.cell)) {
                continue;
            }
            from.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (t0, t1) = self.cells[pair[0]].moved.domain().0;
            // Where along the edge the plane square to it is that `p` is in.
            let mut t = from[0].1;
            let mut off = f64::INFINITY;
            let mut on = Point3::ZERO;
            for _ in 0..12 {
                let e = (t1 - t0) * 1e-5;
                let (lo, hi) = ((t - e).max(t0), (t + e).min(t1));
                let pace =
                    (self.across_fold(fold, hi)[0] - self.across_fold(fold, lo)[0]) / (hi - lo);
                let fast = pace.length();
                if fast < 1e-12 {
                    break;
                }
                on = pace / fast;
                off = (p - self.across_fold(fold, t)[0]).dot(on);
                if off.abs() < self.d * 1e-7 {
                    break;
                }
                t = (t + off / fast).clamp(t0, t1);
            }
            if off.abs() > self.d * 1e-4 {
                continue;
            }
            // (The line the two meet on may be slid along the edge.)
            let [q, a, m, b] = self.across_fold(fold, t);
            let [a, m, b] = [a, m, b].map(|x| x - on * (x - q).dot(on));
            // In from each strip, toward the edge; and between the two ways
            // from the edge to where they start.
            let depth = |from: Point3| {
                let on = (m - from).normalize_or_zero();
                let to = q - from;
                (p - from).dot((to - on * to.dot(on)).normalize_or_zero())
            };
            let beside = |from: Point3| {
                let on = (from - q).normalize_or_zero();
                let to = m - q;
                (p - q).dot((to - on * to.dot(on)).normalize_or_zero())
            };
            let deep = [depth(a), depth(b)];
            if deep[0].min(deep[1]) <= least || beside(a).min(beside(b)) < -self.within {
                continue;
            }
            let k = usize::from(deep[1] < deep[0]);
            let from = [a, b][k];
            let s = (p - from).dot(m - from) / (m - from).length_squared().max(1e-300);
            let guess = Point2::new(t, s.clamp(0.0, 1.0));
            let uv = foot(&self.cells[pair[k]].moved, p, guess).0;
            return Some((Foot { cell: pair[k], uv }, -deep[k]));
        }
        None
    }

    /// Across an inside edge at `t`: the edge, where the strip of the one
    /// wall starts, where both end, and where the other's starts.
    fn across_fold(&self, fold: usize, t: f64) -> [Point3; 4] {
        let [a, b] = self.folds[fold];
        let at = |c: usize, s: f64| self.cells[c].moved.point_at(t, s);
        let low = at(a, 0.0);
        let n = self.normal(Foot {
            cell: a,
            uv: Point2::new(t, 0.0),
        });
        [low + n * self.d, low, at(a, 1.0), at(b, 0.0)]
    }

    /// The place of the walls nearer to `p` than `d`, if one is, that is
    /// none of `known`: the nearest, and how near.
    fn nearer(&self, p: Point3, known: &[Foot]) -> Option<(Foot, f64)> {
        self.nearer_past(p, known, ON_RIM)
    }

    /// The same, but for places of the walls nearer to a rim a wall ends at
    /// square to itself than `rim`, a share of `d`.
    fn nearer_past(&self, p: Point3, known: &[Foot], rim: f64) -> Option<(Foot, f64)> {
        let d = self.d;
        let near = d * 1.03;
        let k = self.key(p);
        let mut found: Vec<(f64, &Sample)> = Vec::new();
        for x in -3..=3 {
            for y in -3..=3 {
                for z in -3..=3 {
                    for s in self
                        .samples
                        .get(&(k.0 + x, k.1 + y, k.2 + z))
                        .into_iter()
                        .flatten()
                    {
                        let r = s.at.distance(p);
                        if r < near {
                            found.push((r, s));
                        }
                    }
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut tried: Vec<(Point3, usize)> = Vec::new();
        let mut best: Option<(Foot, f64)> = None;
        for (_, s) in found {
            // (From the nearest of each lot only.)
            if tried
                .iter()
                .any(|(at, c)| *c == s.foot.cell && at.distance(s.at) < d * 0.3)
            {
                continue;
            }
            if tried.len() >= 24 {
                break;
            }
            tried.push((s.at, s.foot.cell));
            let cell = &self.cells[s.foot.cell];
            let wall = cell.wall.as_ref().expect("a place of a wall");
            let (uv, r) = foot(wall, p, s.foot.uv);
            if r >= d * (1.0 - 1e-6) - self.within || best.is_some_and(|b| b.1 <= r) {
                continue;
            }
            if !inside(uv, &cell.bounds) || self.by_rim(wall.point_at(uv.x, uv.y), d * rim) {
                continue;
            }
            let at = Foot {
                cell: s.foot.cell,
                uv,
            };
            let n = self.normal(at);
            // (Not square to the wall there: the wall runs on nearer to `p`
            // past the end of this face. By an opening it may end there.)
            if !self.rims.is_empty()
                && (wall.point_at(uv.x, uv.y) - p).dot(n) < r * 0.8
                && self.by_rim(p, d * 1.5)
            {
                continue;
            }
            let own = known.iter().any(|k| {
                let least = self.faded(k.cell, at.cell);
                if self.normal(*k).dot(n) > libm::cos(least) {
                    return true;
                }
                // (A strip inside an inside edge is `d` in from the walls
                // beside it by how it is made.)
                self.cells[k.cell].wall.is_none() && self.beside_strip(k.cell, at, p)
            });
            if !own {
                best = Some((at, r));
            }
        }
        best
    }

    /// Whether `at` is on one of the two walls the strip `c` runs on
    /// between, near its edge.
    fn beside_strip(&self, c: usize, at: Foot, p: Point3) -> bool {
        let Some((e, far)) = self.cells[c].strip else {
            return false;
        };
        let of = self.cells[at.cell].of;
        let along = self.solid.faces[of]
            .loops
            .iter()
            .flatten()
            .any(|s| matches!(s.walk, Walk::Edge { edge, .. } if edge == e));
        let wall = self.cells[at.cell].wall.as_ref();
        along
            && wall.is_some_and(|w| {
                let q = w.point_at(at.uv.x, at.uv.y);
                let edge = &self.solid.edges[e];
                let near = (0..=32)
                    .map(|k| {
                        let t = edge.range.0 + (edge.range.1 - edge.range.0) * f64::from(k) / 32.0;
                        edge.point(t)
                    })
                    .map(|x| x.distance(p))
                    .fold(f64::INFINITY, f64::min);
                q.distance(p) > self.d * 0.9 && near < self.d + far * 3.0
            })
    }

    /// Whether the place `at` of the sheet is on the inside of the wall.
    fn valid(&self, at: Foot) -> Option<(Foot, f64)> {
        let p = reaching(&self.cells[at.cell].moved, at.uv).0;
        self.inner(p, &[at])
    }

    /// The crease in the plane through `on` across `way`, near `feet`.
    fn meet(&self, feet: [Foot; 2], on: Point3, way: Point3) -> Option<Spot> {
        let mut feet = feet;
        let surfaces = feet.map(|f| self.cells[f.cell].moved.clone());
        let mut last = f64::INFINITY;
        for _ in 0..40 {
            let (p, pu, pv) = reaching(&surfaces[0], feet[0].uv);
            let (q, qu, qv) = reaching(&surfaces[1], feet[1].uv);
            let miss = q - p;
            let flat = (on - p).dot(way);
            let off = miss.length().max(flat.abs());
            if off <= self.within * 1e-3 || (off <= self.within * 0.05 && off >= last * 0.5) {
                return Some(Spot {
                    feet,
                    at: (p + q) / 2.0,
                });
            }
            last = off;
            let row = |c: usize| [pu[c], pv[c], -qu[c], -qv[c], miss[c]];
            let x = solved([
                row(0),
                row(1),
                row(2),
                [pu.dot(way), pv.dot(way), 0.0, 0.0, flat],
            ])?;
            // (No farther at once than a part of the thickness.)
            let long = (pu * x[0] + pv * x[1])
                .length()
                .max((qu * x[2] + qv * x[3]).length());
            let by = (self.d * 0.5 / long).min(1.0);
            feet[0].uv += Point2::new(x[0], x[1]) * by;
            feet[1].uv += Point2::new(x[2], x[3]) * by;
            if !feet.iter().all(|f| f.uv.is_finite()) {
                return None;
            }
        }
        None
    }

    /// The crease where its foot `k` is on the use `pcurve` of an edge,
    /// near `t`.
    fn land(
        &self,
        spot: &Spot,
        k: usize,
        (cell, pcurve): (usize, &Curve2),
        range: (f64, f64),
        t: f64,
    ) -> Option<(Spot, f64)> {
        let own = self.cells[cell].moved.clone();
        let mut other = spot.feet[1 - k];
        let theirs = self.cells[other.cell].moved.clone();
        let mut t = t;
        let mut last = f64::INFINITY;
        for _ in 0..40 {
            let (uv, duv) = pcurve.derivative_at(t.clamp(range.0, range.1));
            let (p, pu, pv) = reaching(&own, uv);
            let (q, qu, qv) = reaching(&theirs, other.uv);
            let along = pu * duv.x + pv * duv.y;
            let miss = q - p;
            let off = miss.length();
            if off <= self.within * 1e-2 || (off <= self.within && off >= last * 0.5) {
                let mut feet = [other; 2];
                feet[k] = Foot { cell, uv };
                return Some((
                    Spot {
                        feet,
                        at: (p + q) / 2.0,
                    },
                    t.clamp(range.0, range.1),
                ));
            }
            last = off;
            let row = |c: usize| [along[c], -qu[c], -qv[c], miss[c]];
            let x = solved([row(0), row(1), row(2)])?;
            let long = (along * x[0])
                .length()
                .max((qu * x[1] + qv * x[2]).length());
            let by = (self.d * 0.3 / long).min(1.0);
            t = (t + x[0] * by).clamp(range.0, range.1);
            other.uv += Point2::new(x[1], x[2]) * by;
        }
        None
    }

    /// The way the crease goes at `spot`, and the angle between the walls
    /// at its feet.
    fn along(&self, spot: &Spot) -> (Point3, f64) {
        let [a, b] = spot.feet.map(|f| self.normal(f));
        let across = a.cross(b);
        (
            across.normalize_or_zero(),
            libm::atan2(across.length(), a.dot(b)),
        )
    }

    /// Where the way from `from` to `to` in face `c` first leaves it: the
    /// step it leaves over, and where on its edge.
    fn leaves(
        &self,
        c: usize,
        from: Point2,
        to: Point2,
        came: Option<(usize, f64)>,
    ) -> Option<(f64, (usize, usize), f64)> {
        let way = to - from;
        let mut first: Option<(f64, (usize, usize), f64)> = None;
        for s in &self.cells[c].outline {
            let side = s.b - s.a;
            let den = way.perp_dot(side);
            if den.abs() <= 1e-300 {
                continue;
            }
            let x = (s.a - from).perp_dot(side) / den;
            let y = (s.a - from).perp_dot(way) / den;
            // (Out of the face only: it lies left of its outline.)
            if !(-1e-9..=1.0).contains(&x) || !(-1e-9..=1.0 + 1e-9).contains(&y) || den < 0.0 {
                continue;
            }
            let t = s.t.0 + (s.t.1 - s.t.0) * y;
            let edge = self.cells[c].loops[s.step.0][s.step.1].edge;
            if let Some((was, at)) = came
                && was == edge
            {
                let range = self.edges[edge].range;
                if (t - at).abs() < (range.1 - range.0) * 1e-3 && inside(to, &self.cells[c].bounds)
                {
                    continue;
                }
            }
            if first.is_none_or(|f| x < f.0) {
                first = Some((x, s.step, t));
            }
        }
        first
    }

    /// The crease through `seed`, one way (`sign`): its stretches, each
    /// with its feet on the same two faces.
    fn follow(&self, seed: Spot, sign: f64) -> anyhow::Result<(Vec<Arc2>, bool)> {
        let d = self.d;
        let mut arcs: Vec<Arc2> = Vec::new();
        let mut spots = vec![seed];
        let mut start = End::Around;
        let mut spot = seed;
        let mut came: [Option<(usize, f64)>; 2] = [None, None];
        let (mut way, _) = self.along(&seed);
        way *= sign;
        let mut h = d * 0.1;
        let mut gone = 0.0;
        for _ in 0..20_000 {
            let (now, angle) = self.along(&spot);
            let now = if now.dot(way) < 0.0 { -now } else { now };
            let least = self.faded(spot.feet[0].cell, spot.feet[1].cell);
            if angle < least {
                arcs.push(Arc2 {
                    spots,
                    ends: [start, End::Faded],
                });
                return Ok((arcs, false));
            }
            // (Into a fold: not a side of the inside from there on.)
            let left = self.left(spot.feet[0]).min(self.left(spot.feet[1]));
            let faded = || {
                let [a, b] = spot.feet.map(|f| reaching(self.surface(f.cell), f.uv).0);
                match a.distance(b) < d * 0.2 || angle < least * 4.0 {
                    true => End::Faded,
                    false => End::Folded,
                }
            };
            if left < -0.05 {
                arcs.push(Arc2 {
                    spots,
                    ends: [start, faded()],
                });
                return Ok((arcs, false));
            }
            let to = spot.at + now * h;
            let mut guess = spot.feet;
            for f in &mut guess {
                let (_, du, dv) = reaching(&self.cells[f.cell].moved, f.uv);
                f.uv += level(du, dv, now * h);
            }
            let next = self.meet(guess, to, now).filter(|n| {
                // (No jump to another crease; and turning only so much.)
                let (then, open) = self.along(n);
                let apart = (0..2)
                    .map(|k| {
                        let at = |f: Foot| reaching(self.surface(f.cell), f.uv).0;
                        at(n.feet[k]).distance(at(spot.feet[k]))
                    })
                    .fold(0.0, f64::max);
                n.at.distance(spot.at) < h * 2.0 && apart < d * 0.5 && then.dot(now).abs() > 0.95
                    // (Nor both feet on one place, which are always as far
                    // from it as each other.)
                    && open > angle * 0.5
            });
            let Some(next) = next else {
                h /= 2.0;
                if h < d * 1e-4 {
                    // (Close to where its feet come together, or where the
                    // moved wall folds over, it can no longer be told where
                    // it is.)
                    if angle < least * 4.0 || left < 0.05 {
                        arcs.push(Arc2 {
                            spots,
                            ends: [start, faded()],
                        });
                        return Ok((arcs, false));
                    }
                    bail!(
                        "a crease inside the walls could not be followed past ({:.4}, {:.4}, {:.4})",
                        spot.at.x,
                        spot.at.y,
                        spot.at.z
                    );
                }
                continue;
            };
            // (Past its end, where its feet are one, it would go back the
            // way it came, the one foot where the other was.)
            let between = |s: &Spot| {
                let [a, b] = s.feet.map(|f| reaching(self.surface(f.cell), f.uv).0);
                b - a
            };
            let (was, is) = (between(&spot), between(&next));
            let (a, b) = (was.length(), is.length());
            // (Beside an outside edge the two are one all along.)
            if was.dot(is) < -0.9 * a * b && a.min(b) > self.within && a.max(b) < d {
                h /= 2.0;
                if h < d * 1e-3 {
                    arcs.push(Arc2 {
                        spots,
                        ends: [start, End::Faded],
                    });
                    return Ok((arcs, false));
                }
                continue;
            }
            // Over an edge, with one foot or the other?
            let mut over: Option<(f64, usize, (usize, usize), f64)> = None;
            for (k, &from) in came.iter().enumerate() {
                let (a, b) = (spot.feet[k], next.feet[k]);
                if let Some((x, step, t)) = self.leaves(a.cell, a.uv, b.uv, from)
                    && over.is_none_or(|o| x < o.0)
                {
                    over = Some((x, k, step, t));
                }
            }
            // (Right back over the edge it came over? Then it runs along
            // that edge, more or less: looked at more closely.)
            if let Some((_, k, step, t)) = over
                && let Some((was, at)) = came[k]
                && self.cells[spot.feet[k].cell].loops[step.0][step.1].edge == was
                && (t - at).abs() < 0.05 * (self.edges[was].range.1 - self.edges[was].range.0)
                && h > d * 2e-3
            {
                h /= 2.0;
                continue;
            }
            let lost = |f: Foot| {
                let (lo, hi) = self.reach(f.cell);
                let slack = (hi - lo) * 0.05;
                f.uv.cmplt(lo - slack).any() || f.uv.cmpgt(hi + slack).any()
            };
            ensure!(
                over.is_some() || !next.feet.iter().any(|f| lost(*f)),
                "a crease inside the walls was lost near ({:.4}, {:.4}, {:.4})",
                spot.at.x,
                spot.at.y,
                spot.at.z
            );
            let target = match over {
                None => (next, None),
                Some((_, k, step, t)) => {
                    let lands = |k: usize, step: (usize, usize), t: f64| {
                        let c = spot.feet[k].cell;
                        let step = &self.cells[c].loops[step.0][step.1];
                        let range = self.edges[step.edge].range;
                        let (at, t) = self.land(&next, k, (c, &step.pcurve), range, t)?;
                        (at.at.distance(spot.at) < 3.0 * h)
                            .then_some((at, Some((k, step.edge, t, c))))
                    };
                    // (Was the other foot over an edge of its own before
                    // that? By a corner the two may be all but at once.)
                    let first = lands(k, step, t).map(|landed| {
                        let (from, to) = (spot.feet[1 - k], landed.0.feet[1 - k]);
                        if inside(to.uv, &self.cells[to.cell].bounds) {
                            return landed;
                        }
                        let sooner = self.leaves(from.cell, from.uv, to.uv, came[1 - k]);
                        let sooner = sooner
                            .and_then(|(_, step, t)| lands(1 - k, step, t))
                            .filter(|s| {
                                let near = s.0.at.distance(spot.at);
                                near + self.within < landed.0.at.distance(spot.at)
                            });
                        sooner.unwrap_or(landed)
                    });
                    let Some(landed) = first else {
                        h /= 2.0;
                        ensure!(h > d * 1e-5, "a crease could not be led over an edge");
                        continue;
                    };
                    landed
                }
            };
            // Another wall as near before that?
            if let Some((third, _)) = self.inner(target.0.at, &target.0.feet) {
                let (mut lo, mut hi) = (0.0, target.0.at.distance(spot.at));
                let mut last = spot;
                for _ in 0..45 {
                    let mid = (lo + hi) / 2.0;
                    let share = mid / h;
                    let mut guess = spot.feet;
                    for (g, n) in guess.iter_mut().zip(next.feet) {
                        g.uv += (n.uv - g.uv) * share;
                    }
                    let Some(at) = self.meet(guess, spot.at + now * mid, now) else {
                        break;
                    };
                    if self.within(at.at, third).1 < 0.0 {
                        hi = mid;
                    } else {
                        lo = mid;
                        last = at;
                    }
                }
                if last.at.distance(spots[spots.len() - 1].at) > self.within {
                    spots.push(last);
                }
                arcs.push(Arc2 {
                    spots,
                    ends: [start, End::Third],
                });
                return Ok((arcs, false));
            }
            gone += target.0.at.distance(spot.at);
            // Back where it started? (On this step, however short of the
            // step's end: it may have started right beside an edge.)
            let step = target.0.at.distance(spot.at);
            let ahead = (seed.at - spot.at).dot(now);
            if gone > step
                && ahead > 0.0
                && ahead <= step + self.within
                && seed.at.distance(spot.at + now * ahead) < step * 0.5 + self.within
                && (0..2).all(|k| {
                    let (a, b, c) = (spot.feet[k], target.0.feet[k], seed.feet[k]);
                    // (Not on the other side of a seam.)
                    a.cell == c.cell && {
                        let at = |f: Foot| reaching(self.surface(f.cell), f.uv).0;
                        let half = Foot {
                            cell: a.cell,
                            uv: (a.uv + c.uv) / 2.0,
                        };
                        let wide = at(a).distance(at(b)) * 2.0 + self.within * 4.0;
                        at(half).distance(at(a)) < wide && at(c).distance(at(a)) < wide
                    }
                })
            {
                spots.push(seed);
                arcs.push(Arc2 {
                    spots,
                    ends: [start, End::Around],
                });
                return Ok((arcs, true));
            }
            if target.0.at.distance(spots[spots.len() - 1].at) > self.within {
                spots.push(target.0);
            }
            way = now;
            spot = target.0;
            if let Some((_, e, t, _)) = target.1 {
                let edge = &self.edges[e];
                let near = self.within * 4.0 + self.d * 1e-6;
                let at = [edge.range.0, edge.range.1];
                let corner = (0..2).find(|&k| {
                    edge.curve.point_at(at[k]).distance(target.0.at) < near
                        && (t - at[k]).abs() < (at[1] - at[0]) * 1e-3
                });
                if let Some(k) = corner {
                    arcs.push(Arc2 {
                        spots,
                        ends: [start, End::Corner(e, k)],
                    });
                    return Ok((arcs, false));
                }
            }
            if let Some((k, e, t, c)) = target.1 {
                arcs.push(Arc2 {
                    spots: std::mem::take(&mut spots),
                    ends: [start, End::Over(e, t)],
                });
                let edge = &self.edges[e];
                let from = edge.uses.iter().position(|u| {
                    u.0 == c && u.1.point_at(t).distance(spot.feet[k].uv) < 1e-9 + 1e-9 * t.abs()
                });
                let next = match (from, edge.uses.len()) {
                    (Some(i), 2) => &edge.uses[1 - i],
                    (None, 2) => {
                        let i = edge.uses.iter().position(|u| u.0 != c).unwrap_or(1);
                        &edge.uses[i]
                    }
                    _ => return Ok((arcs, false)),
                };
                spot.feet[k] = Foot {
                    cell: next.0,
                    uv: next.1.point_at(t),
                };
                came[k] = Some((e, t));
                // (The two faces may stand a little apart there.)
                let from = self
                    .land(&spot, k, (next.0, &next.1), edge.range, t)
                    .filter(|l| l.0.at.distance(spot.at) < d * 0.05);
                if let Some((at, _)) = from {
                    spot = at;
                }
                // (Over a sharp edge of the sheet, on into the next face,
                // whichever way that is.)
                let (ahead, _) = self.along(&spot);
                let (_, du, dv) = reaching(&self.cells[next.0].moved, spot.feet[k].uv);
                let within = |by: Point3| {
                    let uv = spot.feet[k].uv + level(du, dv, by);
                    inside(uv, &self.cells[next.0].bounds)
                };
                let into = |way: Point3| within(way * (h * 0.1));
                // (The two faces may stand a hair apart there: told from
                // farther in too.)
                let far = h.max(d * 0.03);
                if ahead.dot(way).abs() < 0.9 {
                    way = if into(ahead) { ahead } else { -ahead };
                } else if !into(way) && !within(way * far) && into(-way) && within(-way * far) {
                    // (Over the slightest of edges a crease all but as
                    // slight can turn back, along its other side.)
                    way = -way;
                }
                spots = vec![spot];
                start = End::Over(e, t);
                h = h.max(d * 0.02);
                continue;
            }
            h = (h * 1.4).min(d * 0.15);
        }
        bail!("a crease inside the walls comes to no end")
    }

    fn surface(&self, c: usize) -> &NurbsSurface {
        self.cells[c].wall.as_ref().unwrap_or(&self.cells[c].moved)
    }

    /// Every crease of the sheet.
    fn creases(&self) -> anyhow::Result<Vec<Arc2>> {
        let d = self.d;
        let mut all: Vec<Arc2> = Vec::new();
        // (Followed into a fold: only so as not to do it again.)
        let mut folds: Vec<Arc2> = Vec::new();
        for c in 0..self.cells.len() {
            let (nu, nv) = self.grid(c, d * self.fine, 260);
            let (lo, hi) = self.reach(c);
            let e = 1e-5;
            let uv = |i: usize, j: usize| {
                let share = Point2::new(
                    e + (1.0 - 2.0 * e) * i as f64 / nu as f64,
                    e + (1.0 - 2.0 * e) * j as f64 / nv as f64,
                );
                lo + (hi - lo) * share
            };
            // (None: not in the face.)
            workpiece_core::cancel::checkpoint();
            // (In blocks: nothing is looked for where only the one wall is.)
            const BLOCK: usize = 8;
            let (bu, bv) = (nu / BLOCK + 1, nv / BLOCK + 1);
            let clear: Vec<bool> = each(bu, |i| {
                let row = (0..bv).map(|j| {
                    let ends = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| {
                        let at = |k: usize, x: usize, n: usize| ((k + x) * BLOCK).min(n);
                        uv(at(i, x, nu), at(j, y, nv))
                    });
                    let middle = (ends[0] + ends[3]) / 2.0;
                    let place = |uv| reaching(&self.cells[c].moved, uv).0;
                    let far = ends.map(|e| place(e).distance(place(middle)));
                    let far = far.into_iter().fold(0.0, f64::max) * 1.2 + d * 0.3;
                    self.clear(
                        Foot {
                            cell: c,
                            uv: middle,
                        },
                        far,
                    )
                });
                row.collect::<Vec<_>>()
            })
            .concat();
            let state: Vec<Option<bool>> = each(nu + 1, |i| {
                let row = (0..=nv).map(|j| {
                    if clear[i / BLOCK * bv + j / BLOCK] {
                        return None;
                    }
                    let at = uv(i, j);
                    inside(at, &self.cells[c].bounds)
                        .then(|| self.valid(Foot { cell: c, uv: at }).is_none())
                });
                row.collect::<Vec<_>>()
            })
            .concat();
            for i in 0..=nu {
                for j in 0..=nv {
                    for (k, l) in [(i + 1, j), (i, j + 1)] {
                        if k > nu || l > nv {
                            continue;
                        }
                        let (a, b) = (state[i * (nv + 1) + j], state[k * (nv + 1) + l]);
                        let (Some(a), Some(b)) = (a, b) else {
                            continue;
                        };
                        if a == b {
                            continue;
                        }
                        let (good, bad) = if a {
                            (uv(i, j), uv(k, l))
                        } else {
                            (uv(k, l), uv(i, j))
                        };
                        let Some(seed) = self.seed(c, good, bad) else {
                            continue;
                        };
                        let known = all.iter().chain(&folds).any(|arc| {
                            arc.spots.windows(2).any(|w| {
                                let (p, q) = (w[0].at, w[1].at);
                                let l = ((seed.at - p).dot(q - p)
                                    / (q - p).length_squared().max(1e-300))
                                .clamp(0.0, 1.0);
                                (p + (q - p) * l).distance(seed.at) < d * 0.01
                            })
                        });
                        if known {
                            continue;
                        }
                        let (ahead, around) = self.follow(seed, 1.0)?;
                        if around {
                            // (Where it was found is no end of it.)
                            let mut ahead = ahead;
                            if ahead.len() > 1 {
                                let first = ahead.remove(0);
                                let last = ahead.last_mut().expect("more than one");
                                last.spots.extend(first.spots.into_iter().skip(1));
                                last.ends[1] = first.ends[1];
                            }
                            all.extend(ahead);
                            continue;
                        }
                        let folded = |arcs: &[Arc2]| arcs.iter().any(|a| a.ends[1] == End::Folded);
                        if folded(&ahead) {
                            folds.extend(ahead);
                            continue;
                        }
                        let (mut back, _) = self.follow(seed, -1.0)?;
                        if folded(&back) {
                            folds.extend(ahead);
                            folds.extend(back);
                            continue;
                        }
                        // The two as one, through the seed.
                        for arc in &mut back {
                            arc.spots.reverse();
                            arc.ends.reverse();
                        }
                        back.reverse();
                        let mut ahead = ahead.into_iter();
                        let (mut middle, first) = (
                            back.pop().context("a crease")?,
                            ahead.next().context("a crease")?,
                        );
                        middle.spots.extend(first.spots.into_iter().skip(1));
                        middle.ends[1] = first.ends[1];
                        all.extend(back);
                        all.push(middle);
                        all.extend(ahead);
                    }
                }
            }
        }
        // (Each once: twice over, the faces it bounds would be too.)
        let cells = |arc: &Arc2| {
            let [p, q] = arc.spots[arc.spots.len() / 2].feet.map(|f| f.cell);
            (p.min(q), p.max(q))
        };
        let on = |p: Point3, arc: &Arc2| {
            arc.spots.windows(2).any(|w| {
                let way = w[1].at - w[0].at;
                let l = (p - w[0].at).dot(way) / way.length_squared().max(1e-300);
                (w[0].at + way * l.clamp(0.0, 1.0)).distance(p) < d * 0.01
            })
        };
        let mut once: Vec<Arc2> = Vec::new();
        for a in all {
            let long: f64 = a.spots.windows(2).map(|w| w[0].at.distance(w[1].at)).sum();
            if long >= d * 0.05 {
                let m = a.spots.len() / 2;
                let p = (a.spots[m - 1].at + a.spots[m].at) / 2.0;
                let twice: Vec<&Arc2> = once
                    .iter()
                    .filter(|b| cells(b) == cells(&a) && on(p, b))
                    .collect();
                // (All of it, from the other end maybe: the same.)
                let same = |b: &&Arc2| {
                    a.spots.iter().all(|s| on(s.at, b)) && b.spots.iter().all(|s| on(s.at, &a))
                };
                if twice.iter().any(same) {
                    continue;
                }
                ensure!(
                    twice.is_empty(),
                    "a crease inside the walls was found twice, near ({:.4}, {:.4}, {:.4})",
                    p.x,
                    p.y,
                    p.z
                );
            }
            once.push(a);
        }
        Ok(once)
    }

    /// How much of the wall's size is left at `foot` when it is moved in,
    /// in the direction it shrinks the most in: less than nothing where the
    /// wall is bent more tightly than it is thick. The moved wall has folded
    /// over there, and nothing of it is a side of the inside: another place
    /// of the wall is nearer.
    fn left(&self, foot: Foot) -> f64 {
        let (_, mu, mv) = reaching(&self.cells[foot.cell].moved, foot.uv);
        let (_, wu, wv) = reaching(self.surface(foot.cell), foot.uv);
        let (a, b) = (level(wu, wv, mu), level(wu, wv, mv));
        let (half, det) = ((a.x + b.y) / 2.0, a.perp_dot(b));
        half - (half * half - det).max(0.0).sqrt()
    }

    /// The crease between a place of face `c` that is inside and one that
    /// is not.
    fn seed(&self, c: usize, mut good: Point2, mut bad: Point2) -> Option<Spot> {
        for _ in 0..40 {
            let mid = (good + bad) / 2.0;
            if self.valid(Foot { cell: c, uv: mid }).is_some() {
                bad = mid;
            } else {
                good = mid;
            }
        }
        let own = Foot { cell: c, uv: bad };
        let (other, _) = self.valid(own)?;
        let p = reaching(&self.cells[c].moved, bad).0;
        let feet = [own, other];
        let (way, angle) = self.along(&Spot { feet, at: p });
        if angle < self.faded(c, other.cell) {
            return None;
        }
        let spot = self.meet(feet, p, way)?;
        let (_, angle) = self.along(&spot);
        let clear = angle >= self.faded(c, other.cell)
            && spot.at.distance(p) < self.d * 0.05
            && self.inner(spot.at, &spot.feet).is_none()
            && spot
                .feet
                .iter()
                .all(|f| inside(f.uv, &self.cells[f.cell].bounds));
        clear.then_some(spot)
    }

    /// What of the sheet is on the inside of the walls.
    #[allow(clippy::too_many_lines)]
    fn trimmed(&self) -> anyhow::Result<Solid> {
        let (d, solid) = (self.d, self.solid);
        let creases = self.creases()?;
        // (What of the body stays keeps its place: the walls, and the
        // edges around the openings.)
        let mut out = solid.clone();
        out.faces.clear();
        let vertex = |out: &mut Solid, p: Point3| {
            out.vertices.push(Vertex {
                point: p,
                tolerance: self.within,
                name: None,
            });
            out.vertices.len() - 1
        };
        // The corners of the sheet: an end of an edge is the start of the
        // next around a face.
        let n = self.edges.len();
        let mut root: Vec<usize> = (0..2 * n).collect();
        fn find(root: &mut [usize], mut k: usize) -> usize {
            while root[k] != k {
                root[k] = root[root[k]];
                k = root[k];
            }
            k
        }
        for ring in self.cells.iter().flat_map(|c| &c.loops) {
            for (k, step) in ring.iter().enumerate() {
                let next = &ring[(k + 1) % ring.len()];
                let a = step.edge * 2 + usize::from(!step.reversed);
                let b = next.edge * 2 + usize::from(next.reversed);
                let (a, b) = (find(&mut root, a), find(&mut root, b));
                root[a] = b;
            }
        }
        for (e, edge) in self.edges.iter().enumerate() {
            if edge.rim == Rim::Point {
                let (a, b) = (find(&mut root, e * 2), find(&mut root, e * 2 + 1));
                root[a] = b;
            }
        }
        let mut corners: BTreeMap<usize, Vec<(Point3, Rim)>> = BTreeMap::new();
        for (e, edge) in self.edges.iter().enumerate() {
            for (k, t) in [edge.range.0, edge.range.1].into_iter().enumerate() {
                let r = find(&mut root, e * 2 + k);
                corners
                    .entry(r)
                    .or_default()
                    .push((edge.curve.point_at(t), edge.rim));
            }
        }
        // (An end of a face past a crease is where the wall is, not moved.)
        let corners: BTreeMap<usize, Vec<Point3>> = corners
            .into_iter()
            .map(|(r, all)| {
                let moved = all.iter().filter(|c| c.1 != Rim::End).map(|c| c.0);
                let moved: Vec<Point3> = moved.collect();
                let any = all.iter().map(|c| c.0).collect();
                (r, if moved.is_empty() { any } else { moved })
            })
            .collect();
        let mut corner: BTreeMap<usize, usize> = BTreeMap::new();
        for (e, edge) in self.edges.iter().enumerate() {
            if let Some(own) = edge.own {
                for (k, &v) in solid.edges[own].ends.iter().enumerate() {
                    let r = find(&mut root, e * 2 + k);
                    corner.insert(r, v);
                }
            }
        }
        for (r, all) in &corners {
            if corner.contains_key(r) {
                continue;
            }
            let mean = all.iter().sum::<Point3>() / all.len() as f64;
            corner.insert(*r, vertex(&mut out, mean));
        }
        // The ends of the creases, one where they meet; and what of them
        // is on which edge.
        let mut marks: Vec<Vec<(f64, usize)>> = vec![Vec::new(); n];
        let mut thirds: Vec<usize> = Vec::new();
        // (A stretch no longer than the faces it is on are placed closely
        // is one place: its two ends, and all that ends there.)
        let mut short: Vec<(Point3, usize)> = Vec::new();
        let mut creases = creases;
        creases.retain(|arc| {
            let close = arc.spots[0].feet.map(|f| self.cells[f.cell].tolerance);
            let long: f64 = arc
                .spots
                .windows(2)
                .map(|w| w[0].at.distance(w[1].at))
                .sum();
            let ends = [arc.spots[0].at, arc.spots[arc.spots.len() - 1].at];
            if arc.ends.contains(&End::Around)
                || arc.ends.contains(&End::Faded) && long > self.within * 4.0
                || long > 3.0 * (close[0] + close[1])
            {
                return true;
            }
            let near = self.d * 1e-3 + 2.0 * (close[0] + close[1]);
            let sharp = arc.ends.iter().find_map(|end| match end {
                End::Corner(e, k) => Some(corner[&find(&mut root, e * 2 + k)]),
                _ => None,
            });
            let known = short
                .iter()
                .find(|s| ends.iter().any(|p| s.0.distance(*p) < near));
            let v = sharp.or(known.map(|s| s.1));
            let v = v.unwrap_or_else(|| vertex(&mut out, (ends[0] + ends[1]) / 2.0));
            for (end, at) in arc.ends.iter().zip(ends) {
                short.push((at, v));
                if let End::Over(e, t) = end {
                    marks[*e].push((*t, v));
                }
            }
            false
        });
        let mut ends: Vec<[usize; 2]> = Vec::new();
        // (What is left of an outside edge past where its crease fades out:
        // what the two faces have of it, from where, to which end.)
        let mut stubs: Vec<([usize; 2], (f64, usize), usize)> = Vec::new();
        for arc in &creases {
            let mut own = [0; 2];
            for k in 0..2 {
                let spot = if k == 0 {
                    &arc.spots[0]
                } else {
                    &arc.spots[arc.spots.len() - 1]
                };
                own[k] = match arc.ends[k] {
                    End::Around if k == 1 && arc.ends[0] == End::Around => own[0],
                    End::Corner(e, k) => corner[&find(&mut root, e * 2 + k)],
                    End::Around | End::Third => {
                        let whole = short.iter().find(|s| s.0.distance(spot.at) < d * 1e-3);
                        let near = thirds
                            .iter()
                            .copied()
                            .find(|&v| out.vertices[v].point.distance(spot.at) < d * 2e-3);
                        near.or(whole.map(|s| s.1)).unwrap_or_else(|| {
                            let v = vertex(&mut out, spot.at);
                            thirds.push(v);
                            v
                        })
                    }
                    // (All but faded out as it comes to the edge itself.)
                    End::Over(e, _)
                        if self.edges[e].rim == Rim::End
                            && self.along(spot).1 < 0.05
                            && self.stub(spot).is_some() =>
                    {
                        let (uses, t, k) = self.stub(spot).expect("it is some");
                        let v = vertex(&mut out, spot.at);
                        stubs.push((uses, (t, v), k));
                        v
                    }
                    End::Over(e, t) => {
                        // (The stretch before it ends where this starts.)
                        let range = self.edges[e].range;
                        let same = |t2: f64| (t2 - t).abs() < (range.1 - range.0) * 1e-6;
                        let known = marks[e].iter().find(|m| {
                            same(m.0) && out.vertices[m.1].point.distance(spot.at) < d * 0.05
                        });
                        match known {
                            Some(m) => m.1,
                            None => {
                                let v = vertex(&mut out, spot.at);
                                marks[e].push((t, v));
                                v
                            }
                        }
                    }
                    End::Faded | End::Folded => {
                        // On the edge its feet come together over; or at the
                        // corner, where the two only share that (the end of
                        // an outside edge that runs out into a smooth wall).
                        let one = spot.feet[0].cell == spot.feet[1].cell;
                        let edge = self.between(spot).filter(|b| b.2 < d * 0.02);
                        let sharp = self.corner_between(spot).filter(|c| c.2 < d * 0.05);
                        let stub = self.stub(spot).filter(|_| !one && edge.is_none());
                        match (edge, sharp) {
                            _ if one => vertex(&mut out, spot.at),
                            _ if stub.is_some() => {
                                let (uses, t, k) = stub.expect("it is some");
                                let v = vertex(&mut out, spot.at);
                                stubs.push((uses, (t, v), k));
                                v
                            }
                            (Some((e, t, _)), _) => {
                                let v = vertex(&mut out, spot.at);
                                marks[e].push((t, v));
                                v
                            }
                            (None, Some((e, k, _))) => corner[&find(&mut root, e * 2 + k)],
                            (None, None) => bail!(
                                "a crease fades out between two walls apart, near ({:.4}, \
                                 {:.4}, {:.4}): {:?} {:?}",
                                spot.at.x,
                                spot.at.y,
                                spot.at.z,
                                self.between(spot).map(|b| b.2 / d),
                                self.corner_between(spot).map(|b| b.2 / d)
                            ),
                        }
                    }
                };
            }
            ends.push(own);
        }
        // The steps around what is left of every face.
        struct Half {
            step: Use,
            from: usize,
            to: usize,
            leaves: Point2,
            comes: Point2,
        }
        // (And what each edge at the end of a wall square to itself is cut in:
        // the one part the end's own, the other the opening's that stays.)
        let mut parts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let mut halves: Vec<Vec<Half>> = self.cells.iter().map(|_| Vec::new()).collect();
        for &(uses, (t, v), k) in &stubs {
            let of = uses.map(|e| (&self.edges[e], &self.edges[e].uses[0]));
            let range = of[0].0.range;
            let (a, b) = if k == 1 { (t, range.1) } else { (range.0, t) };
            let sharp = corner[&find(&mut root, uses[0] * 2 + k)];
            let (va, vb) = if k == 1 { (v, sharp) } else { (sharp, v) };
            let on = |(_, (c, pcurve)): (&SheetEdge, &(usize, Arc<Curve2>)), t: f64| {
                reaching(&self.cells[*c].moved, pcurve.point_at(t)).0
            };
            let mut at = |t: f64| Ok(vec![(on(of[0], t) + on(of[1], t)) / 2.0]);
            let loose = d * 0.01;
            let curve = fitted((a, b), &[], &mut at, &farthest, (self.within, loose))?.remove(0);
            let apart = (0..=8)
                .map(|i| a + (b - a) * f64::from(i) / 8.0)
                .map(|t| on(of[0], t).distance(on(of[1], t)))
                .fold(self.within, f64::max);
            out.edges.push(Edge {
                curve: Arc::new(curve),
                range: (a, b),
                ends: [va, vb],
                tolerance: apart,
                name: None,
                also: Vec::new(),
                smooth: true,
            });
            let made = out.edges.len() - 1;
            for (e, (_, (c, pcurve))) in uses.into_iter().zip(of) {
                let own = self.cells[*c].loops.iter().flatten().find(|s| s.edge == e);
                let reversed = own.context("an edge of no face")?.reversed;
                let (p, q) = (pcurve.point_at(a), pcurve.point_at(b));
                let (from, to, leaves, comes) = if reversed {
                    (vb, va, q, p)
                } else {
                    (va, vb, p, q)
                };
                halves[*c].push(Half {
                    step: Use {
                        walk: Walk::Edge {
                            edge: made,
                            reversed,
                        },
                        pcurve: pcurve.clone(),
                    },
                    from,
                    to,
                    leaves,
                    comes,
                });
            }
        }
        for (e, edge) in self.edges.iter().enumerate() {
            if stubs.iter().any(|s| s.0.contains(&e)) {
                continue;
            }
            let (t0, t1) = edge.range;
            let mut stops = marks[e].clone();
            stops.push((t0, corner[&find(&mut root, e * 2)]));
            stops.push((t1, corner[&find(&mut root, e * 2 + 1)]));
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            for w in stops.windows(2) {
                let ((a, va), (b, vb)) = (w[0], w[1]);
                if b - a <= (t1 - t0) * 1e-9 {
                    continue;
                }
                let door_of = |u: &&(usize, Arc<Curve2>)| self.cells[u.0].door;
                let square = edge.uses.len() == 2 && edge.uses.iter().filter(door_of).count() == 1;
                let looked = edge.uses.iter().find(door_of).filter(|_| square);
                let looked = looked.unwrap_or(&edge.uses[0]);
                let good = [0.5, 0.31, 0.73]
                    .into_iter()
                    .filter(|x| {
                        let (cell, pcurve) = looked;
                        let uv = pcurve.point_at(a + (b - a) * x);
                        self.valid(Foot { cell: *cell, uv }).is_none()
                    })
                    .count();
                // (Of an opening, what is left is what is wall.)
                let door = self.cells[edge.uses[0].0].door;
                if !square && door != (good < 2) {
                    ensure!(
                        !door || edge.rim != Rim::End,
                        "the inside of the walls comes out at an opening's edge"
                    );
                    continue;
                }
                let long = edge
                    .curve
                    .point_at(a)
                    .distance(edge.curve.point_at((a + b) / 2.0));
                ensure!(
                    door || square || edge.rim != Rim::End || long < d * 1e-2,
                    "the walls moved in do not meet inside an outside edge, near ({:.4}, {:.4}, \
                     {:.4})",
                    edge.curve.point_at((a + b) / 2.0).x,
                    edge.curve.point_at((a + b) / 2.0).y,
                    edge.curve.point_at((a + b) / 2.0).z
                );
                if !door && edge.rim == Rim::End {
                    continue;
                }
                if edge.rim == Rim::Point {
                    let (c, pcurve) = &edge.uses[0];
                    halves[*c].push(Half {
                        step: Use {
                            walk: Walk::Pole {
                                vertex: va,
                                range: (a, b),
                            },
                            pcurve: pcurve.clone(),
                        },
                        from: va,
                        to: vb,
                        leaves: pcurve.point_at(a),
                        comes: pcurve.point_at(b),
                    });
                    continue;
                }
                let whole = stops.len() == 2;
                let made = match edge.own.filter(|_| whole) {
                    Some(own) => own,
                    None => {
                        out.edges.push(Edge {
                            curve: edge.curve.clone(),
                            range: (a, b),
                            ends: [va, vb],
                            tolerance: self.within,
                            name: None,
                            also: Vec::new(),
                            smooth: if square { good < 2 } else { !door },
                        });
                        out.edges.len() - 1
                    }
                };
                if square && let Some(own) = edge.own {
                    out.edges[made].smooth = good < 2 && solid.edges[own].smooth;
                    parts.entry(own).or_default().push(made);
                }
                for (c, pcurve) in &edge.uses {
                    if square && self.cells[*c].door != (good < 2) {
                        continue;
                    }
                    let own = self.cells[*c]
                        .loops
                        .iter()
                        .flatten()
                        .find(|s| s.edge == e && Arc::ptr_eq(&s.pcurve, pcurve));
                    let reversed = own.context("an edge of no face")?.reversed;
                    let at = |t: f64| pcurve.point_at(t);
                    let (from, to, leaves, comes) = if reversed {
                        (vb, va, at(b), at(a))
                    } else {
                        (va, vb, at(a), at(b))
                    };
                    let walk = Walk::Edge {
                        edge: made,
                        reversed,
                    };
                    let step = Use {
                        walk,
                        pcurve: pcurve.clone(),
                    };
                    halves[*c].push(Half {
                        step,
                        from,
                        to,
                        leaves,
                        comes,
                    });
                }
            }
        }
        for (arc, own) in creases.iter().zip(&ends) {
            let (curve, pcurves) = self.crease_curves(arc)?;
            let range = curve.domain();
            out.edges.push(Edge {
                curve: Arc::new(curve),
                range,
                ends: *own,
                tolerance: self.within,
                name: None,
                also: Vec::new(),
                smooth: false,
            });
            let made = out.edges.len() - 1;
            let spot = &arc.spots[arc.spots.len() / 2];
            let before = &arc.spots[(arc.spots.len() / 2).max(1) - 1];
            let on = (spot.at - before.at).normalize_or_zero();
            for k in 0..2 {
                // The face is on the side of the crease that goes away
                // from the wall at the other foot.
                let own_n = self.normal(spot.feet[k]);
                let away = -self.normal(spot.feet[1 - k]);
                let left = {
                    let own = if self.cells[spot.feet[k].cell].outward {
                        own_n
                    } else {
                        -own_n
                    };
                    own.cross(on)
                };
                let door = self.cells[spot.feet[k].cell].door;
                let reversed = (left.dot(away) < 0.0) != door;
                let (a, b) = range;
                let at = |t: f64| pcurves[k].point_at(t);
                let (from, to, leaves, comes) = if reversed {
                    (own[1], own[0], at(b), at(a))
                } else {
                    (own[0], own[1], at(a), at(b))
                };
                let walk = Walk::Edge {
                    edge: made,
                    reversed,
                };
                let step = Use {
                    walk,
                    pcurve: pcurves[k].clone(),
                };
                halves[spot.feet[k].cell].push(Half {
                    step,
                    from,
                    to,
                    leaves,
                    comes,
                });
            }
        }
        // Around each face, step after step.
        let mut inner: Vec<(usize, bool)> = Vec::new();
        let halves_were: Vec<usize> = halves.iter().map(Vec::len).collect();
        for (c, own) in halves.iter_mut().enumerate() {
            let cell = &self.cells[c];
            let mut rings: Vec<Vec<Use>> = Vec::new();
            while let Some(first) = own.pop() {
                let (start, mut at, mut uv) = (first.from, first.to, first.comes);
                let begun = first.leaves;
                let mut ring = vec![first.step];
                loop {
                    let next = (0..own.len())
                        .filter(|&k| own[k].from == at)
                        .min_by(|&a, &b| {
                            own[a]
                                .leaves
                                .distance(uv)
                                .total_cmp(&own[b].leaves.distance(uv))
                        });
                    let near = next.map(|k| own[k].leaves.distance(uv));
                    if at == start && near.is_none_or(|x| begun.distance(uv) <= x) {
                        break;
                    }
                    let Some(k) = next else {
                        let p = out.vertices[at].point;
                        bail!(
                            "the inside of the wall {:?} does not close around ({:.4}, {:.4}, \
                             {:.4})",
                            self.solid.faces[cell.of]
                                .name
                                .as_deref()
                                .unwrap_or("of the body"),
                            p.x,
                            p.y,
                            p.z
                        );
                    };
                    let half = own.swap_remove(k);
                    (at, uv) = (half.to, half.comes);
                    ring.push(half.step);
                }
                rings.push(ring);
            }
            // Each outline with the holes in it: a face of its own.
            let laid: Vec<Vec<Point2>> = rings
                .iter()
                .map(|ring| {
                    ring.iter()
                        .flat_map(|step| {
                            let (a, b) = out.span(step);
                            (0..32).map(move |k| {
                                step.pcurve.point_at(a + (b - a) * f64::from(k) / 32.0)
                            })
                        })
                        .collect()
                })
                .collect();
            let area = |ring: &[Point2]| {
                (0..ring.len())
                    .map(|k| ring[k].perp_dot(ring[(k + 1) % ring.len()]))
                    .sum::<f64>()
            };
            let outer: Vec<usize> = (0..rings.len()).filter(|&k| area(&laid[k]) > 0.0).collect();
            // (Around a seam, no outline goes around the others.)
            let alone = outer.len() <= 1;
            let mut taken: Vec<Vec<usize>> = outer.iter().map(|k| vec![*k]).collect();
            if alone {
                taken = if rings.is_empty() {
                    Vec::new()
                } else {
                    vec![(0..rings.len()).collect()]
                };
            } else {
                for k in (0..rings.len()).filter(|k| !outer.contains(k)) {
                    let around = outer
                        .iter()
                        .enumerate()
                        .filter(|(_, o)| inside(laid[k][0], std::slice::from_ref(&laid[**o])))
                        .min_by(|a, b| area(&laid[*a.1]).total_cmp(&area(&laid[*b.1])))
                        .map(|(i, _)| i)
                        .context("a hole in the inside of a wall is in no part of it")?;
                    taken[around].push(k);
                }
            }
            for (part, own_part) in taken.into_iter().enumerate() {
                if cell.door {
                    let own = &solid.faces[cell.of];
                    let suffix = |n: &String| {
                        if part == 0 {
                            n.clone()
                        } else {
                            format!("{n}/{part}")
                        }
                    };
                    out.faces.push(Face {
                        loops: own_part.into_iter().map(|k| rings[k].clone()).collect(),
                        name: own.name.as_ref().map(suffix),
                        ..own.clone()
                    });
                    continue;
                }
                inner.push((out.faces.len(), cell.end));
                let name = match (cell.strip, part) {
                    (None, 0) => format!("thick/f{}/far", cell.of),
                    (None, k) => format!("thick/f{}/far{k}", cell.of),
                    (Some((e, _)), 0) => format!("thick/f{}/on{e}", cell.of),
                    (Some((e, _)), k) => format!("thick/f{}/on{e}/{k}", cell.of),
                };
                out.faces.push(Face {
                    surface: cell.moved.clone(),
                    outward: !cell.outward,
                    loops: own_part.into_iter().map(|k| rings[k].clone()).collect(),
                    tolerance: cell.tolerance,
                    name: Some(name),
                    also: Vec::new(),
                    smooth: Vec::new(),
                });
            }
        }
        if self
            .cells
            .iter()
            .zip(&halves_were)
            .all(|(c, n)| c.door || *n == 0)
        {
            // (No point is as far in: all of it is wall.)
            return Ok(solid.clone());
        }
        self.measured(&out, &inner)?;
        let doors: Vec<usize> = self.cells.iter().filter(|c| c.door).map(|c| c.of).collect();
        for (f, face) in solid.faces.iter().enumerate() {
            if !doors.contains(&f) {
                let mut face = face.clone();
                for ring in &mut face.loops {
                    let cut = |step: &Use| match step.walk {
                        Walk::Edge { edge, reversed } => {
                            let mut into = parts.get(&edge).cloned().unwrap_or(vec![edge]);
                            if reversed {
                                into.reverse();
                            }
                            let step = |edge| Use {
                                walk: Walk::Edge { edge, reversed },
                                pcurve: step.pcurve.clone(),
                            };
                            into.into_iter().map(step).collect()
                        }
                        Walk::Pole { .. } => vec![step.clone()],
                    };
                    *ring = ring.iter().flat_map(cut).collect();
                }
                out.faces.push(face);
            }
        }
        // (Only what is used.)
        let all: Vec<usize> = (0..out.faces.len()).collect();
        let mut out = crate::surface::faces_of(&out, &all);
        out.settle();
        let mut scratch = Topo::new();
        workpiece_boolean::write(&mut scratch, &out, "shell")?;
        if let Err(faults) = scratch.validate() {
            let first = faults.first().map(ToString::to_string).unwrap_or_default();
            bail!("the shell would not be sound ({first})");
        }
        Ok(out)
    }

    /// Where a crease that ends at `spot` leaves the rest of the outside
    /// edge it is inside of a smooth one: what the two faces have of that
    /// edge, where on it, and which end of it the crease goes toward.
    fn stub(&self, spot: &Spot) -> Option<([usize; 2], f64, usize)> {
        let cells = spot.feet.map(|f| f.cell);
        let on = spot.feet.map(|f| reaching(self.surface(f.cell), f.uv).0);
        let on = (on[0] + on[1]) / 2.0;
        self.outside
            .iter()
            .filter(|(of, _)| *of == cells || [of[1], of[0]] == cells)
            .filter_map(|(_, uses)| {
                let edge = &self.edges[uses[0]];
                let (t0, t1) = edge.range;
                let off = |t: f64| edge.curve.point_at(t).distance(on);
                let (mut lo, mut hi) = (t0, t1);
                for _ in 0..60 {
                    let step = (hi - lo) / 8.0;
                    let best = (0..=8)
                        .map(|k| lo + step * f64::from(k))
                        .min_by(|a, b| off(*a).total_cmp(&off(*b)))?;
                    (lo, hi) = ((best - step).max(t0), (best + step).min(t1));
                }
                let t = (lo + hi) / 2.0;
                let turn = |t: f64| {
                    let normal = |e: usize| {
                        let (cell, pcurve) = &self.edges[e].uses[0];
                        let uv = pcurve.point_at(t);
                        self.normal(Foot { cell: *cell, uv })
                    };
                    normal(uses[0]).cross(normal(uses[1])).length()
                };
                let k = usize::from(turn(t1) < turn(t0));
                (off(t) < self.d * 0.02).then_some((*uses, t, k))
            })
            .next()
    }

    /// The corner of the sheet both faces under the feet of `spot` have,
    /// nearest to it: the end of an edge, and how far off.
    fn corner_between(&self, spot: &Spot) -> Option<(usize, usize, f64)> {
        let corners = |c: usize| {
            let steps = self.cells[c].loops.iter().flatten();
            steps.flat_map(|step| {
                let edge = &self.edges[step.edge];
                [(0, edge.range.0), (1, edge.range.1)]
                    .map(|(k, t)| (step.edge, k, edge.curve.point_at(t)))
            })
        };
        let near = self.d * 0.05;
        corners(spot.feet[0].cell)
            .filter(|a| corners(spot.feet[1].cell).any(|b| b.2.distance(a.2) < near))
            .map(|(e, k, p)| (e, k, p.distance(spot.at)))
            .min_by(|a, b| a.2.total_cmp(&b.2))
    }

    /// The edge of the sheet between the two feet of `spot`, where on it
    /// they are, and how far that is from the crease.
    fn between(&self, spot: &Spot) -> Option<(usize, f64, f64)> {
        let [a, b] = spot.feet;
        self.edges
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e.uses.len() == 2
                    && ((e.uses[0].0 == a.cell && e.uses[1].0 == b.cell)
                        || (e.uses[0].0 == b.cell && e.uses[1].0 == a.cell))
            })
            .map(|(k, e)| {
                let (t0, t1) = e.range;
                let off = |t: f64| e.curve.point_at(t).distance(spot.at);
                let n = 400;
                let at = |i: usize| t0 + (t1 - t0) * i as f64 / f64::from(n);
                let best = (0..=n as usize)
                    .min_by(|&i, &j| off(at(i)).total_cmp(&off(at(j))))
                    .unwrap_or(0);
                let (mut lo, mut hi) = (at(best.saturating_sub(1)), at((best + 1).min(n as usize)));
                for _ in 0..60 {
                    let (x, y) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                    if off(x) < off(y) {
                        hi = y;
                    } else {
                        lo = x;
                    }
                }
                let t = (lo + hi) / 2.0;
                (k, t, off(t))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
    }

    /// The curve of a stretch of crease, and its curves under its feet.
    fn crease_curves(&self, arc: &Arc2) -> anyhow::Result<(Curve3, [Arc<Curve2>; 2])> {
        let spots = &arc.spots;
        let mut along = vec![0.0];
        for w in spots.windows(2) {
            along.push(along[along.len() - 1] + w[0].at.distance(w[1].at));
        }
        let whole = along[along.len() - 1];
        ensure!(whole > self.within, "a crease of no length");
        let surfaces = [0, 1].map(|k| self.cells[spots[0].feet[k].cell].moved.clone());
        let mut at = |t: f64| -> anyhow::Result<Vec<Point3>> {
            let k = along.partition_point(|x| *x <= t).clamp(1, along.len() - 1);
            let (a, b) = (&spots[k - 1], &spots[k]);
            let l = ((t - along[k - 1]) / (along[k] - along[k - 1])).clamp(0.0, 1.0);
            let mut feet = a.feet;
            for (f, g) in feet.iter_mut().zip(b.feet) {
                f.uv += (g.uv - f.uv) * l;
            }
            let on = a.at + (b.at - a.at) * l;
            let far = a.at.distance(b.at);
            let spot = if l <= 1e-9 {
                *a
            } else if l >= 1.0 - 1e-9 {
                *b
            } else {
                self.meet(feet, on, (b.at - a.at) / far)
                    .filter(|s| s.at.distance(on) < far)
                    .unwrap_or(Spot { feet, at: on })
            };
            let flat = |f: Foot| Point3::new(f.uv.x, f.uv.y, 0.0);
            Ok(vec![spot.at, flat(spot.feet[0]), flat(spot.feet[1])])
        };
        let apart = |_: f64, truth: &[Point3], made: &[Point3]| {
            let under =
                |k: usize| reaching(&surfaces[k], Point2::new(made[k + 1].x, made[k + 1].y)).0;
            truth[0]
                .distance(made[0])
                .max(under(0).distance(made[0]))
                .max(under(1).distance(made[0]))
        };
        let breaks: Vec<f64> = along.iter().copied().skip(3).step_by(3).collect();
        let loose = (self.d * 2e-3).max(self.solid.tolerance() * 2.0);
        let made = fitted(
            (0.0, whole),
            &breaks,
            &mut at,
            &apart,
            (self.within * 2.0, loose),
        )
        .context("a crease inside the walls")?;
        let flat = |c: &Curve3| -> anyhow::Result<Arc<Curve2>> {
            let points = c
                .control_points()
                .iter()
                .map(|p| Point2::new(p.x, p.y))
                .collect();
            Ok(Arc::new(Curve2::new(
                c.degree(),
                c.knots().to_vec(),
                points,
                None,
            )?))
        };
        let under = [flat(&made[1])?, flat(&made[2])?];
        Ok((made[0].clone(), under))
    }

    /// An error if a place of the faces `faces` of `inside_of` is nearer to
    /// a wall than the wall is to be thick.
    fn measured(&self, inside_of: &Solid, faces: &[(usize, bool)]) -> anyhow::Result<()> {
        let most = (self.d * 2e-3).max(self.solid.tolerance() * 2.0);
        for &(face, end) in faces {
            let face = &inside_of.faces[face];
            // (The end of a wall starts at the wall: what is beside the rim
            // it is at is no other wall come near.)
            let rim = if end { 1.0 } else { ON_RIM };
            let laid: Vec<Vec<Point2>> = face
                .loops
                .iter()
                .map(|ring| {
                    ring.iter()
                        .flat_map(|step| {
                            let span = inside_of.span(step);
                            let mut stops = laid_out(&face.surface, &step.pcurve, span, most * 0.2);
                            stops.pop();
                            stops.into_iter().map(|t| step.pcurve.point_at(t))
                        })
                        .collect()
                })
                .collect();
            let all = laid.iter().flatten();
            let (lo, hi) = all.fold((Point2::INFINITY, Point2::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(*p), hi.max(*p))
            });
            let thin = each(40, |i| {
                (0..40).find_map(|j| {
                    let share = Point2::new((i as f64 + 0.47) / 40.0, (f64::from(j) + 0.53) / 40.0);
                    let uv = lo + (hi - lo) * share;
                    let p = inside(uv, &laid).then(|| face.surface.point_at(uv.x, uv.y))?;
                    let (at, r) = self.nearer_past(p, &[], rim)?;
                    (r < self.d - most).then_some((p, at, r))
                })
            });
            if let Some((p, at, r)) = thin.into_iter().flatten().next() {
                let wall = &self.solid.faces[self.cells[at.cell].of];
                bail!(
                    "the wall would be only {r:.4} thick at ({:.3}, {:.3}, {:.3}), to the face \
                     {:?}",
                    p.x,
                    p.y,
                    p.z,
                    wall.name.as_deref().unwrap_or("of the body")
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use workpiece_boolean::{Op, block, combine, measure};

    use super::*;
    use crate::tests::{faults, round, turned};

    const AXES: [Point3; 3] = [Point3::X, Point3::Y, Point3::Z];

    /// The face of `solid` that `p` is on.
    fn at(solid: &Solid, p: Point3) -> usize {
        (0..solid.faces.len())
            .find(|&f| workpiece_boolean::lies_on(solid, f, p, 1e-6))
            .expect("a face there")
    }

    /// `solid` hollowed open at the faces the points `open` are on: a
    /// sound body, of volume `wanted` to within `share` of it.
    fn hollow(solid: &Solid, t: f64, open: &[Point3], wanted: f64, share: f64) -> Solid {
        let open: Vec<usize> = open.iter().map(|p| at(solid, *p)).collect();
        let made = hollowed(solid, t, &open).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(faults(&made), Vec::<String>::new());
        let volume = measure(&made).volume;
        assert!(
            (volume - wanted).abs() <= wanted * share,
            "{volume} is not {wanted}"
        );
        made
    }

    /// `solid` with every edge `which` picks (by its middle) rounded.
    fn rounded(solid: &Solid, r: f64, which: &dyn Fn(Point3) -> bool) -> Solid {
        let edges: Vec<_> = (0..solid.edges.len())
            .filter(|&e| which(solid.edges[e].point(solid.edges[e].middle())))
            .map(|e| (e, round(r)))
            .collect();
        crate::blend_each(solid, "round", &edges).unwrap()
    }

    #[test]
    fn a_box_is_hollowed_open_or_closed() {
        let solid = block("b", Point3::ZERO, AXES, [6.0, 5.0, 4.0]).unwrap();
        hollow(&solid, 0.5, &[], 120.0 - 5.0 * 4.0 * 3.0, 1e-7);
        let top = Point3::new(3.0, 2.5, 4.0);
        hollow(&solid, 0.5, &[top], 120.0 - 5.0 * 4.0 * 3.5, 1e-7);
        // Open at two sides that meet, and at two across from each other.
        let side = Point3::new(6.0, 2.5, 2.0);
        hollow(&solid, 0.5, &[top, side], 120.0 - 5.5 * 4.0 * 3.5, 1e-7);
        let bottom = Point3::new(3.0, 2.5, 0.0);
        hollow(&solid, 0.5, &[top, bottom], 120.0 - 5.0 * 4.0 * 4.0, 1e-7);
        // Too thick to leave a hollow.
        let whole = hollow(&solid, 2.6, &[top], 120.0, 1e-9);
        assert_eq!(whole.faces.len(), 6);
    }

    #[test]
    fn walls_meet_sharply_inside_an_inside_edge() {
        let flange = block("f", Point3::new(-3.0, -2.5, 0.0), AXES, [6.0, 5.0, 1.0]).unwrap();
        let house = block("h", Point3::new(-2.0, -1.5, 1.0), AXES, [4.0, 3.0, 2.0]).unwrap();
        let solid = combine(Op::Union, &flange, &house).unwrap().solid;
        let t = 0.375;
        let cavity =
            (6.0 - 2.0 * t) * (5.0 - 2.0 * t) * (1.0 - t) + (4.0 - 2.0 * t) * (3.0 - 2.0 * t) * 2.0;
        hollow(&solid, t, &[Point3::ZERO], 54.0 - cavity, 1e-6);
        // An L, open at its foot and at an end.
        let foot = block("a", Point3::ZERO, AXES, [6.0, 3.0, 2.0]).unwrap();
        let leg = block("b", Point3::ZERO, AXES, [2.0, 3.0, 6.0]).unwrap();
        let ell = combine(Op::Union, &foot, &leg).unwrap().solid;
        let t = 0.4;
        let inner =
            (6.0 - 2.0 * t) * (3.0 - 2.0 * t) * (2.0 - t) + (2.0 - 2.0 * t) * (3.0 - 2.0 * t) * 4.0;
        hollow(&ell, t, &[Point3::new(4.0, 1.5, 0.0)], 60.0 - inner, 1e-6);
        let inner =
            (6.0 - t) * (3.0 - 2.0 * t) * (2.0 - 2.0 * t) + (2.0 - 2.0 * t) * (3.0 - 2.0 * t) * 4.0;
        hollow(&ell, t, &[Point3::new(6.0, 1.5, 1.0)], 60.0 - inner, 1e-6);
    }

    #[test]
    fn rounds_smaller_than_the_wall_leave_sharp_corners_inside() {
        // A box rounded by r along its four upright edges, hollowed from
        // the top: with walls thinner than r the hollow is rounded too,
        // with thicker ones it is a plain box.
        let upright = |p: Point3| (p.z - 2.0).abs() < 1e-9;
        let solid = block("b", Point3::ZERO, AXES, [8.0, 6.0, 4.0]).unwrap();
        let r = 0.6;
        let solid = rounded(&solid, r, &upright);
        let volume = (48.0 - (4.0 - PI) * r * r) * 4.0;
        let top = Point3::new(4.0, 3.0, 4.0);
        let t: f64 = 0.4;
        let corner = (4.0 - PI) * (r - t).powi(2);
        let hollowed = ((8.0 - 2.0 * t) * (6.0 - 2.0 * t) - corner) * (4.0 - t);
        hollow(&solid, t, &[top], volume - hollowed, 1e-6);
        let t = 1.0;
        hollow(&solid, t, &[top], volume - 6.0 * 4.0 * 3.0, 1e-5);
    }

    #[test]
    fn a_box_rounded_all_over_the_bottom_is_hollowed_past_its_rounds() {
        // Balls at the corners too: all of the walls one smooth sheet.
        let solid = block("b", Point3::ZERO, AXES, [8.0, 6.0, 4.0]).unwrap();
        let r = 0.6;
        let solid = rounded(&solid, r, &|p| p.z < 3.9);
        let volume = measure(&solid).volume;
        let top = Point3::new(4.0, 3.0, 4.0);
        hollow(&solid, 1.0, &[top], volume - 6.0 * 4.0 * 3.0, 1e-4);
    }

    #[test]
    fn slanted_walls_come_out_at_the_opening_as_thick_as_they_are() {
        // A frustum, open at its small end and at its large one.
        let (a, b, h) = (4.0, 2.5, 3.0);
        let solid = turned(
            "c",
            (0.0, 0.0),
            &[
                ((a, 0.0), None),
                ((b, h), None),
                ((0.0, h), None),
                ((0.0, 0.0), None),
            ],
        )
        .unwrap();
        let lean = libm::hypot(h, a - b) / h;
        let t: f64 = 0.3;
        let radius = |z: f64| a - (a - b) * z / h - t * lean;
        let frustum = |z0: f64, z1: f64| {
            let (p, q) = (radius(z0), radius(z1));
            PI * (z1 - z0) * (p * p + p * q + q * q) / 3.0
        };
        let whole = PI * h * (a * a + a * b + b * b) / 3.0;
        hollow(
            &solid,
            t,
            &[Point3::new(0.3, 0.2, h)],
            whole - frustum(t, h),
            1e-6,
        );
        hollow(
            &solid,
            t,
            &[Point3::new(0.3, 0.2, 0.0)],
            whole - frustum(0.0, h - t),
            1e-6,
        );
    }

    /// A rod of radius `r` along z, from `z0` to `z1`, about (x, y).
    fn rod(id: &str, (x, y): (f64, f64), r: f64, z0: f64, z1: f64) -> Solid {
        let around = [
            ((r, z0), None),
            ((r, z1), None),
            ((0.0, z1), None),
            ((0.0, z0), None),
        ];
        turned(id, (0.0, z0), &around)
            .unwrap()
            .moved(&|p: Point3| p + Point3::new(x, y, 0.0))
            .unwrap()
    }

    #[test]
    fn walls_around_a_boss_and_a_hole_are_as_thick_as_the_others() {
        // A plate with a round boss on it, hollowed from below: the hollow
        // goes up into the boss, sharp where it does.
        let plate = block("p", Point3::new(-5.0, -4.0, 0.0), AXES, [10.0, 8.0, 2.0]).unwrap();
        let boss = rod("r", (0.3, 0.2), 2.0, 1.0, 5.0);
        let solid = combine(Op::Union, &plate, &boss).unwrap().solid;
        let t = 0.4;
        let whole = 160.0 + PI * 4.0 * 3.0;
        let inner = 9.2 * 7.2 * 1.6 + PI * 1.6 * 1.6 * 3.0;
        hollow(
            &solid,
            t,
            &[Point3::new(-4.0, -3.0, 0.0)],
            whole - inner,
            1e-6,
        );
        // A hole through the plate: a wall around it.
        let hole = rod("h", (0.3, 0.2), 1.0, -1.0, 3.0);
        let solid = combine(Op::Cut, &plate, &hole).unwrap().solid;
        let whole = 160.0 - PI * 2.0;
        let inner = (9.2 * 7.2 - PI * 1.4 * 1.4) * 1.6;
        hollow(
            &solid,
            t,
            &[Point3::new(-4.0, -3.0, 2.0)],
            whole - inner,
            1e-6,
        );
        // A blind one, from the side the hollow is not open to.
        let hole = rod("h", (0.3, 0.2), 1.0, -1.0, 0.8);
        let solid = combine(Op::Cut, &plate, &hole).unwrap().solid;
        let whole = 160.0 - PI * 0.8;
        let inner = 9.2 * 7.2 * 1.6 - PI * 1.4 * 1.4 * 0.8;
        hollow(
            &solid,
            t,
            &[Point3::new(-4.0, -3.0, 2.0)],
            whole - inner,
            1e-6,
        );
    }

    #[test]
    fn a_ball_is_hollowed_open_at_a_flat() {
        let ball = turned(
            "b",
            (0.0, -3.0),
            &[((0.0, 3.0), Some((0.0, 0.0))), ((0.0, -3.0), None)],
        )
        .unwrap();
        let cut = block("c", Point3::new(-5.0, -5.0, 1.5), AXES, [10.0, 10.0, 5.0]).unwrap();
        let solid = combine(Op::Cut, &ball, &cut).unwrap().solid;
        let cap = |r: f64, z: f64| PI * (2.0 * r * r * r / 3.0 + r * r * z - z * z * z / 3.0);
        let wanted = cap(3.0, 1.5) - cap(2.5, 1.5);
        hollow(&solid, 0.5, &[Point3::new(0.4, 0.3, 1.5)], wanted, 1e-5);
    }

    #[test]
    fn an_opening_cut_slanting_across_the_walls_leaves_them_whole() {
        // A box rounded along its upright edges by less than the wall is
        // thick, cut off slanting: open there.
        let solid = block("b", Point3::ZERO, AXES, [8.0, 6.0, 8.0]).unwrap();
        let solid = rounded(&solid, 0.6, &|p| (p.z - 4.0).abs() < 1e-9);
        let n = Point3::new(-0.4, -0.25, 1.0).normalize();
        let on = Point3::new(4.0, 3.0, 4.0);
        let [_, solid] = crate::halves(&solid, on, n).unwrap();
        // (Under a plane, what stands on an area is as high as the plane
        // is at the middle of it.)
        let volume = measure(&solid).volume;
        hollow(&solid, 1.0, &[on], volume - 6.0 * 4.0 * 3.0, 1e-5);
    }

    #[test]
    fn small_rounds_and_an_inside_edge_go_together() {
        // An L, its outer edges at both ends rounded by less than the wall
        // is thick.
        let foot = block("a", Point3::ZERO, AXES, [8.0, 4.0, 3.0]).unwrap();
        let leg = block("b", Point3::ZERO, AXES, [3.0, 4.0, 9.0]).unwrap();
        let ell = combine(Op::Union, &foot, &leg).unwrap().solid;
        let ell = rounded(&ell, 0.3, &|p| p.z > 8.9 || p.x > 7.9 && p.z > 0.1);
        let volume = measure(&ell).volume;
        let inner = 7.0 * 3.0 * 2.5 + 2.0 * 3.0 * 6.0;
        let below = Point3::new(5.0, 2.0, 0.0);
        hollow(&ell, 0.5, &[below], volume - inner, 1e-5);
        // With the opening's own edge rounded too there is no edge for the
        // wall to end at: that is what is said.
        let ell = rounded(&ell, 0.3, &|p| p.x > 7.9 && p.z < 0.1);
        let refused = crate::thick::shelled(&ell, 0.5, &[at(&ell, below)]);
        let why = format!("{:#}", refused.unwrap_err());
        assert!(why.contains("run on smoothly into the opening"), "{why}");
    }
}
