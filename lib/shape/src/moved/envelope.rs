//! What a solid with curved faces passes through under a motion whose
//! contour moves across it: the envelope of its places, followed from
//! instant to instant.
//!
//! At each instant `s` the solid's points move by a twist
//! ([`Motion::twist_at`]), and its contour is where `n · v = 0` for it;
//! as the twist changes, the contour moves across the faces. It is
//! found once, where the motion starts, as under a steady motion, and
//! then carried: each of many points of it (its *marks*) is moved on
//! from one instant to the next square to the contour across the face,
//! as fast as the contour moves there — the way `n · v`, kept at
//! nothing, makes it go (`−∇g · (∂g/∂s) / |∇g|²`, `g` = `n · v` and its
//! gradient taken across the face). That is a smooth path for every
//! mark, followed in fourth-order steps (each put back on the face and
//! on the contour), from face to face across their edges, by a pole
//! (where it is found again from the other side) and over a seam. So the
//! contour is never looked for again: the marks are where it is.
//!
//! Each loop of the contour is a spline around it in `u` through its
//! marks, which are first put along it at even shares of its length
//! where the motion starts; and the sheet it sweeps is that spline
//! carried along the motion in `v`, fitted through the places of its
//! control points at instants along the motion, to a billionth of the
//! size of all of it, as a steady motion's is. Around it, marks are
//! added where the spline strays from the contour by more, at instants
//! all along. The sheet is made in patches, each over a stretch of the
//! motion that turns the solid a quarter of a turn at most.
//!
//! The solid is then sewn whole, with no boolean: the pieces of the
//! faces that trail where the motion starts, the patches of the sheet,
//! and the pieces that lead where it stops.
//!
//! What is refused: a contour that runs along an edge where the motion
//! starts, or whose loops meet, split or close up as the motion goes
//! (a mark finds no contour near it, or the contour has no way across
//! the face there); and, as under a steady motion, a sheet that folds
//! back inside what the solid passes through or comes back over itself
//! (see [`super::folds`]) — that is told, and not trimmed here.

use std::sync::Arc;

use anyhow::{Context, bail, ensure};
use workpiece_boolean::Solid;
use workpiece_boolean::model::{Edge, Face, Use, Vertex, Walk};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface};

use super::{Contour, Motion, Twist, contour, loops, outline, sides_of, split, within};

/// How close the sheet is made to the envelope: a billionth of the
/// size of all of it, as a steady motion's is.
const NEAR: f64 = 1e-9;

/// What `start` (a solid placed where `motion` starts) passes through
/// under `motion`, named `id`; `size` is about how big all of it is.
pub(super) fn passed(
    start: &Solid,
    motion: &Motion,
    size: f64,
    id: &str,
) -> anyhow::Result<Solid> {
    let sheet = Sheet::new(start, motion, size)?;
    let mut patches = Vec::new();
    for (k, (l, s0, s1, surface)) in sheet.surfaces()?.into_iter().enumerate() {
        let mut patch = sheet.unfolded(l, (s0, s1), &Arc::new(surface), &format!("{id}/e{k}"))?;
        // (Along its sides where an instant is, it runs on smoothly,
        // tangent, into the patch before or after it, or into the
        // pieces of the solid's faces where the motion starts or stops.)
        for face in &mut patch.faces {
            face.smooth = face
                .loops
                .iter()
                .flatten()
                .filter_map(|step| match step.walk {
                    Walk::Edge { edge, .. } => {
                        let (a, b) = step.pcurve.domain();
                        let (p, q) = (step.pcurve.point_at(a), step.pcurve.point_at(b));
                        let m = step.pcurve.point_at((a + b) / 2.0);
                        let row = (p.y - q.y).abs() <= 1e-12 && (p.y - m.y).abs() <= 1e-12;
                        let end = p.y.abs() <= 1e-12 || (p.y - 1.0).abs() <= 1e-12;
                        (row && end).then_some(edge)
                    }
                    Walk::Pole { .. } => None,
                })
                .collect();
        }
        patches.push(patch);
    }
    let mut ends = Vec::new();
    let last = motion.from_start(1.0);
    for (contour, s) in [(&sheet.first, 0.0), (&sheet.last, 1.0)] {
        for (leads, mut piece) in split(start, contour, &motion.twist_at(s), size)? {
            if leads != (s == 1.0) {
                continue;
            }
            // (Along the curves of the contour across it, it runs on
            // smoothly into the sheet.)
            let across: Vec<usize> = (0..piece.edges.len())
                .filter(|&e| {
                    contour
                        .crossings
                        .iter()
                        .any(|c| Arc::ptr_eq(&c.curve, &piece.edges[e].curve))
                })
                .collect();
            for face in &mut piece.faces {
                face.smooth = across.clone();
            }
            ends.push(if leads {
                piece.moved(&|p| last.of(p))?
            } else {
                piece
            });
        }
    }
    super::trim::trimmed(start, motion, patches, ends, size, id)
}

/// A place on the solid's surface: a face, and (u, v) on it.
#[derive(Debug, Clone, Copy)]
struct Spot {
    face: usize,
    uv: Point2,
}

/// How the points of the solid move at an instant, and how that
/// changes: each point `p` at `spin × p + shift`, and that changing at
/// `turning × p + pushing` (per unit of `s`).
#[derive(Debug, Clone, Copy)]
struct Moment {
    spin: Point3,
    shift: Point3,
    turning: Point3,
    pushing: Point3,
}

impl Moment {
    /// The motion at the instant `s`, as seen from where the solid
    /// starts.
    fn at(motion: &Motion, s: f64) -> Moment {
        let linear = |t: Twist| (t.spin, t.shift - t.spin.cross(t.origin));
        let h = 1e-5;
        let (spin, shift) = linear(motion.twist_at(s));
        let (a, b) = linear(motion.twist_at(s - h));
        let (c, d) = linear(motion.twist_at(s + h));
        Moment {
            spin,
            shift,
            turning: (c - a) / (2.0 * h),
            pushing: (d - b) / (2.0 * h),
        }
    }

    fn velocity(&self, p: Point3) -> Point3 {
        self.spin.cross(p) + self.shift
    }

    fn change(&self, p: Point3) -> Point3 {
        self.turning.cross(p) + self.pushing
    }
}

/// The solid's faces made ready to be walked on: the outline of each
/// in its (u, v), and how wide its (u, v) is.
struct Body<'a> {
    solid: &'a Solid,
    outlines: Vec<Vec<Vec<Point2>>>,
    /// Of each face, a ten-millionth of how wide its (u, v) is: what
    /// slopes across it are taken over.
    hair: Vec<f64>,
    size: f64,
}

impl<'a> Body<'a> {
    fn new(solid: &'a Solid, size: f64) -> Body<'a> {
        Body {
            solid,
            outlines: solid.faces.iter().map(|f| outline(solid, f)).collect(),
            hair: solid
                .faces
                .iter()
                .map(|f| {
                    let ((u0, u1), (v0, v1)) = f.surface.domain();
                    (u1 - u0).max(v1 - v0) * 1e-7
                })
                .collect(),
            size,
        }
    }

    fn inside(&self, face: usize, uv: Point2) -> bool {
        let ((u0, u1), (v0, v1)) = self.solid.faces[face].surface.domain();
        uv.x >= u0 && uv.x <= u1 && uv.y >= v0 && uv.y <= v1 && within(&self.outlines[face], uv)
    }

    fn point(&self, at: Spot) -> Point3 {
        self.solid.faces[at.face].surface.point_at(at.uv.x, at.uv.y)
    }

    /// The point, its ways across the face, and its outward normal.
    fn frame(&self, at: Spot) -> (Point3, Point3, Point3, Point3) {
        let face = &self.solid.faces[at.face];
        let (p, du, dv) = face.surface.derivatives_at(at.uv.x, at.uv.y);
        let n = du.cross(dv).try_normalize().unwrap_or(Point3::ZERO);
        (p, du, dv, if face.outward { n } else { -n })
    }

    /// `n · v` at (u, v) of a face under `moment`.
    fn leads(&self, face: usize, uv: Point2, moment: &Moment) -> f64 {
        let (p, _, _, n) = self.frame(Spot { face, uv });
        n.dot(moment.velocity(p))
    }

    /// The slope of `n · v` across the face, in (u, v): by differences
    /// a hair either way, or to one side where the other is off it.
    fn slope(&self, at: Spot, moment: &Moment) -> Point2 {
        let ((u0, u1), (v0, v1)) = self.solid.faces[at.face].surface.domain();
        let h = self.hair[at.face];
        let g = |uv: Point2| self.leads(at.face, uv, moment);
        let across = |lo: f64, hi: f64, x: f64, way: Point2| {
            let (a, b) = ((x - h).max(lo), (x + h).min(hi));
            (g(at.uv + way * (b - x)) - g(at.uv + way * (a - x))) / (b - a)
        };
        Point2::new(
            across(u0, u1, at.uv.x, Point2::new(1.0, 0.0)),
            across(v0, v1, at.uv.y, Point2::new(0.0, 1.0)),
        )
    }

    /// How fast the contour carries the mark at `at` along (in space,
    /// per unit of `s`): square to the contour across the face, as
    /// fast as keeps `n · v` at nothing there.
    fn carried(&self, at: Spot, moment: &Moment) -> anyhow::Result<Point3> {
        let at = self.off_pole(at);
        let (p, du, dv, n) = self.frame(at);
        let grad = self.slope(at, moment);
        // (The slope in space: across the face, by its metric.)
        let (e, f, g) = (du.dot(du), du.dot(dv), dv.dot(dv));
        let det = e * g - f * f;
        ensure!(
            det > 0.0,
            "the contour runs into a point where the face has no normal (at {p})"
        );
        let way = (du * (g * grad.x - f * grad.y) + dv * (e * grad.y - f * grad.x)) / det;
        let steep = way.length_squared();
        let fast = moment.velocity(p).length().max(self.size * 1e-12);
        ensure!(
            steep > (fast / self.size) * (fast / self.size) * 1e-14,
            "the contour's loops meet as the motion goes (at {p}): it splits or closes up there, \
             and that is not followed"
        );
        Ok(-way * (n.dot(moment.change(p)) / steep))
    }

    /// How far `q` (which `at` is the place of the surface nearest) is
    /// from the contour under `moment`: off the surface, and across it
    /// by as far as `n · v` there says, over how steeply it changes.
    fn astray(&self, at: Spot, q: Point3, moment: &Moment) -> f64 {
        let off = self.point(at).distance(q);
        let at = self.off_pole(at);
        let (p, du, dv, n) = self.frame(at);
        let grad = self.slope(at, moment);
        let (e, f, g) = (du.dot(du), du.dot(dv), dv.dot(dv));
        let det = e * g - f * f;
        if det <= 0.0 {
            return off;
        }
        let way = (du * (g * grad.x - f * grad.y) + dv * (e * grad.y - f * grad.x)) / det;
        let steep = way.length();
        if steep == 0.0 {
            return f64::MAX;
        }
        let across = n.dot(moment.velocity(p)) / steep;
        (off * off + across * across).sqrt()
    }

    /// `at`, or where it is at a pole (where the face has no normal), a
    /// hair off it toward the middle of the face: the contour through a
    /// pole goes on through it as it goes beside it.
    fn off_pole(&self, at: Spot) -> Spot {
        let (_, du, dv, _) = self.frame(at);
        if du.cross(dv).length() > 1e-9 * du.length_squared().max(dv.length_squared()) {
            return at;
        }
        let ((u0, u1), (v0, v1)) = self.solid.faces[at.face].surface.domain();
        let middle = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let way = (middle - at.uv).try_normalize().unwrap_or(Point2::ZERO);
        Spot {
            face: at.face,
            uv: at.uv + way * (self.hair[at.face] * 10.0),
        }
    }

    /// How the solid's place at `at` (on the contour under `moment`)
    /// is left as the motion goes on, seen from the solid: more than
    /// nothing where the solid leaves it on both sides of the instant
    /// (it bounds what is swept there), less where the solid holds it
    /// just before and just after (the sheet folds back inside). The
    /// second change of the place's height over the solid's surface:
    /// how the surface bends along the way the place goes across it,
    /// less how the motion's change and its turning carry the place.
    fn bend(&self, at: Spot, moment: &Moment) -> f64 {
        let (p, du, dv, n) = self.frame(at);
        let w = moment.velocity(p);
        // (The way across the face, in (u, v), that goes along `w`.)
        let (e, f, g) = (du.dot(du), du.dot(dv), dv.dot(dv));
        let det = e * g - f * f;
        if det <= 0.0 {
            return 0.0;
        }
        let (a, b) = (du.dot(w), dv.dot(w));
        let d = Point2::new((g * a - f * b) / det, (e * b - f * a) / det);
        let h = self.hair[at.face] * 10.0 / d.length().max(1e-300);
        let normal = |uv: Point2| self.frame(Spot { face: at.face, uv }).3;
        let ((u0, u1), (v0, v1)) = self.solid.faces[at.face].surface.domain();
        let fits = |uv: Point2| uv.x >= u0 && uv.x <= u1 && uv.y >= v0 && uv.y <= v1;
        let (x, y) = (at.uv - d * h, at.uv + d * h);
        let turn = match (fits(x), fits(y)) {
            (true, true) => (normal(y) - normal(x)) / (2.0 * h),
            (false, true) => (normal(y) - n) / h,
            (true, false) => (n - normal(x)) / h,
            (false, false) => Point3::ZERO,
        };
        turn.dot(w) - n.dot(moment.change(p)) + n.dot(moment.spin.cross(w))
    }

    /// Where a straight way in (u, v) from `from` (in its face) to `to`
    /// leaves the face: the face across the edge it leaves by, and the
    /// place there; or, where it leaves by a pole, the place nearest
    /// `toward` just off the pole on the face.
    fn across(&self, from: Spot, to: Point2, toward: Point3) -> anyhow::Result<Spot> {
        let face = from.face;
        let (mut a, mut b) = (0.0, 1.0);
        for _ in 0..60 {
            let m = (a + b) / 2.0;
            if self.inside(face, from.uv + (to - from.uv) * m) {
                a = m;
            } else {
                b = m;
            }
        }
        let edge_uv = from.uv + (to - from.uv) * a;
        // The step of its loops it leaves by, and where along it.
        let solid = self.solid;
        let mut best: Option<(f64, usize, usize, f64)> = None;
        for (lp, walk) in solid.faces[face].loops.iter().enumerate() {
            for (k, step) in walk.iter().enumerate() {
                let (x, y) = solid.span(step);
                let off = |t: f64| step.pcurve.point_at(t).distance(edge_uv);
                let n = 64;
                let mut t = x;
                let mut near = f64::MAX;
                for i in 0..=n {
                    let at = x + (y - x) * f64::from(i) / f64::from(n);
                    if off(at) < near {
                        near = off(at);
                        t = at;
                    }
                }
                let (mut lo, mut hi) = (
                    (t - (y - x) / f64::from(n)).clamp(x.min(y), x.max(y)),
                    (t + (y - x) / f64::from(n)).clamp(x.min(y), x.max(y)),
                );
                for _ in 0..80 {
                    let (p, q) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                    if off(p) < off(q) {
                        hi = q;
                    } else {
                        lo = p;
                    }
                }
                let t = (lo + hi) / 2.0;
                if best.is_none_or(|b| off(t) < b.0) {
                    best = Some((off(t), lp, k, t));
                }
            }
        }
        let (_, lp, k, t) = best.context("a face with no edges")?;
        let step = &solid.faces[face].loops[lp][k];
        match step.walk {
            Walk::Edge { edge, .. } => {
                // The other use of the edge: the face across it (the
                // same face, across a seam).
                let other = solid.faces.iter().enumerate().find_map(|(g, f)| {
                    f.loops.iter().enumerate().find_map(|(l, walk)| {
                        walk.iter().enumerate().find_map(|(m, s)| {
                            let same = matches!(s.walk, Walk::Edge { edge: e, .. } if e == edge);
                            (same && !(g == face && l == lp && m == k)).then_some(s)
                        })
                    })
                    .map(|s| (g, s))
                });
                let (g, s) = other.context("a mark leaves the solid by an edge with one face")?;
                Ok(Spot {
                    face: g,
                    uv: s.pcurve.point_at(t),
                })
            }
            Walk::Pole { .. } => {
                // Off the pole the other way: of places a hair off it
                // all along it, the nearest.
                let (x, y) = solid.span(step);
                let ((u0, u1), (v0, v1)) = solid.faces[face].surface.domain();
                let off = (u1 - u0).max(v1 - v0) * 1e-3;
                let (_, d) = step.pcurve.derivative_at((x + y) / 2.0);
                let d = if y < x { -d } else { d };
                let inward = Point2::new(-d.y, d.x).try_normalize().unwrap_or(Point2::ZERO);
                let n = 256;
                let spot = (0..=n)
                    .map(|i| {
                        let t = x + (y - x) * f64::from(i) / f64::from(n);
                        Spot {
                            face,
                            uv: step.pcurve.point_at(t) + inward * off,
                        }
                    })
                    .filter(|s| self.inside(face, s.uv))
                    .min_by(|a, b| {
                        self.point(*a)
                            .distance(toward)
                            .total_cmp(&self.point(*b).distance(toward))
                    })
                    .context("a pole with no face beside it")?;
                Ok(spot)
            }
        }
    }

    /// A step in (u, v) from `at` by `by`, crossing into the face
    /// across where it leaves its own; `toward` is about where it is
    /// going, in space.
    fn stepped(&self, at: Spot, by: Point2, toward: Point3) -> anyhow::Result<Spot> {
        let to = at.uv + by;
        if self.inside(at.face, to) {
            return Ok(Spot {
                face: at.face,
                uv: to,
            });
        }
        self.across(at, to, toward)
    }

    /// The place on the surface nearest `q` (which is near it), found
    /// from `hint` by Newton's method across faces.
    fn located(&self, hint: Spot, q: Point3) -> anyhow::Result<Spot> {
        let mut at = hint;
        let tight = self.size * 1e-14;
        for _ in 0..40 {
            let (p, du, dv, _) = self.frame(at);
            let r = q - p;
            let (e, f, g) = (du.dot(du), du.dot(dv), dv.dot(dv));
            let det = e * g - f * f;
            if det <= (e * g) * 1e-12 {
                // (At a pole, where the face has no normal: from a hair
                // off it, toward the middle of the face.)
                let ((u0, u1), (v0, v1)) = self.solid.faces[at.face].surface.domain();
                let middle = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
                at.uv += (middle - at.uv) * 1e-6;
                continue;
            }
            let (a, b) = (du.dot(r), dv.dot(r));
            let by = Point2::new((g * a - f * b) / det, (e * b - f * a) / det);
            let next = self.stepped(at, by, q)?;
            let moved = (du * by.x + dv * by.y).length();
            at = next;
            if moved <= tight {
                break;
            }
        }
        Ok(at)
    }

    /// `at` moved onto the contour under `moment`, across it.
    fn settled(&self, mut at: Spot, moment: &Moment) -> anyhow::Result<Spot> {
        for _ in 0..30 {
            let (p, du, dv, n) = self.frame(at);
            let g = n.dot(moment.velocity(p));
            let fast = moment.velocity(p).length().max(1e-300);
            if g.abs() <= fast * 1e-15 {
                break;
            }
            let grad = self.slope(at, moment);
            let len = grad.length_squared();
            ensure!(len > 0.0, "the contour runs flat (at {p})");
            let by = -grad * (g / len);
            let toward = p + du * by.x + dv * by.y;
            let moved = (du * by.x + dv * by.y).length();
            at = self.stepped(at, by, toward)?;
            if moved <= self.size * 1e-15 {
                break;
            }
        }
        Ok(at)
    }
}

/// The contour carried along: where each of its marks is at each of
/// the instants of `times`.
struct Track<'a> {
    body: Body<'a>,
    motion: &'a Motion,
    times: Vec<f64>,
    moments: Vec<Moment>,
}

impl Track<'_> {
    /// A mark at `at` at the instant `s`, carried on to `s + ds`: by
    /// the classic fourth-order step, each stage put back on the face,
    /// and the end put on the contour.
    fn step(&self, at: Spot, s: f64, ds: f64, then: &Moment) -> anyhow::Result<Spot> {
        let body = &self.body;
        let p = body.point(at);
        let (m0, m1) = (Moment::at(self.motion, s), Moment::at(self.motion, s + ds / 2.0));
        let k1 = body.carried(at, &m0)?;
        let a = body.located(at, p + k1 * (ds / 2.0))?;
        let k2 = body.carried(a, &m1)?;
        let b = body.located(a, p + k2 * (ds / 2.0))?;
        let k3 = body.carried(b, &m1)?;
        let c = body.located(b, p + k3 * ds)?;
        let k4 = body.carried(c, then)?;
        let q = p + (k1 + k2 * 2.0 + k3 * 2.0 + k4) * (ds / 6.0);
        let d = body.located(c, q)?;
        body.settled(d, then)
    }

    /// The mark at `first` where the motion starts, carried through all
    /// of `times`.
    fn path(&self, first: Spot) -> anyhow::Result<Vec<Mark>> {
        if std::env::var("PATHDBG").is_ok() {
            eprintln!("DBG path from {:?}", first);
        }
        let mut out: Vec<Mark> = Vec::with_capacity(self.times.len());
        let mut spot = self.body.settled(first, &self.moments[0])?;
        for k in 0..self.times.len() {
            if k > 0 {
                let (s, t) = (self.times[k - 1], self.times[k]);
                spot = self.step(spot, s, t - s, &self.moments[k])?;
            }
            out.push(Mark {
                spot,
                point: self.body.point(spot),
                way: self.body.carried(spot, &self.moments[k])?,
            });
        }
        Ok(out)
    }

    /// Where the mark whose path is `path` is at the instant `s`: from
    /// the cubic between where it is at the instants either side (and
    /// how it goes there), put on the face and on the contour.
    fn at(&self, path: &[Mark], s: f64) -> anyhow::Result<Point3> {
        let k = self.times.partition_point(|t| *t <= s).clamp(1, self.times.len() - 1) - 1;
        let (from, to) = (self.times[k], self.times[k + 1]);
        let (a, b) = (&path[k], &path[k + 1]);
        let h = to - from;
        let x = (s - from) / h;
        if x <= 0.0 {
            return Ok(a.point);
        }
        if x >= 1.0 {
            return Ok(b.point);
        }
        let (x2, x3) = (x * x, x * x * x);
        let q = a.point * (2.0 * x3 - 3.0 * x2 + 1.0)
            + a.way * (h * (x3 - 2.0 * x2 + x))
            + b.point * (-2.0 * x3 + 3.0 * x2)
            + b.way * (h * (x3 - x2));
        let spot = self.body.located(if x < 0.5 { a.spot } else { b.spot }, q)?;
        let spot = self.body.settled(spot, &Moment::at(self.motion, s))?;
        Ok(self.body.point(spot))
    }
}

/// Where a mark is at an instant: on the face, in space, and how fast
/// the contour carries it along then.
#[derive(Debug, Clone, Copy)]
struct Mark {
    spot: Spot,
    point: Point3,
    way: Point3,
}

/// A closed loop of the contour where the motion starts, as the curves
/// across faces it is made of, walked end to end and measured along.
struct Chain {
    /// Each curve, its curve in its face's (u, v), its face, and
    /// whether it is walked against its parameter.
    parts: Vec<(Arc<Curve3>, Arc<Curve2>, usize, bool)>,
    /// Of each part, parameters along it and how far the chain has gone
    /// at each, from its start.
    table: Vec<Vec<(f64, f64)>>,
    length: f64,
}

/// Points of the 5-point Gauss–Legendre rule on [0, 1], with weights.
const GAUSS: [(f64, f64); 5] = [
    (0.046_910_077_030_668, 0.118_463_442_528_095),
    (0.230_765_344_947_158, 0.239_314_335_249_683),
    (0.5, 0.284_444_444_444_444),
    (0.769_234_655_052_842, 0.239_314_335_249_683),
    (0.953_089_922_969_332, 0.118_463_442_528_095),
];

/// How long `curve` is from `x` to `y`.
fn length_over(curve: &Curve3, x: f64, y: f64) -> f64 {
    let mut sum = 0.0;
    for (at, weight) in GAUSS {
        let (_, d) = curve.derivative_at(x + (y - x) * at);
        sum += d.length() * weight;
    }
    sum * (y - x).abs()
}

impl Chain {
    /// The loop `ring` (indices of the contour's curves, end to end)
    /// of `contour`.
    fn new(contour: &Contour, ring: &[usize], size: f64) -> anyhow::Result<Chain> {
        let near = size * 1e-7;
        let mut parts = Vec::new();
        let ends = |k: usize| {
            let c = &contour.crossings[k].curve;
            let (a, b) = c.domain();
            (c.point_at(a), c.point_at(b))
        };
        for (i, &k) in ring.iter().enumerate() {
            let crossing = &contour.crossings[k];
            let pcurve = crossing
                .pcurve
                .clone()
                .context("a curve of the contour across a flat face")?;
            let (p, q) = ends(k);
            // (Walked so that it runs on into the next.)
            let next = ring[(i + 1) % ring.len()];
            let (x, y) = ends(next);
            let meets = |a: Point3| a.distance(x) <= near || a.distance(y) <= near;
            let reversed = ring.len() > 1 && meets(p) && !meets(q);
            parts.push((crossing.curve.clone(), pcurve, crossing.face, reversed));
        }
        let mut table = Vec::new();
        let mut gone = 0.0;
        for (curve, _, _, reversed) in &parts {
            let (a, b) = curve.domain();
            let (from, to) = if *reversed { (b, a) } else { (a, b) };
            let steps = 64 * curve.knots().len().max(2);
            let mut rows = vec![(from, gone)];
            for k in 0..steps {
                let (x, y) = (
                    from + (to - from) * k as f64 / steps as f64,
                    from + (to - from) * (k + 1) as f64 / steps as f64,
                );
                gone += length_over(curve, x, y);
                rows.push((y, gone));
            }
            table.push(rows);
        }
        ensure!(gone > 0.0, "a loop of the contour of no length");
        Ok(Chain {
            parts,
            table,
            length: gone,
        })
    }

    /// The place `share` of the way along the chain, on its face.
    fn at(&self, share: f64) -> Spot {
        let l = share.clamp(0.0, 1.0) * self.length;
        let part = self
            .table
            .iter()
            .position(|rows| rows[rows.len() - 1].1 >= l)
            .unwrap_or(self.table.len() - 1);
        let rows = &self.table[part];
        let k = rows.partition_point(|r| r.1 < l).clamp(1, rows.len() - 1);
        let ((x, lx), (y, ly)) = (rows[k - 1], rows[k]);
        let (curve, pcurve, face, _) = &self.parts[part];
        // Newton's method on how far it has gone, from between the two.
        let mut t = if ly > lx {
            x + (y - x) * (l - lx) / (ly - lx)
        } else {
            x
        };
        for _ in 0..8 {
            let gone = lx + length_over(curve, x, t);
            let (_, d) = curve.derivative_at(t);
            let speed = d.length();
            if speed == 0.0 {
                break;
            }
            let step = (l - gone) / speed * (y - x).signum();
            t += step;
            if step.abs() <= (y - x).abs() * 1e-14 {
                break;
            }
        }
        Spot {
            face: *face,
            uv: pcurve.point_at(t),
        }
    }

    /// The shares of the way along it where its parts meet.
    fn joins(&self) -> Vec<f64> {
        self.table
            .iter()
            .skip(1)
            .map(|rows| rows[0].1 / self.length)
            .collect()
    }
}

/// The degree of the sheet's splines, around and along: quintic, so
/// that a few marks around keep it within the tolerance.
const DEGREE: usize = 5;

/// The knots of a spline of [`DEGREE`] over [0, 1] with inner knots
/// `inner`, and the places its control points weigh most (where it is
/// made to pass).
fn spline_knots(inner: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let mut knots = vec![0.0; DEGREE + 1];
    knots.extend_from_slice(inner);
    knots.extend([1.0; DEGREE + 1]);
    let count = inner.len() + DEGREE + 1;
    let greville = (0..count)
        .map(|j| knots[j + 1..=j + DEGREE].iter().sum::<f64>() / DEGREE as f64)
        .collect();
    (knots, greville)
}

/// A spline of [`DEGREE`] over `pieces` even spans of [0, 1],
/// straight: what is swept along it takes its knots and degree.
fn carrier(pieces: usize) -> anyhow::Result<Curve3> {
    let (knots, greville) = spline_knots(
        &(1..pieces)
            .map(|k| k as f64 / pieces as f64)
            .collect::<Vec<_>>(),
    );
    let points = greville.iter().map(|g| Point3::X * *g).collect();
    Ok(Curve3::new(DEGREE, knots, points, None)?)
}

/// What takes the places at `at` to the control points of the spline
/// over `knots` through them: the inverse of its basis there.
fn inverse(knots: &[f64], at: &[f64]) -> anyhow::Result<Vec<Vec<f64>>> {
    let n = at.len();
    let mut m: Vec<Vec<f64>> = vec![vec![0.0; 2 * n]; n];
    for (j, row) in m.iter_mut().enumerate() {
        let (first, values) = crate::sweep::basis(DEGREE, knots, at[j]);
        row[first..first + values.len()].copy_from_slice(&values);
        row[n + j] = 1.0;
    }
    for c in 0..n {
        let pivot = (c..n)
            .max_by(|a, b| m[*a][c].abs().total_cmp(&m[*b][c].abs()))
            .unwrap_or(c);
        ensure!(
            m[pivot][c].abs() > 1e-12,
            "the spline through the places is not one"
        );
        m.swap(c, pivot);
        let top = m[c].clone();
        for (r, row) in m.iter_mut().enumerate() {
            if r == c || row[c] == 0.0 {
                continue;
            }
            let f = row[c] / top[c];
            for (x, y) in row.iter_mut().zip(&top) {
                *x -= f * y;
            }
        }
    }
    Ok(m.into_iter()
        .enumerate()
        .map(|(c, row)| row[n..].iter().map(|x| x / row[c]).collect())
        .collect())
}

/// `inverse` applied to `places`.
fn apply(inverse: &[Vec<f64>], places: &[Point3]) -> Vec<Point3> {
    inverse
        .iter()
        .map(|row| {
            row.iter()
                .zip(places)
                .fold(Point3::ZERO, |sum, (w, p)| sum + *p * *w)
        })
        .collect()
}

/// One loop of the contour carried along: its spline's knots around
/// it, and the path of the mark at each place the spline passes
/// through.
struct Ring {
    knots: Vec<f64>,
    /// Where around it its marks are (shares of its length where the
    /// motion starts).
    greville: Vec<f64>,
    inverse: Vec<Vec<f64>>,
    paths: Vec<Vec<Mark>>,
    /// Where its parts meet where the motion starts (shares around).
    joins: Vec<f64>,
}

/// The sheet the contour sweeps: its loops carried along, and the
/// contour where the motion starts and where it stops.
struct Sheet<'a> {
    track: Track<'a>,
    rings: Vec<Ring>,
    first: Contour,
    last: Contour,
    /// The instants the motion is cut at into stretches.
    stretches: Vec<f64>,
    size: f64,
}

impl<'a> Sheet<'a> {
    fn new(start: &'a Solid, motion: &'a Motion, size: f64) -> anyhow::Result<Sheet<'a>> {
        let tolerance = size * NEAR;
        let first = contour(start, &motion.twist_at(0.0), size)
            .context("the contour where the motion starts")?;
        let last = contour(start, &motion.twist_at(1.0), size)
            .context("the contour where the motion stops")?;
        for c in [&first, &last] {
            ensure!(
                c.all.len() == c.crossings.len() && c.crossings.iter().all(|x| x.pcurve.is_some()),
                "the contour runs along an edge, or across a flat face: that is not followed \
                 under a motion that moves it"
            );
        }
        // How far the motion turns the solid, all told: the instants it
        // is followed at are a degree apart at most, and at least 256.
        let mut turned = 0.0;
        let looks = 1024;
        for k in 0..looks {
            let s = (f64::from(k) + 0.5) / f64::from(looks);
            turned += motion.twist_at(s).spin.length() / f64::from(looks);
        }
        let count = ((turned / 1f64.to_radians()).ceil() as usize).max(256);
        let quarters = ((turned / std::f64::consts::FRAC_PI_2 - 1e-9).ceil() as usize).max(1);
        // (Each stretch an even number of instants.)
        let count = count.div_ceil(quarters) * quarters;
        let times: Vec<f64> = (0..=count).map(|k| k as f64 / count as f64).collect();
        let moments = times.iter().map(|s| Moment::at(motion, *s)).collect();
        let stretches = (0..=quarters).map(|k| k as f64 / quarters as f64).collect();
        let track = Track {
            body: Body::new(start, size),
            motion,
            times,
            moments,
        };
        let mut rings = Vec::new();
        for ring in loops(&first.all, size)? {
            let chain = Chain::new(&first, &ring, size)?;
            let clock = std::time::Instant::now();
            let r = carry(&track, &chain, tolerance)?;
            if std::env::var("BENDMIN").is_ok() {
                for k in (0..track.times.len()).step_by(8) {
                    let (mut lo, mut at) = (f64::MAX, 0);
                    for (j, p) in r.paths.iter().enumerate() {
                        let b = track.body.bend(p[k].spot, &track.moments[k]);
                        if b < lo { lo = b; at = j; }
                    }
                    eprintln!("BEND {:5.3} {lo:.5} at {at}", track.times[k]);
                }
            }
            if std::env::var("FOLDMAP").is_ok() {
                let cols = 120usize;
                for k in (0..track.times.len()).step_by((track.times.len() / 60).max(1)) {
                    let line: String = (0..cols).map(|c| {
                        let j = c * (r.paths.len() - 1) / (cols - 1);
                        let b = track.body.bend(r.paths[j][k].spot, &track.moments[k]);
                        if b < 0.0 { '#' } else { '.' }
                    }).collect();
                    eprintln!("FOLD {:5.3} {line}", track.times[k]);
                }
            }
            eprintln!("DBG ring: {} marks, joins {:?}, {:?}, times {}", r.paths.len(), chain.joins(), clock.elapsed(), track.times.len());
            rings.push(r);
        }
        Ok(Sheet {
            track,
            rings,
            first,
            last,
            stretches,
            size,
        })
    }

    /// The patches of the sheet, each a face of its own: of each loop,
    /// one over each stretch of the motion.
    fn surfaces(&self) -> anyhow::Result<Vec<(usize, f64, f64, NurbsSurface)>> {
        let tolerance = self.size * NEAR;
        let motion = self.track.motion;
        let mut out = Vec::new();
        for (l, ring) in self.rings.iter().enumerate() {
            for (k, w) in self.stretches.windows(2).enumerate() {
                let (s0, s1) = (w[0], w[1]);
                let carrier = carrier(8)?;
                let (from, to) = carrier.domain();
                let mut flat = |t: f64| -> anyhow::Result<Vec<[f64; 4]>> {
                    let s = s0 + (s1 - s0) * (t - from) / (to - from);
                    let place = motion.from_start(s);
                    let places = ring
                        .paths
                        .iter()
                        .map(|path| self.track.at(path, s))
                        .collect::<anyhow::Result<Vec<Point3>>>()?;
                    Ok(apply(&ring.inverse, &places)
                        .into_iter()
                        .map(|p| {
                            let q = place.of(p);
                            [q.x, q.y, q.z, 1.0]
                        })
                        .collect())
                };
                let (degree, knots_v, rows) =
                    crate::sweep::along(&carrier, (from, to), tolerance, self.size, &mut flat)?;
                let nu = ring.knots.len() - DEGREE - 1;
                let nv = rows.len();
                let mut points = Vec::with_capacity(nu * nv);
                for i in 0..nu {
                    for r in &rows {
                        let h = r[i];
                        points.push(Point3::new(h[0], h[1], h[2]) / h[3]);
                    }
                }
                let surface = NurbsSurface::new(
                    DEGREE,
                    degree,
                    ring.knots.clone(),
                    knots_v,
                    nu,
                    nv,
                    points,
                    None,
                )?;
                eprintln!("DBG patch l{l} k{k}: nv {nv}");
                out.push((l, s0, s1, surface));
            }
        }
        Ok(out)
    }

    /// How the solid's place at (u, v) of the patch `surface` of loop
    /// `l` over the stretch `(s0, s1)` is left as the motion goes on
    /// ([`Body::bend`]): less than nothing where the sheet folds back.
    fn bend_at(
        &self,
        l: usize,
        (s0, s1): (f64, f64),
        surface: &NurbsSurface,
        uv: Point2,
    ) -> anyhow::Result<f64> {
        let ring = &self.rings[l];
        let track = &self.track;
        let s = s0 + (s1 - s0) * uv.y;
        let back = track.motion.from_start(s).inverse();
        let p = back.of(surface.point_at(uv.x, uv.y));
        let k = track.times.partition_point(|t| *t < s).min(track.times.len() - 1);
        let k = if k > 0 && s - track.times[k - 1] < track.times[k] - s {
            k - 1
        } else {
            k
        };
        let j = ring
            .greville
            .partition_point(|g| *g < uv.x)
            .min(ring.greville.len() - 1);
        let moment = Moment::at(track.motion, s);
        let spot = track.body.located(ring.paths[j][k].spot, p)?;
        let spot = track.body.settled(spot, &moment)?;
        Ok(track.body.bend(spot, &moment))
    }

    /// The patch `surface` of loop `l` over the stretch `(s0, s1)` as
    /// faces of a sheet, named `id`: all of it, or where it folds back
    /// inside what the solid passes through (where the place on it is
    /// held by the solid just before and just after its instant) cut
    /// out along the fold — which is inside too, and is no boundary.
    fn unfolded(
        &self,
        l: usize,
        stretch: (f64, f64),
        surface: &Arc<NurbsSurface>,
        id: &str,
    ) -> anyhow::Result<Solid> {
        // How it bends over a grid of its (u, v): twice as many across
        // as marks around, and as many along as rows of control points.
        let (nu, nv) = surface.counts();
        let (cols, rows) = (2 * nu, nv.max(16));
        let mut grid = vec![vec![0.0; rows + 1]; cols + 1];
        let at = |i: usize, j: usize| Point2::new(i as f64 / cols as f64, j as f64 / rows as f64);
        let mut folds = false;
        for (i, column) in grid.iter_mut().enumerate() {
            for (j, b) in column.iter_mut().enumerate() {
                *b = self.bend_at(l, stretch, surface, at(i, j))?;
                folds |= *b < 0.0;
            }
        }
        if !folds {
            return crate::surface::whole(surface, id);
        }
        if std::env::var("KEEPMAP").is_ok() {
            let start = self.track.body.solid;
            let holder = workpiece_boolean::Holder::new(start);
            let motion = self.track.motion;
            let places: Vec<_> = (0..=2048).map(|k| motion.from_start(k as f64 / 2048.0).inverse()).collect();
            let passed = |p: Point3| places.iter().any(|b| holder.holds(b.of(p)) == Some(true));
            for j in (0..=rows).rev() {
                let line: String = (0..=cols).map(|i| {
                    if grid[i][j] < 0.0 { return '#'; }
                    let uv = at(i, j);
                    let (p, du, dv) = surface.derivatives_at(uv.x.clamp(1e-6, 1.0 - 1e-6), uv.y.clamp(1e-6, 1.0 - 1e-6));
                    let n = du.cross(dv).normalize() * self.size * 1e-6;
                    if passed(p + n) && passed(p - n) { 'o' } else { '.' }
                }).collect();
                eprintln!("KEEP {j:3} {line}");
            }
        }
        let bend = |uv: Point2| self.bend_at(l, stretch, surface, uv);
        let region = Region::traced(&grid, &bend)?;
        let made = region.faces(surface, self.size, id)?;
        for e in &made.edges {
            eprintln!("DBGE {id} edge tol {:e} from {:?} to {:?}", e.tolerance, e.curve.point_at(e.range.0), e.curve.point_at(e.range.1));
        }
        for v in &made.vertices {
            eprintln!("DBGE {id} vertex tol {:e}", v.tolerance);
        }
        Ok(made)
    }

    /// Where the seam of each loop's sheet ends where the motion stops,
    /// as the solid is where it starts.
    fn seams_at_end(&self) -> Vec<Point3> {
        self.rings
            .iter()
            .map(|r| r.paths[0][r.paths[0].len() - 1].point)
            .collect()
    }

    /// Where the parts of the contour where the motion stops meet
    /// along the loop `ring` there: shares around it.
    fn joins_at_end(&self, ring: &Ring) -> anyhow::Result<Vec<f64>> {
        let places: Vec<Point3> = ring
            .paths
            .iter()
            .map(|path| path[path.len() - 1].point)
            .collect();
        let curve = Curve3::new(DEGREE, ring.knots.clone(), apply(&ring.inverse, &places), None)?;
        let near = self.size * 1e-6;
        let mut out = Vec::new();
        for c in &self.last.crossings {
            let (a, b) = c.curve.domain();
            for p in [c.curve.point_at(a), c.curve.point_at(b)] {
                // (The nearest place of the loop: among many, then by
                // Newton's method.)
                let n = 4096;
                let (mut best, mut t) = (f64::MAX, 0.0);
                for i in 0..=n {
                    let u = f64::from(i) / f64::from(n);
                    let d = curve.point_at(u).distance(p);
                    if d < best {
                        best = d;
                        t = u;
                    }
                }
                if best > near * 1e3 {
                    continue;
                }
                for _ in 0..20 {
                    let (q, d) = curve.derivative_at(t);
                    let dd = d.length_squared();
                    if dd == 0.0 {
                        break;
                    }
                    t = (t - (q - p).dot(d) / dd).clamp(0.0, 1.0);
                }
                if curve.point_at(t).distance(p) <= near {
                    out.push(t);
                }
            }
        }
        out.sort_by(f64::total_cmp);
        out.dedup_by(|x, y| (*x - *y).abs() <= 1e-9);
        Ok(out)
    }
}

/// The loop `chain` carried along `track`: marks put at even shares of
/// its length, more added where the spline through them strays from
/// the contour by more than `tolerance`, at instants all along.
fn carry(track: &Track, chain: &Chain, tolerance: f64) -> anyhow::Result<Ring> {
    let mut inner: Vec<f64> = (1..16).map(|k| f64::from(k) / 16.0).collect();
    let mut known: Vec<(f64, Vec<Mark>)> = Vec::new();
    let path_of = |share: f64, known: &mut Vec<(f64, Vec<Mark>)>| -> anyhow::Result<Vec<Mark>> {
        if let Some((_, p)) = known.iter().find(|(s, _)| (*s - share).abs() <= 1e-15) {
            return Ok(p.clone());
        }
        let path = track.path(chain.at(share))?;
        known.push((share, path.clone()));
        Ok(path)
    };
    let count = track.times.len();
    let looks: Vec<usize> = (0..=16).map(|k| k * (count - 1) / 16).collect();
    for _ in 0..12 {
        let (knots, greville) = spline_knots(&inner);
        let inv = inverse(&knots, &greville)?;
        let paths = greville
            .iter()
            .map(|g| path_of(*g, &mut known))
            .collect::<anyhow::Result<Vec<_>>>()?;
        // How far the spline strays from the contour between its
        // places, at each of the looks.
        let mut more = Vec::new();
        for k in DEGREE..knots.len() - DEGREE - 1 {
            let (a, b) = (knots[k], knots[k + 1]);
            if b <= a {
                continue;
            }
            let mut worst = 0.0_f64;
            for &i in &looks {
                let places: Vec<Point3> = paths.iter().map(|p| p[i].point).collect();
                let points = apply(&inv, &places);
                let curve = Curve3::new(DEGREE, knots.clone(), points, None)?;
                let moment = &track.moments[i];
                for f in [0.25, 0.5, 0.75] {
                    let u = a + (b - a) * f;
                    let q = curve.point_at(u);
                    // (From the mark nearest before it.)
                    let j = greville.partition_point(|g| *g <= u).clamp(1, greville.len()) - 1;
                    let spot = track.body.located(paths[j][i].spot, q)?;
                    worst = worst.max(track.body.astray(spot, q, moment));
                }
            }
            if worst > tolerance {
                more.push((a + b) / 2.0);
            }
        }
        if more.is_empty() {
            return Ok(Ring {
                knots,
                greville,
                inverse: inv,
                paths,
                joins: chain.joins(),
            });
        }
        ensure!(
            inner.len() < 4096,
            "a loop of the contour is not fitted around closely enough"
        );
        inner.extend(more);
        inner.sort_by(f64::total_cmp);
    }
    bail!("a loop of the contour is not fitted around closely enough")
}

/// `sheet` with its edges cut where they pass through `points` (not
/// at their ends, to within `within`): so that what meets it there
/// meets it end to end.
fn cut_through(sheet: &Solid, points: &[Point3], within: f64) -> anyhow::Result<Solid> {
    let mut out = sheet.clone();
    for &p in points {
        let found = out.edges.iter().enumerate().find_map(|(e, edge)| {
            let (a, b) = edge.range;
            let curve = &edge.curve;
            if curve.point_at(a).distance(p) <= within || curve.point_at(b).distance(p) <= within {
                return None;
            }
            let n = 512;
            let mut t = a;
            for i in 0..=n {
                let x = a + (b - a) * f64::from(i) / f64::from(n);
                if curve.point_at(x).distance(p) < curve.point_at(t).distance(p) {
                    t = x;
                }
            }
            for _ in 0..30 {
                let (q, d) = curve.derivative_at(t);
                let dd = d.length_squared();
                if dd == 0.0 {
                    break;
                }
                t = (t - (q - p).dot(d) / dd).clamp(a, b);
            }
            (curve.point_at(t).distance(p) <= within && t > a && t < b).then_some((e, t))
        });
        let Some((e, t)) = found else {
            continue;
        };
        out.vertices.push(Vertex {
            point: p,
            tolerance: within,
            name: None,
        });
        let v = out.vertices.len() - 1;
        let old = out.edges[e].clone();
        let (a, b) = old.range;
        out.edges[e] = Edge {
            range: (a, t),
            ends: [old.ends[0], v],
            ..old.clone()
        };
        out.edges.push(Edge {
            range: (t, b),
            ends: [v, old.ends[1]],
            ..old
        });
        let second = out.edges.len() - 1;
        for face in &mut out.faces {
            for walk in &mut face.loops {
                let mut steps = Vec::new();
                for step in walk.drain(..) {
                    match step.walk {
                        Walk::Edge { edge, reversed } if edge == e => {
                            let one = Use {
                                walk: step.walk,
                                pcurve: Arc::new(step.pcurve.trimmed(a, t)?),
                            };
                            let two = Use {
                                walk: Walk::Edge {
                                    edge: second,
                                    reversed,
                                },
                                pcurve: Arc::new(step.pcurve.trimmed(t, b)?),
                            };
                            if reversed {
                                steps.extend([two, one]);
                            } else {
                                steps.extend([one, two]);
                            }
                        }
                        _ => steps.push(step),
                    }
                }
                *walk = steps;
            }
        }
    }
    Ok(out)
}

/// The sheet `surface` (closed around in `u`) as one face, its sides
/// where the motion starts and stops cut at the shares `cuts`, its
/// sides along the motion one seam.
fn band(
    surface: &NurbsSurface,
    cuts: &[Vec<f64>; 2],
    size: f64,
    id: &str,
) -> anyhow::Result<Solid> {
    let ((u0, u1), (v0, v1)) = surface.domain();
    let sides = sides_of(surface)?;
    let tolerance = size * NEAR;
    let mut out = Solid::default();
    let vertex = |out: &mut Solid, point: Point3| -> usize {
        if let Some(k) = out
            .vertices
            .iter()
            .position(|v| v.point.distance(point) <= tolerance)
        {
            return k;
        }
        out.vertices.push(Vertex {
            point,
            tolerance,
            name: None,
        });
        out.vertices.len() - 1
    };
    let line = |a: Point2, b: Point2, range: (f64, f64)| -> anyhow::Result<Arc<Curve2>> {
        Ok(Arc::new(Curve2::new(
            1,
            vec![range.0, range.0, range.1, range.1],
            vec![a, b],
            None,
        )?))
    };
    let mut walk = Vec::new();
    // The seam: where the loop is taken around from, along the motion.
    let (a, b) = (
        vertex(&mut out, surface.point_at(u0, v0)),
        vertex(&mut out, surface.point_at(u0, v1)),
    );
    out.edges.push(Edge {
        curve: Arc::new(sides[3].clone()),
        range: (v0, v1),
        ends: [a, b],
        tolerance,
        name: Some(format!("{id}/seam")),
        also: Vec::new(),
    });
    let seam = out.edges.len() - 1;
    for (end, row) in [(0, &sides[0]), (1, &sides[1])] {
        let v = if end == 0 { v0 } else { v1 };
        let mut at: Vec<f64> = cuts[end]
            .iter()
            .map(|c| u0 + (u1 - u0) * c)
            .filter(|u| *u > u0 + (u1 - u0) * 1e-9 && *u < u1 - (u1 - u0) * 1e-9)
            .collect();
        at.sort_by(f64::total_cmp);
        let stops: Vec<f64> = [u0].into_iter().chain(at).chain([u1]).collect();
        let row = Arc::new(row.clone());
        let mut uses = Vec::new();
        for w in stops.windows(2) {
            let ends = [
                vertex(&mut out, surface.point_at(w[0], v)),
                vertex(&mut out, surface.point_at(w[1], v)),
            ];
            out.edges.push(Edge {
                curve: row.clone(),
                range: (w[0], w[1]),
                ends,
                tolerance,
                name: None,
                also: Vec::new(),
            });
            uses.push(Use {
                walk: Walk::Edge {
                    edge: out.edges.len() - 1,
                    reversed: end == 1,
                },
                pcurve: line(Point2::new(w[0], v), Point2::new(w[1], v), (w[0], w[1]))?,
            });
        }
        if end == 1 {
            uses.reverse();
        }
        walk.push(uses);
    }
    let north = walk.pop().unwrap_or_default();
    let south = walk.pop().unwrap_or_default();
    let mut lp = south;
    lp.push(Use {
        walk: Walk::Edge {
            edge: seam,
            reversed: false,
        },
        pcurve: line(Point2::new(u1, v0), Point2::new(u1, v1), (v0, v1))?,
    });
    lp.extend(north);
    lp.push(Use {
        walk: Walk::Edge {
            edge: seam,
            reversed: true,
        },
        pcurve: line(Point2::new(u0, v0), Point2::new(u0, v1), (v0, v1))?,
    });
    out.faces.push(Face {
        surface: Arc::new(surface.clone()),
        outward: true,
        loops: vec![lp],
        tolerance,
        name: Some(format!("{id}/face")),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    out.settle();
    Ok(out)
}

/// The part of a patch's (u, v) square where the sheet does not fold:
/// the curves around it, each a run of places where it starts to fold
/// (found on the grid's lines between places that do and that do not)
/// or a piece of a side of the square.
struct Region {
    loops: Vec<Vec<Piece>>,
}

/// A piece of a loop around the part of a patch that does not fold.
#[derive(Debug, Clone)]
enum Piece {
    /// Along where it starts to fold, through these places, with the
    /// part that does not fold on its left.
    Fold(Vec<Point2>),
    /// Along the square's side, around it the way it goes round (with
    /// the square on its left), from one place of its rim to another:
    /// how far round each is, from (0, 0), a unit to a side.
    Rim(f64, f64),
}

/// The place on the square's rim `p` (how far round it is) of the way.
fn rim_point(p: f64) -> Point2 {
    let p = p.rem_euclid(4.0);
    match p {
        p if p < 1.0 => Point2::new(p, 0.0),
        p if p < 2.0 => Point2::new(1.0, p - 1.0),
        p if p < 3.0 => Point2::new(3.0 - p, 1.0),
        p => Point2::new(0.0, 4.0 - p),
    }
}

/// How far round the square's rim the place `uv` on it is.
fn round_of(uv: Point2) -> f64 {
    let e = 1e-12;
    if uv.y <= e {
        uv.x
    } else if uv.x >= 1.0 - e {
        1.0 + uv.y
    } else if uv.y >= 1.0 - e {
        3.0 - uv.x
    } else {
        4.0 - uv.y
    }
}

impl Region {
    /// Traced from `grid` (how the sheet bends at even places of the
    /// square, by column and row), the places where it starts to fold
    /// found between them by halving with `bend`.
    fn traced(grid: &[Vec<f64>], bend: &dyn Fn(Point2) -> anyhow::Result<f64>) -> anyhow::Result<Region> {
        use std::collections::BTreeMap;
        let cols = grid.len() - 1;
        let rows = grid[0].len() - 1;
        let at = |i: usize, j: usize| Point2::new(i as f64 / cols as f64, j as f64 / rows as f64);
        let good = |i: usize, j: usize| grid[i][j] >= 0.0;
        // Where it starts to fold on each line of the grid between a
        // place that does and one that does not: (0, i, j) along u from
        // (i, j), (1, i, j) along v.
        let mut cut: BTreeMap<(u8, usize, usize), Point2> = BTreeMap::new();
        let mut find = |key: (u8, usize, usize)| -> anyhow::Result<Point2> {
            if let Some(p) = cut.get(&key) {
                return Ok(*p);
            }
            let (w, i, j) = key;
            let (a, b) = if w == 0 {
                (at(i, j), at(i + 1, j))
            } else {
                (at(i, j), at(i, j + 1))
            };
            let first = if w == 0 { good(i, j) } else { good(i, j) };
            let (mut x, mut y) = (0.0, 1.0);
            for _ in 0..40 {
                let m = (x + y) / 2.0;
                if (bend(a + (b - a) * m)? >= 0.0) == first {
                    x = m;
                } else {
                    y = m;
                }
            }
            let p = a + (b - a) * ((x + y) / 2.0);
            cut.insert(key, p);
            Ok(p)
        };
        // In each cell, from where its rim (walked round) goes from not
        // folding to folding to where it goes back: the part that does
        // not fold on the left.
        let mut next: BTreeMap<(u8, usize, usize), (u8, usize, usize)> = BTreeMap::new();
        for i in 0..cols {
            for j in 0..rows {
                let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
                let sides = [(0, i, j), (1, i + 1, j), (0, i, j + 1), (1, i, j)];
                let g: Vec<bool> = corners.iter().map(|&(a, b)| good(a, b)).collect();
                let mut out = Vec::new();
                let mut back = Vec::new();
                for k in 0..4 {
                    match (g[k], g[(k + 1) % 4]) {
                        (true, false) => out.push(k),
                        (false, true) => back.push(k),
                        _ => {}
                    }
                }
                if out.is_empty() {
                    continue;
                }
                let middle = if out.len() == 2 {
                    bend(Point2::new(
                        (i as f64 + 0.5) / cols as f64,
                        (j as f64 + 0.5) / rows as f64,
                    ))? >= 0.0
                } else {
                    true
                };
                for &o in &out {
                    // (Round the cell from `o`: the next side it comes
                    // back on, or the one before if the middle folds.)
                    let b = if middle {
                        (1..4).map(|d| (o + d) % 4).find(|k| back.contains(k))
                    } else {
                        (1..4).map(|d| (o + 4 - d) % 4).find(|k| back.contains(k))
                    }
                    .context("a cell of the grid is cut oddly")?;
                    next.insert(sides[o], sides[b]);
                }
            }
        }
        let on_rim = |k: &(u8, usize, usize)| match *k {
            (0, _, j) => j == 0 || j == rows,
            (_, i, _) => i == 0 || i == cols,
        };
        // The runs: from the rim to the rim, or closed.
        let mut runs: Vec<(Vec<(u8, usize, usize)>, bool)> = Vec::new();
        let mut used: std::collections::BTreeSet<(u8, usize, usize)> = Default::default();
        let starts: Vec<_> = next
            .keys()
            .copied()
            .filter(|k| on_rim(k) && !next.values().any(|v| v == k))
            .collect();
        for first in starts.into_iter().chain(next.keys().copied().collect::<Vec<_>>()) {
            if used.contains(&first) {
                continue;
            }
            let mut run = vec![first];
            used.insert(first);
            let mut here = first;
            let closed = loop {
                let Some(&to) = next.get(&here) else {
                    break false;
                };
                if to == first {
                    break true;
                }
                ensure!(!used.contains(&to), "where the sheet folds is not traced");
                used.insert(to);
                run.push(to);
                here = to;
            };
            runs.push((run, closed));
        }
        let mut folds: Vec<(Vec<Point2>, bool)> = Vec::new();
        for (run, closed) in runs {
            let mut places = run.iter().map(|k| find(*k)).collect::<anyhow::Result<Vec<_>>>()?;
            if closed {
                places.push(places[0]);
            }
            folds.push((places, closed));
        }
        // The loops: each closed run alone, and the open ones joined
        // round the rim by the stretches of it that do not fold.
        let mut loops: Vec<Vec<Piece>> = Vec::new();
        let open: Vec<&Vec<Point2>> = folds.iter().filter(|f| !f.1).map(|f| &f.0).collect();
        for (places, closed) in &folds {
            if *closed {
                loops.push(vec![Piece::Fold(places.clone())]);
            }
        }
        if open.is_empty() {
            // (The rim all one way.)
            if good(0, 0) {
                loops.push(vec![Piece::Rim(0.0, 4.0)]);
            }
        } else {
            let starts: Vec<f64> = open.iter().map(|f| round_of(f[0])).collect();
            let ends: Vec<f64> = open.iter().map(|f| round_of(f[f.len() - 1])).collect();
            let mut taken = vec![false; open.len()];
            for first in 0..open.len() {
                if taken[first] {
                    continue;
                }
                let mut pieces = Vec::new();
                let mut k = first;
                loop {
                    taken[k] = true;
                    pieces.push(Piece::Fold(open[k].clone()));
                    // Round the rim from where it ends to the next start.
                    let from = ends[k];
                    let (m, to) = (0..open.len())
                        .map(|m| (m, (starts[m] - from).rem_euclid(4.0)))
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .context("where the sheet folds ends on the rim alone")?;
                    pieces.push(Piece::Rim(from, from + to));
                    if m == first {
                        break;
                    }
                    ensure!(!taken[m], "where the sheet folds is not traced");
                    k = m;
                }
                loops.push(pieces);
            }
        }
        Ok(Region { loops })
    }

    /// The loop's places in (u, v), in order: for telling its way round
    /// and what it holds.
    fn outline(pieces: &[Piece]) -> Vec<Point2> {
        let mut out = Vec::new();
        for piece in pieces {
            match piece {
                Piece::Fold(places) => out.extend(places.iter().copied()),
                Piece::Rim(a, b) => {
                    let n = ((b - a) * 16.0).ceil().max(1.0) as usize;
                    out.extend((0..=n).map(|k| rim_point(a + (b - a) * k as f64 / n as f64)));
                }
            }
        }
        out
    }

    /// The faces the loops bound on `surface` (closed around in u: its
    /// sides where u is least and most are one), each loop that goes
    /// round the way of the square with the loops inside it that go
    /// the other way, named `id`.
    fn faces(&self, surface: &Arc<NurbsSurface>, size: f64, id: &str) -> anyhow::Result<Solid> {
        let tolerance = size * NEAR;
        let sides = sides_of(surface)?;
        let mut out = Solid::default();
        let mut vertex = |out: &mut Solid, point: Point3| -> usize {
            if let Some(k) = out
                .vertices
                .iter()
                .position(|v| v.point.distance(point) <= tolerance * 10.0)
            {
                return k;
            }
            out.vertices.push(Vertex {
                point,
                tolerance,
                name: None,
            });
            out.vertices.len() - 1
        };
        let line = |a: Point2, b: Point2, range: (f64, f64)| -> anyhow::Result<Arc<Curve2>> {
            Ok(Arc::new(Curve2::new(
                1,
                vec![range.0, range.0, range.1, range.1],
                vec![a, b],
                None,
            )?))
        };
        // The seam's pieces, made once for both its sides.
        let mut seams: Vec<((f64, f64), usize)> = Vec::new();
        let mut walks: Vec<Vec<Use>> = Vec::new();
        for pieces in &self.loops {
            let mut walk = Vec::new();
            for piece in pieces {
                match piece {
                    Piece::Fold(places) => {
                        let (curve, pcurve) = on_surface(surface, places, size)?;
                        let (a, b) = curve.domain();
                        let ends = [
                            vertex(&mut out, curve.point_at(a)),
                            vertex(&mut out, curve.point_at(b)),
                        ];
                        out.edges.push(Edge {
                            curve: Arc::new(curve),
                            range: (a, b),
                            ends,
                            tolerance,
                            name: None,
                            also: Vec::new(),
                        });
                        walk.push(Use {
                            walk: Walk::Edge {
                                edge: out.edges.len() - 1,
                                reversed: false,
                            },
                            pcurve: Arc::new(pcurve),
                        });
                    }
                    Piece::Rim(from, to) => {
                        // Side by side.
                        let mut a = *from;
                        while a < to - 1e-12 {
                            let side = a.floor();
                            let b = (side + 1.0).min(*to);
                            if b - a > 1e-12 {
                                let (p, q) = (rim_point(a), rim_point(b));
                                let (curve, x, y, reversed, seam) = match side.rem_euclid(4.0) as i64 {
                                    0 => (&sides[0], p.x, q.x, false, false),
                                    1 => (&sides[3], p.y, q.y, false, true),
                                    2 => (&sides[1], q.x, p.x, true, false),
                                    _ => (&sides[2], q.y, p.y, true, true),
                                };
                                let found = if seam {
                                    seams
                                        .iter()
                                        .find(|(r, _)| (r.0 - x).abs() <= 1e-12 && (r.1 - y).abs() <= 1e-12)
                                        .map(|(_, e)| *e)
                                } else {
                                    None
                                };
                                let edge = match found {
                                    Some(e) => e,
                                    None => {
                                        let ends = [
                                            vertex(&mut out, curve.point_at(x)),
                                            vertex(&mut out, curve.point_at(y)),
                                        ];
                                        out.edges.push(Edge {
                                            curve: Arc::new(sides[if seam { 3 } else if side as i64 % 4 == 0 { 0 } else { 1 }].clone()),
                                            range: (x, y),
                                            ends,
                                            tolerance,
                                            name: None,
                                            also: Vec::new(),
                                        });
                                        let e = out.edges.len() - 1;
                                        if seam {
                                            seams.push(((x, y), e));
                                        }
                                        e
                                    }
                                };
                                let (pa, pb) = if reversed { (q, p) } else { (p, q) };
                                walk.push(Use {
                                    walk: Walk::Edge { edge, reversed },
                                    pcurve: line(pa, pb, (x, y))?,
                                });
                            }
                            a = b;
                        }
                    }
                }
            }
            walks.push(walk);
        }
        // Which loops go round the square's way, and which are inside.
        let outlines: Vec<Vec<Point2>> = self.loops.iter().map(|l| Region::outline(l)).collect();
        let area = |o: &[Point2]| {
            (0..o.len())
                .map(|k| {
                    let (a, b) = (o[k], o[(k + 1) % o.len()]);
                    a.x * b.y - b.x * a.y
                })
                .sum::<f64>()
        };
        let outer: Vec<usize> = (0..walks.len()).filter(|&k| area(&outlines[k]) > 0.0).collect();
        let mut faces: Vec<Vec<Vec<Use>>> = outer.iter().map(|&k| vec![walks[k].clone()]).collect();
        for k in 0..walks.len() {
            if outer.contains(&k) {
                continue;
            }
            let p = outlines[k][0];
            let home = outer
                .iter()
                .position(|&o| within(&[outlines[o].clone()], p))
                .context("a hole of the sheet where it folds is in no part of it")?;
            faces[home].push(walks[k].clone());
        }
        for (n, loops) in faces.into_iter().enumerate() {
            out.faces.push(Face {
                surface: surface.clone(),
                outward: true,
                loops,
                tolerance,
                name: Some(format!("{id}/f{n}")),
                also: Vec::new(),
                smooth: Vec::new(),
            });
        }
        out.settle();
        Ok(out)
    }
}

/// The curve on `surface` through the places `places` of its (u, v),
/// in space and in (u, v) on the same knots: a cubic in (u, v) through
/// them with the way between its neighbours at each, and the curve in
/// space fitted to where that is on the surface, to a billionth of
/// `size`.
fn on_surface(
    surface: &NurbsSurface,
    places: &[Point2],
    size: f64,
) -> anyhow::Result<(Curve3, Curve2)> {
    let n = places.len();
    ensure!(n >= 2, "a fold of no length");
    let mut shares = vec![0.0];
    for w in places.windows(2) {
        shares.push(shares[shares.len() - 1] + w[0].distance(w[1]));
    }
    let whole = shares[n - 1];
    ensure!(whole > 0.0, "a fold of no length");
    let shares: Vec<f64> = shares.iter().map(|l| l / whole).collect();
    let tangents: Vec<Point2> = (0..n)
        .map(|k| {
            let (a, b) = (k.saturating_sub(1), (k + 1).min(n - 1));
            (places[b] - places[a]) / (shares[b] - shares[a]).max(1e-300)
        })
        .collect();
    let on = |s: f64| -> Point2 {
        let s = s.clamp(0.0, 1.0);
        let k = shares.partition_point(|x| *x <= s).clamp(1, n - 1) - 1;
        let h = shares[k + 1] - shares[k];
        if h <= 0.0 {
            return places[k];
        }
        let x = (s - shares[k]) / h;
        let (x2, x3) = (x * x, x * x * x);
        places[k] * (2.0 * x3 - 3.0 * x2 + 1.0)
            + tangents[k] * (h * (x3 - 2.0 * x2 + x))
            + places[k + 1] * (-2.0 * x3 + 3.0 * x2)
            + tangents[k + 1] * (h * (x3 - x2))
    };
    let carrier = super::spans(n.min(64))?;
    let (from, to) = carrier.domain();
    let mut sections = |t: f64| -> anyhow::Result<Vec<[f64; 4]>> {
        let uv = on((t - from) / (to - from));
        let p = surface.point_at(uv.x, uv.y);
        Ok(vec![
            [p.x, p.y, p.z, 1.0],
            [uv.x * size, uv.y * size, 0.0, 1.0],
        ])
    };
    let (degree, knots, rings) =
        crate::sweep::along(&carrier, (from, to), size * 1e-9, size, &mut sections)?;
    let points = rings
        .iter()
        .map(|r| Point3::new(r[0][0], r[0][1], r[0][2]) / r[0][3])
        .collect();
    let flat = rings
        .iter()
        .map(|r| Point2::new(r[1][0] / r[1][3] / size, r[1][1] / r[1][3] / size))
        .collect();
    Ok((
        Curve3::new(degree, knots.clone(), points, None)?,
        Curve2::new(degree, knots, flat, None)?,
    ))
}

#[cfg(test)]
mod probe {
    use super::*;
    use std::f64::consts::FRAC_1_SQRT_2;

    /// The torus about the vertical line through `centre`, radii
    /// `major` and `minor`: the whole of the biquadratic NURBS torus.
    pub(super) fn torus(centre: Point3, major: f64, minor: f64) -> Solid {
        let w = FRAC_1_SQRT_2;
        let circle = [
            (1.0, 0.0, 1.0),
            (1.0, 1.0, w),
            (0.0, 1.0, 1.0),
            (-1.0, 1.0, w),
            (-1.0, 0.0, 1.0),
            (-1.0, -1.0, w),
            (0.0, -1.0, 1.0),
            (1.0, -1.0, w),
            (1.0, 0.0, 1.0),
        ];
        let (mut points, mut weights) = (Vec::new(), Vec::new());
        for (cx, cy, wc) in circle {
            for (a, b, wm) in circle {
                let rho = major + minor * a;
                points.push(centre + Point3::new(rho * cx, rho * cy, minor * b));
                weights.push(wc * wm);
            }
        }
        let knots = vec![
            0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0,
        ];
        let surface = NurbsSurface::new(2, 2, knots.clone(), knots, 9, 9, points, Some(weights))
            .expect("a torus");
        let face = crate::surface::whole(&Arc::new(surface), "torus").expect("its face");
        crate::surface::knitted(&[face], "torus").expect("the torus")
    }

    #[test]
    #[ignore]
    fn probe_torus() {
        let get = |k: &str, d: f64| -> f64 {
            std::env::var(k)
                .ok()
                .and_then(|x| x.parse().ok())
                .unwrap_or(d)
        };
        let (t0, t1) = (get("T0", -90.0), get("T1", 60.0));
        let (l, a, h) = (get("L", 30.0), get("A", 20.0), get("H", 0.7071));
        let (rate, sign, minor) = (get("K", 0.375), get("SG", -1.0), get("R", 0.16));
        let (cx, cz) = (get("CX", 3.0), get("CZ", 2.0));
        let (l, a) = (l.to_radians(), a.to_radians());
        let q = Point3::new(0.0, h * l.cos(), h * l.sin());
        let u = Point3::new(a.cos(), a.sin() * l.cos(), a.sin() * l.sin());
        let (t0, t1) = (t0.to_radians(), t1.to_radians());
        let motion = Motion::Both(
            Box::new(Motion::turn(
                Point3::new(2.0, 0.0, 0.0),
                Point3::Z,
                rate * t0,
                rate * t1,
            )),
            Box::new(Motion::turn(q, u, sign * t0, sign * t1)),
        );
        let tor = torus(Point3::new(cx, 0.0, cz), 1.0, minor);
        let time = std::time::Instant::now();
        match super::super::passed(&tor, &motion, "t") {
            Ok(m) => {
                let x = workpiece_boolean::measure(&m);
                println!(
                    "torus volume {:.10} area {:.10} in {:?}",
                    x.volume,
                    x.area,
                    time.elapsed()
                );
            }
            Err(e) => println!("torus error {e:#} in {:?}", time.elapsed()),
        }
    }
}

#[cfg(test)]
mod probe_ball {
    use super::*;

    #[test]
    #[ignore]
    fn probe_ball() {
        let ball = super::super::tests::ball_at(0.0);
        let rolled = Motion::Both(
            Box::new(Motion::turn(Point3::ZERO, Point3::Z, 0.0, std::f64::consts::PI)),
            Box::new(Motion::Slide {
                by: Point3::new(25.0, 0.0, 0.0),
            }),
        );
        let time = std::time::Instant::now();
        match super::super::passed(&ball, &rolled, "rolled") {
            Ok(m) => {
                let x = workpiece_boolean::measure(&m);
                println!("ball volume {:.10} area {:.10} in {:?}", x.volume, x.area, time.elapsed());
            }
            Err(e) => println!("ball error {e:#} in {:?}", time.elapsed()),
        }
    }
}
