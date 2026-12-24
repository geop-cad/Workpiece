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
//!   (Where two walls run on into each other only nearly smoothly, both go
//!   the same way at the edge between them, for the sheet to be closed:
//!   see [`Joined`].)
//! * The creases ([`Sheet::creases`]): found on a grid over every face,
//!   and followed foot by foot — over the edges of the sheet from face to
//!   face — to where they end: at a third place as near, where they fade
//!   out (the two feet come together, at a round just as tight as the
//!   wall is thick), or where they come back to. One that was not found is
//!   told by the faces it leaves open, and looked for there.
//! * What is left ([`Sheet::trimmed`]): of every face the part the
//!   creases bound, and the creases as its edges; and of an opening
//!   what the walls leave of it.
//!
//! Where a wall runs on smoothly into an opening it ends square to itself:
//! a strip across it there, from the edge to where the wall is moved to, is
//! of the sheet too.
//!
//! Where the edge of an opening bends more tightly than the wall is thick,
//! what the walls run on to past it goes through itself. There the body is
//! hollowed closed, and opened after ([`opened`]): what of the inside lies
//! behind an opening goes, and the wall's end is spanned from the edge of
//! the opening to the edge of what is left. An opening behind which the walls
//! around it meet has nothing behind it, and stays closed.
//!
//! What is made is measured before it is handed back: no point of it is
//! nearer to a wall than the wall is thick, but for a share of that
//! ([`EVEN`]). What this is not for (strips inside two inside edges that lie
//! on each other: a rib, see [`crate::ribs`]) is refused.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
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

/// Where another wall is nearer by less than this share of the walls'
/// thickness, that alone does not tell what of an edge is left.
const EVEN: f64 = 4e-3;

/// What the creases leave open closer together than this share of the
/// walls' thickness is one corner: what is between them is too small to be
/// made out.
const CORNER: f64 = 6e-3;

/// What a crease would still cut off beyond a place of it is nothing if it
/// is thinner than this share of the walls' thickness: it ends there.
const CLOSED: f64 = 5e-4;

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
    /// For the end of a wall, how far off the rim its foot may be (where it
    /// leans over to a mitre).
    leans: f64,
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
#[derive(Debug, Clone, Copy, PartialEq)]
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
    /// At a third place of the walls as near: that.
    Third(Foot),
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

/// A corner of the opening's edge that an outside edge between two walls
/// comes out at. Both walls end square to themselves on either side of it;
/// there they end on one line, from the corner to the point as far in from
/// both walls as those are thick.
struct Mitre {
    at: Point3,
    /// How far in the line goes.
    long: f64,
}

/// How the end of a wall at a rim leans over to the corners it is mitred at:
/// how far the foot of its inner edge is off the rim at either end, in the
/// wall's (u, v), and for how much of the rim it is off it.
#[derive(Clone, Copy, Default)]
struct Leaning {
    by: [Point2; 2],
    share: [f64; 2],
    /// How far along the rim the inner corners are, as a share of it.
    ahead: [f64; 2],
    /// It goes straight from one to the other: the rim is too short for
    /// anything rounder.
    straight: bool,
}

impl Leaning {
    /// How far off the rim it is `x` of the way along it.
    fn at(&self, x: f64) -> Point2 {
        [x, 1.0 - x]
            .into_iter()
            .zip(self.by)
            .zip(self.share)
            .filter(|((x, _), far)| *far > x.max(0.0))
            .map(|((x, by), far)| {
                let left = 1.0 - x / far;
                by * left * if self.straight { 1.0 } else { left }
            })
            .fold(Point2::ZERO, |a, b| a + b)
    }
}

/// A place the walls are looked at.
struct Sample {
    at: Point3,
    /// The wall's normal there.
    normal: Point3,
    foot: Foot,
}

/// A piece of an edge of the sheet, between two places creases cross it.
struct Part {
    edge: usize,
    range: (f64, f64),
    /// The vertices at its ends.
    ends: [usize; 2],
    /// No other wall is nearer there: of a wall moved in, it is an edge of
    /// the inside.
    kept: bool,
    /// It parts the end of a wall from the opening: both have a side of it.
    cut: bool,
    /// It could be either: how much speaks against the other.
    even: Option<f64>,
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
    /// Where outside edges come out at such rims.
    mitres: Vec<Mitre>,
    /// The least angle at which two faces beside each other make a
    /// crease, where they do not quite run on smoothly.
    slight: BTreeMap<(usize, usize), f64>,
    /// How closely the sheet is looked at, as a share of `d`.
    fine: f64,
    /// The faces to open once all is moved in and trimmed.
    later: Vec<usize>,
    /// The edges of the solid those of the sheet are, moved in.
    stands: BTreeMap<usize, usize>,
}

/// Why a body cannot be hollowed open: however closely it is looked at, its
/// walls are too thick for that.
#[derive(Debug)]
pub(crate) struct Shut;

impl std::fmt::Display for Shut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "the walls are so thick that they meet behind the openings: nothing would be open. \
             Make the walls thinner, or open more faces",
        )
    }
}

impl std::error::Error for Shut {}

/// The shell of `solid` with walls `d` thick inside it, open through its
/// faces `open`: its walls moved in as one sheet, trimmed where that
/// goes through itself.
pub(crate) fn hollowed(solid: &Solid, d: f64, open: &[usize]) -> anyhow::Result<Solid> {
    let solid = &prepared(solid)?;
    let mut why = None;
    // (A crease shorter than the grid is wide is missed, and what is
    // made found wanting: looked at more closely then.)
    for fine in FINE {
        // (Where the edge of an opening bends more tightly than the wall is
        // thick, its end square to the wall would go through itself.)
        let sheet = Sheet::of(solid, d, open, fine);
        let square = sheet.as_ref().is_ok_and(|s| s.cells.iter().any(|c| c.end));
        let tight = square && sheet.as_ref().is_ok_and(Sheet::tight);
        let later = || {
            let mut sheet = Sheet::of(solid, d, &[], fine)?;
            sheet.later = open.to_vec();
            sheet.trimmed()
        };
        if tight {
            match later() {
                Ok(made) => return Ok(made),
                Err(e) if e.is::<Shut>() => return Err(e),
                Err(e) => why = why.or(Some(e)),
            }
            // (The other way has been tried.)
            if fine < FINE[0] {
                continue;
            }
        }
        match sheet.and_then(Sheet::trimmed) {
            Ok(made) => return Ok(made),
            Err(e) => why = why.or(Some(e)),
        }
        if square
            && !tight
            && let Ok(made) = later()
        {
            return Ok(made);
        }
    }
    Err(why.expect("it was tried"))
}

/// `solid` with every edge one kind of edge, outside or inside, all along:
/// cut where it goes over from the one to the other. And with its flat faces
/// that come to a corner of their surface where its two sides are in line
/// (which says of no direction there how it goes on) on a plain plane.
fn prepared(solid: &Solid) -> anyhow::Result<Solid> {
    let mut out = solid.clone();
    for f in 0..out.faces.len() {
        let surface = out.faces[f].surface.clone();
        let ((u0, u1), (v0, v1)) = surface.domain();
        let corners = [(u0, v0), (u1, v0), (u0, v1), (u1, v1)];
        let flat = |(u, v): (f64, f64)| crate::thick::flat_corner(&surface, Point2::new(u, v));
        if corners.into_iter().any(flat)
            && let Some((plane, laid)) = on_plane(&out, f)
        {
            out.faces[f].surface = Arc::new(plane);
            let steps = out.faces[f].loops.iter_mut().flatten();
            for (step, pcurve) in steps.zip(laid) {
                step.pcurve = Arc::new(pcurve);
            }
        }
    }
    for e in 0..solid.edges.len() {
        let mut beside = Vec::new();
        for (f, face) in out.faces.iter().enumerate() {
            let steps = face.loops.iter().flatten();
            let along = steps.filter(|s| matches!(s.walk, Walk::Edge { edge, .. } if edge == e));
            beside.extend(along.map(|s| (f, s.clone())));
        }
        let [(a, step), (b, other)] = &beside[..] else {
            continue;
        };
        let curve = out.edges[e].curve.clone();
        let turn = |t: f64| turning(&out, (*a, step), (*b, other), &curve, t);
        let (t0, t1) = out.edges[e].range;
        const PARTS: i32 = 32;
        let at = |k: i32| t0 + (t1 - t0) * f64::from(k) / f64::from(PARTS);
        let turns: Vec<f64> = (0..=PARTS).map(|k| turn(at(k))).collect();
        let least = turns.iter().copied().fold(f64::INFINITY, f64::min);
        let most = turns.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        // (Not one that is all but smooth, nor a crease that only fades out.)
        if least > -FADED || most < FADED || most - least < SLIGHT {
            continue;
        }
        let mut cuts = Vec::new();
        let mut was: Option<(f64, f64)> = None;
        for (k, &turn_here) in turns.iter().enumerate() {
            if turn_here.abs() < FADED * 0.5 {
                continue;
            }
            let here = at(k as i32);
            if let Some((from, before)) = was
                && before * turn_here < 0.0
            {
                let (mut lo, mut hi) = (from, here);
                for _ in 0..50 {
                    let mid = (lo + hi) / 2.0;
                    if turn(mid) * before > 0.0 {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                cuts.push((lo + hi) / 2.0);
            }
            was = Some((here, turn_here));
        }
        // (From the far end: what is before a cut keeps the edge's place.)
        for t in cuts.into_iter().rev() {
            cut_at(&mut out, e, t);
        }
    }
    Ok(out)
}

/// How the faces `a` and `b` of `solid` turn at `t` of the edge `curve` both
/// walk (radians): more than nothing at an outside edge, less at an inside
/// one.
fn turning(
    solid: &Solid,
    (a, step): (usize, &Use),
    (b, other): (usize, &Use),
    curve: &Curve3,
    t: f64,
) -> f64 {
    let normal = |f: usize, step: &Use| {
        let face = &solid.faces[f];
        out_of(&face.surface, face.outward, step.pcurve.point_at(t))
    };
    let (na, nb) = (normal(a, step), normal(b, other));
    let on = curve.derivative_at(t).1;
    let reversed = matches!(step.walk, Walk::Edge { reversed: true, .. });
    // (The face lies to the left of its walk seen from its own normal's
    // side.)
    let on = if reversed == solid.faces[a].outward {
        -on
    } else {
        on
    };
    libm::atan2(na.cross(nb).dot(on.normalize_or_zero()), na.dot(nb))
}

/// The plane face `f` of `solid` lies on, if it is flat, and its edges'
/// curves in that, in the order it walks them.
fn on_plane(solid: &Solid, f: usize) -> Option<(NurbsSurface, Vec<Curve2>)> {
    let face = &solid.faces[f];
    let surface = &face.surface;
    let ((u0, u1), (v0, v1)) = surface.domain();
    let middle = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let (from, up) = (
        surface.point_at(middle.x, middle.y),
        surface.normal_at(middle),
    );
    let points = surface.control_points();
    let size = points.iter().map(|p| p.distance(from)).fold(0.0, f64::max);
    if points
        .iter()
        .any(|p| (*p - from).dot(up).abs() > size * 1e-9)
    {
        return None;
    }
    let (x, y) = up.any_orthonormal_pair();
    let y = if x.cross(y).dot(up) < 0.0 { -y } else { y };
    let mut laid = Vec::new();
    for step in face.loops.iter().flatten() {
        let Walk::Edge { edge, .. } = step.walk else {
            return None;
        };
        let curve = &solid.edges[edge].curve;
        let points = curve.control_points().iter().map(|p| *p - from);
        let points = points.map(|p| Point2::new(p.dot(x), p.dot(y))).collect();
        let (knots, weights) = (curve.knots().to_vec(), curve.weights().to_vec());
        laid.push(Curve2::new(curve.degree(), knots, points, Some(weights)).ok()?);
    }
    let ends = |k: usize| vec![-size, -size, size, size][k];
    let knots: Vec<f64> = (0..4).map(ends).collect();
    let at = |u: f64, v: f64| from + x * u + y * v;
    let points = vec![
        at(-size, -size),
        at(-size, size),
        at(size, -size),
        at(size, size),
    ];
    let plane = NurbsSurface::new(1, 1, knots.clone(), knots, 2, 2, points, None).ok()?;
    (plane.normal_at(Point2::ZERO).dot(up) > 0.0).then_some((plane, laid))
}

/// Where in `range` `curve` is nearest to `p`, and how near.
fn nearest(curve: &Curve3, range: (f64, f64), p: Point3) -> (f64, f64) {
    let off = |t: f64| curve.point_at(t).distance(p);
    let step = (range.1 - range.0) / 64.0;
    let best = (0..=64)
        .map(|k| range.0 + step * f64::from(k))
        .min_by(|a, b| off(*a).total_cmp(&off(*b)))
        .unwrap_or(range.0);
    let (mut lo, mut hi) = ((best - step).max(range.0), (best + step).min(range.1));
    for _ in 0..60 {
        let (x, y) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if off(x) < off(y) {
            hi = y;
        } else {
            lo = x;
        }
    }
    let t = (lo + hi) / 2.0;
    (t, off(t))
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

/// Makes one corner of the two ends of every edge of `out` after the first
/// `own` that is no longer than its ends are placed closely; and one edge of
/// the two that leaves of a face with nothing else.
fn gathered(out: &mut Solid, own: usize) {
    let edge_of = |step: &Use| match step.walk {
        Walk::Edge { edge, .. } => Some(edge),
        Walk::Pole { .. } => None,
    };
    // (Each makes the corner it leaves a little less sure: not for ever.)
    for _ in 0..64 {
        let (vertices, _) = out.tolerances();
        let used: std::collections::BTreeSet<usize> = out
            .faces
            .iter()
            .flat_map(|f| f.loops.iter().flatten().filter_map(edge_of))
            .collect();
        let short = used.into_iter().find(|&e| {
            let [a, b] = out.edges[e].ends;
            let [p, q] = [a, b].map(|v| out.vertices[v].point);
            let middle = out.edges[e].point(out.edges[e].middle());
            let (long, least) = match a == b {
                true => (p.distance(middle), vertices[a]),
                false => (p.distance(q), vertices[a] + vertices[b]),
            };
            e >= own && long <= least * 1.05
        });
        let Some(e) = short else { return };
        let [a, b] = out.edges[e].ends;
        let (keep, gone) = (a.min(b), a.max(b));
        for edge in &mut out.edges {
            edge.ends = edge.ends.map(|v| if v == gone { keep } else { v });
        }
        for step in out
            .faces
            .iter_mut()
            .flat_map(|f| f.loops.iter_mut().flatten())
        {
            if let Walk::Pole { vertex, .. } = &mut step.walk
                && *vertex == gone
            {
                *vertex = keep;
            }
        }
        for ring in out.faces.iter_mut().flat_map(|f| &mut f.loops) {
            ring.retain(|step| edge_of(step) != Some(e));
        }
        for face in &mut out.faces {
            face.loops
                .retain(|ring| ring.iter().any(|s| edge_of(s).is_some()));
        }
        out.faces.retain(|face| !face.loops.is_empty());
        let flat = (0..out.faces.len()).find_map(|f| {
            let [ring] = &out.faces[f].loops[..] else {
                return None;
            };
            let left: Vec<usize> = ring.iter().filter_map(edge_of).collect();
            let &[x, y] = &left[..] else { return None };
            let (p, q) = (&out.edges[x], &out.edges[y]);
            let one = x != y
                && x.max(y) >= own
                && p.ends == q.ends
                && p.range == q.range
                && p.point(p.middle()).distance(q.point(q.middle()))
                    <= vertices[p.ends[0]] + vertices[p.ends[1]];
            one.then_some((f, x.min(y), x.max(y)))
        });
        if let Some((f, keep, gone)) = flat {
            out.faces.remove(f);
            for step in out
                .faces
                .iter_mut()
                .flat_map(|f| f.loops.iter_mut().flatten())
            {
                if let Walk::Edge { edge, .. } = &mut step.walk
                    && *edge == gone
                {
                    *edge = keep;
                }
            }
        }
    }
}

/// A step of an outline between what is open and what is wall: the edge,
/// and whether it is walked against its curve.
type Side = (usize, bool);

/// The outlines of the faces of `out` that are `open` against those that
/// are not, the walls on the left seen from outside, and each around one
/// opening only where two touch at a corner.
fn outlines(out: &Solid, open: &[bool], of: &dyn Fn(usize) -> bool) -> Vec<Vec<Side>> {
    let mut beside: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
    for (f, face) in out.faces.iter().enumerate().filter(|(f, _)| of(*f)) {
        for step in face.loops.iter().flatten() {
            if let Walk::Edge { edge, reversed } = step.walk {
                let uses = beside.entry(edge).or_default();
                uses.push((f, reversed == face.outward));
            }
        }
    }
    let mut left: Vec<(Side, usize)> = Vec::new();
    // The openings beside each other over an edge: at which corners.
    let mut joined: BTreeMap<usize, Vec<[usize; 2]>> = BTreeMap::new();
    for (e, uses) in &beside {
        let &[a, b] = &uses[..] else { continue };
        match (open[a.0], open[b.0]) {
            (false, true) => left.push(((*e, a.1), b.0)),
            (true, false) => left.push(((*e, b.1), a.0)),
            (true, true) => {
                for v in out.edges[*e].ends {
                    joined.entry(v).or_default().push([a.0, b.0]);
                }
            }
            _ => {}
        }
    }
    let ends = |(e, back): Side| {
        let [a, b] = out.edges[e].ends;
        if back { (b, a) } else { (a, b) }
    };
    let mut all = Vec::new();
    while let Some(first) = left.pop() {
        let start = ends(first.0).0;
        let (mut at, mut door) = (ends(first.0).1, first.1);
        let mut ring = vec![first.0];
        while at != start || {
            // (Through a corner two openings touch at.)
            let around = fan(&joined, at, door);
            !around.contains(&first.1)
        } {
            let around = fan(&joined, at, door);
            let next = left
                .iter()
                .position(|(s, f)| ends(*s).0 == at && around.contains(f));
            let next = next.or_else(|| left.iter().position(|(s, _)| ends(*s).0 == at));
            let Some(k) = next else { break };
            let (side, f) = left.swap_remove(k);
            ring.push(side);
            (at, door) = (ends(side).1, f);
        }
        all.push(ring);
    }
    all
}

/// The openings around the corner `v` from `f` on.
fn fan(joined: &BTreeMap<usize, Vec<[usize; 2]>>, v: usize, f: usize) -> Vec<usize> {
    let mut all = vec![f];
    let mut k = 0;
    while k < all.len() {
        for [a, b] in joined.get(&v).into_iter().flatten() {
            for (a, b) in [(a, b), (b, a)] {
                if *a == all[k] && !all.contains(b) {
                    all.push(*b);
                }
            }
        }
        k += 1;
    }
    all
}

/// Cuts the edge `e` of `out` in two at its parameter `t`: the edges, the
/// first where it was, and the vertex between.
fn cut_at(out: &mut Solid, e: usize, t: f64) -> (usize, usize) {
    let point = out.edges[e].point(t);
    out.vertices.push(Vertex {
        point,
        tolerance: out.edges[e].tolerance,
        name: None,
    });
    let v = out.vertices.len() - 1;
    let mut rest = out.edges[e].clone();
    rest.range.0 = t;
    rest.ends[0] = v;
    rest.name = rest.name.map(|n| format!("{n}/1"));
    out.edges[e].range.1 = t;
    out.edges[e].ends[1] = v;
    out.edges.push(rest);
    let made = out.edges.len() - 1;
    for ring in out.faces.iter_mut().flat_map(|f| &mut f.loops) {
        while let Some(k) = (0..ring.len()).find(|&k| {
            matches!(ring[k].walk, Walk::Edge { edge, reversed } if edge == e && {
                // (Not yet with its other half beside it.)
                let n = ring.len();
                let by = if reversed { (k + n - 1) % n } else { (k + 1) % n };
                !matches!(ring[by].walk, Walk::Edge { edge, .. } if edge == made)
            })
        }) {
            let Walk::Edge { reversed, .. } = ring[k].walk else {
                break;
            };
            let other = Use {
                walk: Walk::Edge {
                    edge: made,
                    reversed,
                },
                pcurve: ring[k].pcurve.clone(),
            };
            ring.insert(if reversed { k } else { k + 1 }, other);
        }
    }
    (made, v)
}

/// The outlines `a` and `b` as one: from where they are nearest to each other
/// along a new edge from the one to the other, and back.
fn bridged(
    out: &mut Solid,
    mut a: Vec<Side>,
    mut b: Vec<Side>,
    within: f64,
) -> anyhow::Result<Vec<Side>> {
    let first = |out: &Solid, (e, back): Side| out.edges[e].ends[usize::from(back)];
    let mut best: Option<(f64, usize, usize)> = None;
    for (i, p) in a.iter().enumerate() {
        for (j, q) in b.iter().enumerate() {
            let [p, q] = [*p, *q].map(|s| out.vertices[first(out, s)].point);
            if best.is_none_or(|b| p.distance(q) < b.0) {
                best = Some((p.distance(q), i, j));
            }
        }
    }
    let (_, i, j) = best.context("an outline has edges")?;
    a.rotate_left(i);
    b.rotate_left(j);
    let ends = [first(out, a[0]), first(out, b[0])];
    let points = ends.map(|v| out.vertices[v].point).to_vec();
    out.edges.push(Edge {
        curve: Arc::new(Curve3::new(1, vec![0.0, 0.0, 1.0, 1.0], points, None)?),
        range: (0.0, 1.0),
        ends,
        tolerance: within,
        name: None,
        also: Vec::new(),
        smooth: false,
    });
    let made = out.edges.len() - 1;
    a.push((made, false));
    a.extend(b);
    a.push((made, true));
    Ok(a)
}

/// Opens `out`, a body hollowed all around, at the faces `open` of `solid`:
/// takes those out and what is inside them, and ends the walls there with
/// faces from the edge of the opening to what is left of it moved in. `of`
/// says which face each of its first faces is the inside of, and `stands`
/// which edge of the solid an edge inside is, moved in, and `hollow` whether
/// a place is farther than the walls are thick from all of them.
fn opened(
    out: &mut Solid,
    solid: &Solid,
    of: &[usize],
    open: &[usize],
    stands: &BTreeMap<usize, usize>,
    (d, within): (f64, f64),
    hollow: &dyn Fn(Point3) -> bool,
) -> anyhow::Result<()> {
    let n = of.len();
    // (The walls' outsides follow, one for each face of the solid.)
    let face_of = |f: usize| if f < n { of[f] } else { f - n };
    let mut doors: Vec<bool> = (0..out.faces.len())
        .map(|f| open.contains(&face_of(f)))
        .collect();
    let rims = outlines(out, &doors, &|f| f >= n);
    let mut chains = outlines(out, &doors, &|f| f < n);
    // (Seen from inside the hollow the walls are on the other side.)
    for chain in &mut chains {
        chain.reverse();
        for side in chain.iter_mut() {
            side.1 = !side.1;
        }
    }
    // The walls' ends go by the opening they are at.
    let wall_at: BTreeMap<usize, usize> = out
        .faces
        .iter()
        .enumerate()
        .filter(|(f, _)| *f >= n && !doors[*f])
        .flat_map(|(f, face)| {
            face.loops
                .iter()
                .flatten()
                .filter_map(move |s| match s.walk {
                    Walk::Edge { edge, .. } => Some((edge, f - n)),
                    Walk::Pole { .. } => None,
                })
        })
        .collect();
    let mut ends: Vec<Face> = Vec::new();
    for rim in rims {
        // How far around the rim everything is: by its edges, 0 to 1 each.
        let place = |e: usize, t: f64| {
            let k = rim.iter().position(|s| s.0 == e)?;
            let (a, b) = solid.edges[e].range;
            let x = ((t - a) / (b - a)).clamp(0.0, 1.0);
            Some(k as f64 + if rim[k].1 { 1.0 - x } else { x })
        };
        let whole = rim.len() as f64;
        let on = |s: f64| {
            let s = s.rem_euclid(whole);
            let k = (s.floor() as usize).min(rim.len() - 1);
            let (a, b) = solid.edges[rim[k].0].range;
            let x = if rim[k].1 {
                1.0 - (s - k as f64)
            } else {
                s - k as f64
            };
            solid.edges[rim[k].0].point(a + (b - a) * x)
        };
        let known = |chain: &Vec<Side>| {
            let sides = chain.iter();
            sides
                .filter(|s| stands.get(&s.0).is_some_and(|e| place(*e, 0.0).is_some()))
                .count()
        };
        let k = (0..chains.len()).max_by_key(|k| known(&chains[*k]));
        let Some(k) = k.filter(|k| known(&chains[*k]) > 0) else {
            // (An opening narrower than the walls around it are thick: they
            // meet behind it, and the inside does not come out there.)
            let beside = |out: &Solid, e: usize, f: usize| {
                let mut steps = out.faces[f].loops.iter().flatten();
                steps.any(|s| matches!(s.walk, Walk::Edge { edge, .. } if edge == e))
            };
            let mut edges: Vec<usize> = rim.iter().map(|s| s.0).collect();
            while let Some(e) = edges.pop() {
                for f in (n..n + solid.faces.len()).filter(|f| beside(out, e, *f)) {
                    if std::mem::take(&mut doors[f]) {
                        let steps = out.faces[f].loops.iter().flatten();
                        edges.extend(steps.filter_map(|s| match s.walk {
                            Walk::Edge { edge, .. } => Some(edge),
                            Walk::Pole { .. } => None,
                        }));
                    }
                }
            }
            continue;
        };
        let mut chain = chains.swap_remove(k);
        // (Where two walls meet halfway across it, the inside comes to it on
        // both sides of that: the one outline and the other are one then,
        // with an edge between them there that is walked both ways.)
        while let Some(k) = (0..chains.len()).find(|k| known(&chains[*k]) > 0) {
            let other = chains.swap_remove(k);
            chain = bridged(out, chain, other, within)?;
        }
        // Where each corner of the inner edge belongs on the rim.
        let m = chain.len();
        let spans: Vec<Option<(f64, f64)>> = chain
            .iter()
            .map(|(g, back)| {
                let e = *stands.get(g)?;
                let (a, b) = out.edges[*g].range;
                let (a, b) = (place(e, a)?, place(e, b)?);
                Some(if *back { (b, a) } else { (a, b) })
            })
            .collect();
        let first = |k: usize| {
            let (g, back) = chain[k];
            out.edges[g].ends[usize::from(back)]
        };
        // (The nearest place of the rim from one to another.)
        let nearest = |p: Point3, (from, to): (f64, f64)| {
            let far = |s: f64| on(s).distance_squared(p);
            let parts = ((to - from) * 64.0).ceil().max(1.0) as usize;
            let mut step = (to - from) / parts as f64;
            let mut best = from;
            for i in 0..=parts {
                let s = from + i as f64 * step;
                if far(s) < far(best) {
                    best = s;
                }
            }
            while step > 1e-7 {
                step /= 2.0;
                for s in [best - step, best + step] {
                    let s = s.clamp(from, to);
                    if far(s) < far(best) {
                        best = s;
                    }
                }
            }
            best
        };
        // (From one that is known on; round and round, never back.)
        let start = spans
            .iter()
            .position(Option::is_some)
            .context("it has some")?;
        let base = spans[start].context("it is one")?.0;
        let ahead = |s: f64| (s - base).rem_euclid(whole);
        let there: Vec<Option<f64>> = (0..m)
            .map(|i| {
                let k = (start + i) % m;
                let (before, here) = (spans[(k + m - 1) % m], spans[k]);
                Some(match (i, before, here) {
                    (0, ..) => 0.0,
                    (_, Some(a), Some(b)) => {
                        let (a, b) = (ahead(a.1), ahead(b.0));
                        if (a - b).abs() < whole / 2.0 {
                            (a + b) / 2.0
                        } else {
                            b.max(a)
                        }
                    }
                    (_, Some(a), None) => ahead(a.1),
                    (_, None, Some(b)) => ahead(b.0),
                    (_, None, None) => return None,
                })
            })
            .collect();
        // (Between those known before and after it: the rim may come near on
        // its other side.)
        let mut at: Vec<f64> = (0..m)
            .map(|i| {
                there[i].unwrap_or_else(|| {
                    let from = there[..i].iter().rev().flatten().next();
                    let to = there[i..].iter().flatten().next();
                    let from = from.copied().unwrap_or(0.0);
                    let to = to.copied().unwrap_or(whole).max(from);
                    let p = out.vertices[first((start + i) % m)].point;
                    nearest(p, (from + base, to + base)) - base
                })
            })
            .collect();
        at.push(whole);
        // (What comes out of order is where the rim is folded over inside:
        // all of that belongs to the one place between.)
        let mut blocks: Vec<(f64, usize)> = Vec::new();
        for s in &at[1..m] {
            blocks.push((*s, 1));
            while let [.., a, b] = blocks[..]
                && b.0 < a.0
            {
                let all = a.1 + b.1;
                let mean = (a.0 * a.1 as f64 + b.0 * b.1 as f64) / all as f64;
                blocks.truncate(blocks.len() - 2);
                blocks.push((mean, all));
            }
        }
        let flat = blocks.iter().flat_map(|(s, n)| std::iter::repeat_n(*s, *n));
        // (And next to a corner of the rim, it is that.)
        for (own, s) in at[1..m].iter_mut().zip(flat) {
            let near = (s + base).round() - base;
            let close = on(near + base).distance(on(s + base)) < d * 0.05;
            *own = if close { near } else { s }.clamp(0.0, whole);
        }
        // Both cut where the other has a corner.
        let mut inner: Vec<(f64, f64, Side)> = (0..m)
            .map(|i| (at[i], at[i + 1], chain[(start + i) % m]))
            .collect();
        let corners = (0..rim.len())
            .map(|k| ahead(k as f64))
            .filter(|s| *s > 1e-9);
        for s in corners.collect::<Vec<_>>() {
            let Some(k) = inner.iter().position(|i| i.0 < s - 1e-9 && i.1 > s + 1e-9) else {
                continue;
            };
            let (a, b, (g, back)) = inner[k];
            let x = (s - a) / (b - a);
            let (t0, t1) = out.edges[g].range;
            let t = t0 + (t1 - t0) * if back { 1.0 - x } else { x };
            let (made, _) = cut_at(out, g, t);
            let (p, q) = if back { (made, g) } else { (g, made) };
            inner[k] = (a, s, (p, back));
            inner.insert(k + 1, (s, b, (q, back)));
            // (An edge between two outlines is walked the other way too.)
            if let Some(k) = inner.iter().position(|i| i.2 == (g, !back)) {
                let (a, b, _) = inner[k];
                let s = b - (b - a) * x;
                inner[k] = (a, s, (q, !back));
                inner.insert(k + 1, (s, b, (p, !back)));
            }
        }
        // (The parts of each edge of the rim: how far from its start.)
        let mut cuts: Vec<Vec<(f64, usize)>> = rim.iter().map(|s| vec![(0.0, s.0)]).collect();
        for s in inner.iter().map(|i| i.0) {
            let s = (s + base).rem_euclid(whole);
            let k = (s.floor() as usize).min(rim.len() - 1);
            let x = s - k as f64;
            let known = cuts[k].iter().any(|c| (c.0 - x).abs() < 1e-9);
            if known || x > 1.0 - 1e-9 {
                continue;
            }
            let i = cuts[k]
                .iter()
                .rposition(|c| c.0 < x)
                .context("a part of the rim")?;
            let (e, back) = (cuts[k][i].1, rim[k].1);
            let (a, b) = solid.edges[rim[k].0].range;
            let (made, _) = cut_at(out, e, a + (b - a) * if back { 1.0 - x } else { x });
            if back {
                cuts[k][i].1 = made;
                cuts[k].insert(i + 1, (x, e));
            } else {
                cuts[k].insert(i + 1, (x, made));
            }
        }
        let outer: Vec<(f64, Side, usize)> = cuts
            .iter()
            .enumerate()
            .flat_map(|(k, all)| {
                let rim = rim[k];
                all.iter()
                    .map(move |(x, e)| (k as f64 + x, (*e, rim.1), rim.0))
            })
            .collect();
        // One face after the other between the two.
        let ends_of = |out: &Solid, (e, back): Side| {
            let [a, b] = out.edges[e].ends;
            if back { (b, a) } else { (a, b) }
        };
        let mut ribs: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
        for (a, b, side) in inner {
            let (g, back) = side;
            let from = (a + base).rem_euclid(whole);
            let over = b - a > 1e-9;
            // (Never more than one part of the rim: it is cut where these
            // are, and these where that is.)
            let part = outer
                .iter()
                .min_by(|p, q| {
                    let off =
                        |s: f64| ((s - from + whole / 2.0).rem_euclid(whole) - whole / 2.0).abs();
                    off(p.0).total_cmp(&off(q.0))
                })
                .context("a part of the rim")?;
            let (rim_from, rim_to) = ends_of(out, part.1);
            let rim_to = if over { rim_to } else { rim_from };
            let (in_from, in_to) = ends_of(out, side);
            let mut rib = |out: &mut Solid, v: usize, w: usize| -> anyhow::Result<usize> {
                if let Some(e) = ribs.get(&(v, w)) {
                    return Ok(*e);
                }
                let (p, q) = (out.vertices[v].point, out.vertices[w].point);
                let knots = vec![0.0, 0.0, 1.0, 1.0];
                out.edges.push(Edge {
                    curve: Arc::new(Curve3::new(1, knots, vec![p, q], None)?),
                    range: (0.0, 1.0),
                    ends: [v, w],
                    tolerance: within,
                    name: None,
                    also: Vec::new(),
                    smooth: false,
                });
                ribs.insert((v, w), out.edges.len() - 1);
                Ok(out.edges.len() - 1)
            };
            let along = |out: &Solid, (e, back): Side, x: f64| {
                let (a, b) = out.edges[e].range;
                out.edges[e].point(a + (b - a) * if back { 1.0 - x } else { x })
            };
            let apex = out.vertices[rim_from].point;
            let mut row = |x: f64| {
                let p = if over { along(out, part.1, x) } else { apex };
                Ok(vec![p, along(out, side, x)])
            };
            let loose = (d * 2e-3).max(within * 4.0);
            let made = fitted((0.0, 1.0), &[], &mut row, &farthest, (within * 2.0, loose))
                .context("the wall's end at an opening")?;
            let surface = ruled(&made[0], &made[1])?;
            // (All of it is wall: an end that went through the inside would
            // close some of that off.)
            for i in 0..15 {
                let share = Point2::new([0.1, 0.3, 0.5, 0.7, 0.9][i % 5], [0.2, 0.5, 0.8][i / 5]);
                let p = surface.point_at(share.x, share.y);
                ensure!(
                    !hollow(p),
                    "the wall's end at the opening would go through the inside at ({:.3}, {:.3}, \
                     {:.3})",
                    p.x,
                    p.y,
                    p.z
                );
            }
            let (left, right) = (rib(out, rim_from, in_from)?, rib(out, rim_to, in_to)?);
            // (Along `u` with the rim, along `v` in: its normal goes into
            // the wall.)
            let row = |(e, back): Side, v: f64| -> anyhow::Result<Arc<Curve2>> {
                let (p, q) = (Point2::new(0.0, v), Point2::new(1.0, v));
                let (p, q) = if back { (q, p) } else { (p, q) };
                line2(out.edges[e].range, p, q)
            };
            let first = if over {
                Use {
                    walk: Walk::Edge {
                        edge: part.1.0,
                        reversed: part.1.1,
                    },
                    pcurve: row(part.1, 0.0)?,
                }
            } else {
                Use {
                    walk: Walk::Pole {
                        vertex: rim_from,
                        range: (0.0, 1.0),
                    },
                    pcurve: line2((0.0, 1.0), Point2::ZERO, Point2::new(1.0, 0.0))?,
                }
            };
            let last = Use {
                walk: Walk::Edge {
                    edge: g,
                    reversed: !back,
                },
                pcurve: row(side, 1.0)?,
            };
            let up = |edge: usize, x: f64, reversed: bool| -> anyhow::Result<Use> {
                let ends = (Point2::new(x, 0.0), Point2::new(x, 1.0));
                Ok(Use {
                    walk: Walk::Edge { edge, reversed },
                    pcurve: line2((0.0, 1.0), ends.0, ends.1)?,
                })
            };
            let ring = vec![first, up(right, 1.0, false)?, last, up(left, 0.0, true)?];
            for e in [g, part.1.0] {
                out.edges[e].smooth = false;
            }
            let wall = wall_at.get(&part.2).copied().unwrap_or_default();
            let count = counts.entry(part.2).or_default();
            let name = match *count {
                0 => format!("thick/f{wall}/on{}", part.2),
                k => format!("thick/f{wall}/on{}/{k}", part.2),
            };
            *count += 1;
            ends.push(Face {
                surface: Arc::new(surface),
                outward: false,
                loops: vec![ring],
                tolerance: within * 2.0,
                name: Some(name),
                also: Vec::new(),
                smooth: Vec::new(),
            });
        }
    }
    ensure!(
        chains.is_empty(),
        "the inside comes to an opening more than once"
    );
    if ends.is_empty() {
        return Err(Shut.into());
    }
    let mut k = 0;
    out.faces.retain(|_| {
        k += 1;
        !doors[k - 1]
    });
    out.faces.extend(ends);
    Ok(())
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

/// Which way the walls of a body are moved so that they stay closed: patches
/// that run on into each other only nearly smoothly, moved each along its own
/// normals, would come apart by as much. Along an edge between two all of
/// them go along the mean of their normals, at a corner along that of all
/// that run on into each other there — as far as it takes to be one off them
/// —, and in between a wall's own normal is bent over to those (see
/// [`crate::thick::carried_in`]).
struct Joined<'a> {
    solid: &'a Solid,
    /// The edges they are joined along: the two uses.
    edges: BTreeMap<usize, [Spot3; 2]>,
    /// For each wall that is a whole patch, its sides.
    sides: BTreeMap<usize, [Vec<crate::thick::Side>; 4]>,
    /// The way a corner of a wall goes: by the corner and the wall.
    corners: BTreeMap<(usize, usize), Point3>,
}

impl<'a> Joined<'a> {
    fn of(solid: &'a Solid, beside: &[Vec<Spot3>], over: &dyn Fn(usize) -> bool) -> Self {
        let mut sides = BTreeMap::new();
        for (e, uses) in beside.iter().enumerate() {
            for u in uses.iter().filter(|_| over(e)) {
                if let std::collections::btree_map::Entry::Vacant(new) = sides.entry(u.0)
                    && let Some(all) = crate::thick::Side::all(solid, u.0)
                {
                    new.insert(all);
                }
            }
        }
        let mut edges = BTreeMap::new();
        for (e, uses) in beside.iter().enumerate().filter(|(e, _)| over(*e)) {
            if let [a, b] = uses[..]
                && a.0 != b.0
                && sides.contains_key(&a.0)
                && sides.contains_key(&b.0)
            {
                edges.insert(e, [a, b]);
            }
        }
        // The walls around each corner, those joined there together.
        let mut around: BTreeMap<usize, Vec<Vec<usize>>> = BTreeMap::new();
        for (&e, [a, b]) in &edges {
            for v in solid.edges[e].ends {
                let lots = around.entry(v).or_default();
                let mut lot = vec![a.0, b.0];
                lots.retain(|l| {
                    let apart = !l.contains(&a.0) && !l.contains(&b.0);
                    if !apart {
                        lot.extend(l);
                    }
                    apart
                });
                lot.sort_unstable();
                lot.dedup();
                lots.push(lot);
            }
        }
        let mut corners = BTreeMap::new();
        for (v, lots) in around {
            for lot in lots {
                let normals = lot.iter().flat_map(|&f| {
                    let face = &solid.faces[f];
                    let steps = face.loops.iter().flatten();
                    steps
                        .filter(move |step| solid.ends(step).0 == v)
                        .map(move |step| out_of(&face.surface, face.outward, solid.start(step)))
                });
                let normals: Vec<Point3> = normals.collect();
                let way = normals.iter().sum::<Point3>().normalize_or_zero();
                // (No less than one off any of them.)
                let least = normals.iter().map(|n| n.dot(way)).fold(1.0, f64::min);
                let way = way / least.max(0.5);
                corners.extend(lot.iter().map(|&f| ((v, f), way)));
            }
        }
        Self {
            solid,
            edges,
            sides,
            corners,
        }
    }

    fn has(&self, e: usize) -> bool {
        self.edges.contains_key(&e)
    }

    /// The way edge `e` goes at `t`, as an edge of wall `f`.
    fn beside(&self, f: usize, e: usize, t: f64) -> Point3 {
        let edge = &self.solid.edges[e];
        let own = |f: usize, t: f64| {
            let face = &self.solid.faces[f];
            let mut steps = face.loops.iter().flatten();
            let step = steps.find(|s| matches!(s.walk, Walk::Edge { edge, .. } if edge == e));
            let uv = step.expect("an edge of the wall").pcurve.point_at(t);
            out_of(&face.surface, face.outward, uv)
        };
        let mean = |t: f64| match self.edges.get(&e) {
            Some([a, b]) => {
                let sum = own(a.0, t) + own(b.0, t);
                sum * (2.0 / sum.length_squared())
            }
            None => own(f, t),
        };
        let (t0, t1) = edge.range;
        let l = (t - t0) / (t1 - t0);
        let [a, b] = [(edge.ends[0], t0), (edge.ends[1], t1)].map(|(v, t)| {
            let way = self.corners.get(&(v, f));
            way.map_or(Point3::ZERO, |way| *way - mean(t))
        });
        mean(t) + a * (1.0 - l) + b * l
    }

    /// The way the edge `e` between two walls goes at `t`, if they are
    /// joined along it.
    fn along_edge(&self, e: usize, t: f64) -> Option<Point3> {
        let [a, _] = self.edges.get(&e)?;
        let (t0, t1) = self.solid.edges[e].range;
        Some(self.beside(a.0, e, t.clamp(t0, t1)))
    }

    /// The way each point of wall `f` goes, if that is not simply along its
    /// normal.
    fn along(&self, f: usize) -> Option<impl Fn(Point2) -> Point3> {
        let four = self.sides.get(&f)?;
        let face = &self.solid.faces[f];
        let ((u0, u1), (v0, v1)) = face.surface.domain();
        let own = move |uv: Point2| out_of(&face.surface, face.outward, uv);
        let side_at = move |k: usize, uv: Point2| match k {
            0 => Point2::new(uv.x, v0),
            1 => Point2::new(uv.x, v1),
            2 => Point2::new(u0, uv.y),
            _ => Point2::new(u1, uv.y),
        };
        let off = move |k: usize, x: f64| {
            let (e, t) = crate::thick::Side::at(&four[k], k, x, self.solid);
            self.beside(f, e, t) - own(side_at(k, Point2::new(x, x)))
        };
        let differs = (0..4).any(|k| {
            let (a, b) = if k < 2 { (u0, u1) } else { (v0, v1) };
            (0..=8).any(|i| off(k, a + (b - a) * f64::from(i) / 8.0).length() > 1e-9)
        });
        if !differs {
            return None;
        }
        let corners = [off(0, u0), off(0, u1), off(1, u0), off(1, u1)];
        // (The places asked for are in rows and columns, mostly.)
        let known: std::cell::RefCell<HashMap<(usize, u64), Point3>> = Default::default();
        Some(move |uv: Point2| {
            let sides: [Point3; 4] = std::array::from_fn(|k| {
                let x = if k < 2 { uv.x } else { uv.y };
                let key = (k, x.to_bits());
                if let Some(off) = known.borrow().get(&key) {
                    return *off;
                }
                let off = off(k, x);
                known.borrow_mut().insert(key, off);
                off
            });
            let x = ((uv.x - u0) / (u1 - u0)).clamp(0.0, 1.0);
            let y = ((uv.y - v0) / (v1 - v0)).clamp(0.0, 1.0);
            // (What goes sideways at the sides goes sideways here too, where
            // the wall may face another way: the wall gets no thinner by it.)
            let n = own(uv);
            let aside = crate::thick::carried_in(x, y, sides, corners);
            let up = |k: usize, of: Point3| Point3::new(of.dot(own(side_at(k, uv))), 0.0, 0.0);
            let corner = |k: usize, of: Point3| {
                let at = Point2::new([u0, u1][k % 2], [v0, v1][k / 2]);
                Point3::new(of.dot(own(at)), 0.0, 0.0)
            };
            let more = crate::thick::carried_in(
                x,
                y,
                std::array::from_fn(|k| up(k, sides[k])),
                std::array::from_fn(|k| corner(k, corners[k])),
            );
            n * (1.0 + more.x) + (aside - n * aside.dot(n))
        })
    }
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

    /// Which of the lots of walls beside each other about corner `v` the
    /// face `f` is of: the first of them.
    fn fan(&self, v: usize, f: usize) -> usize {
        let mut lot = BTreeSet::from([f]);
        loop {
            let more: Vec<usize> = (0..self.beside.len())
                .filter(|&e| self.solid.edges[e].ends.contains(&v) && self.ways[e] != Way::Door)
                .map(|e| &self.beside[e])
                .filter(|uses| uses.iter().all(|u| self.walls.contains_key(&u.0)))
                .filter(|uses| uses.iter().any(|u| lot.contains(&u.0)))
                .flat_map(|uses| uses.iter().map(|u| u.0))
                .filter(|f| !lot.contains(f))
                .collect();
            if more.is_empty() {
                return *lot.first().expect("the face itself");
            }
            lot.extend(more);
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
            mitres: Vec::new(),
            outside: Vec::new(),
            slight: BTreeMap::new(),
            fine,
            later: Vec::new(),
            stands: BTreeMap::new(),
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
        // The walls, run on as far as that takes, and moved: all along the
        // edges they run on smoothly over to the same place.
        let joined = Joined::of(solid, &beside, &|e| ways[e] == Way::On && lean[e] <= SLIGHT);
        let mut cell_of: BTreeMap<usize, usize> = BTreeMap::new();
        workpiece_core::cancel::checkpoint();
        let all = each(solid.faces.len(), |f| -> anyhow::Result<_> {
            let face = &solid.faces[f];
            if !wall(f) {
                return Ok((face.surface.clone(), face.surface.as_ref().clone(), within));
            }
            let by = if face.outward { -d } else { d };
            let surface = on.wider(f)?;
            let way = joined
                .along(f)
                .filter(|_| surface.domain() == face.surface.domain());
            let moved = |u: f64, v: f64| {
                let n = surface.normal_at(Point2::new(u, v));
                let own = if face.outward { n } else { -n };
                let way = way.as_ref().map_or(own, |way| way(Point2::new(u, v)));
                surface.point_at(u, v) - way * d
            };
            // (Bent over from its own normals to its edges' a wall is as good
            // as it needs to be long before it is that close.)
            let mut near = if way.is_some() {
                close.max(d * 3e-5)
            } else {
                close
            };
            loop {
                let made = match way {
                    Some(_) => crate::thick::moved_surface(&surface, &moved, near),
                    None => crate::thick::offset_surface(&surface, &|_| by, near),
                };
                match made {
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
                leans: 0.0,
                tolerance: face.tolerance.max(near),
                outline: Vec::new(),
                bounds: Vec::new(),
            });
        }
        let leaning = sheet.mitred(&on, &cell_of)?;
        let breaks_at = |e: usize| {
            let edge = &solid.edges[e];
            let mut breaks = breaks_of(&edge.curve, edge.range);
            if on.past[e][0] > 0.0 {
                breaks.insert(0, edge.range.0);
            }
            if on.past[e][1] > 0.0 {
                breaks.push(edge.range.1);
            }
            breaks
        };
        // The edges they share: halfway between the two, moved in as far
        // as it takes to be `d` in from both.
        let mut shared = each(solid.edges.len(), |e| {
            if ways[e] != Way::On {
                return None;
            }
            let &[a, b] = &beside[e][..] else {
                return None;
            };
            let cells = [a, b].map(|u| cell_of[&u.0]);
            let mut at = |t: f64| {
                let (na, nb) = (on.normal(a, t), on.normal(b, t));
                let p = on.point(e, t);
                if let Some(way) = joined.along_edge(e, t) {
                    return Ok(vec![p - way * d]);
                }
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
            let how = (within, loose);
            let made = fitted(on.range(e), &breaks_at(e), &mut at, &apart, how);
            Some(made.map(|mut all| all.remove(0)))
        });
        let mut made: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut leant: BTreeMap<usize, Arc<Curve2>> = BTreeMap::new();
        for (e, uses) in beside.iter().enumerate() {
            let edge = &solid.edges[e];
            let range = on.range(e);
            let mut breaks = breaks_at(e);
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
                    let curve = shared[e].take().context("an edge between two walls")??;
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
                        if let Some((lean, _)) = leaning.get(&e) {
                            let moved = &sheet.cells[cell_of[&u.0]].moved;
                            let x = |t: f64| (t - range.0) / (range.1 - range.0);
                            let ends = [lean.share[0], 1.0 - lean.share[1]];
                            let ends = ends.map(|x| range.0 + (range.1 - range.0) * x);
                            let inner = |t: &f64| *t > range.0 && *t < range.1;
                            breaks.extend(ends.into_iter().filter(inner));
                            breaks.sort_by(f64::total_cmp);
                            breaks.dedup_by(|a, b| (*a - *b).abs() < (range.1 - range.0) * 1e-6);
                            let mut at = |t: f64| {
                                let uv = on.under(u, t) + lean.at(x(t));
                                let flat = Point3::new(uv.x, uv.y, 0.0);
                                Ok(vec![reaching(moved, uv).0, flat])
                            };
                            let apart = |_: f64, a: &[Point3], b: &[Point3]| {
                                let under = |p: Point3| reaching(moved, Point2::new(p.x, p.y)).0;
                                a[0].distance(b[0]).max(a[0].distance(under(b[1])))
                            };
                            let mut both =
                                fitted(range, &breaks, &mut at, &apart, (within, loose))?;
                            let flat = both.pop().expect("two");
                            let points = flat.control_points().iter();
                            leant.insert(
                                e,
                                Arc::new(Curve2::new(
                                    flat.degree(),
                                    flat.knots().to_vec(),
                                    points.map(|p| Point2::new(p.x, p.y)).collect(),
                                    None,
                                )?),
                            );
                            let curve = Arc::new(both.pop().expect("two"));
                            let k = push(&mut sheet, curve, range, Rim::Shared, None);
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
        // (Where the walls do not quite run on smoothly, the edge has slid
        // along them: where to, for each of its two.)
        let slides: Vec<(Spot3, usize)> = (0..solid.edges.len())
            .filter(|&e| ways[e] == Way::On && lean[e] > 1e-3 && !joined.has(e))
            .flat_map(|e| beside[e].iter().map(move |u| (*u, e)))
            .collect();
        let slid = each(slides.len(), |k| {
            let (u, e) = slides[k];
            let edge = &sheet.edges[made[&(e, u.0)]];
            let middle = (edge.range.0 + edge.range.1) / 2.0;
            let surface = &sheet.cells[cell_of[&u.0]].moved;
            let near = foot(surface, edge.curve.point_at(middle), on.under(u, middle)).0;
            let near = (middle, near);
            workpiece_boolean::geometry::pcurve(surface, &edge.curve, edge.range, near, within)
                .filter(|s| s.1 <= loose)
                .map(|s| (u, s.0))
        });
        let mut slid: BTreeMap<Spot3, Curve2> = slid.into_iter().flatten().collect();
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
                    } else if ways[e] == Way::On && lean[e] > 1e-3 && !joined.has(e) {
                        // (Where the walls do not quite run on smoothly,
                        // the edge has slid along them.)
                        pcurve = match slid.remove(&u) {
                            Some(slid) => Arc::new(slid),
                            None => on.lengthened(u, within)?,
                        };
                    } else if let Some(leant) = leant.get(&e).filter(|_| wall(f)) {
                        pcurve = leant.clone();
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
                    // (Or from where the inner edge of the wall's end does.)
                    let leans = |s: usize, end: bool| {
                        let Walk::Edge { edge, reversed } = ring[s].walk else {
                            return None;
                        };
                        let k = usize::from(end != reversed);
                        let lean = leaning.get(&edge).filter(|l| l.0.share[k] > 0.0)?;
                        let range = solid.edges[edge].range;
                        let t = if k == 1 { range.1 } else { range.0 };
                        Some(on.under((f, l, s), t) + lean.0.by[k])
                    };
                    if let Some(from) = leans((s + n - 1) % n, true).filter(|_| is_end) {
                        rib(&mut sheet, from, ends[0])?;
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
                    if let Some(to) = leans((s + 1) % n, false).filter(|_| is_end) {
                        rib(&mut sheet, ends[1], to)?;
                    }
                }
            }
        }
        sheet.run_on(&on, &made, &cell_of, &leaning, loose)?;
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
        sheet.stands = made.iter().map(|((e, _), own)| (*own, *e)).collect();
        for c in 0..sheet.cells.len() {
            sheet.outline(c);
        }
        Ok(sheet)
    }

    /// Whether a wall bends so tightly along an opening it ends square at
    /// that next to nothing is left there of it, moved in.
    fn tight(&self) -> bool {
        self.edges.iter().any(|edge| {
            let end = edge.uses.iter().any(|u| self.cells[u.0].end);
            let walls = edge.uses.iter().filter(|u| {
                let cell = &self.cells[u.0];
                end && cell.wall.is_some() && !cell.end && !cell.door
            });
            walls.into_iter().any(|(c, pcurve)| {
                (0..=32).any(|k| {
                    let t = edge.range.0 + (edge.range.1 - edge.range.0) * f64::from(k) / 32.0;
                    let uv = pcurve.point_at(t);
                    self.left(Foot { cell: *c, uv }) < 0.1
                })
            })
        })
    }

    /// The corners of openings that outside edges come out at, between two
    /// walls that end square to themselves there; and how the ends of those
    /// lean over to meet: by the rim, with how far off it the ends get.
    fn mitred(
        &mut self,
        on: &Ons<'_>,
        cell_of: &BTreeMap<usize, usize>,
    ) -> anyhow::Result<BTreeMap<usize, (Leaning, f64)>> {
        let (solid, d) = (self.solid, self.d);
        let mut all: BTreeMap<usize, (Leaning, f64)> = BTreeMap::new();
        for (e, uses) in on.beside.iter().enumerate() {
            let &[a, b] = &uses[..] else { continue };
            if on.ways[e] != Way::Ends {
                continue;
            }
            for (k, &v) in solid.edges[e].ends.iter().enumerate() {
                // The rims beside it there: the step, and which end of it.
                let rim = |u: Spot3| {
                    let last = (k == 1) != on.edge_of(u).1;
                    let n = solid.faces[u.0].loops[u.1].len();
                    let next = (u.0, u.1, (if last { u.2 + 1 } else { u.2 + n - 1 }) % n);
                    (on.way(next) == Way::Square)
                        .then(|| (next, usize::from(last == on.edge_of(next).1)))
                };
                let (Some(p), Some(q)) = (rim(a), rim(b)) else {
                    continue;
                };
                let sides = [p, q];
                let at = solid.vertices[v].point;
                let ts = sides.map(|(u, k)| {
                    let range = solid.edges[on.edge_of(u).0].range;
                    if k == 1 { range.1 } else { range.0 }
                });
                let normals = [0, 1].map(|i| on.normal(sides[i].0, ts[i]));
                let way = normals[0].cross(normals[1]);
                if way.length() < 0.03 {
                    continue;
                }
                let way = way.normalize();
                // Off the opening, and along each rim from the corner.
                let out = [0, 1].map(|i| on.across(sides[i].0, ts[i]).0);
                let rims = [0, 1].map(|i| {
                    let along = on
                        .along(on.edge_of(sides[i].0).0, ts[i])
                        .normalize_or_zero();
                    if sides[i].1 == 1 { -along } else { along }
                });
                let cells = [0, 1].map(|i| cell_of[&sides[i].0.0]);
                let start = [0, 1].map(|i| on.under(sides[i].0, ts[i]));
                let feet_at = |sheet: &Self, spot: &Spot| {
                    let mut far = [Point3::ZERO; 2];
                    for (far, f) in far.iter_mut().zip(spot.feet) {
                        *far = reaching(sheet.surface(f.cell), f.uv).0 - at;
                    }
                    far
                };
                // (As far out as both walls still are under it.)
                let mut middle = at;
                let near =
                    at - (normals[0] + normals[1]) * (d / (1.0 + normals[0].dot(normals[1])));
                let mut feet = [0, 1].map(|i| {
                    let cell = &self.cells[cells[i]];
                    let (from, du, dv) = reaching(&cell.moved, start[i]);
                    Foot {
                        cell: cells[i],
                        uv: start[i] + level(du, dv, near - from),
                    }
                });
                let mut found = None;
                for _ in 0..12 {
                    let Some(spot) = self.meet(feet, middle, way) else {
                        break;
                    };
                    feet = spot.feet;
                    let far = feet_at(self, &spot);
                    let over = far[0].dot(out[0]).max(far[1].dot(out[1]));
                    found = Some((spot, far));
                    if over.abs() < d * 1e-4 {
                        break;
                    }
                    let pace = way.dot(out[0] + out[1]) / 2.0;
                    if pace.abs() < 0.2 {
                        break;
                    }
                    middle -= way * (over / pace);
                }
                let Some((spot, far)) = found.filter(|(spot, _)| spot.at.distance(near) < d) else {
                    continue;
                };
                self.mitres.push(Mitre {
                    at,
                    long: spot.at.distance(at),
                });
                for i in 0..2 {
                    let (u, k) = sides[i];
                    let e = on.edge_of(u).0;
                    let (t0, t1) = solid.edges[e].range;
                    let long: f64 = (0..32)
                        .map(|j| {
                            let p =
                                |j: u32| solid.edges[e].point(t0 + (t1 - t0) * f64::from(j) / 32.0);
                            p(j).distance(p(j + 1))
                        })
                        .sum();
                    let ahead = far[i].dot(rims[i]).max(0.0) / long;
                    let (lean, off) = all.entry(e).or_default();
                    lean.by[k] = spot.feet[i].uv - start[i];
                    lean.ahead[k] = ahead;
                    // (Never back along the rim, nor in a hurry.)
                    lean.share[k] = (ahead * 4.0).clamp(0.05, 1.0);
                    if lean.share[0] + lean.share[1] > 1.0 && lean.share[1 - k] > 0.0 {
                        let all = lean.share[0] + lean.share[1];
                        lean.share = lean.share.map(|x| x / all);
                    }
                    if (0..2).any(|k| lean.share[k] < lean.ahead[k] * 2.05) {
                        lean.straight = true;
                        lean.share = lean.by.map(|by| f64::from(u8::from(by != Point2::ZERO)));
                    }
                    ensure!(
                        lean.ahead[0] + lean.ahead[1] < 0.95,
                        "the wall is too thick for its end between two corners of the opening, \
                         near ({:.4}, {:.4}, {:.4})",
                        at.x,
                        at.y,
                        at.z
                    );
                    *off = off.max(far[i].dot(out[i]).abs());
                }
            }
        }
        Ok(all)
    }

    /// The strips the walls run on by inside an inside edge, to where the
    /// next wall comes.
    fn run_on(
        &mut self,
        on: &Ons<'_>,
        made: &BTreeMap<(usize, usize), usize>,
        cell_of: &BTreeMap<usize, usize>,
        leaning: &BTreeMap<usize, (Leaning, f64)>,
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
        let mut ribs: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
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
                            let mitred = leaning.get(&e).is_some_and(|l| l.0.share[k] > 0.0);
                            free[k] = own.0 > 1 && on.way(next) != Way::Square && !mitred;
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
                    let own_edge = self.edges[made[&(e, f)]].curve.clone();
                    let mut at = |t: f64| {
                        if square {
                            return Ok(vec![own_edge.point_at(t), on.point(e, t)]);
                        }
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
                        // (Walls that only touch at a corner end by themselves.)
                        let v = edge.ends[k];
                        let all = ribs.entry((v, on.fan(v, f))).or_default();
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
                        leans: if square {
                            leaning.get(&e).map_or(0.0, |l| l.1)
                        } else {
                            0.0
                        },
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
        let ends = known.iter().any(|k| self.cells[k.cell].end);
        let leans = known.iter().map(|k| self.cells[k.cell].leans);
        let leans = leans.fold(0.0, f64::max) * 1.05 / d;
        let k = self.key(p);
        // What is known to be `d` away, and the wall's normal there. Where
        // the wall from there on turns clearly less than it would around
        // `p`, the way to it only gets longer: nothing to be found there.
        let own: Vec<(Point3, Point3)> = known
            .iter()
            .filter(|f| self.cells[f.cell].wall.is_some() && !self.cells[f.cell].door)
            .map(|f| (reaching(self.surface(f.cell), f.uv).0, self.normal(*f)))
            .collect();
        let goes_on = |s: &Sample| {
            own.iter().any(|(q, n)| {
                let far = s.at.distance(*q) / d;
                far < 0.8 && s.normal.distance_squared(*n) < 0.36 * far * far
            })
        };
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
                        if r < near && !goes_on(s) {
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
            let q = wall.point_at(uv.x, uv.y);
            if !inside(uv, &cell.bounds) || self.by_rim(q, d * rim.max(leans)) {
                continue;
            }
            // (The ends of two walls that share a mitre are inside neither.)
            if ends && self.mitred_at(p, q) {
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

    /// Whether a crease is at its end at `spot`: what lies between its two
    /// feet, moved in, is there already, but for less than can be told. So
    /// it is at the tip of what a crease cuts off, where its feet come
    /// together; and all through where a wall is just as round as it is
    /// thick, and comes to a line moved in: where on it the crease is could
    /// not be said there, and nothing depends on it.
    fn closes(&self, spot: &Spot) -> bool {
        let off = self.d * CLOSED;
        let cells = spot.feet.map(|f| f.cell);
        let walls = cells.iter().all(|&c| {
            let cell = &self.cells[c];
            cell.wall.is_some() && !cell.door
        });
        let outside = self
            .slight
            .get(&(cells[0], cells[1]))
            .is_some_and(|s| *s < 0.0);
        if !walls || outside || self.along(spot).1 > 0.5 {
            return false;
        }
        let [a, b] = spot.feet.map(|f| reaching(self.surface(f.cell), f.uv).0);
        if a.distance(b) > self.d * 0.6 {
            return false;
        }
        let there = |c: usize, from: Point2, to: Point2| {
            [0.25, 0.5, 0.75].into_iter().all(|x| {
                let p = reaching(&self.cells[c].moved, from + (to - from) * x).0;
                p.distance(spot.at) < off
            })
        };
        let [p, q] = spot.feet;
        if p.cell == q.cell {
            return there(p.cell, p.uv, q.uv);
        }
        // Over the edge between the two.
        self.cells[p.cell].loops.iter().flatten().any(|step| {
            let edge = &self.edges[step.edge];
            let Some(theirs) = edge.uses.iter().find(|u| u.0 == q.cell) else {
                return false;
            };
            let far = |t: f64| edge.curve.point_at(t).distance_squared(spot.at);
            let (mut lo, mut hi) = edge.range;
            let mut n = 24;
            while hi - lo > (edge.range.1 - edge.range.0) * 1e-7 {
                let step = (hi - lo) / f64::from(n);
                let best = (0..=n)
                    .map(|k| lo + step * f64::from(k))
                    .min_by(|x, y| far(*x).total_cmp(&far(*y)))
                    .expect("some");
                (lo, hi) = (
                    (best - step).max(edge.range.0),
                    (best + step).min(edge.range.1),
                );
                n = 6;
            }
            let t = (lo + hi) / 2.0;
            far(t) < off * off
                && there(p.cell, p.uv, step.pcurve.point_at(t))
                && there(q.cell, q.uv, theirs.1.point_at(t))
        }) || {
            let corner = self.corner_between(spot);
            corner.is_some_and(|c| c.2 < off)
        }
    }

    /// Whether `p`, on the end of a wall, is as near to `q` only because of
    /// a mitre both are at.
    fn mitred_at(&self, p: Point3, q: Point3) -> bool {
        let near = |m: &Mitre, x: Point3| m.at.distance(x) < m.long * 1.3;
        self.mitres.iter().any(|m| near(m, p) && near(m, q))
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

    /// Whether halfway from `a` to `b` along a crease its feet are about
    /// halfway too: else the two are of different creases.
    fn steady(&self, a: &Spot, b: &Spot) -> bool {
        let way = (b.at - a.at).normalize_or_zero();
        let mut feet = a.feet;
        for (f, g) in feet.iter_mut().zip(b.feet) {
            f.uv = (f.uv + g.uv) / 2.0;
        }
        let far = a.at.distance(b.at);
        if far <= self.within {
            return true;
        }
        let on = (a.at + b.at) / 2.0;
        self.meet(feet, on, way).is_some_and(|m| {
            m.at.distance(on) < far * 0.25
                && (0..2).all(|k| {
                    let [p, q, m] =
                        [a, b, &m].map(|s| reaching(self.surface(s.feet[k].cell), s.feet[k].uv).0);
                    let off = m.distance((p + q) / 2.0);
                    off < p.distance(q) * 0.3 + self.d * 2e-3
                })
        })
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
        let mut slides = 0;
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
            if self.closes(&spot) {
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
                    // (Nor over to one that runs close beside it, on the
                    // same two walls: it opens no faster than a tip does.)
                    && (open < angle * 2.0 + 0.02 || h < d * 0.01)
                    // (And where the feet run far ahead of it, by steps as
                    // much shorter.)
                    && (apart < d * 0.1 || apart < h * 8.0 || h < d * 1e-3)
                    && (h < d * 2e-3 || self.steady(&spot, n))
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
            // (By a corner both feet may come to an edge at once, and the
            // second be out of its face by a hair already as the first is
            // led over: over the edge just behind it, then.)
            if over.is_none() {
                over = (0..2).find_map(|k| {
                    let (a, b) = (spot.feet[k], next.feet[k]);
                    let bounds = &self.cells[a.cell].bounds;
                    if inside(a.uv, bounds) || inside(b.uv, bounds) {
                        return None;
                    }
                    let behind = a.uv - (b.uv - a.uv) * 0.2;
                    let (_, step, t) = self.leaves(a.cell, behind, a.uv, came[k])?;
                    Some((0.0, k, step, t))
                });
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
            let gone_off = over.is_none() && next.feet.iter().any(|f| lost(*f));
            if gone_off && h > d * 1e-3 {
                h /= 2.0;
                continue;
            }
            ensure!(
                !gone_off,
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
                        // (The first place it comes to the edge at: up to there
                        // it is in the face.)
                        let first = |to: &Spot| {
                            let way = (to.at - spot.at).normalize_or_zero();
                            let bounds = &self.cells[c].bounds;
                            [0.6, 0.85, 0.95].into_iter().all(|x| {
                                let mut feet = spot.feet;
                                for (f, g) in feet.iter_mut().zip(to.feet) {
                                    f.uv += (g.uv - f.uv) * x;
                                }
                                let on = spot.at + (to.at - spot.at) * x;
                                self.meet(feet, on, way)
                                    .is_none_or(|m| inside(m.feet[k].uv, bounds))
                            })
                        };
                        // (Between here and the next, with the other foot
                        // too: there are other places on that edge.)
                        let wall = |f: Foot| reaching(self.surface(f.cell), f.uv).0;
                        let gone =
                            |to: &Spot| wall(to.feet[1 - k]).distance(wall(spot.feet[1 - k]));
                        let near = gone(&at) < gone(&next) * 2.0 + d * 0.02;
                        // (Nor there both feet on one place.)
                        let ahead = (at.at - spot.at).dot(now) > -self.within * 4.0;
                        (near
                            && ahead
                            && at.at.distance(spot.at) < 3.0 * h
                            && self.along(&at).1 > angle * 0.5
                            && (h < d * 2e-3 || self.steady(&spot, &at) && first(&at)))
                        .then_some((at, Some((k, step.edge, t, c))))
                    };
                    // (Was the other foot over an edge of its own before
                    // that? By a corner the two may be all but at once.)
                    let first = lands(k, step, t).and_then(|landed| {
                        let (from, to) = (spot.feet[1 - k], landed.0.feet[1 - k]);
                        if inside(to.uv, &self.cells[to.cell].bounds) {
                            return Some(landed);
                        }
                        let sooner = self.leaves(from.cell, from.uv, to.uv, came[1 - k]);
                        let Some((_, step, t)) = sooner else {
                            return Some(landed);
                        };
                        let Some(sooner) = lands(1 - k, step, t) else {
                            // (Not to be told where: by smaller steps.)
                            return (h <= d * 2e-3).then_some(landed);
                        };
                        let near = sooner.0.at.distance(spot.at);
                        let first = near + self.within < landed.0.at.distance(spot.at);
                        Some(if first { sooner } else { landed })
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
            let third = self.inner(target.0.at, &target.0.feet);
            if let Some((third, _)) = third.filter(|t| t.1 < -d * CLOSED) {
                let mut third = third;
                let mut last = spot;
                let mut reach = target.0.at.distance(spot.at);
                // (Nearer in, it may be another face that is the nearest.)
                for _ in 0..6 {
                    let (mut lo, mut hi) = (0.0, reach);
                    last = spot;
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
                    // (The step before may have been past it by too little to
                    // tell: to the very place, back if need be.)
                    for _ in 0..12 {
                        let over = |s: &Spot| self.within(s.at, third).1;
                        let off = over(&last);
                        if off.abs() < d * 1e-7 {
                            break;
                        }
                        let to = |from: &Spot, by: f64| {
                            let mut guess = from.feet;
                            for f in &mut guess {
                                let (_, du, dv) = reaching(&self.cells[f.cell].moved, f.uv);
                                f.uv += level(du, dv, now * by);
                            }
                            let there = from.at + now * by;
                            self.meet(guess, there, now).filter(|s| {
                                let within = |k: usize| {
                                    let bounds = &self.cells[s.feet[k].cell].bounds;
                                    inside(s.feet[k].uv, bounds) || !inside(from.feet[k].uv, bounds)
                                };
                                s.at.distance(there) < by.abs()
                                    && self.along(s).1 > angle * 0.5
                                    && within(0)
                                    && within(1)
                            })
                        };
                        let step = d * 1e-3;
                        let Some(pace) = to(&last, -step).map(|s| (off - over(&s)) / step) else {
                            break;
                        };
                        let by = -off / pace;
                        if pace.abs() < 1e-3 || by.abs() > d * 0.05 {
                            break;
                        }
                        let Some(next) = to(&last, by) else { break };
                        last = next;
                    }
                    match self.inner(last.at, &last.feet) {
                        Some((sooner, by)) if by < -d * CLOSED => {
                            third = sooner;
                            reach = last.at.distance(spot.at);
                        }
                        _ => break,
                    }
                }
                while spots.len() > 1
                    && (last.at - spots[spots.len() - 1].at).dot(now) < self.within
                    && last.at.distance(spots[spots.len() - 1].at) < d * 0.3
                {
                    spots.pop();
                }
                if last.at.distance(spots[spots.len() - 1].at) > self.within {
                    spots.push(last);
                }
                // (No other wall, but another place of the same where that is
                // just as round as it is thick: on from there.)
                if slides < 32
                    && let Some(on) = self.slid(&last, third, now)
                {
                    slides += 1;
                    gone += on.at.distance(spot.at);
                    spots.push(on);
                    way = now;
                    spot = on;
                    h = d * 0.02;
                    continue;
                }
                arcs.push(Arc2 {
                    spots,
                    ends: [start, End::Third(self.within(last.at, third).0)],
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
                    .filter(|l| {
                        let (then, now) = (self.along(&l.0).1, self.along(&spot).1);
                        let same = then > now * 0.5 && then < now * 2.0 + 0.02;
                        l.0.at.distance(spot.at) < d * 0.01 && same
                    });
                if let Some((at, t)) = from {
                    spot = at;
                    came[k] = Some((e, t));
                }
                // (Over a sharp edge of the sheet, on into the next face,
                // whichever way that is.)
                let (ahead, _) = self.along(&spot);
                // (By a step that way, not by how the wall lies where it is:
                // about to fold over, that says little.)
                let goes = |way: Point3, far: f64| {
                    let mut guess = spot.feet;
                    for f in &mut guess {
                        let (_, du, dv) = reaching(&self.cells[f.cell].moved, f.uv);
                        f.uv += level(du, dv, way * far);
                    }
                    self.meet(guess, spot.at + way * far, way)
                        .filter(|s| s.at.distance(spot.at) < far * 3.0)
                        .map(|s| inside(s.feet[k].uv, &self.cells[next.0].bounds))
                };
                if ahead.dot(way).abs() >= 0.9 && ahead.dot(way) < 0.0 {
                    way = -ahead;
                } else {
                    way = ahead;
                }
                // (Where the next face is to one side only: that way. Over
                // the slightest of edges a crease all but as slight can turn
                // back, along its other side.)
                let into = |way: Point3| {
                    [1e-3, 0.01, 0.03]
                        .into_iter()
                        .filter(|far| goes(way, d * far) == Some(true))
                        .count()
                };
                if into(-way) > into(way) {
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

    /// Where the crease goes on `way` from `spot`, where `third` comes as
    /// near, if that is on the same wall as one of its feet and all between
    /// the two is at one place moved in, but for less than a place of an edge
    /// may be off ([`EVEN`]): a little on, with its feet on those places of the walls nearest there.
    fn slid(&self, spot: &Spot, third: Foot, way: Point3) -> Option<Spot> {
        let d = self.d;
        // (Which of the feet a place takes over from.)
        let over = |at: &Spot, to: Foot| {
            (0..2).find(|&k| {
                let from = at.feet[k];
                let wall = |f: Foot| reaching(self.surface(f.cell), f.uv).0;
                from.cell == to.cell
                    && wall(from).distance(wall(to)) < d * 0.6
                    && [0.25, 0.5, 0.75].into_iter().all(|x| {
                        let uv = from.uv + (to.uv - from.uv) * x;
                        let there = reaching(&self.cells[to.cell].moved, uv).0;
                        there.distance(at.at) < d * EVEN
                    })
            })
        };
        let first = over(spot, third)?;
        for far in [0.003, 0.01, 0.03, 0.06] {
            let to = spot.at + way * (d * far);
            let mut feet = spot.feet;
            feet[first] = third;
            for _ in 0..12 {
                let Some(on) = self.meet(feet, to, way) else {
                    break;
                };
                if on.at.distance(to) > d * (0.01 + far * 0.5)
                    || self.along(&on).1 < self.faded(feet[0].cell, feet[1].cell) * 4.0
                    // (Over an edge it is led with more care.)
                    || !on.feet.iter().all(|f| inside(f.uv, &self.cells[f.cell].bounds))
                {
                    break;
                }
                let near = self.inner(on.at, &on.feet);
                let Some((next, _)) = near.filter(|n| n.1 < -d * CLOSED) else {
                    return Some(on);
                };
                let Some(k) = over(&on, next) else { break };
                feet = on.feet;
                feet[k] = next;
            }
        }
        None
    }

    fn surface(&self, c: usize) -> &NurbsSurface {
        self.cells[c].wall.as_ref().unwrap_or(&self.cells[c].moved)
    }

    /// The whole crease through `seed`, both ways; and whether it goes into
    /// a fold, and is no edge of the inside.
    fn through(&self, seed: Spot) -> anyhow::Result<(Vec<Arc2>, bool)> {
        let (mut ahead, around) = self.follow(seed, 1.0)?;
        if around {
            // (Where it was found is no end of it.)
            if ahead.len() > 1 {
                let first = ahead.remove(0);
                let last = ahead.last_mut().expect("more than one");
                last.spots.extend(first.spots.into_iter().skip(1));
                last.ends[1] = first.ends[1];
            }
            return Ok((ahead, false));
        }
        let folded = |arcs: &[Arc2]| arcs.iter().any(|a| a.ends[1] == End::Folded);
        if folded(&ahead) {
            return Ok((ahead, true));
        }
        let (mut back, _) = self.follow(seed, -1.0)?;
        if folded(&back) {
            ahead.extend(back);
            return Ok((ahead, true));
        }
        // The two as one, through the seed.
        for arc in &mut back {
            arc.spots.reverse();
            arc.ends.reverse();
        }
        back.reverse();
        let mut ahead = ahead.into_iter();
        let mut middle = back.pop().context("a crease")?;
        let first = ahead.next().context("a crease")?;
        middle.spots.extend(first.spots.into_iter().skip(1));
        middle.ends[1] = first.ends[1];
        back.push(middle);
        back.extend(ahead);
        Ok((back, false))
    }

    /// Whether `arc` ends at `at` with its feet where `pair` are.
    fn starts(&self, arc: &Arc2, at: Point3, pair: [Foot; 2]) -> bool {
        let wall = |f: Foot| reaching(self.surface(f.cell), f.uv).0;
        let near = |a: Foot, b: Foot| wall(a).distance(wall(b)) < self.d * 0.01;
        let ends = [arc.spots[0], arc.spots[arc.spots.len() - 1]];
        ends.iter().any(|s| {
            let [a, b] = s.feet;
            s.at.distance(at) < self.d * 0.02
                && (near(a, pair[0]) && near(b, pair[1]) || near(a, pair[1]) && near(b, pair[0]))
        })
    }

    /// Whether one of `arcs`, between the two walls of `pair`, runs on
    /// through `at`, where the wall at `third` is as near: past it by too
    /// little to have been told. It ends there, then.
    fn cut_short(&self, arcs: &mut [Arc2], at: Point3, pair: [Foot; 2], third: Foot) -> bool {
        let d = self.d;
        let wall = |f: Foot| reaching(self.surface(f.cell), f.uv).0;
        for arc in arcs {
            let cells = arc.spots[0].feet.map(|f| f.cell);
            let own = pair.map(|f| f.cell);
            let pair = match cells {
                c if c == own => pair,
                [a, b] if [b, a] == own => [pair[1], pair[0]],
                _ => continue,
            };
            let through = arc.spots.windows(2).position(|w| {
                let way = w[1].at - w[0].at;
                let l = (at - w[0].at).dot(way) / way.length_squared().max(1e-300);
                let same = (0..2).all(|k| {
                    let [a, b] = [w[0], w[1]].map(|s| wall(s.feet[k]));
                    wall(pair[k]).distance(a + (b - a) * l) < d * 0.1
                });
                (0.0..=1.0).contains(&l) && (w[0].at + way * l).distance(at) < d * 0.01 && same
            });
            let Some(k) = through else { continue };
            // (Right beside it: the wall there may be another one's soon.)
            let [before, after] = [arc.spots[k].at, arc.spots[k + 1].at].map(|p| {
                let way = p - at;
                let far = way.length().max(1e-300);
                self.within(at + way * (d * 0.02 / far).min(1.0), third).1
            });
            let spot = Spot { feet: pair, at };
            if before.min(after) >= 0.0 || before.max(after) <= 0.0 {
                continue;
            }
            if after < 0.0 {
                arc.spots.truncate(k + 1);
                arc.spots.push(spot);
                arc.ends[1] = End::Third(third);
            } else {
                arc.spots.drain(..=k);
                arc.spots.insert(0, spot);
                arc.ends[0] = End::Third(third);
            }
            return true;
        }
        false
    }

    /// A place a little way along the crease between the two walls of
    /// `pair`, off from `at` where the walls at `feet` are as near, to the
    /// side the others are farther on; and a place of the walls none of those
    /// that is as near as they are, if there is one.
    fn off_from(&self, at: Point3, pair: [Foot; 2], feet: &[Foot]) -> (Option<Spot>, Option<Foot>) {
        let wall = |f: Foot| reaching(self.surface(f.cell), f.uv).0;
        let mut more = None;
        let (way, _) = self.along(&Spot { feet: pair, at });
        for far in [1e-3, 3e-4, 3e-3, 0.01] {
            let far = self.d * far;
            for way in [way, -way] {
                let mut guess = pair;
                for f in &mut guess {
                    let (_, du, dv) = reaching(&self.cells[f.cell].moved, f.uv);
                    f.uv += level(du, dv, way * far);
                }
                let Some(spot) = self.meet(guess, at + way * far, way) else {
                    continue;
                };
                let [a, b] = spot.feet.map(|f| f.cell);
                let held = |f: &Foot| inside(f.uv, &self.cells[f.cell].bounds);
                if spot.at.distance(at) >= far * 3.0 || !spot.feet.iter().all(held) {
                    continue;
                }
                match self.inner(spot.at, &spot.feet) {
                    Some((near, _)) => {
                        let other = |f: &Foot| wall(*f).distance(wall(near)) > self.d * 0.01;
                        more = more.or(feet.iter().all(other).then_some(near));
                    }
                    None if self.along(&spot).1 > self.faded(a, b) && !self.closes(&spot) => {
                        return (Some(spot), more);
                    }
                    None => {}
                }
            }
        }
        (None, more)
    }

    /// Every crease of the sheet.
    fn creases(&self) -> anyhow::Result<Vec<Arc2>> {
        let d = self.d;
        let mut all: Vec<Arc2> = Vec::new();
        // (Followed into a fold: only so as not to do it again.)
        let mut folds: Vec<Arc2> = Vec::new();
        // Where on a grid over every face another wall is nearer, and where
        // not: from the one to the other a crease is crossed.
        type Change = (Point2, Point2);
        let changes: Vec<Vec<Change>> = each(self.cells.len(), |c| {
            workpiece_core::cancel::checkpoint();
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
            // (In blocks: nothing is looked for where only the one wall is.)
            const BLOCK: usize = 8;
            let (bu, bv) = (nu / BLOCK + 1, nv / BLOCK + 1);
            let clear: Vec<bool> = (0..bu * bv)
                .map(|k| {
                    let (i, j) = (k / bv, k % bv);
                    let ends = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| {
                        let at = |k: usize, x: usize, n: usize| ((k + x) * BLOCK).min(n);
                        uv(at(i, x, nu), at(j, y, nv))
                    });
                    let middle = (ends[0] + ends[3]) / 2.0;
                    let place = |uv| reaching(&self.cells[c].moved, uv).0;
                    let far = ends.map(|e| place(e).distance(place(middle)));
                    let far = far.into_iter().fold(0.0, f64::max) * 1.2 + d * 0.3;
                    let middle = Foot {
                        cell: c,
                        uv: middle,
                    };
                    self.clear(middle, far)
                })
                .collect();
            // (None: not in the face.)
            let state: Vec<Option<bool>> = (0..(nu + 1) * (nv + 1))
                .map(|k| {
                    let (i, j) = (k / (nv + 1), k % (nv + 1));
                    if clear[i / BLOCK * bv + j / BLOCK] {
                        return None;
                    }
                    let at = uv(i, j);
                    inside(at, &self.cells[c].bounds)
                        .then(|| self.valid(Foot { cell: c, uv: at }).is_none())
                })
                .collect();
            let mut changes = Vec::new();
            for i in 0..=nu {
                for j in 0..=nv {
                    for (k, l) in [(i + 1, j), (i, j + 1)] {
                        if k > nu || l > nv {
                            continue;
                        }
                        let (a, b) = (state[i * (nv + 1) + j], state[k * (nv + 1) + l]);
                        match (a, b) {
                            (Some(true), Some(false)) => changes.push((uv(i, j), uv(k, l))),
                            (Some(false), Some(true)) => changes.push((uv(k, l), uv(i, j))),
                            _ => {}
                        }
                    }
                }
            }
            changes
        });
        // And along the edges, right beside them: a crease shorter than the
        // grid is fine crosses one all the same, where two walls opposite each
        // other pass by a little only.
        let along: Vec<Option<(usize, Vec<Change>)>> = each(self.edges.len(), |e| {
            let edge = &self.edges[e];
            let (c, pcurve) = edge.uses.first().filter(|_| edge.rim == Rim::Shared)?;
            let (t0, t1) = edge.range;
            let (lo, hi) = self.reach(*c);
            let beside = |x: f64| {
                let t = t0 + (t1 - t0) * x;
                let (uv, way) = pcurve.derivative_at(t);
                let off = way.perp().normalize_or_zero() * (hi - lo).min_element() * 1e-4;
                let all = [uv + off, uv - off];
                all.into_iter()
                    .find(|uv| inside(*uv, &self.cells[*c].bounds))
            };
            let point = |x: f64| edge.curve.point_at(t0 + (t1 - t0) * x);
            let long = point(0.0).distance(point(0.5)) + point(0.5).distance(point(1.0));
            let n = (long / (d * self.fine)).ceil().clamp(2.0, 64.0) as usize;
            let shares = (0..=n).map(|i| (i as f64 / n as f64).clamp(2e-3, 1.0 - 2e-3));
            let mut changes = Vec::new();
            let mut last: Option<(Point2, bool)> = None;
            for x in shares {
                let here = beside(x).map(|uv| {
                    let good = self.valid(Foot { cell: *c, uv }).is_none();
                    (uv, good)
                });
                match (last, here) {
                    (Some((a, true)), Some((b, false))) | (Some((b, false)), Some((a, true))) => {
                        changes.push((a, b));
                    }
                    _ => {}
                }
                last = here;
            }
            Some((*c, changes))
        });
        let along = along.into_iter().flatten();
        let changes: Vec<(usize, Change)> = changes
            .into_iter()
            .enumerate()
            .chain(along)
            .flat_map(|(c, all)| all.into_iter().map(move |change| (c, change)))
            .collect();
        let mut seeds: Vec<Spot> = each(changes.len(), |k| {
            let (c, (good, bad)) = changes[k];
            self.seed(c, good, bad)
        })
        .into_iter()
        .flatten()
        .collect();
        let on = |p: Point3, arc: &Arc2| {
            arc.spots.windows(2).any(|w| {
                let way = w[1].at - w[0].at;
                let l = (p - w[0].at).dot(way) / way.length_squared().max(1e-300);
                (w[0].at + way * l.clamp(0.0, 1.0)).distance(p) < d * 0.01
            })
        };
        let cells = |arc: &Arc2| {
            let [p, q] = arc.spots[arc.spots.len() / 2].feet.map(|f| f.cell);
            (p.min(q), p.max(q))
        };
        // (All of the one is on the other.)
        let whole =
            |a: &Arc2, b: &Arc2| cells(a) == cells(b) && a.spots.iter().all(|s| on(s.at, b));
        // (Some at once, far enough apart to be of different creases: as
        // many on every machine, for the same to come out.)
        const AT_ONCE: usize = 16;
        while !seeds.is_empty() {
            workpiece_core::cancel::checkpoint();
            let mut now: Vec<Spot> = Vec::new();
            for seed in &seeds {
                if now.iter().all(|s| s.at.distance(seed.at) > d * 4.0) {
                    now.push(*seed);
                    if now.len() == AT_ONCE {
                        break;
                    }
                }
            }
            for (seed, found) in now.iter().zip(each(now.len(), |k| self.through(now[k]))) {
                let known = all.iter().chain(&folds).any(|arc| on(seed.at, arc));
                if !known {
                    let (arcs, folded) = found?;
                    if folded { &mut folds } else { &mut all }.extend(arcs);
                }
            }
            let known = each(seeds.len(), |k| {
                now.iter().any(|s| s.at == seeds[k].at)
                    || all.iter().chain(&folds).any(|arc| on(seeds[k].at, arc))
            });
            let mut known = known.into_iter();
            seeds.retain(|_| !known.next().unwrap_or(true));
        }
        // Where three walls are as near three creases meet, one between
        // each two of them: those shorter than the grid is fine are found
        // from there.
        let mut looked = 0;
        while looked < all.len() {
            let ends: Vec<(Spot, Foot)> = all[looked..]
                .iter()
                .flat_map(|arc| {
                    let spots = [arc.spots[0], arc.spots[arc.spots.len() - 1]];
                    arc.ends.into_iter().zip(spots)
                })
                .filter_map(|(end, spot)| match end {
                    End::Third(third) => Some((spot, third)),
                    _ => None,
                })
                .collect();
            looked = all.len();
            for (spot, third) in ends {
                // (Where the body is the same on both sides, two walls go
                // over to other places of them at once: four are as near.)
                let mut feet = vec![spot.feet[0], spot.feet[1], third];
                let mut pairs = vec![(0, 2), (1, 2)];
                while let Some((a, b)) = pairs.pop() {
                    let pair = [feet[a], feet[b]];
                    let known = all.iter().chain(&folds);
                    if known.clone().any(|arc| self.starts(arc, spot.at, pair)) {
                        continue;
                    }
                    let other = (0..3).find(|k| *k != a && *k != b).unwrap_or(0);
                    if self.cut_short(&mut all, spot.at, pair, feet[other]) {
                        continue;
                    }
                    let (seed, more) = self.off_from(spot.at, pair, &feet);
                    if let Some(more) = more.filter(|_| feet.len() < 6) {
                        pairs.extend((0..feet.len()).map(|k| (k, feet.len())));
                        feet.push(more);
                    }
                    let Some(seed) = seed else {
                        continue;
                    };
                    // (Not to be followed: the outline says so.)
                    if let Ok((mut arcs, folded)) = self.through(seed) {
                        arcs.retain(|a| all.iter().chain(&folds).all(|b| !whole(a, b)));
                        if folded { &mut folds } else { &mut all }.extend(arcs);
                    }
                }
            }
        }
        // (Each once: twice over, the faces it bounds would be too.)
        let mut once: Vec<Arc2> = Vec::new();
        for a in all {
            // (Out and back the same way: begun right at an edge, it was led
            // to one side of that both ways. It is looked for again where
            // faces are left open.)
            let back = a.spots.windows(3).any(|w| {
                let [p, q] = [w[1].at - w[0].at, w[2].at - w[1].at];
                p.normalize_or_zero().dot(q.normalize_or_zero()) < -0.9
            });
            let shut = a.spots[0].at.distance(a.spots[a.spots.len() - 1].at) < d * 1e-3;
            if back && shut {
                continue;
            }
            let long: f64 = a.spots.windows(2).map(|w| w[0].at.distance(w[1].at)).sum();
            if a.spots.len() > 1 {
                let m = a.spots.len() / 2;
                let p = (a.spots[m - 1].at + a.spots[m].at) / 2.0;
                // (All of it, or that of it which could be followed from
                // there: the longer is it.)
                if once.iter().any(|b| whole(&a, b)) {
                    continue;
                }
                once.retain(|b| b.spots.len() < 2 || !whole(b, &a));
                let twice: Vec<&Arc2> = once
                    .iter()
                    .filter(|b| cells(b) == cells(&a) && on(p, b))
                    .collect();
                ensure!(
                    twice.is_empty() || long < d * 0.05,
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
            && !self.closes(&spot)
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
    fn trimmed(mut self) -> anyhow::Result<Solid> {
        self.look();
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
            // (Of two walls that only touch, at a corner of the body: one
            // point there too, on a line each has as its own edge.)
            let there = (solid.vertices.len()..out.vertices.len())
                .find(|&v| out.vertices[v].point.distance(mean) < self.within * 3.0);
            let v = there.unwrap_or_else(|| vertex(&mut out, mean));
            corner.insert(*r, v);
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
            let spots = [&arc.spots[0], &arc.spots[arc.spots.len() - 1]];
            for ((end, at), spot) in arc.ends.iter().zip(ends).zip(spots) {
                short.push((at, v));
                let over = match end {
                    End::Over(e, t) => Some((*e, *t)),
                    End::Faded if spot.feet[0].cell != spot.feet[1].cell => {
                        let edge = self.between(spot).filter(|b| b.2 < d * 0.02);
                        edge.map(|(e, t, _)| (e, t))
                    }
                    _ => None,
                };
                if let Some((e, t)) = over {
                    marks[e].push((t, v));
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
                    End::Around | End::Third(_) => {
                        let whole = short.iter().find(|s| s.0.distance(spot.at) < d * 1e-3);
                        let near = thirds
                            .iter()
                            .copied()
                            .find(|&v| out.vertices[v].point.distance(spot.at) < d * 4e-3);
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
        // (What is left of an edge may be too short to be one: a place.)
        let mut one: Vec<usize> = (0..out.vertices.len()).collect();
        let join = |one: &mut Vec<usize>, a: usize, b: usize| {
            for v in one.iter_mut() {
                if *v == a.max(b) {
                    *v = a.min(b);
                }
            }
        };
        let mut tries = 0;
        let mut pieces = loop {
            let mut pieces: Vec<Part> = Vec::new();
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
                    let square =
                        edge.uses.len() == 2 && edge.uses.iter().filter(door_of).count() == 1;
                    let looked = edge.uses.iter().find(door_of).filter(|_| square);
                    let looked = looked.unwrap_or(&edge.uses[0]);
                    // (By less than the sheet is made closely: no nearer.)
                    let near = [0.5, 0.31, 0.73].map(|x| {
                        let (cell, pcurve) = looked;
                        let uv = pcurve.point_at(a + (b - a) * x);
                        let at = Foot { cell: *cell, uv };
                        let near = self.valid(at);
                        let near = near.map_or(0.0, |(_, by)| (-by / d).max(0.0));
                        // (Folded over it is no side of the inside, by
                        // however little it is.)
                        let wall = !square && self.cells[*cell].wall.is_some();
                        let folded = wall && !self.cells[*cell].door && self.left(at) < -0.01;
                        if folded { near.max(1.1e-3) } else { near }
                    });
                    let good = near.iter().filter(|by| **by < 1e-3).count();
                    let door = self.cells[edge.uses[0].0].door;
                    let worst = near.into_iter().fold(0.0, f64::max);
                    let point = |x: f64| edge.curve.point_at(a + (b - a) * x);
                    let long = point(0.0).distance(point(0.5)) + point(0.5).distance(point(1.0));
                    let end = edge.uses.iter().any(|u| self.cells[u.0].end);
                    let even = !square && !door && !end && edge.rim == Rim::Shared && worst < EVEN;
                    let kept = good >= 2;
                    pieces.push(Part {
                        edge: e,
                        range: (a, b),
                        ends: [one[va], one[vb]],
                        kept,
                        cut: square,
                        even: (even && (worst > 0.0 || long < d * 0.3)).then_some(if kept {
                            EVEN * 1.01 - worst
                        } else {
                            worst
                        }),
                    });
                }
            }
            let mut around: BTreeMap<(usize, usize), i32> = BTreeMap::new();
            for (c, own) in halves.iter().enumerate() {
                for half in own {
                    *around.entry((c, one[half.from])).or_default() += 1;
                    *around.entry((c, one[half.to])).or_default() -= 1;
                }
            }
            for (arc, own) in creases.iter().zip(&ends) {
                for k in 0..2 {
                    let by = if self.turned(arc, k) { -1 } else { 1 };
                    let c = arc.spots[0].feet[k].cell;
                    *around.entry((c, one[own[0]])).or_default() += by;
                    *around.entry((c, one[own[1]])).or_default() -= by;
                }
            }
            let around = self.settled(&mut pieces, around);
            // Does a face not close around? Where what it is left open at is
            // all but one place, it is one, of the edges through it too.
            tries += 1;
            let open: Vec<(usize, usize)> =
                around.iter().filter(|a| *a.1 != 0).map(|a| *a.0).collect();
            if open.is_empty() || tries > 6 {
                break pieces;
            }
            if let Some(k) = self.idle(&creases, &ends, &one, &out, &around) {
                creases.remove(k);
                ends.remove(k);
                continue;
            }
            let near = d * CORNER;
            let mut changed = false;
            for &(_, a) in &open {
                for &(_, b) in &open {
                    let at = |v: usize| out.vertices[v].point;
                    if one[a] != one[b] && at(a).distance(at(b)) < near {
                        let (a, b) = (one[a], one[b]);
                        join(&mut one, a, b);
                        changed = true;
                    }
                }
            }
            for &(c, v) in &open {
                let v = one[v];
                let p = out.vertices[v].point;
                for step in self.cells[c].loops.iter().flatten() {
                    let edge = &self.edges[step.edge];
                    let ends = [0, 1].map(|k| one[corner[&find(&mut root, step.edge * 2 + k)]]);
                    let known = marks[step.edge].iter().any(|m| one[m.1] == v);
                    if edge.rim != Rim::Shared || known || ends.contains(&v) {
                        continue;
                    }
                    let (t, off) = nearest(&edge.curve, edge.range, p);
                    if off < near {
                        marks[step.edge].push((t, v));
                        changed = true;
                    }
                }
            }
            if !changed {
                // (All that is open is known: what is missing between?)
                let missing = self.missing(&around, &out);
                if missing.is_empty() {
                    break pieces;
                }
                for (arc, own) in missing {
                    creases.push(arc);
                    ends.push(own);
                }
            }
        };
        let long = |part: &Part| {
            let edge = &self.edges[part.edge];
            let at = |x: f64| {
                let (a, b) = part.range;
                edge.curve.point_at(a + (b - a) * x)
            };
            at(0.0).distance(at(0.5)) + at(0.5).distance(at(1.0))
        };
        let least = d * 2e-3 + self.within * 4.0;
        let mut left = Vec::new();
        for (arc, own) in creases.into_iter().zip(ends) {
            let pairs = arc.spots.windows(2);
            let long: f64 = pairs.map(|w| w[0].at.distance(w[1].at)).sum();
            let [a, b] = own.map(|v| one[v]);
            if a != b && long < least {
                join(&mut one, a, b);
            } else if a != b || long > d * CORNER * 2.0 {
                left.push((arc, own));
            }
        }
        let (creases, mut ends): (Vec<Arc2>, Vec<[usize; 2]>) = left.into_iter().unzip();
        pieces.retain(|part| {
            let edge = &self.edges[part.edge];
            let inner = !part.cut && edge.uses.iter().all(|u| !self.cells[u.0].door);
            let [a, b] = part.ends.map(|v| one[v]);
            if inner && a == b && long(part) < d * CORNER * 2.0 {
                return false;
            }
            if !inner || !part.kept || edge.rim != Rim::Shared || a == b || long(part) > least {
                return true;
            }
            join(&mut one, a, b);
            false
        });
        for part in &mut pieces {
            part.ends = part.ends.map(|v| one[v]);
        }
        for own in &mut ends {
            *own = own.map(|v| one[v]);
        }
        for half in halves.iter_mut().flatten() {
            (half.from, half.to) = (one[half.from], one[half.to]);
        }
        // What of the inside is which edge of the solid, moved in.
        let mut stands: BTreeMap<usize, usize> = BTreeMap::new();
        let mut pieces = pieces.into_iter().peekable();
        while let Some(first) = pieces.next() {
            let e = first.edge;
            let edge = &self.edges[e];
            let mut own = vec![first];
            while let Some(more) = pieces.next_if(|p| p.edge == e) {
                own.push(more);
            }
            let whole = own.len() == 1 && own[0].range == edge.range;
            for piece in own {
                let ((a, b), [va, vb]) = (piece.range, piece.ends);
                let (square, good) = (piece.cut, if piece.kept { 3 } else { 0 });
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
                // (Past a mitre, beside where the other wall ends.)
                let half = edge.curve.point_at((a + b) / 2.0);
                let scrap = self.mitred_at(half, half);
                ensure!(
                    door || square || edge.rim != Rim::End || long < d * 1e-2 || scrap,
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
                if let Some(of) = self.stands.get(&e) {
                    stands.insert(made, *of);
                }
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
            for k in 0..2 {
                let reversed = self.turned(arc, k);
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
                halves[arc.spots[0].feet[k].cell].push(Half {
                    step,
                    from,
                    to,
                    leaves,
                    comes,
                });
            }
        }
        // Around each face, step after step.
        let mut inner: Vec<(usize, usize)> = Vec::new();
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
                inner.push((out.faces.len(), c));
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
        if !self.later.is_empty() {
            let of: Vec<usize> = inner.iter().map(|(_, c)| self.cells[*c].of).collect();
            let hollow = |p: Point3| self.nearer(p, &[]).is_none();
            opened(
                &mut out,
                solid,
                &of,
                &self.later,
                &stands,
                (d, self.within),
                &hollow,
            )?;
        }
        gathered(&mut out, solid.edges.len());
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

    /// Whether the face under foot `k` of `arc` has it backward around
    /// itself: the face is on the side of the crease that goes away from the
    /// wall at the other foot.
    fn turned(&self, arc: &Arc2, k: usize) -> bool {
        let spot = &arc.spots[arc.spots.len() / 2];
        let before = &arc.spots[(arc.spots.len() / 2).max(1) - 1];
        let on = (spot.at - before.at).normalize_or_zero();
        let cell = &self.cells[spot.feet[k].cell];
        let own = self.normal(spot.feet[k]) * if cell.outward { 1.0 } else { -1.0 };
        let away = -self.normal(spot.feet[1 - k]);
        (own.cross(on).dot(away) < 0.0) != cell.door
    }

    /// What of the edges of the sheet is an edge of the inside, told by what
    /// is nearest there. Where that is nearly even it says nothing: there,
    /// what makes every face close around. `around` is how often each corner
    /// of a face is left, less how often it is come to, by all else; and
    /// what it is with them, all none if every face closes.
    fn settled(
        &self,
        parts: &mut [Part],
        mut around: BTreeMap<(usize, usize), i32>,
    ) -> BTreeMap<(usize, usize), i32> {
        let ways = |part: &Part| -> Vec<(usize, usize, usize)> {
            let edge = &self.edges[part.edge];
            let uses = edge.uses.iter().filter_map(|(c, pcurve)| {
                if part.cut && self.cells[*c].door == part.kept {
                    return None;
                }
                let mut steps = self.cells[*c].loops.iter().flatten();
                let own = steps.find(|s| s.edge == part.edge && Arc::ptr_eq(&s.pcurve, pcurve))?;
                let [a, b] = part.ends;
                Some(if own.reversed { (*c, b, a) } else { (*c, a, b) })
            });
            uses.collect()
        };
        let turn = |around: &mut BTreeMap<(usize, usize), i32>, part: &Part, by: i32| -> i32 {
            let mut less = 0;
            for (c, from, to) in ways(part) {
                for (v, by) in [(from, by), (to, -by)] {
                    let at = around.entry((c, v)).or_default();
                    less += at.abs() - (*at + by).abs();
                    *at += by;
                }
            }
            less
        };
        let there = |part: &&Part| {
            let edge = &self.edges[part.edge];
            let door = self.cells[edge.uses[0].0].door;
            part.cut || part.kept != door && (door || edge.rim != Rim::End)
        };
        for part in parts.iter().filter(there) {
            turn(&mut around, part, 1);
        }
        let mut at: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (k, part) in parts.iter().enumerate() {
            if part.even.is_some() {
                for (c, from, to) in ways(part) {
                    at.entry((c, from)).or_default().push(k);
                    at.entry((c, to)).or_default().push(k);
                }
            }
        }
        // Row after row of them, each from where the last leaves a face open.
        const ROW: usize = 5;
        while let Some(rows) = {
            let open: Vec<(usize, usize)> =
                around.iter().filter(|a| *a.1 != 0).map(|a| *a.0).collect();
            let mut best: Option<(f64, Vec<usize>)> = None;
            let mut rows: Vec<Vec<usize>> = Vec::new();
            for place in &open {
                rows.extend(at.get(place).into_iter().flatten().map(|k| vec![*k]));
            }
            for long in 1..=ROW {
                let mut longer = Vec::new();
                for row in rows {
                    let mut then = around.clone();
                    let flip = |k: &usize| if parts[*k].kept { -1 } else { 1 };
                    let less: i32 = row
                        .iter()
                        .map(|k| turn(&mut then, &parts[*k], flip(k)))
                        .sum();
                    let cost: f64 = row.iter().filter_map(|k| parts[*k].even).sum();
                    if less > 0 {
                        if best.as_ref().is_none_or(|b| cost < b.0) {
                            best = Some((cost, row));
                        }
                    } else if less == 0 && long < ROW {
                        for (c, from, to) in ways(&parts[row[row.len() - 1]]) {
                            for place in [(c, from), (c, to)] {
                                if then.get(&place).is_none_or(|n| *n == 0) {
                                    continue;
                                }
                                for k in at.get(&place).into_iter().flatten() {
                                    if !row.contains(k) {
                                        longer.push([&row[..], &[*k]].concat());
                                    }
                                }
                            }
                        }
                    }
                }
                rows = longer;
                rows.truncate(2000);
                if best.is_some() {
                    break;
                }
            }
            best
        } {
            for k in rows.1 {
                let by = if parts[k].kept { -1 } else { 1 };
                turn(&mut around, &parts[k], by);
                parts[k].kept = !parts[k].kept;
            }
        }
        around
    }

    /// The creases that were not found: where two faces are open at the same
    /// two corners (`around`: see [`Self::settled`]), the one from where the
    /// other comes to, there is one between them from corner to corner. It is
    /// looked for right there, and is one only if all of it is as far from
    /// both walls as they are thick, and no nearer to another.
    fn missing(
        &self,
        around: &BTreeMap<(usize, usize), i32>,
        out: &Solid,
    ) -> Vec<(Arc2, [usize; 2])> {
        let mut open: BTreeMap<usize, Vec<(usize, i32)>> = BTreeMap::new();
        for (&(c, v), &n) in around.iter().filter(|a| *a.1 != 0) {
            open.entry(c).or_default().push((v, n));
        }
        let mut left = around.clone();
        let mut found = Vec::new();
        for (&c, own) in &open {
            for (&e, theirs) in open.range(c + 1..) {
                for &(a, _) in own.iter().filter(|o| o.1 > 0) {
                    for &(b, _) in own.iter().filter(|o| o.1 < 0) {
                        let across = |v: usize, sign: i32| {
                            theirs.iter().any(|t| t.0 == v && t.1.signum() == sign)
                        };
                        let still = [((c, a), 1), ((c, b), -1), ((e, a), -1), ((e, b), 1)];
                        if !across(a, -1)
                            || !across(b, 1)
                            || still.iter().any(|(at, sign)| left[at].signum() != *sign)
                        {
                            continue;
                        }
                        let ends = [a, b].map(|v| out.vertices[v].point);
                        let Some(arc) = self.across_gap([c, e], ends) else {
                            continue;
                        };
                        // (With each face on its own side of it.)
                        let by = |k: usize| if self.turned(&arc, k) { -1 } else { 1 };
                        if by(0) != -1 || by(1) != 1 {
                            continue;
                        }
                        for (at, sign) in still {
                            *left.entry(at).or_default() -= sign;
                        }
                        found.push((arc, [a, b]));
                    }
                }
            }
        }
        found
    }

    /// The crease between the faces `cells` from the one of `ends` to the
    /// other, if there is one that way.
    fn across_gap(&self, cells: [usize; 2], ends: [Point3; 2]) -> Option<Arc2> {
        let d = self.d;
        let whole = ends[1] - ends[0];
        let long = whole.length();
        let way = whole.try_normalize()?;
        // (The place of a face nearest to an end of it.)
        let under = |c: usize, p: Point3| {
            let cell = &self.cells[c];
            let (lo, hi) = self.reach(c);
            let far = |uv: Point2| reaching(&cell.moved, uv).0.distance(p);
            const PARTS: i32 = 16;
            let grid = (0..=PARTS).flat_map(|i| (0..=PARTS).map(move |j| (i, j)));
            let grid = grid.map(|(i, j)| {
                let share = Point2::new(f64::from(i), f64::from(j)) / f64::from(PARTS);
                lo + (hi - lo) * share
            });
            let near = grid.min_by(|a, b| far(*a).total_cmp(&far(*b)))?;
            let (uv, off) = foot(&cell.moved, p, near);
            (off < d * 0.02).then_some(Foot { cell: c, uv })
        };
        let spot = |p: Point3| {
            // (The corner may be a little beside the crease itself.)
            let feet = [under(cells[0], p)?, under(cells[1], p)?];
            let on = self.meet(feet, p, way);
            on.filter(|on| on.at.distance(p) < d * 0.02)
        };
        let (first, last) = (spot(ends[0])?, spot(ends[1])?);
        let open = [&first, &last].map(|s| self.along(s).1);
        let least = open[0].min(open[1]) * 0.5;
        let parts = (long / (d * 0.02)).ceil().max(2.0);
        let mut spots = vec![first];
        for k in 1..parts as usize {
            let x = k as f64 / parts;
            let mut feet = first.feet;
            for (f, g) in feet.iter_mut().zip(last.feet) {
                f.uv += (g.uv - f.uv) * x;
            }
            // (From between those of its ends, or from what is nearest.)
            let p = ends[0] + whole * x;
            let good = |on: &Spot| {
                let nearer = self.inner(on.at, &on.feet);
                on.at.distance(p) < long * 0.3 + d * 1e-3
                    && self.along(on).1 > least
                    && nearer.is_none_or(|n| n.1 > -d * EVEN)
            };
            let between = self.meet(feet, p, way).filter(good);
            let on = between.or_else(|| {
                let feet = [under(cells[0], p)?, under(cells[1], p)?];
                self.meet(feet, p, way).filter(good)
            })?;
            spots.push(on);
        }
        spots.push(last);
        Some(Arc2 {
            spots,
            ends: [End::Around; 2],
        })
    }

    /// Which of the `creases`, if one of them is short and bounds nothing:
    /// without it less is open of the faces (`around`: see
    /// [`Self::settled`]), those of their corners that are all but one place
    /// taken as one.
    fn idle(
        &self,
        creases: &[Arc2],
        ends: &[[usize; 2]],
        one: &[usize],
        out: &Solid,
        around: &BTreeMap<(usize, usize), i32>,
    ) -> Option<usize> {
        let open: BTreeSet<usize> = around.iter().filter(|a| *a.1 != 0).map(|a| a.0.1).collect();
        let at = |v: usize| out.vertices[v].point;
        let short: Vec<usize> = (0..creases.len())
            .filter(|&k| {
                let long: f64 = creases[k]
                    .spots
                    .windows(2)
                    .map(|w| w[0].at.distance(w[1].at))
                    .sum();
                long < self.d * 0.05 && ends[k].iter().any(|v| open.contains(&one[*v]))
            })
            .collect();
        let mut near: Vec<usize> = open.iter().copied().collect();
        near.extend(short.iter().flat_map(|&k| ends[k].map(|v| one[v])));
        let place = |v: usize| {
            let there = near
                .iter()
                .filter(|w| at(**w).distance(at(v)) < self.d * CORNER);
            there.copied().min().unwrap_or(v)
        };
        let left = |without: &[usize]| -> i32 {
            let mut sums: BTreeMap<(usize, usize), i32> = BTreeMap::new();
            for (&(c, v), n) in around.iter().filter(|a| *a.1 != 0) {
                *sums.entry((c, place(v))).or_default() += n;
            }
            for &k in without {
                for i in 0..2 {
                    let by = if self.turned(&creases[k], i) { 1 } else { -1 };
                    let c = creases[k].spots[0].feet[i].cell;
                    *sums.entry((c, place(one[ends[k][0]]))).or_default() += by;
                    *sums.entry((c, place(one[ends[k][1]]))).or_default() -= by;
                }
            }
            sums.values().map(|n| n.abs()).sum()
        };
        let now = left(&[]);
        let sets = short.iter().flat_map(|&a| {
            let two = short.iter().filter(move |b| a < **b);
            std::iter::once(vec![a]).chain(two.map(move |&b| vec![a, b]))
        });
        let best = sets.map(|set| (left(&set), set)).min();
        best.filter(|b| b.0 < now).map(|b| b.1[0])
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
                // (Close to a tip there is always the answer that both feet
                // are one place, too: not that one.)
                let way = (b.at - a.at) / far;
                let least = self.along(a).1.min(self.along(b).1) * 0.6;
                [feet, a.feet, b.feet]
                    .into_iter()
                    .filter_map(|from| self.meet(from, on, way))
                    .find(|s| s.at.distance(on) < far && self.along(s).1 > least)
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
        let loose = (self.d * 5e-3).max(self.solid.tolerance() * 2.0);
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
    fn measured(&self, inside_of: &Solid, faces: &[(usize, usize)]) -> anyhow::Result<()> {
        // (As near as a place of an edge may be to stay.)
        let most = (self.d * EVEN).max(self.solid.tolerance() * 2.0);
        let thin = each(faces.len(), |k| {
            let (face, c) = faces[k];
            let face = &inside_of.faces[face];
            // (The end of a wall starts at the wall: what is beside the rim
            // it is at is no other wall come near.)
            let rim = if self.cells[c].end { 1.0 } else { ON_RIM };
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
            let (nu, nv) = self.grid(c, self.d * 0.12, 40);
            (0..nu * nv).find_map(|i| {
                let share = Point2::new(
                    ((i / nv) as f64 + 0.47) / nu as f64,
                    ((i % nv) as f64 + 0.53) / nv as f64,
                );
                let uv = lo + (hi - lo) * share;
                let p = inside(uv, &laid).then(|| face.surface.point_at(uv.x, uv.y))?;
                let own = Foot { cell: c, uv };
                let walled = self.cells[c].wall.is_some();
                let near = walled.then(|| self.within(p, own));
                let near = near.filter(|n| n.1 < -most).map(|(at, r)| (at, r + self.d));
                let known: &[Foot] = if walled { &[own] } else { &[] };
                let (at, r) = near.or_else(|| self.nearer_past(p, known, rim))?;
                (r < self.d - most).then_some((p, at, r))
            })
        });
        if let Some((p, at, r)) = thin.into_iter().flatten().next() {
            let wall = &self.solid.faces[self.cells[at.cell].of];
            bail!(
                "the wall would be only {r:.4} thick at ({:.3}, {:.3}, {:.3}), to the face {:?}",
                p.x,
                p.y,
                p.z,
                wall.name.as_deref().unwrap_or("of the body")
            );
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
