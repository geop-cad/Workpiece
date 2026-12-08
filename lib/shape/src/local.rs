//! Blends made where they are: the two faces beside an edge cut back
//! to the blend's rails, the blend's face laid between them, and the
//! faces the edge ends on cut by the blend's end sections — nothing is
//! combined. For the blends that touch nothing but those faces: the
//! rails stay inside the two faces — of any shape: a rail's curve in a
//! flat face is the rail itself, exactly; around a cylinder's rim it is
//! the edge's, moved over; in any other face it is the rail's feet on
//! the surface — and each end is at a corner of three faces: where the
//! third is flat and holds the blend's section there, the blend ends in
//! that section; on a third face of any other shape, or one the edge
//! does not meet squarely, the blend is made a little on past its end
//! and ends in the curve where its own surface meets that face. Or
//! there is no end: the edge closes on itself, and the blend with it.
//! Whatever is not so is left to the tools and the booleans of
//! [`crate::blend`]; so is whatever comes out unsound here.

use std::sync::Arc;

use workpiece_boolean::Solid;
use workpiece_boolean::model::{Edge, Face, Use, Vertex, Walk};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface, Topo};

use crate::roll::{Rolled, Stretch};

/// A flat surface whose (u, v) is a straight measure of it: where a
/// point of its plane is in (u, v).
pub(crate) struct Flat {
    origin: Point3,
    /// The (u, v) of a point as two rows to multiply its offset by.
    rows: [Point3; 2],
    low: Point2,
    normal: Point3,
    within: f64,
}

impl Flat {
    /// `surface`, if it is such a one (a parallelogram's patch).
    pub(crate) fn of(surface: &NurbsSurface, within: f64) -> Option<Flat> {
        if surface.degrees() != (1, 1)
            || surface.counts() != (2, 2)
            || surface.weights().iter().any(|w| *w != 1.0)
        {
            return None;
        }
        let ((u0, u1), (v0, v1)) = surface.domain();
        let origin = surface.point_at(u0, v0);
        let (a, b) = (
            surface.point_at(u1, v0) - origin,
            surface.point_at(u0, v1) - origin,
        );
        let far = surface.point_at(u1, v1);
        if (origin + a + b).distance(far) > within {
            return None;
        }
        let normal = a.cross(b);
        let area = normal.length_squared();
        if area <= 0.0 || !area.is_finite() {
            return None;
        }
        // (a·x + b·y = p: solved with the two's reciprocal pair.)
        let rows = [
            b.cross(normal) / area * (u1 - u0),
            normal.cross(a) / area * (v1 - v0),
        ];
        Some(Flat {
            origin,
            rows,
            low: Point2::new(u0, v0),
            normal: normal / area.sqrt(),
            within,
        })
    }

    /// Where `p` is in (u, v), if it is in the plane.
    fn at(&self, p: Point3) -> Option<Point2> {
        let d = p - self.origin;
        if d.dot(self.normal).abs() > self.within {
            return None;
        }
        Some(self.low + Point2::new(d.dot(self.rows[0]), d.dot(self.rows[1])))
    }

    /// `curve` in (u, v): its control points there, if all are in the
    /// plane (the curve is then, and this is it exactly).
    pub(crate) fn curve(&self, curve: &Curve3) -> Option<Arc<Curve2>> {
        let points: Option<Vec<Point2>> =
            curve.control_points().iter().map(|p| self.at(*p)).collect();
        Curve2::new(
            curve.degree(),
            curve.knots().to_vec(),
            points?,
            Some(curve.weights().to_vec()),
        )
        .ok()
        .map(Arc::new)
    }
}

/// Whether `pcurve` over `range` stays on `surface`'s patch, and is
/// there where `curve` is, within `within`.
fn lies(
    surface: &NurbsSurface,
    pcurve: &Curve2,
    curve: &Curve3,
    range: (f64, f64),
    within: f64,
) -> bool {
    let ((u0, u1), (v0, v1)) = surface.domain();
    let slack = Point2::new(u1 - u0, v1 - v0) * 1e-9;
    (0..=16).all(|i| {
        let t = range.0 + (range.1 - range.0) * f64::from(i) / 16.0;
        let uv = pcurve.point_at(t);
        uv.x >= u0 - slack.x
            && uv.x <= u1 + slack.x
            && uv.y >= v0 - slack.y
            && uv.y <= v1 + slack.y
            && surface.point_at(uv.x, uv.y).distance(curve.point_at(t)) <= within
    })
}

/// The curve of `rail` (over `range`) in `face`'s (u, v), and how far
/// the rail strays from the face along it (nothing, where it lies in
/// it exactly): the rail itself, if the face is flat; else the straight
/// line through where the rail is a quarter, half and three quarters of
/// the way along (`at`: each a parameter and the place) — if that is
/// where the rail is all along: a cylinder's or a cone's rim, as the
/// surface itself runs around; else, on any surface, the rail's feet on
/// it, followed from where it is halfway along.
fn in_face(
    face: &Face,
    rail: &Curve3,
    range: (f64, f64),
    at: [(f64, Point2); 3],
    within: f64,
) -> Option<(Arc<Curve2>, f64)> {
    let exact = match Flat::of(&face.surface, within) {
        Some(flat) => flat.curve(rail),
        None => {
            let [(ta, a), (tm, m), (tb, b)] = at;
            let slope = (b - a) / (tb - ta);
            let line = |t: f64| m + slope * (t - tm);
            let (t0, t1) = range;
            Curve2::new(1, vec![t0, t0, t1, t1], vec![line(t0), line(t1)], None)
                .ok()
                .map(Arc::new)
        }
    };
    if let Some(made) = exact.filter(|made| lies(&face.surface, made, rail, range, within)) {
        return Some((made, 0.0));
    }
    // The ball touches the face along the rail, which is fitted to
    // where it does: it lies in the face as closely as the face and the
    // fit are known, and its curve there is told as closely.
    let (_, middle) = at[1];
    let (made, off) =
        workpiece_boolean::geometry::pcurve(&face.surface, rail, range, (at[1].0, middle), within)?;
    let held = within * 16.0 + face.tolerance;
    (off <= held && lies(&face.surface, &made, rail, range, held)).then(|| (Arc::new(made), off))
}

/// Where a blend ends on a face that does not hold its end section (one
/// that is not flat, or that the edge does not meet squarely): the
/// curve in which the blend's own surface meets that face.
struct Ending {
    /// Where along the edge's parameter each rail ends.
    at: [f64; 2],
    /// The curve, from the first rail to the second, over 0 to 1.
    curve: Curve3,
    /// It in the blend's (u, v).
    in_blend: Curve2,
    /// It in the face's (u, v).
    in_face: Curve2,
    /// How far the three stray from each other.
    off: f64,
}

/// Where the blend `blend` meets the surface `third`, near the edge's
/// end: for every share of the way from the first rail to the second,
/// how far along the edge (within `span`, as far as the blend is made)
/// the blend's point there comes to lie on `third`. `uv(j, t)` is where
/// rail `j` is in the blend's (u, v) at the edge's parameter `t`: a
/// section of the blend is the straight line between the two there.
struct Meets<'a> {
    blend: &'a NurbsSurface,
    uv: &'a dyn Fn(usize, f64) -> Point2,
    span: (f64, f64),
    third: &'a NurbsSurface,
    within: f64,
    /// What was found last, to look from: the share, where along the
    /// edge, and where on the face.
    known: std::cell::RefCell<Vec<(f64, f64, Point2)>>,
    /// Whether the two touch where they start to meet: there a point
    /// as near the face as asked may be far along it from where the
    /// two meet, and is looked for as closely as it can be had.
    touch: bool,
    /// Whether the first of `known` is only where to look from, not
    /// yet a place the two meet.
    unfound: std::cell::Cell<bool>,
}

impl<'a> Meets<'a> {
    /// Looked for from the edge's end at `end_at`, the point `corner`.
    fn new(
        blend: &'a NurbsSurface,
        uv: &'a dyn Fn(usize, f64) -> Point2,
        span: (f64, f64),
        third: &'a NurbsSurface,
        (end_at, corner): (f64, Point3),
        within: f64,
    ) -> Self {
        let ((u0, u1), (v0, v1)) = third.domain();
        let middle = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let start = workpiece_boolean::geometry::foot(third, corner, middle).0;
        Self {
            blend,
            uv,
            span,
            third,
            within,
            known: std::cell::RefCell::new(vec![(0.5, end_at, start)]),
            touch: false,
            unfound: std::cell::Cell::new(true),
        }
    }

    /// At `share` of the way across: where along the edge, where on the
    /// face, the point, and where in the blend's (u, v). `None` where
    /// the blend does not reach the face.
    fn at(&self, share: f64) -> Option<(f64, Point2, Point3, Point2)> {
        use workpiece_boolean::geometry::foot;
        let span = self.span;
        // How far above the face the blend's point is, and where its
        // foot.
        let above = |t: f64, guess: Point2| {
            let q = (self.uv)(0, t).lerp((self.uv)(1, t), share);
            let p = self.blend.point_at(q.x, q.y);
            let (at, _) = foot(self.third, p, guess);
            // (As far as it is from the face, on the side of it that it
            // is: beside the face, past its rim, it is not on it though
            // it be level with it.)
            let off = p - self.third.point_at(at.x, at.y);
            let height = off.length().copysign(off.dot(self.third.normal_at(at)));
            (height, at, p, q)
        };
        // Where the two touch at an end of the curve they meet in, the
        // blend's points near there are on the face twice, close
        // together, along the edge: the one that is meant is between
        // where the two were found to meet to either side of this
        // share — looked for between those, and nowhere else.
        if self.touch && !self.unfound.get() {
            let known = self.known.borrow();
            let nearest = |below: bool| {
                known
                    .iter()
                    .filter(|k| if below { k.0 < share } else { k.0 > share })
                    .min_by(|x, y| (x.0 - share).abs().total_cmp(&(y.0 - share).abs()))
                    .copied()
            };
            let between = nearest(true).zip(nearest(false));
            drop(known);
            if let Some(((_, mut lo, guess), (_, mut hi, _))) = between {
                let (mut hl, ..) = above(lo, guess);
                let (mut hh, mut at, mut p, mut q) = above(hi, guess);
                if hl != 0.0 && hh != 0.0 && (hl > 0.0) != (hh > 0.0) {
                    let mut t = hi;
                    for turn in 0..96 {
                        if (hi - lo).abs() <= (span.1 - span.0) * 1e-13 {
                            break;
                        }
                        // (By the chord and by halves in turn: the one
                        // is quick, the other sure.)
                        let next = if turn % 2 == 0 {
                            lo - hl * (hi - lo) / (hh - hl)
                        } else {
                            (lo + hi) / 2.0
                        };
                        let (h, at_next, p_next, q_next) = above(next, at);
                        t = next;
                        (at, p, q) = (at_next, p_next, q_next);
                        if (h > 0.0) == (hl > 0.0) {
                            (lo, hl) = (next, h);
                        } else {
                            (hi, hh) = (next, h);
                        }
                        if h.abs() <= self.within * 1e-9 {
                            hh = h;
                            break;
                        }
                    }
                    let (h, at, p, q) = if t == hi {
                        (hh, at, p, q)
                    } else {
                        above(t, at)
                    };
                    if h.abs() <= self.within {
                        self.known.borrow_mut().push((share, t, at));
                        return Some((t, at, p, q));
                    }
                }
            }
        }
        let (_, mut a, guess) = *self
            .known
            .borrow()
            .iter()
            .min_by(|x, y| (x.0 - share).abs().total_cmp(&(y.0 - share).abs()))?;
        let step = (span.1 - span.0) * 1e-3;
        let mut b = (a + if a + step <= span.1 { step } else { -step }).clamp(span.0, span.1);
        let (mut ha, ..) = above(a, guess);
        let (mut hb, mut at, mut p, mut q) = above(b, guess);
        for _ in 0..48 {
            if hb.abs() <= self.within * if self.touch { 1e-9 } else { 0.05 } {
                break;
            }
            let slope = (hb - ha) / (b - a);
            if !slope.is_finite() || slope == 0.0 {
                // (No nearer to be had: as near as it is.)
                break;
            }
            let next = (b - hb / slope).clamp(span.0, span.1);
            (a, ha) = (b, hb);
            b = next;
            (hb, at, p, q) = above(b, at);
            if (b - a).abs() <= (span.1 - span.0) * 1e-14 {
                break;
            }
        }
        (hb.abs() <= self.within).then(|| {
            let mut known = self.known.borrow_mut();
            if self.touch && self.unfound.replace(false) {
                known.clear();
            }
            known.push((share, b, at));
            (b, at, p, q)
        })
    }

    /// The curve in which the two meet, from the share `shares.0` of
    /// the way across to `shares.1`, fitted to within what was asked;
    /// `None` where the blend does not reach the surface, or the curve
    /// cannot be had so closely.
    fn curve(&self, shares: (f64, f64)) -> Option<Ending> {
        let share = |x: f64| shares.0 + (shares.1 - shares.0) * x;
        let flat = |q: Point2| [q.x, q.y, 0.0, 1.0];
        let mut section = |x: f64| -> anyhow::Result<Vec<crate::fit::H>> {
            let (_, at, p, q) = self
                .at(share(x))
                .ok_or_else(|| anyhow::anyhow!("the blend does not reach the face"))?;
            Ok(vec![[p.x, p.y, p.z, 1.0], flat(q), flat(at)])
        };
        let apart = |_: f64, truth: &[crate::fit::H], fitted: &[crate::fit::H]| {
            let p = crate::fit::point(&fitted[0]);
            let (q, at) = (fitted[1], fitted[2]);
            p.distance(crate::fit::point(&truth[0]))
                .max(self.blend.point_at(q[0], q[1]).distance(p))
                .max(self.third.point_at(at[0], at[1]).distance(p))
        };
        // (Smooth, if it can be: what a later blend rolls along. With
        // kinks where it cannot — where the blend's surface or the face
        // has a crease.)
        let how = |kinks: bool| crate::fit::How {
            degree: 3,
            range: (0.0, 1.0),
            looked: &[0.21, 0.5, 0.79],
            apart: &apart,
            within: self.within,
            passes: 14,
            most: if kinks { 160 } else { 400 },
            kinks,
            settles: false,
        };
        // (Finer and finer towards its two ends: there it is to run the
        // right way as closely as it is in the right place — a blend
        // that fades out along it comes to nothing at its end, and goes
        // by which way it runs there.)
        let knots = || {
            let near = [1e-5, 1e-4, 1e-3, 1e-2, 0.1];
            let mut knots = vec![0.0; 4];
            knots.extend(near);
            knots.push(0.5);
            knots.extend(near.iter().rev().map(|x| 1.0 - x));
            knots.extend([1.0; 4]);
            knots
        };
        let smooth = crate::fit::sections(&how(false), knots(), &mut section).ok();
        let made = match smooth.filter(|made| made.within()) {
            Some(made) => made,
            None => crate::fit::sections(&how(true), knots(), &mut section).ok()?,
        };
        if !made.within() {
            return None;
        }
        // Laid out evenly along its length, if it can be had so: a
        // later blend that rolls along it goes by its parameter. (Where
        // along it each share of its length is, from a few places along
        // it; in between, smoothly.)
        let made = {
            const PLACES: usize = 256;
            let place = |x: f64| -> Point3 {
                let n = made.knots.len() - 4;
                let (first, values) = crate::fit::basis(3, &made.knots, x.clamp(0.0, 1.0));
                let mut p = [0.0; 4];
                for (value, section) in values.iter().zip(&made.control[first.min(n - 1)..]) {
                    for (sum, c) in p.iter_mut().zip(section[0]) {
                        *sum += value * c;
                    }
                }
                crate::fit::point(&p)
            };
            let mut gone = vec![0.0; PLACES + 1];
            for i in 1..=PLACES {
                let (a, b) = (
                    place((i - 1) as f64 / PLACES as f64),
                    place(i as f64 / PLACES as f64),
                );
                gone[i] = gone[i - 1] + a.distance(b);
            }
            let long = gone[PLACES];
            let even = gone.windows(2).all(|w| w[1] > w[0]);
            let evenly = even.then(|| {
                // (x as the length goes: through those places, never
                // turning back.)
                let s: Vec<f64> = gone.iter().map(|g| g / long).collect();
                let x = |i: usize| i as f64 / PLACES as f64;
                let rise: Vec<f64> = (0..PLACES)
                    .map(|i| (x(i + 1) - x(i)) / (s[i + 1] - s[i]))
                    .collect();
                let mut slope = vec![0.0; PLACES + 1];
                slope[0] = rise[0];
                slope[PLACES] = rise[PLACES - 1];
                for i in 1..PLACES {
                    slope[i] = 2.0 * rise[i - 1] * rise[i] / (rise[i - 1] + rise[i]);
                }
                move |at: f64| -> f64 {
                    let i = s.partition_point(|v| *v <= at).clamp(1, PLACES) - 1;
                    let h = s[i + 1] - s[i];
                    let t = ((at - s[i]) / h).clamp(0.0, 1.0);
                    let (t2, t3) = (t * t, t * t * t);
                    (2.0 * t3 - 3.0 * t2 + 1.0) * x(i)
                        + (t3 - 2.0 * t2 + t) * h * slope[i]
                        + (-2.0 * t3 + 3.0 * t2) * x(i + 1)
                        + (t3 - t2) * h * slope[i + 1]
                }
            });
            match evenly {
                Some(along) => {
                    let mut by_length = |at: f64| section(along(at).clamp(0.0, 1.0));
                    let again = crate::fit::sections(&how(false), knots(), &mut by_length).ok();
                    again.filter(|again| again.within()).unwrap_or(made)
                }
                None => made,
            }
        };
        let at = [self.at(shares.0)?.0, self.at(shares.1)?.0];
        let plane = |k: usize| -> Option<Curve2> {
            let points = made.control.iter().map(|c| Point2::new(c[k][0], c[k][1]));
            Curve2::new(3, made.knots.clone(), points.collect(), None).ok()
        };
        let points = made.control.iter().map(|c| crate::fit::point(&c[0]));
        Some(Ending {
            at,
            curve: Curve3::new(3, made.knots.clone(), points.collect(), None).ok()?,
            in_blend: plane(1)?,
            in_face: plane(2)?,
            off: made.off,
        })
    }
}

/// The step of `solid`'s face `face` along `edge`, if there is one
/// only: its loop and its place there.
fn step_of(solid: &Solid, face: usize, edge: usize) -> Option<(usize, usize)> {
    let mut found = None;
    for (l, lp) in solid.faces[face].loops.iter().enumerate() {
        for (s, step) in lp.iter().enumerate() {
            if matches!(step.walk, Walk::Edge { edge: e, .. } if e == edge) {
                if found.is_some() {
                    return None;
                }
                found = Some((l, s));
            }
        }
    }
    found
}

/// Whether the faces `f` and `g` of `solid` are joined around its
/// vertex `v` across edges there that their faces run on smoothly
/// across ([`Edge::smooth`]: seams between a subdivided surface's
/// patches), one patch after another.
///
/// [`Edge::smooth`]: workpiece_boolean::model::Edge::smooth
fn patched_round(solid: &Solid, v: usize, f: usize, g: usize) -> bool {
    if f == g {
        return false;
    }
    let mut reached = vec![f];
    let mut i = 0;
    while i < reached.len() {
        let at = reached[i];
        i += 1;
        for (e, edge) in solid.edges.iter().enumerate() {
            if !edge.smooth || !edge.ends.contains(&v) {
                continue;
            }
            let faces = beside(solid, e);
            if faces.len() == 2 && faces.contains(&at) {
                let next = if faces[0] == at { faces[1] } else { faces[0] };
                if next == g {
                    return true;
                }
                if !reached.contains(&next) {
                    reached.push(next);
                }
            }
        }
    }
    false
}

/// Whether the border of `face` of `solid` goes through its vertex `v`.
fn on_border(solid: &Solid, face: usize, v: usize) -> bool {
    solid.faces[face].loops.iter().flatten().any(|step| {
        let (a, b) = solid.ends(step);
        a == v || b == v
    })
}

/// Closes the border of `face` of `solid` at its vertex `x`, where a
/// blend's rail ends on what is left of a seam that went off from the
/// corner `v` the blend cuts away: the steps that come to `v` go, if the
/// border closes at `x` without them.
fn closed_at(solid: &mut Solid, face: usize, x: usize, v: usize) -> Option<()> {
    for l in 0..solid.faces[face].loops.len() {
        let lp = &solid.faces[face].loops[l];
        let touches = |step: &Use| {
            let (a, b) = solid.ends(step);
            a == v || b == v
        };
        if !lp
            .iter()
            .any(|step| solid.ends(step).0 == x || solid.ends(step).1 == x)
            || !lp.iter().any(touches)
        {
            continue;
        }
        let kept: Vec<Use> = lp.iter().filter(|step| !touches(step)).cloned().collect();
        let n = kept.len();
        let chained =
            n > 0 && (0..n).all(|i| solid.ends(&kept[i]).1 == solid.ends(&kept[(i + 1) % n]).0);
        if !chained {
            return None;
        }
        solid.faces[face].loops[l] = kept;
        return Some(());
    }
    Some(())
}

/// Whether the border of `face` of `solid` goes through its vertex `v`
/// along an edge other than `but`.
fn on_border_but(solid: &Solid, face: usize, v: usize, but: usize) -> bool {
    solid.faces[face].loops.iter().flatten().any(|step| {
        let (a, b) = solid.ends(step);
        (a == v || b == v) && !matches!(step.walk, Walk::Edge { edge, .. } if edge == but)
    })
}

/// Parts the one edge of the border of `face` of `solid` that its
/// vertex `x` lies on (within `held`), between that edge's ends, at `x`.
/// Whether it did.
fn parted_at(solid: &mut Solid, face: usize, x: usize, held: f64) -> bool {
    let point = solid.vertices[x].point;
    let mut hits = Vec::new();
    for step in solid.faces[face].loops.iter().flatten() {
        let Walk::Edge { edge: e, .. } = step.walk else {
            continue;
        };
        let it = &solid.edges[e];
        if it.ends.contains(&x) {
            continue;
        }
        let near = |v: usize| solid.vertices[v].point.distance(point) <= held;
        if near(it.ends[0]) || near(it.ends[1]) {
            continue;
        }
        for at in workpiece_boolean::geometry::on_curve(&it.curve, it.range, point, held) {
            hits.push((e, at));
        }
    }
    hits.sort_by_key(|hit| hit.0);
    hits.dedup_by(|a, b| a.0 == b.0);
    let &[(e, at)] = &hits[..] else {
        return false;
    };
    part(solid, e, at, x);
    true
}

/// The faces of `solid` that walk `edge`.
fn beside(solid: &Solid, edge: usize) -> Vec<usize> {
    let walks = |f: &Face| -> usize {
        f.loops
            .iter()
            .flatten()
            .filter(|step| matches!(step.walk, Walk::Edge { edge: e, .. } if e == edge))
            .count()
    };
    let mut out = Vec::new();
    for (f, face) in solid.faces.iter().enumerate() {
        out.extend(std::iter::repeat_n(f, walks(face)));
    }
    out
}

/// The faces of `solid` at the vertex `v` that the faces `from` run on
/// into across seams of one smooth surface that end there (edges marked
/// smooth), one after the other — `from` among them.
fn sheet_at(solid: &Solid, v: usize, from: &[usize]) -> Vec<usize> {
    let at_v = |f: usize| -> Vec<usize> {
        solid.faces[f]
            .loops
            .iter()
            .flatten()
            .filter_map(|step| match step.walk {
                Walk::Edge { edge, .. } if solid.edges[edge].ends.contains(&v) => Some(edge),
                _ => None,
            })
            .collect()
    };
    let mut sheet = from.to_vec();
    loop {
        let more = (0..solid.faces.len()).find(|f| {
            !sheet.contains(f)
                && at_v(*f)
                    .iter()
                    .any(|e| solid.edges[*e].smooth && sheet.iter().any(|g| at_v(*g).contains(e)))
        });
        match more {
            Some(f) => sheet.push(f),
            None => return sheet,
        }
    }
}

/// Parts the edge `e` of `work` at its parameter `at`, where the
/// vertex `vertex` is: `e` is from now on the edge up to there, and the
/// edge from there on — which is handed back — is walked with it
/// wherever it was.
fn part(work: &mut Solid, e: usize, at: f64, vertex: usize) -> usize {
    let mut rest = work.edges[e].clone();
    rest.range.0 = at;
    rest.ends[0] = vertex;
    work.edges[e].range.1 = at;
    work.edges[e].ends[1] = vertex;
    work.edges.push(rest);
    let made = work.edges.len() - 1;
    for lp in work.faces.iter_mut().flat_map(|f| f.loops.iter_mut()) {
        let mut s = 0;
        while s < lp.len() {
            match lp[s].walk {
                Walk::Edge { edge, reversed } if edge == e => {
                    let walk = Walk::Edge {
                        edge: made,
                        reversed,
                    };
                    let pcurve = lp[s].pcurve.clone();
                    lp.insert(if reversed { s } else { s + 1 }, Use { walk, pcurve });
                    s += 2;
                }
                _ => s += 1,
            }
        }
    }
    made
}

/// `pcurve`, a curve over `range`, the other way around: at every
/// parameter where it was at the one as far from the range's other
/// end.
fn turned(pcurve: &Curve2, range: (f64, f64)) -> Option<Curve2> {
    let knots = pcurve.knots().iter().rev();
    let points = pcurve.control_points().iter().rev().copied().collect();
    let weights = pcurve
        .is_rational()
        .then(|| pcurve.weights().iter().rev().copied().collect());
    Curve2::new(
        pcurve.degree(),
        knots.map(|k| range.0 + range.1 - k).collect(),
        points,
        weights,
    )
    .ok()
}

/// `surface` — flat, laid out as a parallelogram over its (u, v) —
/// laid out from `lo` to `hi` of its (u, v) instead, every point of it
/// at the (u, v) it was at. `None` if it is not laid out so.
fn laid_out(surface: &NurbsSurface, lo: Point2, hi: Point2) -> Option<NurbsSurface> {
    if surface.degrees() != (1, 1) || surface.counts() != (2, 2) {
        return None;
    }
    if surface.weights().iter().any(|w| (*w - 1.0).abs() > 1e-12) {
        return None;
    }
    let ((u0, u1), (v0, v1)) = surface.domain();
    let origin = surface.point_at(u0, v0);
    let (along, across) = (
        (surface.point_at(u1, v0) - origin) / (u1 - u0),
        (surface.point_at(u0, v1) - origin) / (v1 - v0),
    );
    let place = |u: f64, v: f64| origin + along * (u - u0) + across * (v - v0);
    let size = place(u1, v1).distance(origin);
    if place(u1, v1).distance(surface.point_at(u1, v1)) > size * 1e-12 {
        return None;
    }
    if !(hi.x > lo.x && hi.y > lo.y) {
        return None;
    }
    NurbsSurface::new(
        1,
        1,
        vec![lo.x, lo.x, hi.x, hi.x],
        vec![lo.y, lo.y, hi.y, hi.y],
        2,
        2,
        vec![
            place(lo.x, lo.y),
            place(lo.x, hi.y),
            place(hi.x, lo.y),
            place(hi.x, hi.y),
        ],
        None,
    )
    .ok()
}

/// [`laid_out`] `by` farther on every side than it is: what a face's
/// surface has to be for the face to come to lie where it did not
/// reach, beside where it is.
fn widened(surface: &NurbsSurface, by: f64) -> Option<NurbsSurface> {
    let ((u0, u1), (v0, v1)) = surface.domain();
    let far = |u: f64, v: f64| surface.point_at(u, v);
    let more = Point2::new(
        by / far(u1, v0).distance(far(u0, v0)) * (u1 - u0),
        by / far(u0, v1).distance(far(u0, v0)) * (v1 - v0),
    );
    if !more.is_finite() {
        return None;
    }
    laid_out(
        surface,
        Point2::new(u0, v0) - more,
        Point2::new(u1, v1) + more,
    )
}

/// `surface`, laid out `by` farther each way along the parameter it is
/// straight in (a surface swept straight: a cylinder along its axis),
/// every point of it at the (u, v) it was at; `None` if it is straight
/// in neither, evenly.
fn stretched(surface: &NurbsSurface, by: f64) -> Option<NurbsSurface> {
    let (p, q) = surface.degrees();
    let (nu, nv) = surface.counts();
    let (ku, kv) = surface.knots();
    let ((u0, u1), (v0, v1)) = surface.domain();
    let weights = surface.weights();
    let at = |i: usize, j: usize| (surface.control_point(i, j), weights[i * nv + j]);
    if q == 1 && nv == 2 {
        // Straight in v: each row of control points goes on its own way.
        let mut points = Vec::new();
        let mut ws = Vec::new();
        let long = (surface.point_at((u0 + u1) / 2.0, v1) - surface.point_at((u0 + u1) / 2.0, v0))
            .length();
        let more = by / long * (v1 - v0);
        if !more.is_finite() {
            return None;
        }
        for i in 0..nu {
            let ((a, wa), (b, wb)) = (at(i, 0), at(i, 1));
            if (wa - wb).abs() > 1e-12 {
                return None;
            }
            let way = (b - a) / (v1 - v0);
            points.extend([a - way * more, b + way * more]);
            ws.extend([wa, wb]);
        }
        let (lo, hi) = (v0 - more, v1 + more);
        return NurbsSurface::new(
            p,
            1,
            ku.to_vec(),
            vec![lo, lo, hi, hi],
            nu,
            2,
            points,
            Some(ws),
        )
        .ok();
    }
    if p == 1 && nu == 2 {
        let long = (surface.point_at(u1, (v0 + v1) / 2.0) - surface.point_at(u0, (v0 + v1) / 2.0))
            .length();
        let more = by / long * (u1 - u0);
        if !more.is_finite() {
            return None;
        }
        let (mut first, mut last, mut ws) = (Vec::new(), Vec::new(), Vec::new());
        for j in 0..nv {
            let ((a, wa), (b, wb)) = (at(0, j), at(1, j));
            if (wa - wb).abs() > 1e-12 {
                return None;
            }
            let way = (b - a) / (u1 - u0);
            first.push(a - way * more);
            last.push(b + way * more);
            ws.push(wa);
        }
        let (lo, hi) = (u0 - more, u1 + more);
        let weights = [ws.clone(), ws].concat();
        first.extend(last);
        return NurbsSurface::new(
            1,
            q,
            vec![lo, lo, hi, hi],
            kv.to_vec(),
            2,
            nv,
            first,
            Some(weights),
        )
        .ok();
    }
    None
}

/// The straight line `curve` is, laid out over `range` too — every
/// point of it at the parameter it was at; `None` if it is not a
/// straight line laid out evenly.
fn longer3(curve: &Curve3, range: (f64, f64)) -> Option<Curve3> {
    let &[a, b] = curve.control_points() else {
        return None;
    };
    if curve.degree() != 1 || curve.is_rational() {
        return None;
    }
    let (t0, t1) = curve.domain();
    let at = |t: f64| a + (b - a) * ((t - t0) / (t1 - t0));
    let (lo, hi) = (range.0.min(t0), range.1.max(t1));
    Curve3::new(1, vec![lo, lo, hi, hi], vec![at(lo), at(hi)], None).ok()
}

/// [`longer3`], of a line in a face's (u, v).
fn longer2(curve: &Curve2, range: (f64, f64)) -> Option<Curve2> {
    let &[a, b] = curve.control_points() else {
        return None;
    };
    if curve.degree() != 1 || curve.is_rational() {
        return None;
    }
    let (t0, t1) = curve.domain();
    let at = |t: f64| a + (b - a) * ((t - t0) / (t1 - t0));
    let (lo, hi) = (range.0.min(t0), range.1.max(t1));
    Curve2::new(1, vec![lo, lo, hi, hi], vec![at(lo), at(hi)], None).ok()
}

/// Where the surfaces `flat` (a flat one) and `other` meet, from the
/// point `from` of both to the point `to` of both: the curve over 0 to
/// 1, its line in each one's (u, v), and how far the three stray from
/// each other. Looked for square to the straight line between the two
/// points, in the flat surface; fitted to within `within`. (`seed` is
/// where `from` is in the other's (u, v): of a surface that closes on
/// itself, the curve is told where that is, not a turn away from it.)
fn between_two(
    flat: &NurbsSurface,
    other: &NurbsSurface,
    (from, to): (Point3, Point3),
    seed: Point2,
    within: f64,
) -> Option<(Curve3, Curve2, Curve2, f64)> {
    use workpiece_boolean::geometry::foot;
    let middle = |s: &NurbsSurface| {
        let ((u0, u1), (v0, v1)) = s.domain();
        Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0)
    };
    let (in_flat, _) = foot(flat, from, middle(flat));
    let way = to - from;
    let across = flat.normal_at(in_flat).cross(way).try_normalize()?;
    let guess = std::cell::Cell::new(seed);
    let at = |share: f64| -> Option<(Point3, Point2, Point2)> {
        let base = from + way * share;
        let above = |by: f64| {
            let x = base + across * by;
            let (uv, _) = foot(other, x, guess.get());
            guess.set(uv);
            (
                (x - other.point_at(uv.x, uv.y)).dot(other.normal_at(uv)),
                uv,
                x,
            )
        };
        let (mut a, mut b) = (0.0, way.length() * 1e-3);
        let (mut ha, ..) = above(a);
        let (mut hb, mut uv, mut x) = above(b);
        for _ in 0..48 {
            if hb.abs() <= within * 0.05 {
                break;
            }
            let slope = (hb - ha) / (b - a);
            if !slope.is_finite() || slope == 0.0 {
                return None;
            }
            let next = b - hb / slope;
            (a, ha) = (b, hb);
            b = next;
            (hb, uv, x) = above(b);
        }
        (hb.abs() <= within).then(|| (x, foot(flat, x, in_flat).0, uv))
    };
    laid_between(flat, other, &at, within)
}

/// Where the surfaces `one` and `other` meet, of any shape, from the
/// point `from` of both to the point `to` of both, as [`between_two`]
/// has it (`seeds`: where `from` is in each one's (u, v)). Each point
/// of it is found in the plane square to the straight line between the
/// two points, where the tangent planes of the two at the nearest
/// points of each meet that plane, again and again, as they come to
/// rest: the two surfaces have to meet at an angle there.
fn between_curved(
    one: &NurbsSurface,
    other: &NurbsSurface,
    (from, to): (Point3, Point3),
    seeds: [Point2; 2],
    within: f64,
) -> Option<(Curve3, Curve2, Curve2, f64)> {
    use workpiece_boolean::geometry::foot;
    let way = to - from;
    let guesses = std::cell::Cell::new(seeds);
    let at = |share: f64| -> Option<(Point3, Point2, Point2)> {
        let base = from + way * share;
        let mut x = base;
        for _ in 0..32 {
            let [ga, gb] = guesses.get();
            let (a, _) = foot(one, x, ga);
            let (b, _) = foot(other, x, gb);
            guesses.set([a, b]);
            let (pa, pb) = (one.point_at(a.x, a.y), other.point_at(b.x, b.y));
            if pa.distance(x) <= within * 0.05 && pb.distance(x) <= within * 0.05 {
                return Some((x, a, b));
            }
            let (na, nb) = (one.normal_at(a), other.normal_at(b));
            // (The point of the three planes: by Cramer's rule.)
            let det = na.dot(nb.cross(way));
            if det.abs() <= 1e-12 * way.length() {
                return None;
            }
            let next = (nb.cross(way) * na.dot(pa)
                + way.cross(na) * nb.dot(pb)
                + na.cross(nb) * way.dot(base))
                / det;
            if !next.is_finite() {
                return None;
            }
            x = next;
        }
        None
    };
    laid_between(one, other, &at, within)
}

/// The curve through the points `at` finds where the surfaces `flat`
/// and `other` meet (each with where it is in the one's and the other's
/// (u, v)), from 0 to 1 along it, fitted to within `within`: the curve
/// over 0 to 1, its line in each one's (u, v), and how far the three
/// stray from each other.
fn laid_between(
    flat: &NurbsSurface,
    other: &NurbsSurface,
    at: &dyn Fn(f64) -> Option<(Point3, Point2, Point2)>,
    within: f64,
) -> Option<(Curve3, Curve2, Curve2, f64)> {
    let lay = |q: Point2| [q.x, q.y, 0.0, 1.0];
    let mut section = |share: f64| -> anyhow::Result<Vec<crate::fit::H>> {
        let (x, a, b) = at(share).ok_or_else(|| anyhow::anyhow!("the two do not meet there"))?;
        Ok(vec![[x.x, x.y, x.z, 1.0], lay(a), lay(b)])
    };
    let apart = |_: f64, truth: &[crate::fit::H], fitted: &[crate::fit::H]| {
        let p = crate::fit::point(&fitted[0]);
        let (a, b) = (fitted[1], fitted[2]);
        p.distance(crate::fit::point(&truth[0]))
            .max(flat.point_at(a[0], a[1]).distance(p))
            .max(other.point_at(b[0], b[1]).distance(p))
    };
    let how = crate::fit::How {
        degree: 3,
        range: (0.0, 1.0),
        looked: &[0.21, 0.5, 0.79],
        apart: &apart,
        within,
        passes: 14,
        most: 160,
        kinks: true,
        settles: false,
    };
    let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    let made = crate::fit::sections(&how, knots, &mut section).ok()?;
    if !made.within() {
        return None;
    }
    let plane = |k: usize| -> Option<Curve2> {
        let points = made.control.iter().map(|c| Point2::new(c[k][0], c[k][1]));
        Curve2::new(3, made.knots.clone(), points.collect(), None).ok()
    };
    let points = made.control.iter().map(|c| crate::fit::point(&c[0]));
    let curve = Curve3::new(3, made.knots.clone(), points.collect(), None).ok()?;
    Some((curve, plane(1)?, plane(2)?, made.off))
}

/// Brings the vertex `vertex` onto the border of `face`, where it lies
/// on it (to within `held`): the edge it lies on is parted there — or,
/// where that is at a vertex of the border, that vertex is the one,
/// and is handed back instead. `None` if it is not on the border, or
/// on more of it than one place.
fn lands(work: &mut Solid, face: usize, vertex: usize, held: f64) -> Option<usize> {
    let point = work.vertices[vertex].point;
    let mut hits: Vec<(usize, f64)> = Vec::new();
    for step in work.faces[face].loops.iter().flatten() {
        // (Not where the face comes to a point.)
        let Walk::Edge { edge: e, .. } = step.walk else {
            continue;
        };
        let it = &work.edges[e];
        if it.ends.contains(&vertex) {
            return Some(vertex);
        }
        let at = workpiece_boolean::geometry::on_curve(&it.curve, it.range, point, held);
        hits.extend(at.into_iter().map(|at| (e, at)));
    }
    // (An edge the border walks both ways — a seam — is one edge.)
    hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    hits.dedup_by(|a, b| a.0 == b.0);
    let near = |v: usize| work.vertices[v].point.distance(point) <= held;
    let at_vertex = hits
        .iter()
        .flat_map(|(e, _)| work.edges[*e].ends)
        .find(|v| near(*v));
    match (at_vertex, &hits[..]) {
        (Some(there), _) => Some(there),
        (None, &[(e, at)]) => {
            part(work, e, at, vertex);
            Some(vertex)
        }
        _ => None,
    }
}

/// Closes the end of a blend of an inside edge that ends at the vertex
/// `v` on two faces `faces` that are one smooth surface but for the
/// seams between them (patches of a subdivided surface, a hole's corner
/// between them where the surface has none): what the blend adds ends
/// in a face of its own over the corner, between the end of the blend
/// and the two edges at the vertex that its rails end on (the first
/// rail's end, of `corners`, on the first face's, the second's on the
/// second's). Its surface is filled in between those three, running on
/// from each face along its edge ([`crate::fill::filled_over`]); the
/// end is where the blend's surface (`ends.0`) meets the first face's
/// surface by its first rail and the second's by its second (`ends.1`,
/// `ends.2`), going from the one to the other across it — the two only
/// nearly being one. The two edges are seams of one smooth surface from
/// now on. Hands back the end's edge and its line in the blend's
/// (u, v).
fn filled_end(
    work: &mut Solid,
    v: usize,
    faces: (usize, usize),
    corners: [usize; 2],
    (blend, a, b, far): (&NurbsSurface, &Ending, &Ending, f64),
    within: f64,
) -> Option<(usize, Curve2)> {
    // The two edges from the vertex to the rails' ends.
    let piece = |work: &Solid, to: usize, face: usize| {
        (0..work.edges.len()).find(|&e| {
            let ends = work.edges[e].ends;
            (ends == [v, to] || ends == [to, v]) && beside(work, e).contains(&face)
        })
    };
    let (first, last) = (
        piece(work, corners[0], faces.0)?,
        piece(work, corners[1], faces.1)?,
    );
    // The end: from the one to the other in the blend's (u, v), leaving
    // the first rail along where the blend meets the first face and
    // coming to the second along where it meets the second.
    let (p0, p1) = (a.in_blend.point_at(0.0), b.in_blend.point_at(1.0));
    let h = 1e-4;
    let t0 = (a.in_blend.point_at(h) - p0) / h / far;
    let t1 = (p1 - b.in_blend.point_at(1.0 - h)) / h / far;
    let mixed = |s: f64| {
        let (s2, s3) = (s * s, s * s * s);
        p0 * (2.0 * s3 - 3.0 * s2 + 1.0)
            + t0 * (s3 - 2.0 * s2 + s)
            + p1 * (3.0 * s2 - 2.0 * s3)
            + t1 * (s3 - s2)
    };
    // (Its ends exactly where the two edges end, which are where the
    // rails end within how closely those are known.)
    let at_end = |e: usize, x: usize| {
        let it = &work.edges[e];
        it.point(if it.ends[0] == x {
            it.range.0
        } else {
            it.range.1
        })
    };
    let (e0, e1) = (at_end(first, corners[0]), at_end(last, corners[1]));
    let (q0, q1) = (blend.point_at(p0.x, p0.y), blend.point_at(p1.x, p1.y));
    let mut section = |share: f64| -> anyhow::Result<Vec<crate::fit::H>> {
        let uv = mixed(share);
        let p = blend.point_at(uv.x, uv.y) + (e0 - q0) * (1.0 - share) + (e1 - q1) * share;
        Ok(vec![[p.x, p.y, p.z, 1.0], [uv.x, uv.y, 0.0, 1.0]])
    };
    let off = e0.distance(q0).max(e1.distance(q1));
    let apart = |_: f64, truth: &[crate::fit::H], fitted: &[crate::fit::H]| {
        let p = crate::fit::point(&fitted[0]);
        p.distance(crate::fit::point(&truth[0]))
            .max(blend.point_at(fitted[1][0], fitted[1][1]).distance(p) - off)
    };
    let how = crate::fit::How {
        degree: 3,
        range: (0.0, 1.0),
        looked: &[0.21, 0.5, 0.79],
        apart: &apart,
        within,
        passes: 14,
        most: 160,
        kinks: false,
        settles: false,
    };
    let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    let made = crate::fit::sections(&how, knots, &mut section).ok()?;
    if !made.within() {
        return None;
    }
    let points = made.control.iter().map(|c| crate::fit::point(&c[0]));
    let curve = Curve3::new(3, made.knots.clone(), points.collect(), None).ok()?;
    let in_blend = Curve2::new(
        3,
        made.knots.clone(),
        made.control
            .iter()
            .map(|c| Point2::new(c[1][0], c[1][1]))
            .collect(),
        None,
    )
    .ok()?;
    // (Its ends where the rails end.)
    for (k, at) in [(0, corners[0]), (1, corners[1])] {
        let p = curve.point_at(k as f64);
        let vertex = &mut work.vertices[at];
        vertex.tolerance = vertex
            .tolerance
            .max(p.distance(vertex.point) * 2.0)
            .max(off * 2.0);
    }
    work.edges.push(Edge {
        curve: Arc::new(curve.clone()),
        range: (0.0, 1.0),
        ends: corners,
        tolerance: within.max(made.off * 1.5).max(off * 1.5),
        name: None,
        also: Vec::new(),
        smooth: false,
    });
    let end = work.edges.len() - 1;
    // How the surface leaves each of the two edges: as the face beside
    // it goes on past it, square to it.
    let leaving = |face: usize, e: usize| {
        let surface = work.faces[face].surface.clone();
        let it = work.edges[e].clone();
        let (l, s) = step_of(work, face, e).expect("a step along the edge");
        let pcurve = work.faces[face].loops[l][s].pcurve.clone();
        // (Into the face: on the left of the way it is walked, with the
        // surface's normal up.)
        let reversed = matches!(
            work.faces[face].loops[l][s].walk,
            Walk::Edge { reversed: true, .. }
        );
        move |t: f64| {
            let uv = pcurve.point_at(t);
            let (_, du, dv) = surface.derivatives_at(uv.x, uv.y);
            let normal = du.cross(dv).normalize_or_zero();
            let along = it.curve.derivative_at(t).1.normalize_or_zero();
            let along = if reversed { -along } else { along };
            crate::fill::Across {
                away: along.cross(normal).normalize_or_zero(),
                normal,
                bend: 0.0,
            }
        }
    };
    let (by_first, by_last) = (leaving(faces.0, first), leaving(faces.1, last));
    let side = |e: usize| (work.edges[e].curve.clone(), work.edges[e].range);
    let ((c0, r0), (c1, r1), (c2, r2)) = (side(first), side(end), side(last));
    let sides = [
        crate::fill::Side {
            curve: c0,
            range: r0,
            across: Some((&by_first, false)),
            name: None,
        },
        crate::fill::Side {
            curve: c1,
            range: r1,
            across: None,
            name: None,
        },
        crate::fill::Side {
            curve: c2,
            range: r2,
            across: Some((&by_last, false)),
            name: None,
        },
    ];
    let sheet = crate::fill::filled_over(&sides, "end").ok()?;
    let filled = sheet.faces.first()?;
    // Its edges are those three, by their curves.
    let mine = [first, end, last];
    let mut border = Vec::new();
    for step in filled.loops.first()? {
        let Walk::Edge { edge, reversed } = step.walk else {
            return None;
        };
        let theirs = &sheet.edges[edge];
        let e = mine
            .into_iter()
            .find(|&e| Arc::ptr_eq(&work.edges[e].curve, &theirs.curve))?;
        work.edges[e].tolerance = work.edges[e].tolerance.max(theirs.tolerance);
        border.push(Use {
            walk: Walk::Edge { edge: e, reversed },
            pcurve: step.pcurve.clone(),
        });
    }
    // (Going around with its surface's normal up: the way that rounds
    // its (u, v) the right way, which the sheet's own walk need not.)
    let mut around = Vec::new();
    for step in &border {
        let Walk::Edge { edge, reversed } = step.walk else {
            return None;
        };
        let (a, b) = work.edges[edge].range;
        for k in 0..16 {
            let f = f64::from(k) / 16.0;
            let f = if reversed { 1.0 - f } else { f };
            around.push(step.pcurve.point_at(a + (b - a) * f));
        }
    }
    let area: f64 = (0..around.len())
        .map(|i| around[i].perp_dot(around[(i + 1) % around.len()]))
        .sum();
    if area < 0.0 {
        border.reverse();
        for step in &mut border {
            if let Walk::Edge { reversed, .. } = &mut step.walk {
                *reversed = !*reversed;
            }
        }
    }
    for e in [first, last] {
        work.edges[e].smooth = true;
    }
    // (Its outside on the side that walks the first edge the other way
    // around from the first face, outsides counted.)
    let like = &work.faces[faces.0];
    let (l, k) = step_of(work, faces.0, first)?;
    let Walk::Edge {
        reversed: theirs, ..
    } = like.loops[l][k].walk
    else {
        return None;
    };
    let ours = border.iter().find_map(|step| match step.walk {
        Walk::Edge { edge, reversed } if edge == first => Some(reversed),
        _ => None,
    })?;
    let outward = (theirs == like.outward) != ours;
    let name = like.name.as_ref().map(|n| format!("{n}/over"));
    let tolerance = like.tolerance.max(filled.tolerance);
    work.faces.push(Face {
        surface: filled.surface.clone(),
        outward,
        loops: vec![border],
        tolerance,
        name,
        also: Vec::new(),
        smooth: Vec::new(),
    });
    Some((end, in_blend))
}

/// Where a blend of an outside edge ends at the vertex `v` on the face
/// `end`, its faces `faces`: of a face of the two whose seam of one
/// smooth surface (an edge marked smooth) goes on from the vertex as the
/// end face's edge with the next face comes to it (a hole's rim, where
/// the patches around the hole's corner are laid out square to it), the
/// end face's surface laid on past the vertex along that seam — the
/// surface the seam sweeps along the end face's edge with the blend's
/// other face, straight on from the vertex, `far` each way. With which
/// face of the two that is, and the seam.
fn swept_on(
    work: &Solid,
    end: usize,
    v: usize,
    faces: [usize; 2],
    far: f64,
) -> Option<(usize, usize, NurbsSurface)> {
    // (The way an edge leaves the vertex.)
    let out = |e: usize| -> Point3 {
        let it = &work.edges[e];
        if it.ends[0] == v {
            it.curve.derivative_at(it.range.0).1.normalize_or_zero()
        } else {
            -it.curve.derivative_at(it.range.1).1.normalize_or_zero()
        }
    };
    let at_v = |e: usize| work.edges[e].ends.contains(&v);
    for j in 0..2 {
        let (own, wall) = (faces[j], faces[1 - j]);
        let between = |a: usize, b: usize| {
            let mut found = (0..work.edges.len()).filter(|&e| {
                let faces = beside(work, e);
                at_v(e) && faces.contains(&a) && faces.contains(&b) && a != b
            });
            match (found.next(), found.next()) {
                (Some(e), None) => Some(e),
                _ => None,
            }
        };
        let Some(side) = between(end, wall) else {
            continue;
        };
        let rims: Vec<usize> = (0..work.edges.len())
            .filter(|&e| e != side && at_v(e) && beside(work, e).contains(&end))
            .collect();
        let &[rim] = &rims[..] else {
            continue;
        };
        // (Going on from the rim within a degree.)
        let seam = (0..work.edges.len()).find(|&e| {
            work.edges[e].smooth
                && at_v(e)
                && beside(work, e).contains(&own)
                && out(e).dot(out(rim)) < -(1.0 - 1.5e-4)
        });
        let Some(seam) = seam else {
            continue;
        };
        let it = &work.edges[seam];
        let curve = &it.curve;
        let way = out(side) * far;
        let mut points = Vec::new();
        let mut weights = Vec::new();
        for (p, w) in curve.control_points().iter().zip(curve.weights()) {
            points.extend([*p - way, *p + way]);
            weights.extend([*w, *w]);
        }
        let surface = NurbsSurface::new(
            curve.degree(),
            1,
            curve.knots().to_vec(),
            vec![-1.0, -1.0, 1.0, 1.0],
            curve.control_points().len(),
            2,
            points,
            Some(weights),
        )
        .ok()?;
        return Some((j, seam, surface));
    }
    None
}

/// Lays the end of a blend of an outside edge (`edge`, ending at the
/// vertex `v`) into the face `end` it ends on, where that face turns in
/// past the vertex — as a wall of a hole does at the hole's corner, the
/// edge along the rim of the next wall: the blend's end `section` (its
/// edge, and its line in that face's (u, v)) lies on that face's
/// surface, laid on past the edge it shares with the blend's face
/// `faces.2`, and the end face grows over it there. Of that edge, from
/// where the rail in that face ends to the vertex, nothing is left; the
/// face grows from there along the end to the other rail's end, which
/// is in the blend's face `faces.1` (`own`, the rail `j` of the two
/// whose ends are `corners`), and back to the vertex along where its
/// surface meets that face — an edge that face's border takes too,
/// beside the blended edge, where its rail is to come to the vertex.
///
/// With `cap` — a seam of the blend's face that goes on from the end
/// face's rim past the vertex, and the end face's surface laid on along
/// it ([`swept_on`]), which the end lies in instead — the end is a face
/// of its own on that surface, beside the end face across that edge's
/// piece (which stays): around it that piece, the end, and the seam
/// from the rail's end, where it is parted, back to the vertex; that
/// piece of the seam is an edge between the new face and the face
/// across the seam, no longer smooth. Hands back the vertex the rail
/// ends at.
#[allow(clippy::too_many_arguments)]
fn over_end(
    work: &mut Solid,
    (end, own, wall): (usize, usize, usize),
    v: usize,
    edge: usize,
    (section, pcurve): (usize, Arc<Curve2>),
    corners: [usize; 2],
    j: usize,
    within: f64,
    cap: Option<(usize, Arc<NurbsSurface>)>,
) -> Option<usize> {
    let (mut reached, landed) = (corners[j], corners[1 - j]);
    // The piece of the edge between the end face and the wall from the
    // other rail's end to the vertex.
    let mut pair = [end, wall];
    pair.sort_unstable();
    let side = (0..work.edges.len()).find(|&e| {
        let ends = work.edges[e].ends;
        (ends == [landed, v] || ends == [v, landed]) && {
            let mut faces = beside(work, e);
            faces.sort_unstable();
            faces == pair
        }
    })?;
    let from = work.vertices[v].point;
    let to = work.vertices[reached].point;
    // (A curve's line in a surface, by where its middle is.)
    let laid = |work: &Solid, surface: &NurbsSurface, e: usize| -> Option<(Curve2, f64)> {
        let it = &work.edges[e];
        let ((u0, u1), (v0, v1)) = surface.domain();
        let guess = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let t = it.middle();
        let (seed, _) = workpiece_boolean::geometry::foot(surface, it.point(t), guess);
        workpiece_boolean::geometry::pcurve(surface, &it.curve, it.range, (t, seed), within)
    };
    if let Some((seam, surface)) = cap {
        // The seam, parted where the rail ends on it.
        let it = &work.edges[seam];
        let hits = workpiece_boolean::geometry::on_curve(&it.curve, it.range, to, within);
        let &[at] = &hits[..] else {
            return None;
        };
        let near = |x: usize| work.vertices[x].point.distance(to) <= within;
        let far = if it.ends[0] == v {
            it.ends[1]
        } else {
            it.ends[0]
        };
        let piece = if near(far) {
            reached = far;
            seam
        } else {
            let rest = part(work, seam, at, reached);
            if work.edges[seam].ends.contains(&v) {
                seam
            } else {
                rest
            }
        };
        work.edges[piece].smooth = false;
        let (by_side, a) = laid(work, &surface, side)?;
        let (by_seam, b) = laid(work, &surface, piece)?;
        if a.max(b) > within {
            return None;
        }
        // Around the new face: from the vertex down the end face's edge,
        // across the end, and back along the seam — or the other way,
        // whichever has the face on its left with its surface's normal
        // up.
        let step = |e: usize, from: usize, pcurve: Arc<Curve2>| Use {
            walk: Walk::Edge {
                edge: e,
                reversed: work.edges[e].ends[0] != from,
            },
            pcurve,
        };
        let mut border = vec![
            step(side, v, Arc::new(by_side)),
            step(section, landed, pcurve),
            step(piece, reached, Arc::new(by_seam)),
        ];
        // (Which way it goes around: by the polygon of points along it
        // in the surface's (u, v).)
        let mut around = Vec::new();
        for use_ in &border {
            let Walk::Edge { edge: e, reversed } = use_.walk else {
                return None;
            };
            let (t0, t1) = work.edges[e].range;
            for k in 0..8 {
                let share = f64::from(k) / 8.0;
                let t = if reversed {
                    t1 - (t1 - t0) * share
                } else {
                    t0 + (t1 - t0) * share
                };
                around.push(use_.pcurve.point_at(t));
            }
        }
        let area: f64 = (0..around.len())
            .map(|i| around[i].perp_dot(around[(i + 1) % around.len()]))
            .sum();
        if area < 0.0 {
            border = vec![
                step(piece, v, border[2].pcurve.clone()),
                step(section, reached, border[1].pcurve.clone()),
                step(side, landed, border[0].pcurve.clone()),
            ];
        }
        // (Its outside where the end face's is, beside it.)
        let like = &work.faces[end];
        let ((u0, u1), (v0, v1)) = like.surface.domain();
        let guess = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let (there, _) = workpiece_boolean::geometry::foot(&like.surface, from, guess);
        let normal = like.surface.normal_at(there) * if like.outward { 1.0 } else { -1.0 };
        let (here, _) = workpiece_boolean::geometry::foot(&surface, from, Point2::ZERO);
        let outward = surface.normal_at(here).dot(normal) > 0.0;
        let name = like.name.as_ref().map(|n| format!("{n}/on"));
        let tolerance = like.tolerance.max(within);
        work.faces.push(Face {
            surface,
            outward,
            loops: vec![border],
            tolerance,
            name,
            also: Vec::new(),
            smooth: Vec::new(),
        });
        return Some(reached);
    }
    let surface = work.faces[end].surface.clone();
    // Where the end face's surface meets the blend's face, from the
    // vertex to the rail's end.
    let (l, s) = step_of(work, own, edge)?;
    let seed = {
        let step = &work.faces[own].loops[l][s];
        let it = &work.edges[edge];
        let t = if it.ends[0] == v {
            it.range.0
        } else {
            it.range.1
        };
        step.pcurve.point_at(t)
    };
    let other = work.faces[own].surface.clone();
    let made = match Flat::of(&surface, within) {
        Some(_) => between_two(&surface, &other, (from, to), seed, within),
        None => {
            let ((u0, u1), (v0, v1)) = surface.domain();
            let guess = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
            let (in_end, _) = workpiece_boolean::geometry::foot(&surface, from, guess);
            between_curved(&surface, &other, (from, to), [in_end, seed], within)
        }
    };
    let (curve, in_end, in_own, off) = made?;
    work.edges.push(Edge {
        curve: Arc::new(curve),
        range: (0.0, 1.0),
        ends: [v, reached],
        tolerance: within.max(off * 1.5),
        name: None,
        also: Vec::new(),
        smooth: false,
    });
    let back = work.edges.len() - 1;
    // In the end face's border: the end, and that edge back to the
    // vertex, where the piece of the edge was.
    let (l, s) = step_of(work, end, side)?;
    let toward_v = work.ends(&work.faces[end].loops[l][s]).1 == v;
    let in_end = Arc::new(in_end);
    let step = |e: usize, from: usize, pcurve: Arc<Curve2>| Use {
        walk: Walk::Edge {
            edge: e,
            reversed: work.edges[e].ends[0] != from,
        },
        pcurve,
    };
    let steps = if toward_v {
        vec![step(section, landed, pcurve), step(back, reached, in_end)]
    } else {
        vec![step(back, v, in_end), step(section, reached, pcurve)]
    };
    work.faces[end].loops[l].splice(s..=s, steps);
    // In the blend's face, beside the blended edge on the vertex's side,
    // walked from the rail's end to the vertex (or the other way).
    let (l, s) = step_of(work, own, edge)?;
    let comes = work.ends(&work.faces[own].loops[l][s]).1 == v;
    let walk = Walk::Edge {
        edge: back,
        reversed: comes,
    };
    let at = if comes { s + 1 } else { s };
    work.faces[own].loops[l].insert(
        at,
        Use {
            walk,
            pcurve: Arc::new(in_own),
        },
    );
    Some(reached)
}

/// Lays the edge `chord` (with its line `pcurve` in the face's (u, v))
/// into the border of `face`, between the two vertices it ends at: of
/// the two stretches of the border between them, the one the blend
/// takes (as `taken` says of its steps: `None` where it cannot tell)
/// gives way to it. `None` if the two are not on one loop of the
/// border, or it is not one stretch that is taken and the other that
/// is not.
fn chord(
    work: &mut Solid,
    face: usize,
    chord: usize,
    pcurve: Arc<Curve2>,
    taken: &dyn Fn(&Solid, &[&Use]) -> Option<bool>,
) -> Option<()> {
    chord_along(work, face, &[(chord, pcurve)], taken)
}

/// [`chord`] of edges one after another, `path` (each with its line in
/// the face's (u, v)): from a vertex on the border through vertices
/// within the face to another on the border.
fn chord_along(
    work: &mut Solid,
    face: usize,
    path: &[(usize, Arc<Curve2>)],
    taken: &dyn Fn(&Solid, &[&Use]) -> Option<bool>,
) -> Option<()> {
    // The path's two ends: the vertices only one of its edges ends at.
    let ends: Vec<usize> = path.iter().flat_map(|(e, _)| work.edges[*e].ends).collect();
    let mut once = ends
        .iter()
        .copied()
        .filter(|v| ends.iter().filter(|w| *w == v).count() == 1);
    let (Some(p), Some(q), None) = (once.next(), once.next(), once.next()) else {
        return None;
    };
    // Its steps from the one end to the other.
    let walked = |from: usize| -> Option<Vec<Use>> {
        let mut steps = Vec::new();
        let mut at = from;
        let mut left: Vec<&(usize, Arc<Curve2>)> = path.iter().collect();
        while !left.is_empty() {
            let i = left
                .iter()
                .position(|(e, _)| work.edges[*e].ends.contains(&at))?;
            let (edge, pcurve) = left.remove(i);
            let reversed = work.edges[*edge].ends[0] != at;
            at = work.edges[*edge].ends[usize::from(!reversed)];
            steps.push(Use {
                walk: Walk::Edge {
                    edge: *edge,
                    reversed,
                },
                pcurve: pcurve.clone(),
            });
        }
        Some(steps)
    };
    for l in 0..work.faces[face].loops.len() {
        let lp = &work.faces[face].loops[l];
        let n = lp.len();
        // Where in the loop a vertex is: before the step that starts at
        // it, after the one that ends at it.
        let place = |x: usize| -> Option<usize> {
            let mut found = None;
            for i in 0..n {
                let starts = work.ends(&lp[i]).0 == x;
                let ended = work.ends(&lp[(i + n - 1) % n]).1 == x;
                if starts || ended {
                    if found.is_some_and(|f| f != i) {
                        return None;
                    }
                    found = Some(i);
                }
            }
            found
        };
        let (Some(ip), Some(iq)) = (place(p), place(q)) else {
            continue;
        };
        if ip == iq {
            return None;
        }
        let stretch = |from: usize, to: usize| -> Vec<usize> {
            let mut steps = Vec::new();
            let mut i = from;
            while i != to {
                steps.push(i);
                i = (i + 1) % n;
            }
            steps
        };
        let taken = |steps: &[usize]| -> Option<bool> {
            let steps: Vec<&Use> = steps.iter().map(|i| &lp[*i]).collect();
            taken(work, &steps)
        };
        let (first, second) = (stretch(ip, iq), stretch(iq, ip));
        // (What is kept runs from one end of the chord to the other;
        // the chord goes back.)
        let (kept, from) = match (taken(&first)?, taken(&second)?) {
            (true, false) => (second, p),
            (false, true) => (first, q),
            _ => return None,
        };
        let mut border: Vec<Use> = kept.iter().map(|i| lp[*i].clone()).collect();
        border.extend(walked(from)?);
        work.faces[face].loops[l] = border;
        return Some(());
    }
    None
}

/// Lays the edge `piece` (a rail, or its piece in this face, with its
/// line `pcurve` in the face's (u, v)) into the border of `face` where
/// the blended edge `edge` is: the edge gives way to it, with whatever
/// of the border is between the edge's ends and the piece's — as far
/// as the piece's ends are on that border at all; one that is not yet
/// (another blend is still to bring it) is where the edge ended.
fn give_way(
    work: &mut Solid,
    face: usize,
    edge: usize,
    piece: usize,
    pcurve: Arc<Curve2>,
) -> Option<()> {
    let (l, s) = step_of(work, face, edge)?;
    let lp = &work.faces[face].loops[l];
    let n = lp.len();
    let Walk::Edge { reversed, .. } = lp[s].walk else {
        return None;
    };
    // (The piece runs the edge's way.)
    let [first, last] = work.edges[piece].ends;
    let (before, after) = if reversed {
        (last, first)
    } else {
        (first, last)
    };
    let on_border = |x: usize| {
        lp.iter().any(|step| {
            let (a, b) = work.ends(step);
            a == x || b == x
        })
    };
    // (Up to where the border comes to the piece's end: the step that
    // starts there, or the one after the step that ends there.)
    let (mut lo, mut hi) = (s, s);
    if on_border(before) {
        let there = |lo: usize| {
            work.ends(&lp[lo]).0 == before || work.ends(&lp[(lo + n - 1) % n]).1 == before
        };
        for _ in 0..n {
            if there(lo) {
                break;
            }
            lo = (lo + n - 1) % n;
        }
        if !there(lo) {
            return None;
        }
    }
    if on_border(after) {
        let there =
            |hi: usize| work.ends(&lp[hi]).1 == after || work.ends(&lp[(hi + 1) % n]).0 == after;
        for _ in 0..n {
            if there(hi) {
                break;
            }
            hi = (hi + 1) % n;
        }
        if !there(hi) {
            return None;
        }
    }
    let mut border = Vec::new();
    let mut i = (hi + 1) % n;
    while i != lo {
        border.push(lp[i].clone());
        i = (i + 1) % n;
    }
    if border.is_empty() {
        return None;
    }
    border.push(Use {
        walk: Walk::Edge {
            edge: piece,
            reversed,
        },
        pcurve,
    });
    work.faces[face].loops[l] = border;
    Some(())
}

/// Lays the edges `pieces` (a rail's pieces in this face, each with
/// its line in the face's (u, v)) into the border of `face` where the
/// blended edge `edge` is, the rail having left the face and come back
/// into it: the edge is gone from the border, and what of it the blend
/// takes (as `taken` says of a step); each stretch that is left is
/// closed by the piece between its ends — the first as the face's
/// border, each other as the border of a face of its own, like it.
/// Those faces are handed back.
fn split(
    work: &mut Solid,
    face: usize,
    edge: usize,
    pieces: &[(usize, Arc<Curve2>)],
    taken: &dyn Fn(&Solid, &Use) -> bool,
) -> Option<Vec<usize>> {
    let (l, _) = step_of(work, face, edge)?;
    let lp = work.faces[face].loops[l].clone();
    let n = lp.len();
    let gone: Vec<bool> = lp
        .iter()
        .map(|step| {
            matches!(step.walk, Walk::Edge { edge: e, .. } if e == edge) || taken(work, step)
        })
        .collect();
    // From after a step that is gone, around.
    let start = (0..n).find(|&i| gone[i] && !gone[(i + 1) % n])?;
    let mut left: Vec<Vec<Use>> = Vec::new();
    let mut run: Vec<Use> = Vec::new();
    for k in 1..=n {
        let i = (start + k) % n;
        if gone[i] {
            if !run.is_empty() {
                left.push(std::mem::take(&mut run));
            }
        } else {
            run.push(lp[i].clone());
        }
    }
    if left.len() != pieces.len() {
        return None;
    }
    let mut used = vec![false; pieces.len()];
    for run in &mut left {
        let (from, to) = (work.ends(&run[0]).0, work.ends(&run[run.len() - 1]).1);
        let k = (0..pieces.len()).find(|&k| {
            let ends = work.edges[pieces[k].0].ends;
            !used[k] && (ends == [to, from] || ends == [from, to])
        })?;
        used[k] = true;
        let reversed = work.edges[pieces[k].0].ends[0] != to;
        run.push(Use {
            walk: Walk::Edge {
                edge: pieces[k].0,
                reversed,
            },
            pcurve: pieces[k].1.clone(),
        });
    }
    let mut made = Vec::new();
    let mut left = left.into_iter();
    work.faces[face].loops[l] = left.next()?;
    for border in left {
        let mut other = work.faces[face].clone();
        other.loops = vec![border];
        work.faces.push(other);
        made.push(work.faces.len() - 1);
    }
    Some(made)
}

/// What closes a corner where three blends end together.
#[derive(Clone, Copy, PartialEq)]
enum Corner {
    /// Not such a corner.
    None,
    /// A patch; the rounds end this far short of the corner.
    Patch(f64),
    /// A flat face through the three points where the blends' rails
    /// meet: each blend ends in a side of it.
    Flat,
    /// The blends themselves, each ending where it meets the two beside
    /// it: corners are not to be closed.
    Mitre,
    /// Not three but two, that meet at an angle: each ends where it
    /// meets the other, halfway between them.
    Kink,
}

/// Where along the curve in which a blend meets one surface (`meets`),
/// from the share `from` of the way across the blend on, it comes to
/// lie on the surface `next`: where the blend's end goes from the one
/// to the other.
fn crosses(meets: &Meets<'_>, next: &NurbsSurface, from: f64) -> Option<f64> {
    let ((u0, u1), (v0, v1)) = next.domain();
    let guess = std::cell::Cell::new(Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0));
    let height = |share: f64| -> Option<f64> {
        let (_, _, p, _) = meets.at(share)?;
        let (at, _) = workpiece_boolean::geometry::foot(next, p, guess.get());
        guess.set(at);
        Some((p - next.point_at(at.x, at.y)).dot(next.normal_at(at)))
    };
    let mut lo = (from, height(from)?);
    let mut found = None;
    for k in 1..=32 {
        let share = from + (1.0 - from) * f64::from(k) / 32.0;
        let Some(h) = height(share) else {
            // (The curve ends before there — it leaves the surface it
            // is on: up to where it ends.)
            let mut past = share;
            for _ in 0..40 {
                let mid = (lo.0 + past) / 2.0;
                match height(mid) {
                    Some(h) if (h > 0.0) != (lo.1 > 0.0) => {
                        found = Some((mid, h));
                        break;
                    }
                    Some(h) => lo = (mid, h),
                    None => past = mid,
                }
            }
            break;
        };
        if (h > 0.0) != (lo.1 > 0.0) {
            found = Some((share, h));
            break;
        }
        lo = (share, h);
    }
    let mut hi = found?;
    for _ in 0..60 {
        let mid = (lo.0 + hi.0) / 2.0;
        let h = height(mid)?;
        if (h > 0.0) == (lo.1 > 0.0) {
            lo = (mid, h);
        } else {
            hi = (mid, h);
        }
    }
    let share = (lo.0 + hi.0) / 2.0;
    (share > from + 1e-9 && share < 1.0 - 1e-9).then_some(share)
}

/// Where the curves `a` and `b` (each with the stretch of it that is
/// meant) cross, if they do within `within`.
fn crossing(a: (&Curve3, (f64, f64)), b: (&Curve3, (f64, f64)), within: f64) -> Option<Point3> {
    const PLACES: usize = 128;
    let spots = |c: (&Curve3, (f64, f64))| -> Vec<(f64, Point3)> {
        (0..=PLACES)
            .map(|i| {
                let t = c.1.0 + (c.1.1 - c.1.0) * i as f64 / PLACES as f64;
                (t, c.0.point_at(t))
            })
            .collect()
    };
    let (of_a, of_b) = (spots(a), spots(b));
    let mut best = (f64::INFINITY, 0.0, 0.0);
    for (s, p) in &of_a {
        for (t, q) in &of_b {
            let apart = p.distance_squared(*q);
            if apart < best.0 {
                best = (apart, *s, *t);
            }
        }
    }
    let (_, mut s, mut t) = best;
    // Nearer, until they are as near as they come: by the least squares
    // of how far apart they stay as each is moved along.
    for _ in 0..40 {
        let ((p, da), (q, db)) = (a.0.derivative_at(s), b.0.derivative_at(t));
        let apart = q - p;
        let (aa, ab, bb) = (da.dot(da), -da.dot(db), db.dot(db));
        let det = aa * bb - ab * ab;
        if det.abs() <= 1e-300 {
            return None;
        }
        let (ra, rb) = (da.dot(apart), -db.dot(apart));
        let (ds, dt) = ((ra * bb - rb * ab) / det, (rb * aa - ra * ab) / det);
        s = (s + ds).clamp(a.1.0, a.1.1);
        t = (t + dt).clamp(b.1.0, b.1.1);
        if ds.abs() <= (a.1.1 - a.1.0) * 1e-14 && dt.abs() <= (b.1.1 - b.1.0) * 1e-14 {
            break;
        }
    }
    let (p, q) = (a.0.point_at(s), b.0.point_at(t));
    (p.distance(q) <= within).then(|| p.midpoint(q))
}

/// A corner's patch as it is laid into the body.
struct Patch {
    /// The ball's radius: how far short of the corner the rounds end.
    radius: f64,
    /// Its corners, each with the vertex it is.
    feet: Vec<(Point3, usize)>,
    /// Its sides: the edge each is, and the vertices it runs between.
    sides: Vec<(usize, [usize; 2])>,
}

/// Lays the patch that closes the corner at vertex `v` of `solid`,
/// where three rounds of `found` end, into `work` — its face, its
/// three sides and its three corners — if the corner is one a patch
/// closes ([`crate::blend::patched`]), an outside one.
#[allow(clippy::too_many_arguments)]
fn patch_at(
    solid: &Solid,
    work: &mut Solid,
    id: &str,
    v: usize,
    found: &[(usize, Rolled)],
    shape: &crate::blend::Shape,
    size: f64,
    tol: f64,
) -> Option<Patch> {
    let patch = crate::blend::patched(solid, v, found, shape, size).ok()??;
    let mut scratch = Topo::new();
    let called = format!("{id}/v{v}/corner");
    let kept = crate::sweep::corner(
        &mut scratch,
        &called,
        patch.centre,
        patch.axes,
        &patch.section,
    )
    .ok()?;
    let kept = workpiece_boolean::read(&scratch, kept).ok()?;
    // The patch itself: the one of its faces that comes to a point.
    let comes_to_a_point = |f: &&Face| {
        let mut steps = f.loops.iter().flatten();
        steps.any(|step| matches!(step.walk, Walk::Pole { .. }))
    };
    let mut patches = kept.faces.iter().filter(comes_to_a_point);
    let (face, None) = (patches.next()?, patches.next()) else {
        return None;
    };
    let [lp] = &face.loops[..] else {
        return None;
    };
    let mut vertex_at: Vec<(usize, usize)> = Vec::new();
    let mut vertex = |work: &mut Solid, k: usize| -> usize {
        if let Some(seen) = vertex_at.iter().find(|s| s.0 == k) {
            return seen.1;
        }
        work.vertices.push(Vertex {
            point: kept.vertices[k].point,
            tolerance: tol * 4.0,
            name: None,
        });
        vertex_at.push((k, work.vertices.len() - 1));
        work.vertices.len() - 1
    };
    let mut sides = Vec::new();
    let mut walk = Vec::new();
    for step in lp {
        let stepped = match step.walk {
            Walk::Pole { vertex: k, range } => Walk::Pole {
                vertex: vertex(work, k),
                range,
            },
            Walk::Edge { edge, reversed } => {
                let it = &kept.edges[edge];
                let ends = [vertex(work, it.ends[0]), vertex(work, it.ends[1])];
                work.edges.push(Edge {
                    curve: it.curve.clone(),
                    range: it.range,
                    ends,
                    tolerance: tol,
                    name: None,
                    also: Vec::new(),
                    smooth: false,
                });
                sides.push((work.edges.len() - 1, ends));
                Walk::Edge {
                    edge: work.edges.len() - 1,
                    reversed,
                }
            }
        };
        walk.push(Use {
            walk: stepped,
            pcurve: step.pcurve.clone(),
        });
    }
    if sides.len() != 3 || vertex_at.len() != 3 {
        return None;
    }
    // Its outside is away from the ball's centre — of an outside
    // corner; of an inside one the ball lies outside the body, and the
    // body's outside is towards its centre.
    let ((u0, u1), (v0, v1)) = face.surface.domain();
    let (p, du, dv) = face
        .surface
        .derivatives_at((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let out = du.cross(dv).dot(p - patch.centre);
    if out == 0.0 || !out.is_finite() {
        return None;
    }
    work.faces.push(Face {
        surface: face.surface.clone(),
        outward: (out > 0.0) == patch.convex,
        loops: vec![walk],
        tolerance: face.tolerance,
        name: face.name.clone(),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    let feet = vertex_at
        .iter()
        .map(|&(_, at)| (work.vertices[at].point, at))
        .collect();
    Some(Patch {
        radius: patch.radius,
        feet,
        sides,
    })
}

/// The ball that closes the corner at vertex `v` of `solid` between the
/// three rounds of `found` that end there — outside edges, rounded by
/// one radius, straight or not: the ball of that radius that touches
/// the corner's three faces. Its centre and radius, and for each of
/// the three (as it is numbered in `found`) where along its edge its
/// own ball is that ball: where it ends. `None` where there is no such
/// corner or no such ball.
#[allow(clippy::type_complexity)]
fn corner_ball(
    solid: &Solid,
    v: usize,
    found: &[(usize, Rolled)],
    shape: &crate::blend::Shape,
    size: f64,
) -> Option<(Point3, f64, Vec<(usize, f64)>)> {
    let crate::blend::Shape::Fillet {
        by: crate::blend::By::Radius,
        size: radius,
        until: None,
        section: crate::blend::Section::Circular,
        second: None,
        ..
    } = *shape
    else {
        return None;
    };
    let here: Vec<usize> = (0..found.len())
        .filter(|k| found[*k].1.vertices.contains(&v))
        .collect();
    let mut faces: Vec<usize> = here.iter().flat_map(|k| found[*k].1.faces).collect();
    faces.sort_unstable();
    faces.dedup();
    if here.len() != 3 || faces.len() != 3 || here.iter().any(|k| !found[*k].1.convex) {
        return None;
    }
    let end = |k: usize| usize::from(found[k].1.vertices[0] != v);
    // The centre: a radius inside each of the three faces, from the
    // rounds' own balls where they end.
    let mut centre = Point3::ZERO;
    for &k in &here {
        centre += found[k].1.end(end(k)).ok()?.centre? / 3.0;
    }
    let mut settled = false;
    for _ in 0..40 {
        let mut rows = [Point3::ZERO; 3];
        let mut miss = [0.0; 3];
        for (i, &f) in faces.iter().enumerate() {
            let (foot, n) = crate::roll::face_foot(solid, f, centre);
            rows[i] = n;
            miss[i] = (centre - foot).dot(n) + radius;
        }
        if miss.iter().all(|m| m.abs() <= 1e-12 * size) {
            settled = true;
            break;
        }
        let det = rows[0].dot(rows[1].cross(rows[2]));
        if det.abs() < 1e-9 {
            return None;
        }
        centre += (rows[1].cross(rows[2]) * -miss[0]
            + rows[2].cross(rows[0]) * -miss[1]
            + rows[0].cross(rows[1]) * -miss[2])
            / det;
    }
    if !settled {
        return None;
    }
    // Where each round's ball is that ball.
    let mut ends = Vec::new();
    for &k in &here {
        ends.push((k, ends_at(&found[k].1, end(k), centre, size)?));
    }
    Some((centre, radius, ends))
}

/// Where along its edge the round `rolled`'s own ball is the ball
/// around `centre`, looked for from its end `end`.
fn ends_at(rolled: &Rolled, end: usize, centre: Point3, size: f64) -> Option<f64> {
    let (a, b) = rolled.range;
    let way = rolled.away(end);
    let off =
        |t: f64| -> Option<f64> { Some((rolled.station(t, None).ok()?.centre? - centre).dot(way)) };
    let step = (b - a) * 1e-3;
    let mut t0 = if end == 0 { a } else { b };
    let mut t1 = if end == 0 { a + step } else { b - step };
    let (mut f0, mut f1) = (off(t0)?, off(t1)?);
    for _ in 0..40 {
        if f1.abs() <= 1e-12 * size || f1 == f0 {
            break;
        }
        let next = (t1 - f1 * (t1 - t0) / (f1 - f0)).clamp(a, b);
        (t0, f0) = (t1, f1);
        t1 = next;
        f1 = off(t1)?;
    }
    let there = rolled.station(t1, None).ok()?.centre?;
    if there.distance(centre) > 1e-7 * size || (t1 - a).min(b - t1) <= (b - a) * 1e-6 {
        return None;
    }
    Some(t1)
}

/// The vertex of `work` at `p` among `feet`, made if it is not there.
fn foot_at(work: &mut Solid, feet: &mut Vec<(Point3, usize)>, p: Point3, tol: f64) -> usize {
    if let Some(f) = feet.iter().find(|f| f.0.distance(p) <= tol * 16.0) {
        return f.1;
    }
    work.vertices.push(Vertex {
        point: p,
        tolerance: tol * 4.0,
        name: None,
    });
    feet.push((p, work.vertices.len() - 1));
    work.vertices.len() - 1
}

/// The section the round `rolled` ends in at `t` along its edge, as an
/// edge of `work` between two of `feet`.
fn round_side(
    work: &mut Solid,
    feet: &mut Vec<(Point3, usize)>,
    rolled: &Rolled,
    t: f64,
    tol: f64,
) -> Option<(usize, [usize; 2])> {
    let station = rolled.station(t, None).ok()?;
    let (degree, knots, points) = rolled.section(&station).ok()?;
    let section = Curve3::new(
        degree,
        knots,
        points
            .iter()
            .map(|h| Point3::new(h[0], h[1], h[2]))
            .collect(),
        Some(points.iter().map(|h| h[3]).collect()),
    )
    .ok()?;
    let at = station.rails.map(|rail| foot_at(work, feet, rail, tol));
    let range = section.domain();
    work.edges.push(Edge {
        curve: Arc::new(section),
        range,
        ends: at,
        tolerance: tol,
        name: None,
        also: Vec::new(),
        smooth: false,
    });
    Some((work.edges.len() - 1, at))
}

/// Lays the piece of the ball of `radius` around `centre` between its
/// three `sides` — edges of `work` on it, that go around — as a face
/// of `work` named `name`.
fn ball_face(
    work: &mut Solid,
    name: String,
    (centre, radius): (Point3, f64),
    sides: &[(usize, [usize; 2])],
    tol: f64,
) -> Option<()> {
    use workpiece_boolean::geometry::foot;
    if sides.len() != 3 {
        return None;
    }
    // The ball's surface, turned so that the piece is away from where
    // it closes on itself and from the points it comes to.
    let whole = crate::blend::ball("ball", centre, radius).ok()?;
    let [round] = &whole.faces[..] else {
        return None;
    };
    let ((u0, u1), (v0, v1)) = round.surface.domain();
    let out = |u: f64, v: f64| (round.surface.point_at(u, v) - centre) / radius;
    let (pole, seam) = if out(u0, v0).distance(out(u1, v0)) <= 1e-9 {
        (out(u0, v0), out(u0, (v0 + v1) / 2.0))
    } else if out(u0, v0).distance(out(u0, v1)) <= 1e-9 {
        (out(u0, v0), out((u0 + u1) / 2.0, v0))
    } else {
        return None;
    };
    let middle = sides
        .iter()
        .map(|side| work.edges[side.0].point(0.5))
        .sum::<Point3>()
        / 3.0;
    let towards = (middle - centre).try_normalize()?;
    let axis = towards.any_orthonormal_vector();
    let third = pole.cross(seam);
    let turn = move |p: Point3| {
        let d = p - centre;
        centre + axis * d.dot(pole) - towards * d.dot(seam) - axis.cross(towards) * d.dot(third)
    };
    let turned = whole.moved(&turn).ok()?;
    let surface = turned.faces[0].surface.clone();
    let guess = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let mut lines = Vec::new();
    for &(edge, _) in sides {
        let it = &work.edges[edge];
        let half = (it.range.0 + it.range.1) / 2.0;
        let (seed, _) = foot(&surface, it.curve.point_at(half), guess);
        let (line, strays) =
            workpiece_boolean::geometry::pcurve(&surface, &it.curve, it.range, (half, seed), tol)?;
        if strays > tol * 16.0 {
            return None;
        }
        lines.push(Arc::new(line));
    }
    // Around it: each side going on from the one before; with the
    // surface's normal up, the piece on the left.
    let mut around: Vec<(usize, bool)> = vec![(0, false)];
    let mut at = sides[0].1[1];
    while around.len() < 3 {
        let next =
            (0..3).find(|i| !around.iter().any(|a| a.0 == *i) && sides[*i].1.contains(&at))?;
        let back = sides[next].1[0] != at;
        at = sides[next].1[usize::from(!back)];
        around.push((next, back));
    }
    if at != sides[0].1[0] {
        return None;
    }
    let start = |&(i, back): &(usize, bool)| {
        let range = work.edges[sides[i].0].range;
        lines[i].point_at(if back { range.1 } else { range.0 })
    };
    let (a, b, c) = (start(&around[0]), start(&around[1]), start(&around[2]));
    if (b - a).perp_dot(c - a) < 0.0 {
        around.reverse();
        for step in &mut around {
            step.1 = !step.1;
        }
    }
    let walk = around
        .iter()
        .map(|&(i, back)| Use {
            walk: Walk::Edge {
                edge: sides[i].0,
                reversed: back,
            },
            pcurve: lines[i].clone(),
        })
        .collect();
    let (uv, _) = foot(&surface, centre + towards * radius, guess);
    let facing = surface.normal_at(uv).dot(towards);
    if facing == 0.0 {
        return None;
    }
    work.faces.push(Face {
        surface,
        outward: facing > 0.0,
        loops: vec![walk],
        tolerance: tol,
        name: Some(name),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    Some(())
}

/// Lays the ball of [`corner_ball`] at vertex `v` into `work`: the piece
/// of it between the three places it touches the corner's faces — its
/// three sides the sections the three rounds end in.
fn ball_at(
    work: &mut Solid,
    id: &str,
    v: usize,
    found: &[(usize, Rolled)],
    (centre, radius): (Point3, f64),
    ends: &[(usize, f64)],
    tol: f64,
) -> Option<Patch> {
    let mut feet: Vec<(Point3, usize)> = Vec::new();
    let mut sides: Vec<(usize, [usize; 2])> = Vec::new();
    for &(k, t) in ends {
        sides.push(round_side(work, &mut feet, &found[k].1, t, tol)?);
    }
    if feet.len() != 3 {
        return None;
    }
    let name = format!("{id}/v{v}/ball/side/e0");
    ball_face(work, name, (centre, radius), &sides, tol)?;
    Some(Patch {
        radius,
        feet,
        sides,
    })
}

/// A corner where four or more flat faces meet, every edge between them
/// rounded alike from outside, and no ball touches them all (a
/// pyramid's apex over a rectangle): the faces each moved in by the
/// radius meet in a ridge between points where three of them meet. A
/// ball rolled along the ridge rounds it between the two faces it
/// touches there, and at each of its ends the ball that also touches a
/// third closes it; the rounds of the edges run into those.
struct Ridge {
    radius: f64,
    /// The corner's faces, and each one's normal, outwards.
    faces: Vec<(usize, Point3)>,
    /// The balls at the ridge's ends: the centre of each, and the three
    /// faces (as they are numbered in `faces`) it touches.
    balls: Vec<(Point3, [usize; 3])>,
    /// The rolls along the ridge: the two balls each is between, and
    /// the two faces it touches.
    rolls: Vec<([usize; 2], [usize; 2])>,
    /// Each round here (as it is numbered in `found`): the ball it runs
    /// into, and where along its edge it ends there.
    ends: Vec<(usize, usize, f64)>,
}

/// The [`Ridge`] at vertex `v` of `solid`, if the corner is such a one.
fn corner_ridge(
    solid: &Solid,
    v: usize,
    found: &[(usize, Rolled)],
    shape: &crate::blend::Shape,
    size: f64,
) -> Option<Ridge> {
    let crate::blend::Shape::Fillet {
        by: crate::blend::By::Radius,
        size: radius,
        until: None,
        section: crate::blend::Section::Circular,
        second: None,
        ..
    } = *shape
    else {
        return None;
    };
    let vertex = solid.vertices[v].point;
    let here: Vec<usize> = (0..found.len())
        .filter(|k| found[*k].1.vertices.contains(&v))
        .collect();
    let mut faces: Vec<usize> = here.iter().flat_map(|k| found[*k].1.faces).collect();
    faces.sort_unstable();
    faces.dedup();
    if faces.len() < 4 || faces.len() != here.len() || here.iter().any(|k| !found[*k].1.convex) {
        return None;
    }
    let within = 1e-9 * size;
    // Each face's plane, moved in by the radius.
    let mut planes = Vec::new();
    for &f in &faces {
        let (_, n) = crate::roll::face_foot(solid, f, vertex);
        let flat = solid.faces[f]
            .surface
            .control_points()
            .iter()
            .all(|c| (*c - vertex).dot(n).abs() <= within * 10.0);
        if !flat || n == Point3::ZERO {
            return None;
        }
        planes.push((n, n.dot(vertex) - radius));
    }
    let inside = |p: Point3| planes.iter().all(|(n, d)| n.dot(p) <= d + within);
    let mut balls: Vec<(Point3, [usize; 3])> = Vec::new();
    let count = planes.len();
    for i in 0..count {
        for j in i + 1..count {
            for k in j + 1..count {
                let (a, b, c) = (planes[i], planes[j], planes[k]);
                let det = a.0.dot(b.0.cross(c.0));
                if det.abs() < 1e-9 {
                    continue;
                }
                let p = (b.0.cross(c.0) * a.1 + c.0.cross(a.0) * b.1 + a.0.cross(b.0) * c.1) / det;
                if !inside(p) || p.distance(vertex) > radius * 20.0 {
                    continue;
                }
                if balls.iter().any(|e| e.0.distance(p) <= within * 1e3) {
                    return None;
                }
                balls.push((p, [i, j, k]));
            }
        }
    }
    if balls.len() < 2 {
        return None;
    }
    let round_of = |i: usize, j: usize| {
        here.iter().copied().find(|k| {
            let of = found[*k].1.faces;
            of.contains(&faces[i]) && of.contains(&faces[j])
        })
    };
    let mut rolls = Vec::new();
    let mut ends = Vec::new();
    for a in 0..balls.len() {
        let three = balls[a].1;
        for (i, j) in [
            (three[0], three[1]),
            (three[1], three[2]),
            (three[0], three[2]),
        ] {
            if let Some(k) = round_of(i, j) {
                // (A round runs into one ball.)
                if ends.iter().any(|e: &(usize, usize, f64)| e.0 == k) {
                    return None;
                }
                let end = usize::from(found[k].1.vertices[0] != v);
                ends.push((k, a, ends_at(&found[k].1, end, balls[a].0, size)?));
                continue;
            }
            // A roll from here to the one other ball that touches the
            // same two.
            let mut others = (0..balls.len())
                .filter(|b| *b != a && balls[*b].1.contains(&i) && balls[*b].1.contains(&j));
            let (b, None) = (others.next()?, others.next()) else {
                return None;
            };
            if a < b {
                rolls.push(([a, b], [i, j]));
            }
        }
    }
    if ends.len() != here.len() || rolls.is_empty() {
        return None;
    }
    Some(Ridge {
        radius,
        faces: faces.into_iter().zip(planes.iter().map(|p| p.0)).collect(),
        balls,
        rolls,
        ends,
    })
}

/// Lays the [`Ridge`] at vertex `v` into `work`: its balls' pieces and
/// the rolls between them. With the patch, the edges the rolls touch
/// the corner's faces in: of each the face, the edge and its two ends —
/// for the face's border to go along between the rails that end there.
#[allow(clippy::type_complexity)]
fn ridge_at(
    work: &mut Solid,
    id: &str,
    v: usize,
    found: &[(usize, Rolled)],
    ridge: &Ridge,
    tol: f64,
) -> Option<(Patch, Vec<(usize, usize, [usize; 2])>)> {
    let radius = ridge.radius;
    let mut feet: Vec<(Point3, usize)> = Vec::new();
    let mut sides: Vec<(usize, [usize; 2])> = Vec::new();
    let mut around: Vec<Vec<(usize, [usize; 2])>> = vec![Vec::new(); ridge.balls.len()];
    for &(k, ball, t) in &ridge.ends {
        let side = round_side(work, &mut feet, &found[k].1, t, tol)?;
        sides.push(side);
        around[ball].push(side);
    }
    let mut gaps = Vec::new();
    for &([a, b], [i, j]) in &ridge.rolls {
        let (ni, nj) = (ridge.faces[i].1, ridge.faces[j].1);
        let across = (nj - ni * ni.dot(nj)).try_normalize()?;
        let angle = libm::acos(ni.dot(nj).clamp(-1.0, 1.0));
        let (form, knots) = crate::arcs::arc_form(angle);
        // The arc each ball's piece ends in, from the one face to the
        // other; and the roll between the two.
        let mut arcs = [0usize; 2];
        let mut at = [[0usize; 2]; 2];
        let mut grid = vec![Point3::ZERO; form.len() * 2];
        let mut weights = vec![1.0; form.len() * 2];
        for (n, &ball) in [a, b].iter().enumerate() {
            let centre = ridge.balls[ball].0;
            let place = |p: Point2| centre + (ni * p.x + across * p.y) * radius;
            for (m, (p, w)) in form.iter().enumerate() {
                grid[m * 2 + n] = place(*p);
                weights[m * 2 + n] = *w;
            }
            let arc = Curve3::new(
                2,
                knots.clone(),
                form.iter().map(|(p, _)| place(*p)).collect(),
                Some(form.iter().map(|(_, w)| *w).collect()),
            )
            .ok()?;
            at[n] = [
                foot_at(work, &mut feet, centre + ni * radius, tol),
                foot_at(work, &mut feet, centre + nj * radius, tol),
            ];
            work.edges.push(Edge {
                curve: Arc::new(arc),
                range: (0.0, 1.0),
                ends: at[n],
                tolerance: tol,
                name: None,
                also: Vec::new(),
                smooth: false,
            });
            arcs[n] = work.edges.len() - 1;
            around[ball].push((arcs[n], at[n]));
        }
        let surface = NurbsSurface::new(
            2,
            1,
            knots.clone(),
            vec![0.0, 0.0, 1.0, 1.0],
            form.len(),
            2,
            grid,
            Some(weights),
        )
        .ok()?;
        // The lines it touches the two faces in.
        let mut lines = [0usize; 2];
        for (m, &face) in [i, j].iter().enumerate() {
            let ends = [at[0][m], at[1][m]];
            let line = Curve3::new(
                1,
                vec![0.0, 0.0, 1.0, 1.0],
                vec![work.vertices[ends[0]].point, work.vertices[ends[1]].point],
                None,
            )
            .ok()?;
            work.edges.push(Edge {
                curve: Arc::new(line),
                range: (0.0, 1.0),
                ends,
                tolerance: tol,
                name: None,
                also: Vec::new(),
                smooth: false,
            });
            lines[m] = work.edges.len() - 1;
            gaps.push((ridge.faces[face].0, lines[m], ends));
        }
        let step = |edge: usize, reversed: bool, from: (f64, f64), to: (f64, f64)| {
            let pcurve = Curve2::new(
                1,
                vec![0.0, 0.0, 1.0, 1.0],
                vec![Point2::new(from.0, from.1), Point2::new(to.0, to.1)],
                None,
            )
            .ok()?;
            Some(Use {
                walk: Walk::Edge { edge, reversed },
                pcurve: Arc::new(pcurve),
            })
        };
        let border = vec![
            step(arcs[0], false, (0.0, 0.0), (1.0, 0.0))?,
            step(lines[1], false, (1.0, 0.0), (1.0, 1.0))?,
            step(arcs[1], true, (0.0, 1.0), (1.0, 1.0))?,
            step(lines[0], true, (0.0, 0.0), (0.0, 1.0))?,
        ];
        let out = surface.point_at(0.5, 0.5) - (ridge.balls[a].0 + ridge.balls[b].0) / 2.0;
        let facing = surface.normal_at(Point2::new(0.5, 0.5)).dot(out);
        if facing == 0.0 {
            return None;
        }
        work.faces.push(Face {
            surface: Arc::new(surface),
            outward: facing > 0.0,
            loops: vec![border],
            tolerance: tol,
            name: Some(format!("{id}/v{v}/r{a}{b}/rod/side/e1")),
            also: Vec::new(),
            smooth: Vec::new(),
        });
    }
    for (k, ball) in ridge.balls.iter().enumerate() {
        let name = format!("{id}/v{v}/c{k}/ball/side/e0");
        ball_face(work, name, (ball.0, radius), &around[k], tol)?;
    }
    Some((
        Patch {
            radius,
            feet,
            sides,
        },
        gaps,
    ))
}

/// Lays the face a ball leaves as it turns about the end of the edge at
/// vertex `v` of `solid` that is not rounded, between the two rounds of
/// `found` that end there ([`crate::blend::turned`]), into `work`: the
/// face, its two sides the rounds end in, its side in the face both
/// rounds lie in — which that face's border takes in between the two
/// rounds' edges — and the point it comes to on the edge it turns
/// about, which ends there from now on.
fn turn_at(
    solid: &Solid,
    work: &mut Solid,
    id: &str,
    v: usize,
    found: &[(usize, Rolled)],
    (margin, size): (f64, f64),
    tol: f64,
) -> Option<Patch> {
    let mut both = (0..found.len()).filter(|k| found[*k].1.vertices.contains(&v));
    let (Some(a), Some(b), None) = (both.next(), both.next(), both.next()) else {
        return None;
    };
    let end = |k: usize| usize::from(found[k].1.vertices[0] != v);
    let name = format!("{id}/v{v}/turn");
    let tool = crate::blend::turned(
        solid,
        &name,
        v,
        (&found[a].1, end(a)),
        (&found[b].1, end(b)),
        margin,
        size,
    )
    .ok()??;
    // (The face the ball leaves: the tool's side, which comes to a point
    // on the edge it turns about.)
    let side = format!("{name}/side/e0");
    let face = tool
        .faces
        .iter()
        .find(|f| f.name.as_deref() == Some(side.as_str()))?;
    let [lp] = &face.loops[..] else {
        return None;
    };
    let mut vertex_at: Vec<(usize, usize)> = Vec::new();
    let mut vertex = |work: &mut Solid, k: usize| -> usize {
        if let Some(seen) = vertex_at.iter().find(|s| s.0 == k) {
            return seen.1;
        }
        work.vertices.push(Vertex {
            point: tool.vertices[k].point,
            tolerance: tol * 4.0,
            name: None,
        });
        vertex_at.push((k, work.vertices.len() - 1));
        work.vertices.len() - 1
    };
    let mut sides = Vec::new();
    let mut walk = Vec::new();
    let mut tip = None;
    for step in lp {
        let stepped = match step.walk {
            Walk::Pole { vertex: k, range } => {
                let at = vertex(work, k);
                tip = Some(at);
                Walk::Pole { vertex: at, range }
            }
            Walk::Edge { edge, reversed } => {
                let it = &tool.edges[edge];
                let ends = [vertex(work, it.ends[0]), vertex(work, it.ends[1])];
                work.edges.push(Edge {
                    curve: it.curve.clone(),
                    range: it.range,
                    ends,
                    tolerance: tol,
                    name: None,
                    also: Vec::new(),
                    smooth: false,
                });
                sides.push((work.edges.len() - 1, ends));
                Walk::Edge {
                    edge: work.edges.len() - 1,
                    reversed,
                }
            }
        };
        walk.push(Use {
            walk: stepped,
            pcurve: step.pcurve.clone(),
        });
    }
    let tip = tip?;
    if sides.len() != 3 || vertex_at.len() != 3 {
        return None;
    }
    // The side in the face both rounds lie in: the one that does not
    // come to the point. That face's border takes it in where the two
    // rounds' edges met: from the one's rail to the other's.
    let &(arc, feet) = sides.iter().find(|s| !s.1.contains(&tip))?;
    let shared = *found[a]
        .1
        .faces
        .iter()
        .find(|f| found[b].1.faces.contains(f))?;
    let (ea, eb) = (found[a].0, found[b].0);
    let (l, sa) = step_of(work, shared, ea)?;
    let (l2, sb) = step_of(work, shared, eb)?;
    let n = work.faces[shared].loops[l].len();
    if l != l2 {
        return None;
    }
    // (Walked from the round whose edge comes first to the other's.)
    let (after, first) = if (sa + 1) % n == sb {
        (sa, a)
    } else if (sb + 1) % n == sa {
        (sb, b)
    } else {
        return None;
    };
    let side = (0..2).find(|j| found[first].1.faces[*j] == shared)?;
    let rail = found[first].1.end(end(first)).ok()?.rails[side];
    let near = |at: usize| work.vertices[at].point.distance(rail) <= tol * 16.0;
    let reversed = if near(feet[0]) {
        false
    } else if near(feet[1]) {
        true
    } else {
        return None;
    };
    let it = work.edges[arc].clone();
    let middle = it.middle();
    let ((u0, u1), (v0, v1)) = work.faces[shared].surface.domain();
    let guess = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let (seed, _) =
        workpiece_boolean::geometry::foot(&work.faces[shared].surface, it.point(middle), guess);
    let (pcurve, strays) = workpiece_boolean::geometry::pcurve(
        &work.faces[shared].surface,
        &it.curve,
        it.range,
        (middle, seed),
        tol,
    )?;
    if strays > tol * 16.0 {
        return None;
    }
    let arc_step = Use {
        walk: Walk::Edge {
            edge: arc,
            reversed,
        },
        pcurve: Arc::new(pcurve),
    };
    work.faces[shared].loops[l].insert(after + 1, arc_step);
    // The edge the ball turns about ends at the point.
    let mut about =
        (0..solid.edges.len()).filter(|e| *e != ea && *e != eb && work.edges[*e].ends.contains(&v));
    let (Some(about), None) = (about.next(), about.next()) else {
        return None;
    };
    let point = work.vertices[tip].point;
    let it = &work.edges[about];
    let hits = workpiece_boolean::geometry::on_curve(&it.curve, it.range, point, tol * 16.0);
    let &[at] = &hits[..] else {
        return None;
    };
    let it = &mut work.edges[about];
    if it.ends[0] == v {
        it.ends[0] = tip;
        it.range.0 = at;
    } else {
        it.ends[1] = tip;
        it.range.1 = at;
    }
    // (Its outside is the other way from its tool's: what the tool takes
    // is outside the body.)
    work.faces.push(Face {
        surface: face.surface.clone(),
        outward: !face.outward,
        loops: vec![walk],
        tolerance: face.tolerance,
        name: face.name.clone(),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    let feet = vertex_at
        .iter()
        .map(|&(_, at)| (work.vertices[at].point, at))
        .collect();
    Some(Patch {
        radius: 0.0,
        feet,
        sides,
    })
}

/// Where two blends round a kink each end in their own cut, at the
/// second of them: the edge `between` of `work` between their other
/// faces (as it was before either was made: `was`), already ending at
/// the first one's tip `tips.0`, parted between that and the second's
/// tip `tips.1`. The piece between the two tips is an edge between the
/// face of the blend whose tip is nearer the corner and the step
/// between the two cuts; the face `wall` (the second blend's other
/// face) takes it where it does. Hands back that piece.
fn stepped_up(
    work: &mut Solid,
    was: &Edge,
    between: usize,
    tips: (usize, usize),
    wall: usize,
    within: f64,
) -> Option<usize> {
    let (first, second) = tips;
    let it = &work.edges[between];
    let p = work.vertices[second].point;
    let &[at] = &workpiece_boolean::geometry::on_curve(&was.curve, was.range, p, within)[..] else {
        return None;
    };
    let toward_first = usize::from(it.ends[1] == first);
    if it.ends[toward_first] != first || it.ends[1 - toward_first] == first {
        return None;
    }
    let (lo, hi) = it.range;
    let slack = (was.range.1 - was.range.0) * 1e-6;
    let tip_at = if toward_first == 1 { hi } else { lo };
    if (at - tip_at).abs() <= slack {
        return None;
    }
    if at > lo + slack && at < hi - slack {
        // Short of the first one's tip: this one takes more of the
        // wall the edge leaves. The edge parted there, the piece out
        // to the first tip is no edge of this one's other face.
        let rest = part(work, between, at, second);
        let up = if work.edges[rest].ends.contains(&first) {
            rest
        } else {
            between
        };
        for lp in &mut work.faces[wall].loops {
            lp.retain(|step| !matches!(step.walk, Walk::Edge { edge, .. } if edge == up));
        }
        return Some(up);
    }
    // Past the first one's tip, towards the corner: the piece of the
    // edge from there to here is a new edge, walked by this one's
    // other face with the rest of it.
    let beyond = if toward_first == 1 { at > hi } else { at < lo };
    if !beyond {
        return None;
    }
    let mut up = it.clone();
    (up.range, up.ends) = if toward_first == 1 {
        ((hi, at), [first, second])
    } else {
        ((at, lo), [second, first])
    };
    up.name = None;
    up.also = Vec::new();
    work.edges.push(up);
    let made = work.edges.len() - 1;
    for lp in &mut work.faces[wall].loops {
        let Some(s) = lp
            .iter()
            .position(|step| matches!(step.walk, Walk::Edge { edge, .. } if edge == between))
        else {
            continue;
        };
        let Walk::Edge { reversed, .. } = lp[s].walk else {
            continue;
        };
        let pcurve = lp[s].pcurve.clone();
        // (Walked on from the first tip where the loop comes to it
        // along the edge; else to it, before the edge.)
        let comes = (work.edges[between].ends[1] == first) != reversed;
        let walk = Walk::Edge {
            edge: made,
            reversed: work.edges[made].ends[0] != if comes { first } else { second },
        };
        lp.insert(if comes { s + 1 } else { s }, Use { walk, pcurve });
        return Some(made);
    }
    None
}

/// The flat face that closes the step between two blends round a kink
/// that each end in their own cut by the plane `plane`: around it the
/// edges `edges` of `work` (the first one's cut, the piece of the edge
/// between their other faces between the two tips, the second one's
/// cut), its outside towards `out`. Unnamed. `None` where the two cuts
/// cross, or are not laid in the plane so closely.
fn mitre_step(
    work: &Solid,
    plane: &NurbsSurface,
    edges: [usize; 3],
    out: Point3,
    within: f64,
) -> Option<Face> {
    let ((u0, u1), (v0, v1)) = plane.domain();
    let guess = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let mut lines = Vec::new();
    let mut tolerance = within;
    for e in edges {
        let it = &work.edges[e];
        let t = it.middle();
        let (seed, _) = workpiece_boolean::geometry::foot(plane, it.point(t), guess);
        let (line, off) =
            workpiece_boolean::geometry::pcurve(plane, &it.curve, it.range, (t, seed), within)?;
        if off > it.tolerance.max(within) * 16.0 {
            return None;
        }
        tolerance = tolerance.max(off);
        lines.push(Arc::new(line));
    }
    // Around: each edge on from where the one before came to.
    let [a, b] = work.edges[edges[0]].ends;
    let mut at = if work.edges[edges[1]].ends.contains(&b) {
        a
    } else {
        b
    };
    let mut border = Vec::new();
    for (e, line) in edges.into_iter().zip(lines) {
        let it = &work.edges[e];
        if !it.ends.contains(&at) {
            return None;
        }
        let reversed = it.ends[0] != at;
        at = it.ends[usize::from(!reversed)];
        border.push(Use {
            walk: Walk::Edge { edge: e, reversed },
            pcurve: line,
        });
    }
    if at != work.edges[edges[0]].ends[0] && at != work.edges[edges[0]].ends[1] {
        return None;
    }
    // (By points along it in the plane's (u, v): which way it goes
    // around, and that the cuts do not cross.)
    let mut around: Vec<Point2> = Vec::new();
    for step in &border {
        let Walk::Edge { edge, reversed } = step.walk else {
            return None;
        };
        let (t0, t1) = work.edges[edge].range;
        for i in 0..32 {
            let share = f64::from(i) / 32.0;
            let t = if reversed {
                t1 - (t1 - t0) * share
            } else {
                t0 + (t1 - t0) * share
            };
            around.push(step.pcurve.point_at(t));
        }
    }
    let n = around.len();
    let crosses = |a: Point2, b: Point2, c: Point2, d: Point2| {
        let side = |p: Point2, q: Point2, r: Point2| (q - p).perp_dot(r - p);
        side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
    };
    for i in 0..n {
        for j in i + 2..n {
            if (j + 1) % n == i {
                continue;
            }
            if crosses(
                around[i],
                around[(i + 1) % n],
                around[j],
                around[(j + 1) % n],
            ) {
                return None;
            }
        }
    }
    let area: f64 = (0..n)
        .map(|i| around[i].perp_dot(around[(i + 1) % n]))
        .sum();
    if area < 0.0 {
        border.reverse();
        for step in &mut border {
            if let Walk::Edge { reversed, .. } = &mut step.walk {
                *reversed = !*reversed;
            }
        }
    }
    let outward = plane.normal_at(guess).dot(out) > 0.0;
    Some(Face {
        surface: Arc::new(plane.clone()),
        outward,
        loops: vec![border],
        tolerance,
        name: None,
        also: Vec::new(),
        smooth: Vec::new(),
    })
}

/// Why [`blended_as`] made nothing, where that is known: what was said
/// last before it gave up.
type Why = std::cell::RefCell<Option<String>>;

/// Where each of the rounds `ks` of `found` that end together at
/// vertex `v` of `solid` (and seams between patches that go off from
/// it) ends, set back from the corner: by the round (as it is
/// numbered in `found`), where along its edge, and how far from the
/// corner that is. Of two rounds beside one face, whose rails there
/// would cross near the corner, the one whose edge that crossing takes
/// the less of ends half as far again past it, the other as far as it;
/// each at least half its radius back, and no more than nearly half its
/// edge. `None` where that cannot be: rounds not two to a face around
/// the corner, or an edge too short.
fn corner_setback(
    solid: &Solid,
    v: usize,
    found: &[(usize, Rolled)],
    ks: &[usize],
) -> Option<Vec<(usize, f64, f64)>> {
    // Each round's end here: the way along its edge away from the
    // corner, its rails and the faces they are on, and its radius.
    type End = (usize, Point3, [Point3; 2], [usize; 2], f64);
    let mut ends: Vec<End> = Vec::new();
    for &k in ks {
        let rolled = &found[k].1;
        let end = usize::from(rolled.vertices[0] != v);
        let t = if end == 0 {
            rolled.range.0
        } else {
            rolled.range.1
        };
        let station = rolled.station(t, None).ok()?;
        station.centre?;
        ends.push((
            end,
            rolled.away(end),
            station.rails,
            station.faces(rolled),
            station.radius,
        ));
    }
    let mut need = vec![0.0f64; ks.len()];
    // (And how far along its edge each comes to a crossing at all.)
    let mut reach = vec![0.0f64; ks.len()];
    let mut pairs = 0;
    for i in 0..ks.len() {
        for j in i + 1..ks.len() {
            for a in 0..2 {
                for b in 0..2 {
                    let (f, g) = (ends[i].3[a], ends[j].3[b]);
                    if f != g && !patched_round(solid, v, f, g) {
                        continue;
                    }
                    pairs += 1;
                    // Where the two rails, run on straight from the
                    // corner, come nearest: so far along each.
                    let (p, u) = (ends[i].2[a], ends[i].1);
                    let (q, w) = (ends[j].2[b], ends[j].1);
                    let d = q - p;
                    let (uu, uw, ww) = (u.dot(u), u.dot(w), w.dot(w));
                    let det = uw * uw - uu * ww;
                    if det.abs() <= 1e-12 {
                        continue;
                    }
                    let (du, dw) = (d.dot(u), d.dot(w));
                    let along_i = (-du * ww + uw * dw) / det;
                    let along_j = (uu * dw - uw * du) / det;
                    if along_i <= 0.0 || along_j <= 0.0 {
                        continue;
                    }
                    // (By how much of its edge it takes.)
                    let (li, lj) = (found[ks[i]].1.length, found[ks[j]].1.length);
                    let (ri, rj) = (along_i / li, along_j / lj);
                    if ri <= rj * (1.0 + 1e-3) {
                        need[i] = need[i].max(along_i);
                    }
                    if rj <= ri * (1.0 + 1e-3) {
                        need[j] = need[j].max(along_j);
                    }
                    reach[i] = reach[i].max(along_i);
                    reach[j] = reach[j].max(along_j);
                }
            }
        }
    }
    if pairs != ks.len() {
        return None;
    }
    let mut out = Vec::new();
    for (n, &k) in ks.iter().enumerate() {
        let rolled = &found[k].1;
        let most = rolled.length * 0.45;
        if need[n] * 1.05 > most {
            return None;
        }
        let far = if need[n] > 0.0 {
            need[n] * 1.5
        } else {
            reach[n]
        };
        let far = far.max(ends[n].4 * 0.5).min(most);
        out.push((k, rolled.inset(ends[n].0, far), far));
    }
    Some(out)
}

/// The seams between patches that go off from vertex `v` of `work`
/// across which the face `f` runs on into `g`, one after the other:
/// each, and the face beyond it. `None` where there are no such.
fn seam_path(work: &Solid, v: usize, f: usize, g: usize) -> Option<Vec<(usize, usize)>> {
    // (Each face reached, and the seam and face it was reached from.)
    let mut reached: Vec<(usize, Option<(usize, usize)>)> = vec![(f, None)];
    let mut i = 0;
    while i < reached.len() {
        let at = reached[i].0;
        if at == g {
            let mut path = Vec::new();
            let mut k = i;
            while let Some((seam, before)) = reached[k].1 {
                path.push((seam, reached[k].0));
                k = reached.iter().position(|r| r.0 == before)?;
            }
            path.reverse();
            return Some(path);
        }
        i += 1;
        for (e, edge) in work.edges.iter().enumerate() {
            if !edge.smooth || !edge.ends.contains(&v) {
                continue;
            }
            let faces = beside(work, e);
            if faces.len() == 2 && faces.contains(&at) {
                let next = if faces[0] == at { faces[1] } else { faces[0] };
                if !reached.iter().any(|r| r.0 == next) {
                    reached.push((next, Some((e, at))));
                }
            }
        }
    }
    None
}

/// The (u, v) of the point of the surface of `face` of `work` nearest
/// `p`, looked for from the nearest of its border's ends.
fn uv_in(work: &Solid, face: usize, p: Point3) -> Point2 {
    let it = &work.faces[face];
    let start = it
        .loops
        .iter()
        .flatten()
        .map(|step| step.pcurve.point_at(work.span(step).0))
        .min_by(|a, b| {
            let d = |uv: &Point2| it.surface.point_at(uv.x, uv.y).distance(p);
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(Point2::ZERO);
    workpiece_boolean::geometry::foot(&it.surface, p, start).0
}

/// A curve to lay into a face between two of its vertices, when all
/// else is laid: the face, the edge, its ends, and its line in the face
/// (or none: a line in a flat face).
type Gap = (usize, usize, [usize; 2], Option<Arc<Curve2>>);

/// A corner's patch where the rounds end set back from it: the patch,
/// the edges it has with the corner's faces (each to be laid into its
/// face between the two rails it joins), the edges that are gone (the
/// pieces of seams between the corner and the patch), and the faces
/// it changed.
struct SetBack {
    patch: Patch,
    gaps: Vec<Gap>,
    dead: Vec<usize>,
    touched: Vec<usize>,
}

/// Lays the patch that closes the corner at vertex `v` of `work`, where
/// the rounds of `found` end set back from it (`ends`: each, as it is
/// numbered in `found`, and where along its edge): their end sections,
/// and between each two of them beside one face a curve in that face
/// from the one's rail to the other's — across a seam between patches
/// that goes off from the corner, a curve in each, the seam parted
/// where they meet and its piece towards the corner gone. The patch is
/// filled over all of them, leaving each as the round or the face
/// beside it does.
fn setback_at(
    work: &mut Solid,
    id: &str,
    v: usize,
    found: &[(usize, Rolled)],
    ends: &[(usize, f64)],
    tol: f64,
) -> Option<SetBack> {
    let mut feet: Vec<(Point3, usize)> = Vec::new();
    let mut sides: Vec<(usize, [usize; 2])> = Vec::new();
    // Each foot: the round (as numbered in `ends`), its vertex, and the
    // face it is on.
    let mut at: Vec<(usize, usize, usize)> = Vec::new();
    // Each end section, its ball's centre, and the way to the corner.
    let mut arcs: Vec<(usize, Point3, Point3)> = Vec::new();
    // (And the way along each round's edge, away from the corner.)
    let mut ways: Vec<Point3> = Vec::new();
    for (n, &(k, t)) in ends.iter().enumerate() {
        let rolled = &found[k].1;
        let station = rolled.station(t, None).ok()?;
        let centre = station.centre?;
        let side = round_side(work, &mut feet, rolled, t, tol)?;
        let faces = station.faces(rolled);
        for (&foot, &face) in side.1.iter().zip(&faces) {
            at.push((n, foot, face));
        }
        let end = usize::from(rolled.vertices[0] != v);
        ways.push(rolled.away(end));
        arcs.push((side.0, centre, -rolled.away(end)));
        sides.push(side);
    }
    if feet.len() != at.len() {
        return None;
    }
    // Each foot with the foot of another round beside the same face, or
    // a face one surface with it but for seams from the corner.
    let mut partner: Vec<Option<usize>> = vec![None; at.len()];
    for same in [true, false] {
        for i in 0..at.len() {
            if partner[i].is_some() {
                continue;
            }
            let j = (0..at.len()).find(|&j| {
                at[j].0 != at[i].0
                    && partner[j].is_none()
                    && if same {
                        at[j].2 == at[i].2
                    } else {
                        patched_round(work, v, at[i].2, at[j].2)
                    }
            });
            if let Some(j) = j {
                partner[i] = Some(j);
                partner[j] = Some(i);
            }
        }
    }
    if partner.iter().any(Option::is_none) {
        return None;
    }
    let mut gaps = Vec::new();
    let mut dead = Vec::new();
    let mut touched = Vec::new();
    // A curve in `face` from the vertex `a` to `b`: in its (u, v), from
    // theirs straight, or bent towards the place `via`.
    let gap = |work: &mut Solid,
               face: usize,
               a: usize,
               b: usize,
               via: Option<Point3>|
     -> Option<(usize, Arc<Curve2>)> {
        let (pa, pb) = (work.vertices[a].point, work.vertices[b].point);
        let (ua, ub) = (uv_in(work, face, pa), uv_in(work, face, pb));
        let line = match via {
            Some(c) => Curve2::new(
                2,
                vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
                vec![ua, uv_in(work, face, c), ub],
                None,
            )
            .ok()?,
            None => Curve2::line(ua, ub).ok()?,
        };
        let surface = work.faces[face].surface.clone();
        let mut section = |share: f64| -> anyhow::Result<Vec<crate::fit::H>> {
            let uv = line.point_at(share);
            let p = surface.point_at(uv.x, uv.y);
            Ok(vec![[p.x, p.y, p.z, 1.0]])
        };
        let apart = |_: f64, truth: &[crate::fit::H], fitted: &[crate::fit::H]| {
            crate::fit::point(&fitted[0]).distance(crate::fit::point(&truth[0]))
        };
        let how = crate::fit::How {
            degree: 3,
            range: (0.0, 1.0),
            looked: &[0.21, 0.5, 0.79],
            apart: &apart,
            within: tol,
            passes: 14,
            most: 160,
            kinks: false,
            settles: false,
        };
        let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let made = crate::fit::sections(&how, knots, &mut section).ok()?;
        let points = made.control.iter().map(|c| crate::fit::point(&c[0]));
        let curve = Curve3::new(3, made.knots.clone(), points.collect(), None).ok()?;
        let strays = [0.0, 1.0]
            .map(|s| {
                let uv = line.point_at(s);
                surface
                    .point_at(uv.x, uv.y)
                    .distance(if s == 0.0 { pa } else { pb })
            })
            .into_iter()
            .fold(made.off, f64::max);
        work.edges.push(Edge {
            curve: Arc::new(curve),
            range: (0.0, 1.0),
            ends: [a, b],
            tolerance: tol.max(strays * 2.0),
            name: None,
            also: Vec::new(),
            smooth: false,
        });
        Some((work.edges.len() - 1, Arc::new(line)))
    };
    // (Each curve laid in a face: its edge, the face, its line in the
    // face, and whether the face walks it as its curve runs.)
    let mut lines: Vec<(usize, usize, Arc<Curve2>, bool)> = Vec::new();
    // (And the two rounds, as numbered in `ends`, each curve is between.)
    let mut between: Vec<(usize, [usize; 2])> = Vec::new();
    // Whether the face `face` walks its border into the corner along
    // the edge `edge`.
    let arrives = |work: &Solid, face: usize, edge: usize| -> Option<bool> {
        work.faces[face]
            .loops
            .iter()
            .flatten()
            .find_map(|step| match step.walk {
                Walk::Edge { edge: e, .. } if e == edge => Some(work.ends(step).1 == v),
                _ => None,
            })
    };
    for i in 0..at.len() {
        let j = partner[i]?;
        if j < i {
            continue;
        }
        let ((ni, a, f), (nj, b, g)) = (at[i], at[j]);
        // (The faces walk the curves from the round whose edge they
        // come into the corner along to the other's.)
        let (ei, ej) = (found[ends[ni].0].0, found[ends[nj].0].0);
        let forward = arrives(work, f, ei).or_else(|| arrives(work, g, ej).map(|x| !x))?;
        let (pa, pb) = (work.vertices[a].point, work.vertices[b].point);
        // (Where the two rails, run on towards the corner, cross behind
        // both ends — a face that goes around the corner — the curve
        // bends towards where they cross; else it goes straight across.)
        let via = {
            let (u, w) = (-ways[ni], -ways[nj]);
            let d = pb - pa;
            let (uu, uw, ww) = (u.dot(u), u.dot(w), w.dot(w));
            let det = uw * uw - uu * ww;
            let (du, dw) = (d.dot(u), d.dot(w));
            let (s0, s1) = ((-du * ww + uw * dw) / det, (uu * dw - uw * du) / det);
            let c = pa + u * s0;
            (det.abs() > 1e-12
                && s0 > 0.0
                && s1 > 0.0
                && c.distance(pb + w * s1) <= pa.distance(pb))
            .then_some(c)
        };
        // (The curve from `from` to `to` of the way along: its middle
        // control place, where it is bent.)
        let piece = |from: f64, to: f64| {
            via.map(|c| {
                let (x, y) = (1.0 - from, 1.0 - to);
                pa * (x * y) + c * (x * to + from * y) + pb * (from * to)
            })
        };
        let path = |share: f64| match via {
            Some(c) => {
                let x = 1.0 - share;
                pa * (x * x) + c * (2.0 * x * share) + pb * (share * share)
            }
            None => pa + (pb - pa) * share,
        };
        if f == g {
            let (e, line) = gap(work, f, a, b, via)?;
            gaps.push((f, e, [a, b], Some(line.clone())));
            lines.push((e, f, line, forward));
            between.push((e, [ni, nj]));
            continue;
        }
        // The seams between the two faces that go off from the corner,
        // from the one's to the other's, and where on each the curve
        // crosses it: parted there, its piece towards the corner gone.
        let mut crossings: Vec<(f64, usize, usize)> = Vec::new();
        for (seam, next) in seam_path(work, v, f, g)? {
            let it = work.edges[seam].clone();
            // (How near the seam at `t` comes to the curve, and where
            // along that it is.)
            let nearest = |t: f64| {
                let p = it.point(t);
                let mut best = (0.0, f64::INFINITY);
                for m in 0..=64 {
                    let share = f64::from(m) / 64.0;
                    let d = p.distance(path(share));
                    if d < best.1 {
                        best = (share, d);
                    }
                }
                let (mut x0, mut x1) = (
                    (best.0 - 1.0 / 64.0).max(0.0),
                    (best.0 + 1.0 / 64.0).min(1.0),
                );
                for _ in 0..40 {
                    let (m0, m1) = (x0 + (x1 - x0) / 3.0, x1 - (x1 - x0) / 3.0);
                    if p.distance(path(m0)) < p.distance(path(m1)) {
                        x1 = m1;
                    } else {
                        x0 = m0;
                    }
                }
                let share = (x0 + x1) / 2.0;
                (share, p.distance(path(share)))
            };
            const N: usize = 256;
            let (lo, hi) = it.range;
            let mut best = (lo, f64::INFINITY);
            for m in 0..=N {
                let t = lo + (hi - lo) * m as f64 / N as f64;
                let off = nearest(t).1;
                if off < best.1 {
                    best = (t, off);
                }
            }
            let step = (hi - lo) / N as f64;
            let (mut x0, mut x1) = ((best.0 - step).max(lo), (best.0 + step).min(hi));
            for _ in 0..60 {
                let (m0, m1) = (x0 + (x1 - x0) / 3.0, x1 - (x1 - x0) / 3.0);
                if nearest(m0).1 < nearest(m1).1 {
                    x1 = m1;
                } else {
                    x0 = m0;
                }
            }
            let t = (x0 + x1) / 2.0;
            let slack = (hi - lo) * 1e-6;
            if t <= lo + slack || t >= hi - slack {
                return None;
            }
            let share = nearest(t).0;
            work.vertices.push(Vertex {
                point: it.point(t),
                tolerance: it.tolerance.max(tol * 4.0),
                name: None,
            });
            let x = work.vertices.len() - 1;
            let made = part(work, seam, t, x);
            let towards = if work.edges[seam].ends[0] == v {
                seam
            } else {
                made
            };
            for face in beside(work, towards) {
                for lp in &mut work.faces[face].loops {
                    lp.retain(
                        |step| !matches!(step.walk, Walk::Edge { edge, .. } if edge == towards),
                    );
                }
                touched.push(face);
            }
            dead.push(towards);
            crossings.push((share, x, next));
        }
        // (In the order the curve crosses them.)
        if crossings.windows(2).any(|w| w[1].0 <= w[0].0) {
            return None;
        }
        let (mut from, mut x, mut face) = (0.0, a, f);
        crossings.push((1.0, b, g));
        for (to, y, next) in crossings {
            let (e, line) = gap(work, face, x, y, piece(from, to))?;
            gaps.push((face, e, [x, y], Some(line.clone())));
            lines.push((e, face, line, forward));
            between.push((e, [ni, nj]));
            (from, x, face) = (to, y, next);
        }
    }
    // How the patch leaves each side: as the round there goes on
    // towards the corner, or the face there.
    type Leaving = Box<dyn Fn(f64) -> crate::fill::Across>;
    let mut leaving: Vec<(usize, Leaving)> = Vec::new();
    for &(e, centre, towards) in &arcs {
        let curve = work.edges[e].curve.clone();
        leaving.push((
            e,
            Box::new(move |u: f64| {
                let (p, d) = curve.derivative_at(u);
                let normal = (p - centre).normalize_or_zero();
                let mut away = normal.cross(d).normalize_or_zero();
                if away.dot(towards) < 0.0 {
                    away = -away;
                }
                crate::fill::Across {
                    away,
                    normal,
                    bend: 0.0,
                }
            }),
        ));
    }
    for (e, face, line, forward) in &lines {
        let curve = work.edges[*e].curve.clone();
        let surface = work.faces[*face].surface.clone();
        let line = line.clone();
        // (The face is on the left of the way it walks the curve, its
        // surface's normal up: the patch on the right.)
        let sign = if *forward { 1.0 } else { -1.0 };
        leaving.push((
            *e,
            Box::new(move |s: f64| {
                let uv = line.point_at(s);
                let (_, du, dv) = surface.derivatives_at(uv.x, uv.y);
                let normal = du.cross(dv).normalize_or_zero();
                let d = curve.derivative_at(s).1;
                let away = d.cross(normal).normalize_or_zero() * sign;
                crate::fill::Across {
                    away,
                    normal,
                    bend: 0.0,
                }
            }),
        ));
    }
    // The patch is filled over four sides: the curves between the two
    // rounds of a kind (or, of three alike, the longest way between
    // two), the end of each of those two, and the rest — the curves on
    // to the third round from each, and its end — as one side. Each
    // side of more than one curve is fitted as one; the patch's edges
    // are the curves themselves.
    // (Each curve with its ends, in turn around the hole.)
    let ends_of = |e: usize| work.edges[e].ends;
    let mut ring: Vec<(usize, bool)> = vec![(leaving[0].0, false)];
    while ring.len() < leaving.len() {
        let &(last, back) = ring.last()?;
        let at = ends_of(last)[usize::from(!back)];
        let next = leaving
            .iter()
            .map(|l| l.0)
            .find(|&e| !ring.iter().any(|r| r.0 == e) && ends_of(e).contains(&at))?;
        ring.push((next, ends_of(next)[0] != at));
    }
    let (first, back) = ring[0];
    let (last, last_back) = *ring.last()?;
    if ends_of(last)[usize::from(!last_back)] != ends_of(first)[usize::from(back)] {
        return None;
    }
    let round_of = |e: usize| arcs.iter().position(|a| a.0 == e);
    let pair_of = |e: usize| between.iter().find(|b| b.0 == e).map(|b| b.1);
    // (Turned so that it starts with the first curve of the top.)
    let convex = |n: usize| found[ends[n].0].1.convex;
    let length = |e: usize| {
        let it = &work.edges[e];
        (0..16)
            .map(|i| {
                let t = |i: usize| it.range.0 + (it.range.1 - it.range.0) * i as f64 / 16.0;
                it.point(t(i)).distance(it.point(t(i + 1)))
            })
            .sum::<f64>()
    };
    let chains: Vec<(usize, [usize; 2], f64)> = (0..ring.len())
        .filter(|&i| {
            let before = ring[(i + ring.len() - 1) % ring.len()].0;
            pair_of(ring[i].0).is_some() && round_of(before).is_some()
        })
        .map(|i| {
            let pair = pair_of(ring[i].0).expect("a curve between two");
            let long: f64 = (0..ring.len())
                .map(|k| ring[(i + k) % ring.len()].0)
                .take_while(|&e| pair_of(e).is_some())
                .map(length)
                .sum();
            (i, pair, long)
        })
        .collect();
    let alike = |pair: [usize; 2]| {
        convex(pair[0]) == convex(pair[1])
            && (0..ends.len()).any(|n| !pair.contains(&n) && convex(n) != convex(pair[0]))
    };
    let top = chains
        .iter()
        .find(|c| alike(c.1))
        .or_else(|| chains.iter().max_by(|a, b| a.2.total_cmp(&b.2)))?
        .0;
    let ring: Vec<(usize, bool)> = (0..ring.len())
        .map(|k| ring[(top + k) % ring.len()])
        .collect();
    // The four sides: runs of the ring.
    let tops = ring.iter().take_while(|r| pair_of(r.0).is_some()).count();
    if tops == 0 || tops + 2 > ring.len() - 1 {
        return None;
    }
    let runs: [Vec<(usize, bool)>; 4] = [
        ring[..tops].to_vec(),
        ring[tops..tops + 1].to_vec(),
        ring[tops + 1..ring.len() - 1].to_vec(),
        ring[ring.len() - 1..].to_vec(),
    ];
    if round_of(runs[1][0].0).is_none() || round_of(runs[3][0].0).is_none() {
        return None;
    }
    let by = |e: usize| leaving.iter().find(|l| l.0 == e).map(|l| l.1.as_ref());
    // Each side: its curve (each of more than one curve fitted through
    // them, the k-th over k to k + 1 of its parameter), its range, and
    // how the patch leaves it there.
    let mut curves: Vec<(Arc<Curve3>, (f64, f64))> = Vec::new();
    let mut across: Vec<Box<dyn Fn(f64) -> crate::fill::Across + '_>> = Vec::new();
    // (Where each curve of a side of more than one is along it.)
    let mut spans: Vec<Vec<f64>> = Vec::new();
    for run in &runs {
        if let [(e, false)] = run[..] {
            curves.push((work.edges[e].curve.clone(), work.edges[e].range));
            let by = by(e)?;
            across.push(Box::new(by));
            spans.push(Vec::new());
            continue;
        }
        // (Each curve over as much of the side's parameter as it is
        // long, so that the side goes on evenly from one to the next;
        // and where along which curve the side's parameter `s` is.)
        let mut breaks = vec![0.0];
        for &(e, _) in run {
            breaks.push(breaks.last()? + length(e));
        }
        let which = |s: f64| {
            (0..run.len())
                .find(|&k| s <= breaks[k + 1])
                .unwrap_or(run.len() - 1)
        };
        let place = |s: f64| -> Option<(usize, f64)> {
            let k = which(s);
            let (e, back) = run[k];
            let (a, b) = work.edges[e].range;
            let f = ((s - breaks[k]) / (breaks[k + 1] - breaks[k])).clamp(0.0, 1.0);
            Some((
                e,
                if back {
                    b - (b - a) * f
                } else {
                    a + (b - a) * f
                },
            ))
        };
        let m = *breaks.last()?;
        let mut section = |s: f64| -> anyhow::Result<Vec<crate::fit::H>> {
            let (e, t) = anyhow::Context::context(place(s), "on the side")?;
            let p = work.edges[e].point(t);
            Ok(vec![[p.x, p.y, p.z, 1.0]])
        };
        let apart = |_: f64, truth: &[crate::fit::H], fitted: &[crate::fit::H]| {
            crate::fit::point(&fitted[0]).distance(crate::fit::point(&truth[0]))
        };
        let how = crate::fit::How {
            degree: 3,
            range: (0.0, m),
            looked: &[0.21, 0.5, 0.79],
            apart: &apart,
            within: tol,
            passes: 14,
            most: 400,
            kinks: false,
            settles: true,
        };
        let mut knots = vec![0.0; 4];
        for &at in &breaks[1..run.len()] {
            knots.extend([at; 3]);
        }
        knots.extend([m; 4]);
        let made = crate::fit::sections(&how, knots, &mut section).ok()?;
        let points = made.control.iter().map(|c| crate::fit::point(&c[0]));
        curves.push((
            Arc::new(Curve3::new(3, made.knots.clone(), points.collect(), None).ok()?),
            (0.0, m),
        ));
        type Piece<'a> = (usize, bool, &'a dyn Fn(f64) -> crate::fill::Across);
        let pieces: Vec<Piece<'_>> = run
            .iter()
            .map(|&(e, back)| Some((e, back, by(e)?)))
            .collect::<Option<_>>()?;
        let ranges: Vec<(f64, f64)> = run.iter().map(|r| work.edges[r.0].range).collect();
        let cuts = breaks.clone();
        across.push(Box::new(move |s: f64| {
            let k = (0..pieces.len())
                .find(|&k| s <= cuts[k + 1])
                .unwrap_or(pieces.len() - 1);
            let (_, back, by) = pieces[k];
            let (a, b) = ranges[k];
            let f = ((s - cuts[k]) / (cuts[k + 1] - cuts[k])).clamp(0.0, 1.0);
            by(if back {
                b - (b - a) * f
            } else {
                a + (b - a) * f
            })
        }));
        spans.push(breaks);
    }
    let around: Vec<crate::fill::Side<'_>> = (0..4)
        .map(|k| crate::fill::Side {
            curve: curves[k].0.clone(),
            range: curves[k].1,
            across: Some((across[k].as_ref(), false)),
            name: None,
        })
        .collect();
    let sheet = crate::fill::filled_over(&around, "corner").ok()?;
    drop(around);
    let filled = sheet.faces.first()?;
    let mut border = Vec::new();
    for step in filled.loops.first()? {
        let Walk::Edge { edge, reversed } = step.walk else {
            return None;
        };
        let theirs = &sheet.edges[edge];
        let k = (0..4).find(|&k| Arc::ptr_eq(&curves[k].0, &theirs.curve))?;
        // Each curve of the side, along its piece of the side's line.
        let run = &runs[k];
        let order: Vec<usize> = if reversed {
            (0..run.len()).rev().collect()
        } else {
            (0..run.len()).collect()
        };
        for i in order {
            let (e, back) = run[i];
            let it = &work.edges[e];
            let (a, b) = it.range;
            let (s0, s1) = if run.len() == 1 && !back {
                (a, b)
            } else if back {
                (spans[k][i + 1], spans[k][i])
            } else {
                (spans[k][i], spans[k][i + 1])
            };
            let pcurve = Curve2::new(
                1,
                vec![a, a, b, b],
                vec![step.pcurve.point_at(s0), step.pcurve.point_at(s1)],
                None,
            )
            .ok()?;
            work.edges[e].tolerance = work.edges[e].tolerance.max(theirs.tolerance);
            border.push(Use {
                walk: Walk::Edge {
                    edge: e,
                    reversed: reversed != back,
                },
                pcurve: Arc::new(pcurve),
            });
        }
    }
    // (Going around with its surface's normal up.)
    let mut ring = Vec::new();
    for step in &border {
        let Walk::Edge { edge, reversed } = step.walk else {
            return None;
        };
        let (a, b) = work.edges[edge].range;
        for k in 0..16 {
            let f = f64::from(k) / 16.0;
            let f = if reversed { 1.0 - f } else { f };
            ring.push(step.pcurve.point_at(a + (b - a) * f));
        }
    }
    let area: f64 = (0..ring.len())
        .map(|i| ring[i].perp_dot(ring[(i + 1) % ring.len()]))
        .sum();
    if area < 0.0 {
        border.reverse();
        for step in &mut border {
            if let Walk::Edge { reversed, .. } = &mut step.walk {
                *reversed = !*reversed;
            }
        }
    }
    // Its outside the way the faces' it leaves are: at each of its
    // sides, where it leaves the face there as that does.
    let mut facing = 0.0;
    for (e, face, _, _) in &lines {
        let t = work.edges[*e].middle();
        let p = work.edges[*e].point(t);
        let step = border
            .iter()
            .find(|step| matches!(step.walk, Walk::Edge { edge, .. } if edge == *e))?;
        let mine = filled.surface.normal_at(step.pcurve.point_at(t));
        let like = &work.faces[*face];
        let theirs = like.surface.normal_at(uv_in(work, *face, p));
        let theirs = if like.outward { theirs } else { -theirs };
        facing += mine.dot(theirs).signum();
    }
    if facing == 0.0 || !facing.is_finite() {
        return None;
    }
    work.faces.push(Face {
        surface: filled.surface.clone(),
        outward: facing > 0.0,
        loops: vec![border],
        tolerance: filled.tolerance.max(tol),
        name: Some(format!("{id}/v{v}/corner")),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    Some(SetBack {
        patch: Patch {
            radius: 0.0,
            feet,
            sides,
        },
        gaps,
        dead,
        touched,
    })
}

/// Says `why` (into `said`) and makes nothing: where [`blended_as`]
/// gives up for a reason the one who asked for the blend can act on.
fn refused<T>(said: &Why, why: String) -> Option<T> {
    *said.borrow_mut() = Some(why);
    None
}

/// A place as a blend's refusal tells it.
fn place(p: Point3) -> String {
    format!("({:.3}, {:.3}, {:.3})", p.x, p.y, p.z)
}

/// `solid` with the edges of `found` blended, each with its own tool's
/// blend face (named as the tools of `id` are; the new edges have no
/// names of their own, as those a tool leaves have none), if every one
/// of them can be made where it is (`size` is how large the body is).
/// Else an error that says why, where that is known.
pub(crate) fn blended(
    solid: &Solid,
    id: &str,
    found: &[(usize, Rolled)],
    shape: &crate::blend::Shape,
    (corners, turns): (bool, bool),
    (margin, size): (f64, f64),
) -> anyhow::Result<Solid> {
    // Each blend ending in its own section, where the faces its edge
    // ends on hold that; else made on past its ends and ended where it
    // meets them.
    // (On blends of its own: what is found out of an end here — that
    // a round fades out there — is not to be known to the tools, which
    // find it for themselves where they come to it.)
    let fresh = || found.to_vec();
    let how = (corners, turns);
    let (own, past) = (Why::default(), Why::default());
    if let Some(made) = blended_as(solid, id, &fresh(), shape, how, (margin, size), false, &own) {
        return Ok(made);
    }
    if let Some(made) = blended_as(solid, id, &fresh(), shape, how, (margin, size), true, &past) {
        return Ok(made);
    }
    // (Or with their edges run on straight past their ends, where the
    // blends are made on past them: an edge that turns, run on as it
    // turns, can curl round, and the ball rolled on along it off the
    // faces.)
    let straight: Vec<(usize, Rolled)> = found
        .iter()
        .map(|(e, rolled)| (*e, rolled.edge_straight().unwrap_or_else(|| rolled.clone())))
        .collect();
    if found.iter().any(|(_, rolled)| !rolled.closed)
        && let Some(made) = blended_as(
            solid,
            id,
            &straight,
            shape,
            how,
            (margin, size),
            true,
            &Why::default(),
        )
    {
        return Ok(made);
    }
    // (Or rolled on, past an end where another ends too, over seams
    // between patches that bend apart a little there, onto the patches
    // beyond: two blends that run on past their ends into each other,
    // each against the face beside it run on past its own piece, rest
    // on different surfaces there and do not meet.)
    let shared_end = |k: usize, end: usize| {
        let v = found[k].1.vertices[end];
        (0..found.len()).any(|n| n != k && found[n].1.vertices.contains(&v))
    };
    let bent: Vec<Option<Rolled>> = (0..found.len())
        .map(|k| {
            found[k]
                .1
                .over_bent(solid, [shared_end(k, 0), shared_end(k, 1)])
        })
        .collect();
    let any_bent = bent.iter().any(Option::is_some);
    if any_bent {
        let bent: Vec<(usize, Rolled)> = found
            .iter()
            .zip(bent)
            .map(|((e, rolled), bent)| (*e, bent.unwrap_or_else(|| rolled.clone())))
            .collect();
        // (With their edges run on straight past their ends too, as
        // above.)
        let straight: Vec<(usize, Rolled)> = bent
            .iter()
            .map(|(e, rolled)| (*e, rolled.edge_straight().unwrap_or_else(|| rolled.clone())))
            .collect();
        for bent in [bent, straight] {
            if let Some(made) = blended_as(
                solid,
                id,
                &bent,
                shape,
                how,
                (margin, size),
                true,
                &Why::default(),
            ) {
                return Ok(made);
            }
        }
    }
    // (Or each corner where two of them end together as the two there
    // are made alone: rolled on over seams that bend apart there or
    // not, their edges run on straight past it or as they go on. One
    // corner takes the one, another the other.)
    let corners_of: Vec<usize> = {
        let mut at: Vec<usize> = found
            .iter()
            .flat_map(|(_, rolled)| rolled.vertices)
            .filter(|&v| {
                found
                    .iter()
                    .filter(|(_, r)| r.vertices.contains(&v))
                    .count()
                    == 2
            })
            .collect();
        at.sort_unstable();
        at.dedup();
        at
    };
    // (Of those of `of`, each made at each corner as `how_at` says:
    // rolled on over seams that bend apart there, its edge run on
    // straight. None where they are to be rolled on so somewhere but
    // none has such seams there.)
    let varied =
        |of: &[usize], how_at: &dyn Fn(usize) -> (bool, bool)| -> Option<Vec<(usize, Rolled)>> {
            let (mut wants, mut bends) = (false, false);
            let out = of
                .iter()
                .map(|&k| {
                    let (e, rolled) = &found[k];
                    let mut at = rolled.vertices.map(how_at);
                    // (An end where no other ends is run on as the other
                    // end is: straight or as it goes on.)
                    for end in 0..2 {
                        let v = rolled.vertices[end];
                        if !found
                            .iter()
                            .enumerate()
                            .any(|(n, (_, r))| n != k && r.vertices.contains(&v))
                        {
                            at[end] = (false, at[1 - end].1);
                        }
                    }
                    wants |= at.iter().any(|h| h.0);
                    let bent = rolled.over_bent(solid, at.map(|h| h.0));
                    bends |= bent.is_some();
                    let bent = bent.unwrap_or_else(|| rolled.clone());
                    let straight = if at.iter().any(|h| h.1) {
                        bent.edge_straight_at(at.map(|h| h.1))
                    } else {
                        None
                    };
                    (*e, straight.unwrap_or(bent))
                })
                .collect();
            (!wants || bends).then_some(out)
        };
    if corners_of.len() > 1 && !found.iter().any(|(_, rolled)| rolled.closed) {
        const WAYS: [(bool, bool); 4] =
            [(false, false), (false, true), (true, false), (true, true)];
        let mut ways: std::collections::BTreeMap<usize, (bool, bool)> = Default::default();
        for &v in &corners_of {
            let pair: Vec<usize> = (0..found.len())
                .filter(|&k| found[k].1.vertices.contains(&v))
                .collect();
            let way = WAYS.into_iter().find(|&way| {
                varied(&pair, &|_| way).is_some_and(|pair| {
                    blended_as(
                        solid,
                        id,
                        &pair,
                        shape,
                        how,
                        (margin, size),
                        true,
                        &Why::default(),
                    )
                    .is_some()
                })
            });
            match way {
                Some(way) => {
                    ways.insert(v, way);
                }
                None => break,
            }
        }
        let alike = ways.values().all(|w| *w == ways[&corners_of[0]]);
        if ways.len() == corners_of.len()
            && !alike
            && let Some(varied) = varied(&(0..found.len()).collect::<Vec<_>>(), &|u| {
                ways.get(&u).copied().unwrap_or((false, false))
            })
            && let Some(made) = blended_as(
                solid,
                id,
                &varied,
                shape,
                how,
                (margin, size),
                true,
                &Why::default(),
            )
        {
            return Ok(made);
        }
    }
    // (Or, where the ball cannot turn about the edge two rounds end at
    // from the one to the other — they do not come to it alike — the
    // two run on and cut each other off, as at a kink.)
    if turns
        && let Some(made) = blended_as(
            solid,
            id,
            &fresh(),
            shape,
            (corners, false),
            (margin, size),
            true,
            &Why::default(),
        )
    {
        return Ok(made);
    }
    // (What the second way, made on past the ends, came to is the
    // nearer: it is tried because the first could not end them.)
    match past.into_inner().or(own.into_inner()) {
        Some(why) => Err(anyhow::anyhow!(why)),
        None => Err(anyhow::anyhow!(
            "its faces cannot be joined up with the faces around it"
        )),
    }
}

/// [`blended`], the blends made on past their open ends if `on_past`:
/// what an end on a face that does not hold the blend's section takes.
/// Why it makes nothing, where that is known, is said into `why`.
#[allow(clippy::too_many_arguments)]
fn blended_as(
    solid: &Solid,
    id: &str,
    found: &[(usize, Rolled)],
    shape: &crate::blend::Shape,
    (corners, turns): (bool, bool),
    (margin, size): (f64, f64),
    on_past: bool,
    why: &Why,
) -> Option<Solid> {
    let tol = size * 1e-9;
    // Two of them that end together run on into each other there
    // (which is seen where they are made); three are closed by a
    // corner's patch.
    let ending = |v: usize| -> Vec<usize> {
        (0..found.len())
            .filter(|&k| found[k].1.vertices.contains(&v))
            .collect()
    };
    for (_, a) in found {
        if a.closed != (a.vertices[0] == a.vertices[1])
            || a.faces[0] == a.faces[1]
            || a.on.iter().any(Option::is_some)
        {
            return None;
        }
        for v in a.vertices {
            let n = ending(v).len();
            if n >= 2 && a.closed {
                return None;
            }
            // (Where more than two of them end together, every edge
            // there is one of them: the corner is theirs alone — but
            // for seams between patches that go off from it, which a
            // setback corner closes over.)
            let all = (0..solid.edges.len())
                .filter(|&e| {
                    let edge = &solid.edges[e];
                    edge.ends.contains(&v) && (!edge.smooth || found.iter().any(|f| f.0 == e))
                })
                .count();
            if n >= 3 && n != all {
                return None;
            }
        }
    }
    let blended: Vec<usize> = found.iter().map(|f| f.0).collect();
    // Where two of them run on into each other: the rails' ends there
    // (as the first of the two has them), the section between them,
    // and the middle of it.
    let mut joints: std::collections::BTreeMap<usize, ([usize; 2], usize, [Point3; 3])> =
        std::collections::BTreeMap::new();
    let poles = solid
        .faces
        .iter()
        .flat_map(|f| f.loops.iter().flatten())
        .filter_map(|step| match step.walk {
            Walk::Pole { vertex, .. } => Some(vertex),
            Walk::Edge { .. } => None,
        })
        .collect::<Vec<usize>>();
    // What closes each corner where three of them end together: a patch
    // (and how far short of the corner the rounds end at it), or — of
    // three that no patch closes — a flat face between the ends of
    // their rails.
    let mut kinds: std::collections::BTreeMap<usize, Corner> = std::collections::BTreeMap::new();
    let mut turn_corners: Vec<usize> = Vec::new();
    // (Corners a ball closes that is not an eighth of one: the ball,
    // and where along its edge each round there ends at it.)
    type Ball = (Point3, f64, Vec<(usize, f64)>);
    let mut balls: std::collections::BTreeMap<usize, Ball> = std::collections::BTreeMap::new();
    let mut ball_ends: std::collections::BTreeMap<(usize, usize), f64> =
        std::collections::BTreeMap::new();
    let mut ridges: std::collections::BTreeMap<usize, Ridge> = std::collections::BTreeMap::new();
    // (Corners the rounds end set back from: where along its edge each
    // ends.)
    let mut setbacks: std::collections::BTreeMap<usize, Vec<(usize, f64)>> = Default::default();
    for (_, a) in found {
        for v in a.vertices {
            if kinds.contains_key(&v) {
                continue;
            }
            if let &[i, j] = &ending(v)[..] {
                // Two of them, around a corner of the one face they
                // share, with one more edge there: a kink, unless the
                // one runs on smoothly into the other.
                let (a, b) = (&found[i].1, &found[j].1);
                let shared = a.faces.iter().filter(|f| b.faces.contains(f)).count();
                // (Or faces that are one surface but for seams between
                // patches that go off from the corner — a patch in the
                // corner between them, or a seam across it: those seams
                // are no edges of the corner.)
                let seamed = shared == 0
                    && a.faces
                        .iter()
                        .any(|&f| b.faces.iter().any(|&g| patched_round(solid, v, f, g)));
                let all = solid
                    .edges
                    .iter()
                    .filter(|e| e.ends.contains(&v) && !(seamed && e.smooth))
                    .count();
                let end = |r: &Rolled| usize::from(r.vertices[0] != v);
                let kinked = a.away(end(a)).dot(b.away(end(b))) > -1.0 + 1e-6;
                if seamed && all == 3 && kinked && !a.closed && !b.closed {
                    // (The two run on and cut each other off: no turn
                    // is laid over patches.)
                    kinds.insert(v, Corner::Kink);
                } else if shared == 1 && all == 3 && kinked && !a.closed && !b.closed {
                    // (Two rounds of outside edges: the ball turns about
                    // the edge between their other faces, from the one
                    // to the other — a face of its own, which both end
                    // at as at a patch, at the vertex itself.)
                    let round = matches!(
                        shape,
                        crate::blend::Shape::Fillet {
                            until: None,
                            section: crate::blend::Section::Circular,
                            ..
                        }
                    );
                    // (As the tools have it: where what is past the
                    // ends of the two is the same, and open to the ball.)
                    let alike = a.air[end(a)] == b.air[end(b)];
                    let open = a.convex != a.air[end(a)];
                    if turns && round && a.convex && b.convex && alike && open {
                        kinds.insert(v, Corner::Patch(0.0));
                        turn_corners.push(v);
                    } else {
                        kinds.insert(v, Corner::Kink);
                    }
                }
                continue;
            }
            if ending(v).len() < 3 {
                continue;
            }
            // (Where seams between patches go off from the corner, the
            // rounds end set back from it, a patch filled over between
            // them.)
            let seamed = solid
                .edges
                .iter()
                .enumerate()
                .any(|(e, edge)| edge.ends.contains(&v) && !blended.contains(&e));
            if seamed {
                if !corners {
                    return None;
                }
                let Some(ends) = corner_setback(solid, v, found, &ending(v)) else {
                    let at = place(solid.vertices[v].point);
                    return refused(why, format!("the corner at {at} cannot be set back"));
                };
                let most = ends.iter().map(|e| e.2).fold(0.0, f64::max);
                for &(k, t, _) in &ends {
                    ball_ends.insert((v, k), t);
                }
                setbacks.insert(v, ends.iter().map(|e| (e.0, e.1)).collect());
                kinds.insert(v, Corner::Patch(most));
                continue;
            }
            let kind = match crate::blend::patched(solid, v, found, shape, size) {
                _ if !corners => Corner::Mitre,
                Ok(Some(patch)) => Corner::Patch(patch.radius),
                // (Three outside rounds no patch of an eighth of a ball
                // closes — not square to each other, or not all along
                // straight edges: the ball that touches the three faces
                // there, if there is one; each round ends where its own
                // ball is that one.)
                Ok(None) => match corner_ball(solid, v, found, shape, size) {
                    Some((centre, radius, ends)) => {
                        for &(k, t) in &ends {
                            ball_ends.insert((v, k), t);
                        }
                        balls.insert(v, (centre, radius, ends));
                        Corner::Patch(radius)
                    }
                    None => match corner_ridge(solid, v, found, shape, size) {
                        // (Or the ridge the faces a radius in meet in.)
                        Some(ridge) => {
                            for &(k, _, t) in &ridge.ends {
                                ball_ends.insert((v, k), t);
                            }
                            let radius = ridge.radius;
                            ridges.insert(v, ridge);
                            Corner::Patch(radius)
                        }
                        None => Corner::Flat,
                    },
                },
                Err(e) => {
                    let at = place(solid.vertices[v].point);
                    return refused(why, format!("the corner at {at} cannot be closed: {e:#}"));
                }
            };
            kinds.insert(v, kind);
        }
    }
    let kind = |v: usize| kinds.get(&v).copied().unwrap_or(Corner::None);
    // Where a round fades out at an end of its edge, its ball rolling
    // on over the rim of one of its faces until it is nothing at the
    // end: the side whose face the ball stays on, where along the edge
    // the other rail reaches the rim, and the rim's point there.
    let mut fades: Vec<[Option<(usize, f64, Point3)>; 2]> = vec![[None, None]; found.len()];
    let mut square: Vec<[bool; 2]> = vec![[false; 2]; found.len()];
    for (k, (_, rolled)) in found.iter().enumerate() {
        for (end, fade) in fades[k].iter_mut().enumerate() {
            let v = rolled.vertices[end];
            if rolled.closed || kind(v) != Corner::None || ending(v).len() != 1 {
                continue;
            }
            let t = if end == 0 {
                rolled.range.0
            } else {
                rolled.range.1
            };
            // (As the edge's end is looked at for the tools: where no
            // blend is to be had at the end at all, it has to be that.)
            let over = match rolled.check_end(solid, end, margin) {
                Ok(Some(cut)) => {
                    // (Cut back square only because the faces go on
                    // smoothly past the end: it ends in its own last
                    // section there, and a wall across the edge.)
                    square[k][end] = cut.smooth && cut.over.is_none();
                    cut.over
                }
                Ok(None) => None,
                Err(_) if rolled.station(t, None).is_ok() => None,
                Err(e) => {
                    let at = place(solid.vertices[v].point);
                    return refused(why, format!("it cannot end at {at}: {e:#}"));
                }
            };
            let Some(over) = over else {
                match rolled.station(t, None) {
                    Ok(_) => continue,
                    Err(e) => {
                        let at = place(solid.vertices[v].point);
                        return refused(why, format!("it cannot end at {at}: {e:#}"));
                    }
                }
            };
            let (stay, from) = rolled.fades(end)?;
            *fade = Some((stay, from, over));
        }
    }
    // Where a blend comes to nothing at an end of its edge — both its
    // rails at the vertex there, as a round that shrinks to no radius
    // does: it ends in that point.
    let mut vanish: Vec<[bool; 2]> = vec![[false; 2]; found.len()];
    for (k, (_, rolled)) in found.iter().enumerate() {
        for (end, gone) in vanish[k].iter_mut().enumerate() {
            let v = rolled.vertices[end];
            if rolled.closed
                || kind(v) != Corner::None
                || ending(v).len() != 1
                || fades[k][end].is_some()
            {
                continue;
            }
            let t = if end == 0 {
                rolled.range.0
            } else {
                rolled.range.1
            };
            let at = solid.vertices[v].point;
            *gone = rolled
                .station(t, None)
                .is_ok_and(|s| s.rails.iter().all(|rail| rail.distance(at) <= tol * 16.0));
        }
    }
    // (The last place along the edge a blend has a section of its own,
    // towards an end: the end, or where its round starts to fade out.)
    let last = |k: usize, end: usize, at: f64| match fades[k][end] {
        Some((_, from, _)) => from,
        None => at,
    };
    // The tool of each blend (and whether it is made on past its
    // ends): made once, for the blend itself and for those that end
    // where they meet it.
    type Tooled = Option<std::rc::Rc<(Solid, bool, Option<Rolled>)>>;
    let tools: std::cell::RefCell<std::collections::BTreeMap<usize, Tooled>> = Default::default();
    let tool_for = |k: usize| -> Tooled {
        let rolled = &found[k].1;
        let name = format!("{id}/e{k}");
        let at_end = |end: usize| match kind(rolled.vertices[end]) {
            Corner::Patch(_) if ball_ends.contains_key(&(rolled.vertices[end], k)) => {
                ball_ends[&(rolled.vertices[end], k)]
            }
            Corner::Patch(radius) => rolled.inset(end, radius),
            _ if end == 0 => rolled.range.0,
            _ => rolled.range.1,
        };
        let (t0, t1) = (last(k, 0, at_end(0)), last(k, 1, at_end(1)));
        let station = |t: f64| match rolled.station(t, None) {
            Ok(station) => Some(station),
            Err(e) => {
                let at = place(rolled.point_at(t));
                refused(why, format!("it cannot be made at {at}: {e:#}"))
            }
        };
        let stations = [station(t0)?, station(t1)?];
        let middle = station((t0 + t1) / 2.0)?;
        // Where an end may be on a face that does not hold the blend's
        // section there, the blend is made a little on past it, to be
        // ended where it meets that face: as far on as it reaches from
        // its edge, and that again.
        let far = [&stations[0], &middle, &stations[1]]
            .iter()
            .flat_map(|s| (0..2).map(|j| s.rails[j].distance(s.at)))
            .fold(0.0, f64::max);
        let open = |end: usize| {
            on_past
                && !rolled.closed
                && fades[k][end].is_none()
                && !vanish[k][end]
                && match kind(rolled.vertices[end]) {
                    Corner::None => ending(rolled.vertices[end]).len() == 1,
                    Corner::Patch(_) => false,
                    Corner::Flat | Corner::Mitre | Corner::Kink => true,
                }
        };
        // (And as much farther as the faces there lean away from the
        // blend's last section: a rail a way off the edge meets a face
        // that slants that much later than the edge does. Not a face
        // that runs on smoothly from one of the blend's own there: the
        // rail runs on into it, and meets it nowhere.)
        let leans = |end: usize| -> f64 {
            let (v, station) = (rolled.vertices[end], &stations[end]);
            let corner = solid.vertices[v].point;
            let normal_at = |f: usize| crate::roll::face_foot(solid, f, corner).1;
            let own = rolled.faces.map(normal_at);
            // (Nor one it runs on into across seams of one smooth
            // surface, however nearly the two share a tangent plane.)
            let sheet = sheet_at(solid, v, &rolled.faces);
            let mut most = 0.0_f64;
            for (f, face) in solid.faces.iter().enumerate() {
                let here = face.loops.iter().flatten().any(|step| {
                    let (a, b) = solid.ends(step);
                    a == v || b == v
                });
                if sheet.contains(&f) || !here {
                    continue;
                }
                let n = normal_at(f);
                if own.iter().any(|m| n.cross(*m).length() <= 1e-6) {
                    continue;
                }
                let ((u0, u1), (v0, v1)) = face.surface.domain();
                let middle = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
                let (uv, _) = workpiece_boolean::geometry::foot(&face.surface, station.at, middle);
                let normal = face.surface.normal_at(uv);
                let across = station.along.dot(normal).abs().max(0.05);
                for rail in station.rails {
                    most = most.max((rail - station.at).dot(normal).abs() / across);
                }
            }
            most
        };
        // (A tool rolled on past an end keeps beside the edge run on
        // there, as far off it as its rails are at the end: where the
        // faces run on curl away from the edge so that the ball rolls
        // off with them, it is not this blend's.)
        let beside_edge = |tool: anyhow::Result<Solid>| -> anyhow::Result<Solid> {
            let Ok(tool) = tool else {
                return tool;
            };
            let near_edge = |p: Point3| -> f64 {
                let (r0, r1) = rolled.range;
                let mut least = (0..=64)
                    .map(|i| {
                        rolled
                            .point_at(r0 + (r1 - r0) * f64::from(i) / 64.0)
                            .distance(p)
                    })
                    .fold(f64::INFINITY, f64::min);
                for end in 0..2 {
                    let base = rolled.point_at(if end == 0 { r0 } else { r1 });
                    let out = -rolled.away(end);
                    let s = (p - base).dot(out);
                    if s > 0.0 {
                        least = least.min((p - base - out * s).length());
                    }
                }
                least
            };
            let rails = (0..2).map(|j| format!("{name}/along/v{j}"));
            for rail in rails {
                for edge in tool
                    .edges
                    .iter()
                    .filter(|e| e.name.as_deref() == Some(&rail))
                {
                    for t in [edge.range.0, edge.range.1] {
                        if near_edge(edge.point(t)) > far * 1.25 + margin {
                            anyhow::bail!("rolled off past an end");
                        }
                    }
                }
            }
            Ok(tool)
        };
        let run_on = Stretch {
            rolled_on: [0, 1].map(|end| open(end).then(|| far * 2.0 + leans(end) * 1.5)),
            ..Stretch::default()
        };
        if run_on.rolled_on.iter().any(Option::is_some)
            && let Ok(tool) = beside_edge(rolled.tool(&name, margin, &run_on))
        {
            return Some(std::rc::Rc::new((tool, true, None)));
        }
        // (Or, past an end where it is cut back to where it meets
        // another blend round a kink, as far as its rails go on to
        // there, and a little: that is all of it that is kept.)
        // (Its faces run on straight past its ends, where they are not
        // so already.)
        let straight = rolled.run_straight(solid);
        let to_meet = |end: usize| -> Option<f64> {
            let v = rolled.vertices[end];
            if kind(v) != Corner::Kink || !open(end) {
                return None;
            }
            let n = (0..found.len()).find(|&n| n != k && found[n].1.vertices.contains(&v))?;
            let other = &found[n].1;
            let their_end = usize::from(other.vertices[0] != v);
            let across = (other.away(their_end) - rolled.away(end)).try_normalize()?;
            let corner = solid.vertices[v].point;
            let rate = rolled.away(end).dot(across).abs().max(0.05);
            let most = stations[end]
                .rails
                .iter()
                .map(|rail| (*rail - corner).dot(across).abs() / rate)
                .fold(0.0, f64::max);
            // (As far as the ball, rolled on, takes its rails across
            // the plane halfway between the two, where it can be told:
            // where the faces past the end bend, the rails do not go on
            // straight, and come to that plane farther on than going on
            // straight would. Against the faces run on straight there
            // where they curl away from the ball, as the tool is.)
            let crosses = |rolling: &Rolled| -> Option<f64> {
                let (r0, r1) = rolling.range;
                let (from, step) = if end == 0 {
                    (r0, -(r1 - r0) / 40.0)
                } else {
                    (r1, (r1 - r0) / 40.0)
                };
                let start = rolling.point_at(from);
                let mut near: Option<crate::roll::Station> = None;
                for i in 1..=40 {
                    let t = from + step * f64::from(i);
                    let station = rolling.station(t, near.as_ref()).ok()?;
                    if station
                        .rails
                        .iter()
                        .all(|rail| (*rail - corner).dot(across) >= 0.0)
                    {
                        return Some(station.at.distance(start));
                    }
                    near = Some(station);
                }
                None
            };
            let rolled_far = crosses(rolled)
                .or_else(|| straight.as_ref().and_then(crosses))
                .or_else(|| {
                    straight
                        .as_ref()
                        .and_then(|s| s.edge_straight())
                        .as_ref()
                        .and_then(crosses)
                });
            Some(match rolled_far {
                Some(reach) => reach * 1.05,
                None => most * 1.5 + far * 0.25,
            })
        };
        let meeting = Stretch {
            rolled_on: [0, 1]
                .map(|end| to_meet(end).or(open(end).then(|| far * 0.25 + leans(end) * 1.5))),
            ..Stretch::default()
        };
        let meets_other = (0..2).any(|end| to_meet(end).is_some());
        if meets_other && let Ok(tool) = beside_edge(rolled.tool(&name, margin, &meeting)) {
            return Some(std::rc::Rc::new((tool, true, None)));
        }
        // (Rolled on less far — as far as the faces lean, and a little
        // — where the ball cannot be rolled on that far: run on past an
        // end, the faces beside it go on as they do there, which they
        // may not for long.)
        let near = Stretch {
            rolled_on: [0, 1].map(|end| open(end).then(|| far * 0.25 + leans(end) * 1.5)),
            ..Stretch::default()
        };
        if near.rolled_on.iter().any(Option::is_some)
            && let Ok(tool) = beside_edge(rolled.tool(&name, margin, &near))
        {
            return Some(std::rc::Rc::new((tool, true, None)));
        }
        // (Rolled on past its ends against faces run on straight there,
        // where those faces, run on as they go on, curl away from the
        // ball.)
        if let Some(straight) = &straight {
            let order = if meets_other {
                [&meeting, &run_on, &near]
            } else {
                [&run_on, &meeting, &near]
            };
            for stretch in order {
                if stretch.rolled_on.iter().any(Option::is_some)
                    && (meets_other || !std::ptr::eq(stretch, &meeting))
                    && let Ok(tool) = beside_edge(straight.tool(&name, margin, stretch))
                {
                    return Some(std::rc::Rc::new((tool, true, Some(straight.clone()))));
                }
            }
        }
        // (Rolled on a half or a quarter as far, where the ball cannot be
        // rolled on as far as the faces lean: where a wall leans far
        // past the end, the ball rests against it beyond where the
        // faces it is cut back to are met, and runs out of room
        // farther on than it need go. How far is far enough is told
        // where the blend is cut back.)
        for share in [0.5, 0.25] {
            let shorter = Stretch {
                rolled_on: near.rolled_on.map(|on| on.map(|on| on * share)),
                ..Stretch::default()
            };
            if shorter.rolled_on.iter().all(Option::is_none) {
                break;
            }
            for rolling in std::iter::once(rolled).chain(straight.as_ref()) {
                if let Ok(tool) = beside_edge(rolling.tool(&name, margin, &shorter)) {
                    return Some(std::rc::Rc::new((
                        tool,
                        true,
                        (!std::ptr::eq(rolling, rolled)).then(|| rolling.clone()),
                    )));
                }
            }
        }
        // (Rolled on past one end and run on straight past the other,
        // where the ball can be rolled on past the one only.)
        if near.rolled_on.iter().all(Option::is_some) {
            for rolls in 0..2 {
                let mut rolled_on = [None, None];
                rolled_on[rolls] = near.rolled_on[rolls];
                let mut on = run_on.rolled_on;
                on[rolls] = None;
                let stretch = Stretch {
                    on,
                    rolled_on,
                    ..Stretch::default()
                };
                if let Ok(tool) = beside_edge(rolled.tool(&name, margin, &stretch)) {
                    return Some(std::rc::Rc::new((tool, true, None)));
                }
            }
        }
        // (Or run on straight, where the ball cannot be rolled on past
        // an end — against faces it would only touch there: as far.)
        let straight = Stretch {
            on: run_on.rolled_on,
            ..Stretch::default()
        };
        if run_on.rolled_on.iter().any(Option::is_some)
            && let Ok(tool) = rolled.tool(&name, margin, &straight)
        {
            return Some(std::rc::Rc::new((tool, true, None)));
        }
        // (Why the tool as it is cannot be made, if no other can be
        // either.)
        let plain = match rolled.tool(&name, margin, &Stretch::default()) {
            Ok(tool) => return Some(std::rc::Rc::new((tool, false, None))),
            Err(e) => e,
        };
        // (A tool that cannot be closed at an end as it is — only its
        // face along the edge is wanted of it, and that is the same
        // wherever the tool ends: run on straight past that end.)
        // (Rolled on still past the ends it is to be, if it can be.)
        let ways = [[false, true], [true, false], [true, true]];
        let rolled_too = ways.into_iter().find_map(|ends| {
            let on = ends.map(|on| on.then_some(far));
            let rolled_on = [0, 1].map(|end| run_on.rolled_on[end].filter(|_| !ends[end]));
            rolled_on.iter().any(Option::is_some).then_some(())?;
            let stretch = Stretch {
                on,
                rolled_on,
                ..Stretch::default()
            };
            rolled.tool(&name, margin, &stretch).ok()
        });
        if let Some(tool) = rolled_too {
            return Some(std::rc::Rc::new((tool, true, None)));
        }
        ways.into_iter()
            .find_map(|ends| {
                let straight = Stretch {
                    on: ends.map(|on| on.then_some(far)),
                    ..Stretch::default()
                };
                rolled.tool(&name, margin, &straight).ok()
            })
            .map(|tool| std::rc::Rc::new((tool, false, None)))
            .or_else(|| refused(why, format!("its tool cannot be made: {plain:#}")))
    };
    let tool_of = |k: usize| -> Tooled {
        if let Some(made) = tools.borrow().get(&k) {
            return made.clone();
        }
        let made = tool_for(k);
        tools.borrow_mut().insert(k, made.clone());
        made
    };
    let mut work = solid.clone();
    // Where three of them end together: the corner's patch, laid there
    // by the first of them — its radius, its three corners (the feet
    // of the ball on the three faces) and its three sides, each with
    // the corners it runs between.
    let mut patches: std::collections::BTreeMap<usize, Patch> = std::collections::BTreeMap::new();
    // Of the corners a flat face closes: the rails' ends (by the corner
    // and the face they are in), and the lines the three blends end in
    // — the flat face's sides.
    let mut mitre_feet: std::collections::BTreeMap<(usize, usize), usize> = Default::default();
    // Pieces of rails that end within a face, by the face and the
    // vertex, till the piece of the rail they meet there is laid.
    let mut dangling: std::collections::BTreeMap<(usize, usize), (usize, Arc<Curve2>)> =
        Default::default();
    let mut flat_sides: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    // Of the corners the blends close themselves: the point all three
    // meet in, and the edge two of them meet in — with its line in the
    // (u, v) of the one that has not made it.
    let mut mitre_tips: std::collections::BTreeMap<usize, usize> = Default::default();
    // (And where a blend that ends against one beside it all the way
    // across has its other rail's end, by the corner and the blend.)
    let mut reach_feet: std::collections::BTreeMap<(usize, usize), usize> = Default::default();
    type Mitres = std::collections::BTreeMap<(usize, usize, usize), (usize, Arc<Curve2>)>;
    let mut mitres: Mitres = Default::default();
    // (Of two round a kink that each end in their own cut, with a flat
    // step between the two: the first one's blend, its end, its tip on
    // the edge between their other faces, and the plane both are cut
    // by.)
    type MitreStep = (usize, usize, usize, Arc<NurbsSurface>);
    let mut mitre_steps: std::collections::BTreeMap<(usize, usize, usize), MitreStep> =
        Default::default();
    // (Vertices a blend's edge ended at that stay: a face laid there
    // comes to them.)
    let mut stay: Vec<usize> = Vec::new();
    // (Flat faces whose surfaces were laid out wider, for a blend to
    // end beside them.)
    let mut wide: Vec<usize> = Vec::new();
    // (Edges a face's border is to go along, between two of its
    // vertices, when all else is laid.)
    let mut gaps: Vec<Gap> = Vec::new();
    let mut dead_edges = Vec::new();
    let mut dead_faces: Vec<usize> = Vec::new();
    let mut dead_vertices = Vec::new();
    let mut touched: Vec<usize> = Vec::new();
    for (k, (edge, rolled)) in found.iter().enumerate() {
        workpiece_core::cancel::checkpoint();
        // (Where its tool is made against its faces run on straight past
        // its ends, the blend is so too.)
        let ran_straight = tool_of(k).and_then(|tool| tool.2.clone());
        let rolled = ran_straight.as_ref().unwrap_or(rolled);
        let edge = *edge;
        if rolled.edge != edge || rolled.vertices.iter().any(|v| poles.contains(v)) {
            return None;
        }
        let name = format!("{id}/e{k}");
        let closed = rolled.closed;
        // (The faces beside the edge that are not the blend's own: one
        // between its two that it takes whole.)
        let between: Vec<usize> = beside(solid, edge)
            .into_iter()
            .filter(|f| !rolled.faces.contains(f))
            .collect();
        // At a corner of three it ends at the corner's patch, short of
        // the edge's end.
        let mut cornered = [false; 2];
        // (Or, at a corner no patch closes, at the flat face that
        // does.)
        let mut mitred = [false; 2];
        for end in 0..2 {
            let v = rolled.vertices[end];
            match kind(v) {
                Corner::None => {}
                Corner::Flat | Corner::Mitre | Corner::Kink if on_past => mitred[end] = true,
                Corner::Flat | Corner::Mitre | Corner::Kink => return None,
                Corner::Patch(_) => {
                    if let std::collections::btree_map::Entry::Vacant(entry) = patches.entry(v) {
                        let patch = if let Some((centre, radius, ends)) = balls.get(&v) {
                            ball_at(&mut work, id, v, found, (*centre, *radius), ends, tol)?
                        } else if let Some(ridge) = ridges.get(&v) {
                            let (patch, more) = ridge_at(&mut work, id, v, found, ridge, tol)?;
                            gaps.extend(more.into_iter().map(|(f, e, ends)| (f, e, ends, None)));
                            patch
                        } else if let Some(ends) = setbacks.get(&v) {
                            let set = setback_at(&mut work, id, v, found, ends, tol)?;
                            gaps.extend(set.gaps);
                            dead_edges.extend(set.dead);
                            touched.extend(set.touched);
                            set.patch
                        } else if turn_corners.contains(&v) {
                            turn_at(solid, &mut work, id, v, found, (margin, size), tol)?
                        } else {
                            patch_at(solid, &mut work, id, v, found, shape, size, tol)?
                        };
                        entry.insert(patch);
                        touched.push(work.faces.len() - 1);
                    }
                    cornered[end] = true;
                }
            }
        }
        let at_end = |end: usize| match patches.get(&rolled.vertices[end]) {
            Some(_) if ball_ends.contains_key(&(rolled.vertices[end], k)) => {
                ball_ends[&(rolled.vertices[end], k)]
            }
            Some(patch) if cornered[end] => rolled.inset(end, patch.radius),
            _ if end == 0 => rolled.range.0,
            _ => rolled.range.1,
        };
        let (t0, t1) = (at_end(0), at_end(1));
        let slack = (rolled.range.1 - rolled.range.0) * 1e-6;
        if cornered == [true; 2] && (t1 - t0).abs() <= slack {
            // Nothing is left of it between the patches of the corners
            // at its two ends: they meet, and close it between them —
            // the side of the one towards it is the other's, and the
            // edge is gone.
            let (va, vb) = (rolled.vertices[0], rolled.vertices[1]);
            let (pa, pb) = (&patches[&va], &patches[&vb]);
            let near = tol * 16.0;
            let same: Vec<(usize, usize)> = pa
                .feet
                .iter()
                .filter_map(|(p, a)| {
                    let theirs = pb.feet.iter().find(|(q, _)| q.distance(*p) <= near)?;
                    Some((*a, theirs.1))
                })
                .collect();
            let &[(a1, b1), (a2, b2)] = &same[..] else {
                return None;
            };
            let side = |patch: &Patch, x: usize, y: usize| {
                let side = patch.sides.iter().find(|s| s.1 == [x, y] || s.1 == [y, x]);
                side.map(|s| s.0)
            };
            let (ea, eb) = (side(pa, a1, a2)?, side(pb, b1, b2)?);
            let (ia, ib) = (work.edges[ea].clone(), work.edges[eb].clone());
            let apart = |x: f64, y: f64| ia.point(x).distance(ib.point(y));
            if apart(ia.middle(), ib.middle()) > near || ia.range != ib.range {
                return None;
            }
            let along = apart(ia.range.0, ib.range.0) <= near;
            if !along && apart(ia.range.0, ib.range.1) > near {
                return None;
            }
            for it in &mut work.edges {
                for end in &mut it.ends {
                    if *end == b1 {
                        *end = a1;
                    } else if *end == b2 {
                        *end = a2;
                    }
                }
            }
            for step in work
                .faces
                .iter_mut()
                .flat_map(|f| f.loops.iter_mut().flatten())
            {
                let (e, reversed) = match &mut step.walk {
                    Walk::Edge { edge, reversed } => (*edge, *reversed),
                    // (A patch comes to a point at one of its corners.)
                    Walk::Pole { vertex, .. } => {
                        if *vertex == b1 {
                            *vertex = a1;
                        } else if *vertex == b2 {
                            *vertex = a2;
                        }
                        continue;
                    }
                };
                if e != eb {
                    continue;
                }
                if along {
                    step.walk = Walk::Edge { edge: ea, reversed };
                } else {
                    step.walk = Walk::Edge {
                        edge: ea,
                        reversed: !reversed,
                    };
                    step.pcurve = Arc::new(turned(&step.pcurve, ib.range)?);
                }
            }
            let theirs = patches.get_mut(&vb)?;
            for foot in &mut theirs.feet {
                if foot.1 == b1 {
                    foot.1 = a1;
                } else if foot.1 == b2 {
                    foot.1 = a2;
                }
            }
            for side in &mut theirs.sides {
                if side.0 == eb {
                    side.0 = ea;
                }
                for end in &mut side.1 {
                    if *end == b1 {
                        *end = a1;
                    } else if *end == b2 {
                        *end = a2;
                    }
                }
            }
            for f in rolled.faces {
                for lp in &mut work.faces[f].loops {
                    lp.retain(|step| !matches!(step.walk, Walk::Edge { edge: e, .. } if e == edge));
                }
                touched.push(f);
            }
            dead_edges.extend([eb, edge]);
            dead_vertices.extend([b1, b2, va, vb]);
            continue;
        }
        if t1 - t0 <= slack {
            return None;
        }
        let (s0, s1) = (last(k, 0, t0), last(k, 1, t1));
        let stations = [
            rolled.station(s0, None).ok()?,
            rolled.station(s1, None).ok()?,
        ];
        let middle = rolled.station((s0 + s1) / 2.0, None).ok()?;
        let prepared = tool_of(k)?;
        let (tool, ran_on) = (&prepared.0, prepared.1);
        let side = format!("{name}/side/e0");
        let blend = tool
            .faces
            .iter()
            .find(|f| f.name.as_deref() == Some(side.as_str()))?;
        // (At its ends the rails are on the edge's own faces — but
        // where a round fades out, the rail the ball stays on: between
        // its ends a rail may roll off onto a face that runs on from
        // its own smoothly.)
        for end in 0..2 {
            let on = stations[end].faces(rolled);
            for (j, on) in on.into_iter().enumerate() {
                let stays = fades[k][end].is_some_and(|fade| fade.0 == j);
                // (Or at an end by itself on one face, which is then
                // found from the vertex.)
                let plain = fades[k][end].is_none()
                    && !closed
                    && !cornered[end]
                    && !mitred[end]
                    && ending(rolled.vertices[end]).len() == 1;
                // (Or where another blend runs on from this one, on
                // one of that one's faces.)
                let joins = match &ending(rolled.vertices[end])[..] {
                    &[a, b] if !closed && !cornered[end] && !mitred[end] => {
                        let other = if a == k { b } else { a };
                        found[other].1.faces.contains(&on)
                    }
                    _ => false,
                };
                if !stays && !plain && !joins && on != rolled.faces[j] {
                    return None;
                }
            }
        }
        if (closed || cornered != [false; 2] || mitred != [false; 2]) && !middle.on_own() {
            return None;
        }
        // The tool's rails: its edges along the blend face, each with
        // its line in that face's (u, v).
        let rail = |j: usize| -> Option<(Arc<Curve3>, &Use, (f64, f64))> {
            let called = format!("{name}/along/v{j}");
            let Some(e) = tool
                .edges
                .iter()
                .position(|e| e.name.as_deref() == Some(called.as_str()))
            else {
                // No edge there: a rail that is one point all along —
                // the blend takes the face on that side down to it, and
                // its own face comes to a point there.
                let mut poles = blend
                    .loops
                    .iter()
                    .flatten()
                    .filter_map(|step| match step.walk {
                        Walk::Pole { vertex, range } => Some((step, vertex, range)),
                        Walk::Edge { .. } => None,
                    });
                let (Some((step, vertex, range)), None) = (poles.next(), poles.next()) else {
                    return None;
                };
                let at = tool.vertices[vertex].point;
                let stays = Curve3::new(
                    1,
                    vec![range.0, range.0, range.1, range.1],
                    vec![at, at],
                    None,
                );
                return Some((Arc::new(stays.ok()?), step, range));
            };
            let step = blend
                .loops
                .iter()
                .flatten()
                .find(|step| matches!(step.walk, Walk::Edge { edge, .. } if edge == e))?;
            let it = &tool.edges[e];
            let slack = (t1 - t0) * 1e-9;
            if it.range.0 > t0 + slack || it.range.1 < t1 - slack {
                return None;
            }
            Some((it.curve.clone(), step, it.range))
        };
        let mut rails = [rail(0)?, rail(1)?];
        let places = [
            (s0, &stations[0]),
            ((s0 + s1) / 2.0, &middle),
            (s1, &stations[1]),
        ];
        let fit = |rails: &[(Arc<Curve3>, &Use, (f64, f64)); 2]| {
            (0..2).all(|j| {
                // (By their middles: a tool cut back to a face ends on
                // it, not where the blend's own last section is.)
                let (t, station) = &places[1];
                rails[j].0.point_at(*t).distance(station.rails[j]) <= tol
            })
        };
        if !fit(&rails) {
            rails.swap(0, 1);
            if !fit(&rails) {
                return None;
            }
        }
        // How far the blend reaches from its edge, at most: nothing
        // farther from the edge than that is taken by it.
        let mut reach = 0.0_f64;
        for station in [&stations[0], &middle, &stations[1]] {
            for j in 0..2 {
                reach = reach.max(station.rails[j].distance(station.at));
            }
        }
        let reach = reach * 2.0 + tol;
        let (mut lo, mut hi) = (Point3::INFINITY, Point3::NEG_INFINITY);
        for p in solid.edges[edge]
            .curve
            .trimmed(t0, t1)
            .ok()?
            .control_points()
        {
            lo = lo.min(*p - Point3::splat(reach));
            hi = hi.max(*p + Point3::splat(reach));
        }
        let near = |p: Point3| p.cmpge(lo).all() && p.cmple(hi).all();

        // The new vertices: the rails' ends (one each, of a blend that
        // closes on itself).
        let mut corners = [[0usize; 2]; 2];
        // (At an end another blend has made already: its, the other
        // way around if that one's sides are the other way around.)
        let mut flipped = [false; 2];
        let mut joined = [false; 2];
        // (The parameters a section's edge has, where it is not made
        // here.)
        let mut spans = [(0.0, 1.0); 2];
        for end in 0..2 {
            if cornered[end] {
                let patch = &patches[&rolled.vertices[end]];
                let foot = |p: Point3| {
                    let near = patch.feet.iter().find(|f| f.0.distance(p) <= tol * 16.0);
                    near.map(|f| f.1)
                };
                let rails = stations[end].rails;
                corners[end] = [foot(rails[0])?, foot(rails[1])?];
                continue;
            }
            if mitred[end] {
                continue;
            }
            if vanish[k][end] {
                corners[end] = [rolled.vertices[end]; 2];
                continue;
            }
            if let Some((stay, _, over)) = fades[k][end] {
                // The rail on the face the ball stays on ends at the
                // edge's end; the other, where it reaches the rim.
                corners[end][stay] = rolled.vertices[end];
                work.vertices.push(Vertex {
                    point: over,
                    tolerance: tol * 4.0,
                    name: None,
                });
                corners[end][1 - stay] = work.vertices.len() - 1;
                continue;
            }
            if let Some((theirs, _, at)) = joints.get(&rolled.vertices[end]) {
                let rails = stations[end].rails;
                let same = |a: Point3, b: Point3| a.distance(b) <= tol;
                flipped[end] = if same(rails[0], at[0]) && same(rails[1], at[1]) {
                    false
                } else if same(rails[0], at[1]) && same(rails[1], at[0]) {
                    true
                } else {
                    return None;
                };
                corners[end] = if flipped[end] {
                    [theirs[1], theirs[0]]
                } else {
                    *theirs
                };
                joined[end] = true;
                continue;
            }
            if end == 1 && closed {
                corners[1] = corners[0];
                continue;
            }
            for (j, rail) in stations[end].rails.into_iter().enumerate() {
                work.vertices.push(Vertex {
                    point: rail,
                    tolerance: tol * 4.0,
                    name: None,
                });
                corners[end][j] = work.vertices.len() - 1;
            }
        }
        // (A rail that is one point all along, of an edge with ends: its
        // two ends are the one vertex.)
        for j in 0..2 {
            let (keep, gone) = (corners[0][j], corners[1][j]);
            if closed || !matches!(rails[j].1.walk, Walk::Pole { .. }) || keep == gone {
                continue;
            }
            if mitred != [false; 2] || cornered != [false; 2] {
                return None;
            }
            let apart = work.vertices[keep]
                .point
                .distance(work.vertices[gone].point);
            if apart > tol * 16.0 {
                return None;
            }
            for it in &mut work.edges {
                for end in &mut it.ends {
                    if *end == gone {
                        *end = keep;
                    }
                }
            }
            for step in work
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
            for joint in joints.values_mut() {
                for corner in &mut joint.0 {
                    if *corner == gone {
                        *corner = keep;
                    }
                }
            }
            corners[1][j] = keep;
            dead_vertices.push(gone);
        }
        // The blend's section at `station`, as a curve.
        let section_at = |station: &crate::roll::Station| -> Option<Curve3> {
            let (degree, knots, points) = rolled.section(station).ok()?;
            let section = Curve3::new(
                degree,
                knots,
                points
                    .iter()
                    .map(|h| Point3::new(h[0], h[1], h[2]))
                    .collect(),
                Some(points.iter().map(|h| h[3]).collect()),
            )
            .ok()?;
            (section.point_at(0.0).distance(station.rails[0]) <= tol
                && section.point_at(1.0).distance(station.rails[1]) <= tol)
                .then_some(section)
        };
        // An edge of the body that ends at the blended one, on its side
        // `j`: from now on it ends at the rail there.
        let shorten =
            |work: &mut Solid, e: usize, v: usize, to: usize, (rail, within): (Point3, f64)| {
                let it = &work.edges[e];
                if it.ends[0] == it.ends[1] {
                    return None;
                }
                let at = workpiece_boolean::geometry::on_curve(&it.curve, it.range, rail, within);
                let &[at] = &at[..] else {
                    return None;
                };
                let slack = (it.range.1 - it.range.0) * 1e-6;
                if at <= it.range.0 + slack
                    || at >= it.range.1 - slack
                    || it.point(at).distance(rail) > within
                {
                    return None;
                }
                let it = &mut work.edges[e];
                if it.ends[0] == v {
                    it.ends[0] = to;
                    it.range.0 = at;
                } else {
                    it.ends[1] = to;
                    it.range.1 = at;
                }
                Some(())
            };
        let mut sections = [0usize; 2];
        // (The seam of a face beside the edge that the blend takes
        // whole.)
        let mut whole_faces: [Option<usize>; 2] = [None, None];
        // Where each rail ends along the edge: at the blend's ends,
        // unless an end is on a face the blend is cut back to.
        let mut ts = [[t0; 2], [t1; 2]];
        // (An end's curve in the blend's (u, v), where it is not a
        // section of it.)
        let mut blend_ends: [Option<Arc<Curve2>>; 2] = [None, None];
        // (And, of an end that runs over more faces than one, the
        // pieces after the first, from the first rail to the second:
        // each one's edge and its line in the blend's (u, v).)
        let mut more: [Vec<(usize, Arc<Curve2>, bool)>; 2] = [Vec::new(), Vec::new()];
        // (An end whose face's border was parted where the rails end
        // and not cut back to them: the faces beside the edge are then
        // to give way to their rails stretch by stretch.)
        let mut parted = [false; 2];
        if closed {
            // No end: but where the edge's vertex is, a seam of a face
            // beside it may end, and the blend's own seam is.
            let v = rolled.vertices[0];
            let others: Vec<usize> = (0..solid.edges.len())
                .filter(|&e| !blended.contains(&e) && work.edges[e].ends.contains(&v))
                .collect();
            let mut seamed = [false; 2];
            for e in others {
                let faces = beside(&work, e);
                let j = (0..2).find(|&j| faces == [rolled.faces[j]; 2])?;
                if std::mem::replace(&mut seamed[j], true) {
                    return None;
                }
                // (Where the blend takes the face whole — its rail is
                // the face's other border, at the seam's far end — the
                // seam is gone with the face.)
                let rail = stations[0].rails[j];
                let it = &work.edges[e];
                let far = if it.ends[0] == v {
                    it.ends[1]
                } else {
                    it.ends[0]
                };
                let there = &work.vertices[far];
                if far != v && there.point.distance(rail) <= tol + there.tolerance {
                    dead_vertices.push(corners[0][j]);
                    corners[0][j] = far;
                    whole_faces[j] = Some(e);
                    continue;
                }
                shorten(&mut work, e, v, corners[0][j], (rail, tol))?;
            }
            work.edges.push(Edge {
                curve: Arc::new(section_at(&stations[0])?),
                range: (0.0, 1.0),
                ends: corners[0],
                tolerance: tol,
                name: None,
                also: Vec::new(),
                smooth: false,
            });
            sections = [work.edges.len() - 1; 2];
        } else {
            // Each end: the corner of three faces there, and the third
            // cut by the blend's section.
            for (end, station) in stations.iter().enumerate() {
                let v = rolled.vertices[end];
                if vanish[k][end] {
                    // (Nothing to end in: both rails end at the vertex,
                    // and nothing else there changes.)
                    continue;
                }
                if square[k][end] {
                    // Its faces go on smoothly past the end, and it does
                    // not: it ends in its own last section, in a wall
                    // across the edge there — between the section and,
                    // on each side, the way from the rail's end to the
                    // vertex (which stays): along the edge of the face
                    // the rail ends on, or straight across the face
                    // where it ends inside it.
                    let corner = solid.vertices[v].point;
                    let (first, last) = (corners[end][0], corners[end][1]);
                    // The wall's plane: through the vertex, square to
                    // the edge there; laid out as far as the blend
                    // reaches from its edge, four times over.
                    let square_to = rolled.away(end);
                    let reach = station
                        .rails
                        .iter()
                        .map(|rail| rail.distance(station.at))
                        .fold(0.0, f64::max)
                        * 4.0;
                    let (along, across) = square_to.any_orthonormal_pair();
                    let (along, across) = (along * reach, across * reach);
                    let up = along.cross(across);
                    let place = |a: f64, b: f64| corner + along * a + across * b;
                    let surface = NurbsSurface::new(
                        1,
                        1,
                        vec![-1.0, -1.0, 1.0, 1.0],
                        vec![-1.0, -1.0, 1.0, 1.0],
                        2,
                        2,
                        vec![
                            place(-1.0, -1.0),
                            place(-1.0, 1.0),
                            place(1.0, -1.0),
                            place(1.0, 1.0),
                        ],
                        None,
                    )
                    .ok()?;
                    // (Where a point of the wall's plane is in it.)
                    let within = |p: Point3| {
                        let d = p - corner;
                        Point2::new(d.dot(along), d.dot(across)) / (reach * reach)
                    };
                    // The blend's own last section, where that is in the
                    // plane (as a round's along a straight edge is); else
                    // the curve its surface meets the plane in.
                    let own = section_at(station).filter(|section| {
                        let off = |p: &Point3| (*p - corner).dot(square_to).abs();
                        section
                            .control_points()
                            .iter()
                            .all(|p| off(p) <= tol * 16.0)
                    });
                    let section = match own {
                        Some(section) => section,
                        None => {
                            let uv = |j: usize, t: f64| rails[j].1.pcurve.point_at(t);
                            let span = (
                                rails[0].2.0.max(rails[1].2.0),
                                rails[0].2.1.min(rails[1].2.1),
                            );
                            let end_at = if end == 0 { t0 } else { t1 };
                            let found = Meets::new(
                                &blend.surface,
                                &uv,
                                span,
                                &surface,
                                (end_at, corner),
                                tol * 4.0,
                            )
                            .curve((0.0, 1.0))?;
                            for j in 0..2 {
                                ts[end][j] = found.at[j];
                                let vertex = &mut work.vertices[corners[end][j]];
                                vertex.point = found.curve.point_at(j as f64);
                                vertex.tolerance = vertex.tolerance.max(found.off * 4.0);
                            }
                            blend_ends[end] = Some(Arc::new(found.in_blend));
                            found.curve
                        }
                    };
                    let lay = |curve: &Curve3| -> Option<Arc<Curve2>> {
                        let points = curve.control_points().iter().map(|p| within(*p)).collect();
                        let weights = curve.is_rational().then(|| curve.weights().to_vec());
                        let laid =
                            Curve2::new(curve.degree(), curve.knots().to_vec(), points, weights);
                        laid.ok().map(Arc::new)
                    };
                    let mut sides = [0usize; 2];
                    for j in 0..2 {
                        let own = rolled.faces[j];
                        let rail = corners[end][j];
                        match lands(&mut work, own, rail, tol * 16.0) {
                            // On an edge of the face: its piece from there
                            // to the vertex.
                            Some(there) if there == rail => {
                                sides[j] = (0..work.edges.len()).find(|&e| {
                                    let ends = work.edges[e].ends;
                                    ends == [v, rail] || ends == [rail, v]
                                })?;
                            }
                            Some(_) => return None,
                            // Inside the face: straight to the vertex, in
                            // a flat one; in another, along where the
                            // wall's plane meets it.
                            None => {
                                let to = work.vertices[rail].point;
                                let (curve, pcurve, off) =
                                    match Flat::of(&work.faces[own].surface, tol) {
                                        Some(flat) => {
                                            let line = Curve3::new(
                                                1,
                                                vec![0.0, 0.0, 1.0, 1.0],
                                                vec![corner, to],
                                                None,
                                            )
                                            .ok()?;
                                            let pcurve = flat.curve(&line)?;
                                            (line, pcurve, 0.0)
                                        }
                                        None => {
                                            let (curve, _, in_own, off) = between_two(
                                                &surface,
                                                &work.faces[own].surface.clone(),
                                                (corner, to),
                                                station.uv()[j],
                                                tol * 4.0,
                                            )?;
                                            (curve, Arc::new(in_own), off)
                                        }
                                    };
                                work.edges.push(Edge {
                                    curve: Arc::new(curve),
                                    range: (0.0, 1.0),
                                    ends: [v, rail],
                                    tolerance: tol.max(off * 1.5),
                                    name: None,
                                    also: Vec::new(),
                                    smooth: false,
                                });
                                let new = work.edges.len() - 1;
                                // (Into the face's border beside the
                                // blended edge, at the vertex.)
                                let (l, s) = step_of(&work, own, edge)?;
                                let comes = work.ends(&work.faces[own].loops[l][s]).1 == v;
                                let walk = Walk::Edge {
                                    edge: new,
                                    reversed: comes,
                                };
                                let at = if comes { s + 1 } else { s };
                                work.faces[own].loops[l].insert(at, Use { walk, pcurve });
                                sides[j] = new;
                            }
                        }
                    }
                    work.edges.push(Edge {
                        curve: Arc::new(section),
                        range: (0.0, 1.0),
                        ends: corners[end],
                        tolerance: tol,
                        name: None,
                        also: Vec::new(),
                        smooth: false,
                    });
                    sections[end] = work.edges.len() - 1;
                    // Around the wall: the section from the first rail to
                    // the second, back to the vertex, and on to the
                    // first rail.
                    let step = |e: usize, from: usize| -> Option<Use> {
                        let it = &work.edges[e];
                        Some(Use {
                            walk: Walk::Edge {
                                edge: e,
                                reversed: it.ends[0] != from,
                            },
                            pcurve: lay(&it.curve)?,
                        })
                    };
                    // (With the plane's normal up, the wall on the left:
                    // which way that is, by where its three corners are
                    // in the plane.)
                    let at = |p: usize| within(work.vertices[p].point);
                    let (a, b, c) = (at(first), at(last), at(v));
                    let border = if (b - a).perp_dot(c - a) > 0.0 {
                        vec![
                            step(sections[end], first)?,
                            step(sides[1], last)?,
                            step(sides[0], v)?,
                        ]
                    } else {
                        vec![
                            step(sections[end], last)?,
                            step(sides[0], first)?,
                            step(sides[1], v)?,
                        ]
                    };
                    // (Its outside is back along the edge: towards what
                    // the blend took.)
                    let out = up.dot(square_to);
                    if out == 0.0 {
                        return None;
                    }
                    work.faces.push(Face {
                        surface: Arc::new(surface),
                        outward: (out > 0.0) == rolled.convex,
                        loops: vec![border],
                        tolerance: tol,
                        name: Some(format!("{name}/past{end}/0/side/e3")),
                        also: Vec::new(),
                        smooth: Vec::new(),
                    });
                    touched.push(work.faces.len() - 1);
                    stay.push(v);
                    parted[end] = true;
                    continue;
                }
                if let Some((stay, from, over)) = fades[k][end] {
                    // The round fades out: from where its rail reaches
                    // the rim of the face the ball leaves, the rim
                    // itself is the blend's border, on to the edge's
                    // end where the round is nothing. The rim is two
                    // edges from now on, parted there.
                    let other = 1 - stay;
                    let mut rims = (0..solid.edges.len()).filter(|&e| {
                        !blended.contains(&e)
                            && work.edges[e].ends.contains(&v)
                            && beside(&work, e).contains(&rolled.faces[other])
                    });
                    let (Some(rim), None) = (rims.next(), rims.next()) else {
                        return None;
                    };
                    let it = work.edges[rim].clone();
                    if it.ends[0] == it.ends[1] {
                        return None;
                    }
                    let held = size * 1e-7;
                    let hits =
                        workpiece_boolean::geometry::on_curve(&it.curve, it.range, over, held);
                    let &[at] = &hits[..] else {
                        return None;
                    };
                    let slack = (it.range.1 - it.range.0) * 1e-6;
                    if at <= it.range.0 + slack || at >= it.range.1 - slack {
                        return None;
                    }
                    let reached = corners[end][other];
                    let starts = it.ends[0] == v;
                    let (range, ends) = if starts {
                        work.edges[rim].range.0 = at;
                        work.edges[rim].ends[0] = reached;
                        ((it.range.0, at), [v, reached])
                    } else {
                        work.edges[rim].range.1 = at;
                        work.edges[rim].ends[1] = reached;
                        ((at, it.range.1), [reached, v])
                    };
                    work.edges.push(Edge {
                        curve: it.curve.clone(),
                        range,
                        ends,
                        tolerance: it.tolerance,
                        name: None,
                        also: Vec::new(),
                        smooth: it.smooth,
                    });
                    let piece = work.edges.len() - 1;
                    // In the faces the rim borders besides, the piece is
                    // walked with what is left of it.
                    for f in 0..work.faces.len() {
                        if f == rolled.faces[other] {
                            continue;
                        }
                        let mut parted = false;
                        for lp in &mut work.faces[f].loops {
                            let mut s = 0;
                            while s < lp.len() {
                                let Walk::Edge { edge: e, reversed } = lp[s].walk else {
                                    s += 1;
                                    continue;
                                };
                                if e != rim {
                                    s += 1;
                                    continue;
                                }
                                let walk = Walk::Edge {
                                    edge: piece,
                                    reversed,
                                };
                                let pcurve = lp[s].pcurve.clone();
                                let first = starts != reversed;
                                lp.insert(if first { s } else { s + 1 }, Use { walk, pcurve });
                                s += 2;
                                parted = true;
                            }
                        }
                        if parted {
                            touched.push(f);
                        }
                    }
                    // Its line in the blend's face: under the rail that
                    // runs along it.
                    let middle = (range.0 + range.1) / 2.0;
                    let end_at = if end == 0 { t0 } else { t1 };
                    let along = (from.min(end_at), from.max(end_at));
                    let p = it.curve.point_at(middle);
                    let hits =
                        workpiece_boolean::geometry::on_curve(&rails[other].0, along, p, held);
                    let &[beside_it] = &hits[..] else {
                        return None;
                    };
                    let seed = rails[other].1.pcurve.point_at(beside_it);
                    let (pcurve, strays) = workpiece_boolean::geometry::pcurve(
                        &blend.surface,
                        &it.curve,
                        range,
                        (middle, seed),
                        tol,
                    )?;
                    // (The blend's surface is as close to the rim as its
                    // tool is made: the edge is known as closely.)
                    if strays > held * 10.0 {
                        return None;
                    }
                    work.edges[piece].tolerance = it.tolerance.max(strays * 1.5);
                    sections[end] = piece;
                    blend_ends[end] = Some(Arc::new(pcurve));
                    flipped[end] = ends[0] != corners[end][0];
                    ts[end][other] = from;
                    parted[end] = true;
                    continue;
                }
                if mitred[end] {
                    // The blend's rails end where they meet the rails of
                    // the two blends beside it: where its surface, the
                    // other blend's and the face both rails lie in
                    // meet.
                    if !ran_on {
                        return None;
                    }
                    let corner = solid.vertices[v].point;
                    if kind(v) == Corner::Kink {
                        // The blend ends where it meets the other one:
                        // from where their rails meet in the face they
                        // share to the edge between their other faces,
                        // which ends there.
                        let n = (0..found.len())
                            .find(|&n| n != k && found[n].1.vertices.contains(&v))?;
                        let other = &found[n].1;
                        // (Or faces that are one surface but for seams
                        // that go off from the corner: patches.)
                        let joined = |f: usize, g: usize| f == g || patched_round(solid, v, f, g);
                        let shared = (0..2)
                            .find(|&j| other.faces.iter().any(|&g| joined(rolled.faces[j], g)))?;
                        let their_face = *other
                            .faces
                            .iter()
                            .find(|&&g| joined(rolled.faces[shared], g))?;
                        // (Known to both by the one of the two first.)
                        let foot_key = (v, rolled.faces[shared].min(their_face));
                        let tool = tool_of(n)?;
                        let side = format!("{id}/e{n}/side/e0");
                        let third = tool
                            .0
                            .faces
                            .iter()
                            .find(|f| f.name.as_deref() == Some(side.as_str()))?
                            .surface
                            .clone();
                        let uv = |j: usize, t: f64| rails[j].1.pcurve.point_at(t);
                        let span = (
                            rails[0].2.0.max(rails[1].2.0),
                            rails[0].2.1.min(rails[1].2.1),
                        );
                        let end_at = if end == 0 { t0 } else { t1 };
                        let within = tol * 4.0;
                        let held = within * 16.0;
                        // (In the plane halfway between the two, where
                        // the tools are cut back to: there the blend is
                        // cut across, where against the other blend
                        // itself it would only touch it at the face
                        // they share.)
                        let their_end = usize::from(other.vertices[0] != v);
                        let across = (other.away(their_end) - rolled.away(end)).try_normalize()?;
                        // (Not a seam between patches that goes off
                        // from the corner: no edge of it.)
                        let between = (0..solid.edges.len()).find(|&e| {
                            !blended.contains(&e)
                                && !solid.edges[e].smooth
                                && solid.edges[e].ends.contains(&v)
                        });
                        // (And through the edge between their other
                        // faces, as it leaves the corner: that edge
                        // ends where the two blends do.)
                        let across = match between {
                            Some(e) => {
                                let it = &solid.edges[e];
                                let t = if it.ends[0] == v {
                                    it.range.0
                                } else {
                                    it.range.1
                                };
                                let along = it.curve.derivative_at(t).1.try_normalize()?;
                                // (And through where the two's rails
                                // cross in the face they share: cut
                                // there, the two end in one curve though
                                // they come to the corner at different
                                // angles.)
                                let crossed = || -> Option<Point3> {
                                    let theirs =
                                        other.faces.iter().position(|f| *f == their_face)?;
                                    let called = format!("{id}/e{n}/along/v{theirs}");
                                    let named = |e: &&Edge| e.name.as_deref() == Some(&called);
                                    let rail = tool.0.edges.iter().find(named)?;
                                    let own = &rails[shared];
                                    crossing((&own.0, own.2), (&rail.curve, rail.range), within)
                                };
                                let through = crossed()
                                    .and_then(|p| along.cross(p - corner).try_normalize())
                                    .filter(|n| n.dot(across).abs() > 0.5);
                                match through {
                                    Some(normal) => normal,
                                    None => across.reject_from(along).try_normalize()?,
                                }
                            }
                            None => across,
                        };
                        let (u, w) = across.any_orthonormal_pair();
                        let at = |a: f64, b: f64| corner + (u * a + w * b) * size;
                        let halfway = NurbsSurface::new(
                            1,
                            1,
                            vec![0.0, 0.0, 1.0, 1.0],
                            vec![0.0, 0.0, 1.0, 1.0],
                            2,
                            2,
                            vec![at(-1.0, -1.0), at(-1.0, 1.0), at(1.0, -1.0), at(1.0, 1.0)],
                            None,
                        )
                        .ok()?;
                        let meets = Meets::new(
                            &blend.surface,
                            &uv,
                            span,
                            &halfway,
                            (end_at, corner),
                            within,
                        );
                        let (first, last) = (meets.at(0.0)?, meets.at(1.0)?);
                        ts[end] = [first.0, last.0];
                        let key = (v, k.min(n), k.max(n));
                        // How the two meet: in one curve both end in,
                        // found by the first of the two; or, where they
                        // do not come to the corner alike (not the same
                        // size there, or their faces bending away
                        // differently) and no curve of both is to be
                        // had, each in its own cut by the plane, and a
                        // flat step between the two cuts.
                        let shared_edge = mitres.get(&key).cloned();
                        let mut upper: Option<usize> = None;
                        let stepped = mitre_steps.get(&key).cloned();
                        let mut met: Option<(Ending, Curve2)> = None;
                        let mut own_cut: Option<Ending> = None;
                        if shared_edge.is_none() && stepped.is_some() {
                            own_cut = Some(meets.curve((0.0, 1.0))?);
                        } else if shared_edge.is_none() {
                            // Where the two blends meet, looked for from
                            // where this one is cut by the plane: the
                            // same curve, where the two come to the
                            // corner alike; else as near it as they
                            // differ.
                            let ((u0, u1), (v0, v1)) = third.domain();
                            let guess = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
                            let mut exact = Meets::new(
                                &blend.surface,
                                &uv,
                                span,
                                &third,
                                (end_at, corner),
                                within,
                            );
                            exact.touch = true;
                            const SEEDS: usize = 64;
                            for i in 0..=SEEDS {
                                let share = i as f64 / SEEDS as f64;
                                if let Some((t, _, p, _)) = meets.at(share) {
                                    let (at, _) =
                                        workpiece_boolean::geometry::foot(&third, p, guess);
                                    exact.known.borrow_mut().push((share, t, at));
                                }
                            }
                            exact.known.borrow_mut().remove(0);
                            exact.unfound.set(false);
                            match exact.curve((0.0, 1.0)) {
                                Some(mut both) => {
                                    let in_theirs =
                                        std::mem::replace(&mut both.in_face, both.in_blend.clone());
                                    met = Some((both, in_theirs));
                                }
                                None => {
                                    let cut = meets.curve((0.0, 1.0))?;
                                    // (And the other blend is there too:
                                    // the curve lies in it, where it is
                                    // told.)
                                    let middle = cut.curve.point_at(0.5);
                                    let (seed, _) =
                                        workpiece_boolean::geometry::foot(&third, middle, guess);
                                    let theirs = workpiece_boolean::geometry::pcurve(
                                        &third,
                                        &cut.curve,
                                        (0.0, 1.0),
                                        (0.5, seed),
                                        tol,
                                    );
                                    match theirs {
                                        Some((in_theirs, strays)) if strays <= held => {
                                            met = Some((cut, in_theirs));
                                        }
                                        _ => own_cut = Some(cut),
                                    }
                                }
                            }
                        }
                        for (j, point) in [(0, first.2), (1, last.2)] {
                            let known = if j == shared {
                                mitre_feet.get(&foot_key).copied()
                            } else if own_cut.is_some() {
                                None
                            } else {
                                mitre_tips.get(&v).copied()
                            };
                            let at = match known {
                                Some(at) => at,
                                None => {
                                    work.vertices.push(Vertex {
                                        point,
                                        tolerance: held,
                                        name: None,
                                    });
                                    let at = work.vertices.len() - 1;
                                    if j == shared {
                                        mitre_feet.insert(foot_key, at);
                                    } else if let Some(step) = &stepped {
                                        // (The second of two that step:
                                        // the edge between their other
                                        // faces is parted between its
                                        // two tips.)
                                        let wall = rolled.faces[1 - shared];
                                        let up = stepped_up(
                                            &mut work,
                                            &solid.edges[between?],
                                            between?,
                                            (step.2, at),
                                            wall,
                                            held,
                                        )?;
                                        upper = Some(up);
                                    } else {
                                        // (Where the faces are run on
                                        // straight past the corner, the
                                        // rail comes to the edge up it
                                        // only as nearly as those are
                                        // to the faces themselves there:
                                        // within a hundred-thousandth of
                                        // the body. The tip's tolerance
                                        // takes in how far off it is.)
                                        let up = between?;
                                        shorten(&mut work, up, v, at, (point, size * 1e-5))?;
                                        let it = &work.edges[up];
                                        let tip = it.point(if it.ends[0] == at {
                                            it.range.0
                                        } else {
                                            it.range.1
                                        });
                                        work.vertices[at].tolerance =
                                            held.max(tip.distance(point) * 1.5);
                                        if own_cut.is_none() {
                                            mitre_tips.insert(v, at);
                                        }
                                    }
                                    at
                                }
                            };
                            corners[end][j] = at;
                        }
                        let (edge, pcurve) = match (shared_edge, met, own_cut) {
                            (Some((edge, pcurve)), _, _) => (edge, pcurve),
                            (None, Some((found_curve, in_theirs)), _) => {
                                work.edges.push(Edge {
                                    curve: Arc::new(found_curve.curve),
                                    range: (0.0, 1.0),
                                    ends: corners[end],
                                    tolerance: held.max(found_curve.off * 1.5),
                                    name: None,
                                    also: Vec::new(),
                                    smooth: false,
                                });
                                let edge = work.edges.len() - 1;
                                mitres.insert(key, (edge, Arc::new(in_theirs)));
                                (edge, Arc::new(found_curve.in_blend))
                            }
                            (None, None, Some(cut)) => {
                                work.edges.push(Edge {
                                    curve: Arc::new(cut.curve),
                                    range: (0.0, 1.0),
                                    ends: corners[end],
                                    tolerance: held.max(cut.off * 1.5),
                                    name: None,
                                    also: Vec::new(),
                                    smooth: false,
                                });
                                let edge = work.edges.len() - 1;
                                let tip = corners[end][1 - shared];
                                match &stepped {
                                    None => {
                                        let plane = Arc::new(halfway.clone());
                                        mitre_steps.insert(key, (k, edge, tip, plane));
                                    }
                                    Some(step) => {
                                        // The step: in the plane, from
                                        // the one's cut to the other's
                                        // round the piece of the edge
                                        // between their tips. Its
                                        // outside is towards the blend
                                        // whose tip is the farther from
                                        // the corner: that one takes
                                        // more of what is in the plane.
                                        let corner_at = work.vertices[v].point;
                                        let far =
                                            |x: usize| work.vertices[x].point.distance(corner_at);
                                        let theirs_away = other.away(their_end);
                                        let out = if far(step.2) > far(tip) {
                                            theirs_away
                                        } else {
                                            rolled.away(end)
                                        };
                                        let face = mitre_step(
                                            &work,
                                            &step.3,
                                            [step.1, upper?, edge],
                                            out,
                                            within,
                                        )?;
                                        work.faces.push(Face {
                                            name: Some(format!("{id}/v{v}/step")),
                                            ..face
                                        });
                                        touched.push(work.faces.len() - 1);
                                    }
                                }
                                (edge, Arc::new(cut.in_blend))
                            }
                            (None, None, None) => return None,
                        };
                        sections[end] = edge;
                        blend_ends[end] = Some(pcurve);
                        flipped[end] = work.edges[edge].ends[0] != corners[end][0];
                        continue;
                    }
                    let beside_it = |j: usize| {
                        (0..found.len()).find(|&n| {
                            n != k
                                && found[n].1.vertices.contains(&v)
                                && found[n].1.faces.contains(&rolled.faces[j])
                        })
                    };
                    let others = [beside_it(0)?, beside_it(1)?];
                    if others[0] == others[1] {
                        return None;
                    }
                    let mut theirs = Vec::new();
                    for n in others {
                        let tool = tool_of(n)?;
                        let side = format!("{id}/e{n}/side/e0");
                        let face = tool
                            .0
                            .faces
                            .iter()
                            .find(|f| f.name.as_deref() == Some(side.as_str()))?;
                        theirs.push(face.surface.clone());
                    }
                    let uv = |j: usize, t: f64| rails[j].1.pcurve.point_at(t);
                    let span = (
                        rails[0].2.0.max(rails[1].2.0),
                        rails[0].2.1.min(rails[1].2.1),
                    );
                    let end_at = if end == 0 { t0 } else { t1 };
                    let within = tol * 4.0;
                    let meets: Vec<Meets<'_>> = theirs
                        .iter()
                        .map(|third| {
                            let mut meets = Meets::new(
                                &blend.surface,
                                &uv,
                                span,
                                third,
                                (end_at, corner),
                                within,
                            );
                            // (Two rounds touch where their rails cross
                            // in the face they share.)
                            meets.touch = true;
                            meets
                        })
                        .collect();
                    let held = within * 16.0;
                    if kind(v) == Corner::Mitre {
                        // The blend ends where it is cut first, coming
                        // along its edge to the corner: by the blend
                        // beside it on its first rail's face, by the
                        // one beside it on its second's, or by the face
                        // those two share — the third at the corner.
                        // Mostly by the one and then the other, from
                        // its first rail to where all three meet and
                        // on to its second; but a blend much wider
                        // than the two beside it reaches the third
                        // face between them, and those two each end
                        // against it all the way across.
                        let third = {
                            let (a, b) = (found[others[0]].1.faces, found[others[1]].1.faces);
                            a.into_iter()
                                .find(|f| b.contains(f) && !rolled.faces.contains(f))
                        };
                        let floor = third.map(|f| work.faces[f].surface.clone());
                        let meets_floor = floor.as_ref().map(|floor| {
                            Meets::new(&blend.surface, &uv, span, floor, (end_at, corner), within)
                        });
                        let inward = if end == 0 { 1.0 } else { -1.0 };
                        let cut = |share: f64| -> Option<usize> {
                            let along = [
                                meets[0].at(share).map(|r| r.0),
                                meets[1].at(share).map(|r| r.0),
                                meets_floor.as_ref().and_then(|m| m.at(share)).map(|r| r.0),
                            ];
                            let depth = |which: usize| along[which].map(|t| (t - end_at) * inward);
                            (0..3)
                                .filter(|which| depth(*which).is_some())
                                .max_by(|x, y| {
                                    depth(*x)
                                        .unwrap_or(0.0)
                                        .total_cmp(&depth(*y).unwrap_or(0.0))
                                })
                        };
                        const PLACES: usize = 32;
                        let mut runs: Vec<(usize, f64, f64)> = Vec::new();
                        let mut last = (0.0, cut(0.0)?);
                        runs.push((last.1, 0.0, 1.0));
                        for i in 1..=PLACES {
                            let share = i as f64 / PLACES as f64;
                            let which = cut(share)?;
                            if which != last.1 {
                                // (Where the one gives way to the
                                // other.)
                                let (mut lo, mut hi) = (last.0, share);
                                for _ in 0..50 {
                                    let middle = (lo + hi) / 2.0;
                                    if cut(middle)? == last.1 {
                                        lo = middle;
                                    } else {
                                        hi = middle;
                                    }
                                }
                                let turn = (lo + hi) / 2.0;
                                runs.last_mut()?.2 = turn;
                                runs.push((which, turn, 1.0));
                            }
                            last = (share, which);
                        }
                        let order: Vec<usize> = runs.iter().map(|r| r.0).collect();
                        if !matches!(order[..], [0, 1] | [0] | [1] | [0, 2, 1]) {
                            return None;
                        }
                        let at_share = |which: usize, share: f64| match which {
                            2 => meets_floor.as_ref()?.at(share),
                            _ => meets[which].at(share),
                        };
                        // The vertices along it: its rails' ends, and
                        // where it turns from one cut to the next.
                        let vertex =
                            |work: &mut Solid, known: Option<usize>, point: Point3| match known {
                                Some(at) => {
                                    (work.vertices[at].point.distance(point) <= held).then_some(at)
                                }
                                None => {
                                    work.vertices.push(Vertex {
                                        point,
                                        tolerance: held,
                                        name: None,
                                    });
                                    Some(work.vertices.len() - 1)
                                }
                            };
                        let (first, last) = (order[0], order[order.len() - 1]);
                        let (start, finish) = (at_share(first, 0.0)?, at_share(last, 1.0)?);
                        ts[end] = [start.0, finish.0];
                        // (A rail's end is the end of the other blend's
                        // rail in that face too — unless this one ends
                        // against the blend across from that face all
                        // the way: then it is its own.)
                        let mut stops = Vec::new();
                        for (j, own, point) in [(0, first == 0, start.2), (1, last == 1, finish.2)]
                        {
                            let at = if own {
                                let key = (v, rolled.faces[j]);
                                let at = vertex(&mut work, mitre_feet.get(&key).copied(), point)?;
                                mitre_feet.insert(key, at);
                                at
                            } else {
                                let key = (v, k);
                                let at = vertex(&mut work, reach_feet.get(&key).copied(), point)?;
                                reach_feet.insert(key, at);
                                at
                            };
                            corners[end][j] = at;
                            if j == 0 {
                                stops.push(at);
                            }
                        }
                        for pair in runs.windows(2) {
                            let ((before, _, turn), (after, ..)) = (pair[0], pair[1]);
                            let point = at_share(before, turn)?.2;
                            let at = match (before, after) {
                                (0, 1) => {
                                    let at = vertex(&mut work, mitre_tips.get(&v).copied(), point)?;
                                    mitre_tips.insert(v, at);
                                    at
                                }
                                // (Where one beside it ends on the third
                                // face: that one's own rail's end.)
                                (0, 2) | (2, 1) => {
                                    let key = (v, others[usize::from(before == 2)]);
                                    let at =
                                        vertex(&mut work, reach_feet.get(&key).copied(), point)?;
                                    reach_feet.insert(key, at);
                                    at
                                }
                                _ => return None,
                            };
                            stops.push(at);
                        }
                        stops.push(corners[end][1]);
                        for (i, &(which, from, to)) in runs.iter().enumerate() {
                            let ends = [stops[i], stops[i + 1]];
                            let (edge, pcurve) = if which == 2 {
                                // Along the third face: an edge that
                                // face's border goes along, between the
                                // rails of the two blends beside this.
                                let found = meets_floor.as_ref()?.curve((from, to))?;
                                work.edges.push(Edge {
                                    curve: Arc::new(found.curve),
                                    range: (0.0, 1.0),
                                    ends,
                                    tolerance: held.max(found.off * 1.5),
                                    name: None,
                                    also: Vec::new(),
                                    smooth: false,
                                });
                                let edge = work.edges.len() - 1;
                                gaps.push((third?, edge, ends, Some(Arc::new(found.in_face))));
                                (edge, Arc::new(found.in_blend))
                            } else {
                                let other = others[which];
                                let key = (v, k.min(other), k.max(other));
                                match mitres.get(&key) {
                                    Some((edge, pcurve)) => (*edge, pcurve.clone()),
                                    None => {
                                        let found = meets[which].curve((from, to))?;
                                        work.edges.push(Edge {
                                            curve: Arc::new(found.curve),
                                            range: (0.0, 1.0),
                                            ends,
                                            tolerance: held.max(found.off * 1.5),
                                            name: None,
                                            also: Vec::new(),
                                            smooth: false,
                                        });
                                        let edge = work.edges.len() - 1;
                                        mitres.insert(key, (edge, Arc::new(found.in_face)));
                                        (edge, Arc::new(found.in_blend))
                                    }
                                }
                            };
                            let against = work.edges[edge].ends[0] != ends[0];
                            if i == 0 {
                                sections[end] = edge;
                                blend_ends[end] = Some(pcurve);
                                flipped[end] = against;
                            } else {
                                more[end].push((edge, pcurve, against));
                            }
                        }
                        continue;
                    }
                    // A rail's end is the end of the other blend's rail
                    // in that face too.
                    let (first, last) = (meets[0].at(0.0)?, meets[1].at(1.0)?);
                    ts[end] = [first.0, last.0];
                    for (j, point) in [(0, first.2), (1, last.2)] {
                        let key = (v, rolled.faces[j]);
                        let at = mitre_feet.get(&key).copied().unwrap_or_else(|| {
                            work.vertices.push(Vertex {
                                point,
                                tolerance: held,
                                name: None,
                            });
                            work.vertices.len() - 1
                        });
                        mitre_feet.insert(key, at);
                        corners[end][j] = at;
                    }
                    // The blend ends in the straight line between the
                    // two, if that lies in it — as a flat cut's does: a
                    // side of the flat face that closes the corner.
                    let (from, to) = (first.2, last.2);
                    let line =
                        Curve3::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![from, to], None).ok()?;
                    let (pcurve, strays) = workpiece_boolean::geometry::pcurve(
                        &blend.surface,
                        &line,
                        (0.0, 1.0),
                        (0.0, first.3),
                        tol,
                    )?;
                    if strays > tol * 16.0 {
                        return None;
                    }
                    work.edges.push(Edge {
                        curve: Arc::new(line),
                        range: (0.0, 1.0),
                        ends: corners[end],
                        tolerance: held,
                        name: None,
                        also: Vec::new(),
                        smooth: false,
                    });
                    sections[end] = work.edges.len() - 1;
                    blend_ends[end] = Some(Arc::new(pcurve));
                    flat_sides.entry(v).or_default().push(sections[end]);
                    continue;
                }
                if cornered[end] {
                    let side = patches[&v].sides.iter().find(|s| {
                        s.1 == corners[end] || s.1 == [corners[end][1], corners[end][0]]
                    })?;
                    sections[end] = side.0;
                    flipped[end] = side.1 != corners[end];
                    spans[end] = work.edges[side.0].range;
                    continue;
                }
                if joined[end] {
                    parted[end] = true;
                    // (Made by the blend it runs on into: the same
                    // section, if it is.)
                    let (_, made, at) = &joints[&v];
                    let middle = section_at(station)?.point_at(0.5);
                    if middle.distance(at[2]) > tol {
                        return None;
                    }
                    sections[end] = *made;
                    continue;
                }
                let others: Vec<usize> = (0..solid.edges.len())
                    .filter(|&e| !blended.contains(&e) && work.edges[e].ends.contains(&v))
                    .collect();
                if let &[_, other] = &ending(v)[..] {
                    // Another blend runs on from here: on each side,
                    // in the same face — or in the next, and the edge
                    // between the two faces ends at the rail.
                    let other = if found[other].0 == edge {
                        ending(v)[0]
                    } else {
                        other
                    };
                    let theirs = found[other].1.faces;
                    let on = station.faces(rolled);
                    // (The faces the other one's rails are on, where
                    // it starts from here.)
                    let it = &found[other].1;
                    let their_end = if it.vertices[0] == v {
                        it.range.0
                    } else {
                        it.range.1
                    };
                    let theirs_on = it.station(their_end, None).ok()?.faces(it);
                    for (j, &own) in rolled.faces.iter().enumerate() {
                        // (A rail that is on a face of the other's — or
                        // the other's rail on the face it is on — has
                        // nothing between to end on: the two go on into
                        // each other within a face.)
                        if theirs.contains(&own)
                            || theirs.contains(&on[j])
                            || theirs_on.contains(&on[j])
                        {
                            // (But for an edge of that face that ends at
                            // the vertex between the two — a seam of it:
                            // the rails meet on it, and it ends there.)
                            let seamed = (0..solid.edges.len()).any(|e| {
                                work.edges[e].ends.contains(&v)
                                    && beside(&work, e) == [on[j], on[j]]
                            });
                            if seamed
                                && let Some(there) =
                                    lands(&mut work, on[j], corners[end][j], tol * 16.0)
                                && there != corners[end][j]
                            {
                                dead_vertices.push(corners[end][j]);
                                corners[end][j] = there;
                            }
                            continue;
                        }
                        // (Wherever on that face's border the rail
                        // ends: the edge between the two faces, or one
                        // past it.)
                        let there = lands(&mut work, own, corners[end][j], tol * 16.0)?;
                        if there != corners[end][j] {
                            dead_vertices.push(corners[end][j]);
                            corners[end][j] = there;
                        }
                    }
                    parted[end] = true;
                    let section = section_at(station)?;
                    let middle = section.point_at(0.5);
                    work.edges.push(Edge {
                        curve: Arc::new(section),
                        range: (0.0, 1.0),
                        ends: corners[end],
                        tolerance: tol,
                        name: None,
                        also: Vec::new(),
                        smooth: false,
                    });
                    sections[end] = work.edges.len() - 1;
                    let at = [station.rails[0], station.rails[1], middle];
                    joints.insert(v, (corners[end], sections[end], at));
                    continue;
                }
                // The face the blend ends on: the one at the vertex that
                // neither rail is on. Where there is one such, its
                // border is parted where the rails end — on whatever
                // edges of it that is, the two beside the blended edge
                // or others past them — and of the two stretches
                // between, the one with the vertex gives way to the
                // blend's end.
                let on = stations[end].faces(rolled);
                // (Not one that a face beside the edge runs on into
                // across seams of one smooth surface: the blend's own
                // faces, as they go on past the vertex.)
                let sheet = sheet_at(&work, v, &rolled.faces);
                let ends_on: Vec<usize> = (0..work.faces.len())
                    .filter(|f| {
                        !rolled.faces.contains(f)
                            && !sheet.contains(f)
                            && !on.contains(f)
                            && !between.contains(f)
                            && work.faces[*f].loops.iter().flatten().any(|step| {
                                let (a, b) = work.ends(step);
                                a == v || b == v
                            })
                    })
                    .collect();
                if let &[c] = &ends_on[..] {
                    let corner = solid.vertices[v].point;
                    let planar_on = |surface: &NurbsSurface| {
                        section_at(station).and_then(|section| {
                            let flat = Flat::of(surface, tol)?;
                            let pcurve = flat.curve(&section)?;
                            lies(surface, &pcurve, &section, (0.0, 1.0), tol)
                                .then_some((section, pcurve))
                        })
                    };
                    let reach = station
                        .rails
                        .iter()
                        .map(|rail| rail.distance(station.at))
                        .fold(0.0, f64::max);
                    // (A blend of an outside edge whose end face turns in
                    // past the vertex, where a seam of one of its faces
                    // goes on from that face's rim: the end is laid in
                    // that face's surface laid on along the seam, a face
                    // of its own ([`swept_on`], [`over_end`]).)
                    let along = if rolled.convex {
                        swept_on(&work, c, v, rolled.faces, reach * 4.0)
                    } else {
                        None
                    };
                    let along = along.map(|(j, seam, surface)| (j, seam, Arc::new(surface)));
                    let end_surface = match &along {
                        Some((.., surface)) => surface.clone(),
                        None => work.faces[c].surface.clone(),
                    };
                    let mut planar = planar_on(&end_surface);
                    // (A blend of an outside edge whose end is past a
                    // flat face's rim, in its plane: the face's surface
                    // laid out that far — as far as the blend reaches
                    // from its edge, and as much again — for the face to
                    // grow over the end.)
                    if planar.is_none()
                        && rolled.convex
                        && along.is_none()
                        && let Some(wider) = widened(&work.faces[c].surface, reach * 4.0)
                    {
                        planar = planar_on(&wider);
                        if planar.is_some() {
                            work.faces[c].surface = Arc::new(wider);
                            wide.push(c);
                        }
                    }
                    let (section, pcurve, strays) = match planar {
                        Some((section, pcurve)) => (section, pcurve, 0.0),
                        None => {
                            if !ran_on {
                                return None;
                            }
                            let uv = |j: usize, t: f64| rails[j].1.pcurve.point_at(t);
                            let span = (
                                rails[0].2.0.max(rails[1].2.0),
                                rails[0].2.1.min(rails[1].2.1),
                            );
                            let end_at = if end == 0 { t0 } else { t1 };
                            let meet = |surface: &NurbsSurface| {
                                Meets::new(
                                    &blend.surface,
                                    &uv,
                                    span,
                                    surface,
                                    (end_at, corner),
                                    tol * 4.0,
                                )
                                .curve((0.0, 1.0))
                            };
                            let found = match meet(&end_surface) {
                                Some(found) => found,
                                None if along.is_some() => return None,
                                // (A blend of an inside edge ends beside
                                // the face, where the face is to come: a
                                // flat face's surface is laid out that
                                // far, where it does not reach — as far
                                // as the blend reaches from its edge, and
                                // as much again. So does a blend of an
                                // outside edge whose end face grows over
                                // its end; a curved one's surface is run
                                // on as it goes.)
                                None => {
                                    let surface = &work.faces[c].surface;
                                    let flat = widened(surface, reach * 4.0);
                                    let is_flat = flat.is_some();
                                    let wider = match flat {
                                        Some(wider) => wider,
                                        None if rolled.convex => {
                                            (*crate::roll::run_on(surface, reach * 4.0)).clone()
                                        }
                                        None => return None,
                                    };
                                    // (Or, where that curls away from the
                                    // blend, run on straight.)
                                    let (wider, found) = match meet(&wider) {
                                        Some(found) => (wider, Some(found)),
                                        None if !is_flat => {
                                            match crate::roll::run_on_straight(surface, reach * 4.0)
                                            {
                                                Some(straight) => {
                                                    let found = meet(&straight);
                                                    (straight, found)
                                                }
                                                None => (wider, None),
                                            }
                                        }
                                        None => (wider, None),
                                    };
                                    let found = found?;
                                    work.faces[c].surface = Arc::new(wider);
                                    if is_flat {
                                        wide.push(c);
                                    }
                                    found
                                }
                            };
                            for j in 0..2 {
                                ts[end][j] = found.at[j];
                                let vertex = &mut work.vertices[corners[end][j]];
                                vertex.point = found.curve.point_at(j as f64);
                                vertex.tolerance = vertex.tolerance.max(found.off * 4.0);
                            }
                            blend_ends[end] = Some(Arc::new(found.in_blend));
                            (found.curve, Arc::new(found.in_face), found.off)
                        }
                    };
                    let held = tol.max(strays * 4.0) * 16.0;
                    // (The edges laid where a face beside the end grows.)
                    let mut grown: Vec<usize> = Vec::new();
                    // (The rail whose end is past the face the blend
                    // ends on, where that face grows over the end.)
                    let mut over: Option<usize> = None;
                    for j in 0..2 {
                        if let Some(there) = lands(&mut work, c, corners[end][j], held) {
                            if there != corners[end][j] {
                                dead_vertices.push(corners[end][j]);
                                corners[end][j] = there;
                            }
                            continue;
                        }
                        // On no edge of the face's border: a blend of an
                        // outside edge whose end face turns in past the
                        // vertex (a wall of a hole, at its corner) has
                        // that face grow over its end ([`over_end`]);
                        if rolled.convex {
                            if over.replace(j).is_some() {
                                return None;
                            }
                            continue;
                        }
                        // a blend of an inside edge leaves the face its
                        // rail is in larger at the end, past the vertex —
                        // there that face and the one the blend ends on
                        // meet farther on than they did, as far as the
                        // rail's end.
                        let own = rolled.faces[j];
                        if on[j] != own || Flat::of(&work.faces[c].surface, tol).is_none() {
                            return None;
                        }
                        let mut shared = (0..work.edges.len()).filter(|&e| {
                            let faces = beside(&work, e);
                            !blended.contains(&e)
                                && work.edges[e].ends.contains(&v)
                                && faces.contains(&c)
                                && faces.contains(&own)
                        });
                        let (Some(shared), None) = (shared.next(), shared.next()) else {
                            return None;
                        };
                        // (The edge between the two that went on from
                        // the vertex goes on from the rail's end instead,
                        // all of it laid anew: one edge, as it was.)
                        let it = work.edges[shared].clone();
                        let starts = it.ends[0] == v;
                        // (A straight one, in flat faces: itself, that
                        // much longer.)
                        let straight = (|| {
                            let &[a, b] = it.curve.control_points() else {
                                return None;
                            };
                            let (t0, t1) = it.curve.domain();
                            let reached = work.vertices[corners[end][j]].point;
                            let way = b - a;
                            let at = t0 + (reached - a).dot(way) / way.length_squared() * (t1 - t0);
                            let range = if starts {
                                (at, it.range.1)
                            } else {
                                (it.range.0, at)
                            };
                            let curve = longer3(&it.curve, range)?;
                            if curve.point_at(at).distance(reached) > held {
                                return None;
                            }
                            let mut lines = Vec::new();
                            for face in [c, own] {
                                let (l, s) = step_of(&work, face, shared)?;
                                let line = longer2(&work.faces[face].loops[l][s].pcurve, range)?;
                                let uv = line.point_at(at);
                                let there = work.faces[face].surface.point_at(uv.x, uv.y);
                                if there.distance(reached) > held {
                                    return None;
                                }
                                lines.push((face, l, s, line));
                            }
                            Some((curve, range, lines))
                        })();
                        if let Some((curve, range, lines)) = straight {
                            // (From 0 to 1 over its length, as a line is
                            // laid out anew.)
                            let unit = vec![0.0, 0.0, 1.0, 1.0];
                            let ends = vec![curve.point_at(range.0), curve.point_at(range.1)];
                            let longer = &mut work.edges[shared];
                            longer.curve = Arc::new(Curve3::new(1, unit.clone(), ends, None).ok()?);
                            longer.range = (0.0, 1.0);
                            longer.ends[usize::from(!starts)] = corners[end][j];
                            for (face, l, s, line) in lines {
                                let ends = vec![line.point_at(range.0), line.point_at(range.1)];
                                let line = Curve2::new(1, unit.clone(), ends, None).ok()?;
                                work.faces[face].loops[l][s].pcurve = Arc::new(line);
                            }
                            grown.push(shared);
                            continue;
                        }
                        let (l, s) = step_of(&work, own, shared)?;
                        let lay = &work.faces[own].loops[l][s].pcurve;
                        let reached = work.vertices[corners[end][j]].point;
                        let (ends, seed) = if starts {
                            ((reached, it.point(it.range.1)), station.uv()[j])
                        } else {
                            ((it.point(it.range.0), reached), lay.point_at(it.range.0))
                        };
                        let (curve, in_end, in_own, off) = between_two(
                            &work.faces[c].surface.clone(),
                            &work.faces[own].surface.clone(),
                            ends,
                            seed,
                            tol * 4.0,
                        )?;
                        let longer = &mut work.edges[shared];
                        longer.curve = Arc::new(curve);
                        longer.range = (0.0, 1.0);
                        longer.ends[usize::from(!starts)] = corners[end][j];
                        longer.tolerance = longer.tolerance.max(held.max(off * 1.5));
                        for (face, pcurve) in [(c, in_end), (own, in_own)] {
                            let (l, s) = step_of(&work, face, shared)?;
                            work.faces[face].loops[l][s].pcurve = Arc::new(pcurve);
                        }
                        grown.push(shared);
                    }
                    work.edges.push(Edge {
                        curve: Arc::new(section),
                        range: (0.0, 1.0),
                        ends: corners[end],
                        tolerance: tol.max(strays * 1.5),
                        name: None,
                        also: Vec::new(),
                        smooth: false,
                    });
                    sections[end] = work.edges.len() - 1;
                    if over.is_none() && along.is_some() {
                        return None;
                    }
                    if let Some(j) = over {
                        let own = rolled.faces[j];
                        let near = held.max(work.vertices[v].tolerance);
                        let cap = match &along {
                            Some((jj, seam, surface)) if *jj == j => Some((*seam, surface.clone())),
                            Some(_) => return None,
                            None => None,
                        };
                        let faces_before = work.faces.len();
                        let reached = over_end(
                            &mut work,
                            (c, own, rolled.faces[1 - j]),
                            v,
                            edge,
                            (sections[end], pcurve),
                            corners[end],
                            j,
                            near,
                            cap,
                        )?;
                        if work.faces.len() > faces_before {
                            touched.push(work.faces.len() - 1);
                        }
                        if reached != corners[end][j] {
                            dead_vertices.push(corners[end][j]);
                            corners[end][j] = reached;
                            work.edges[sections[end]].ends[j] = reached;
                        }
                        touched.extend([c, own]);
                        stay.push(v);
                        parted[end] = true;
                        continue;
                    }
                    // (The stretch with the vertex — but not the one with
                    // an edge that was laid on past it just now.)
                    chord(&mut work, c, sections[end], pcurve, &|work, steps| {
                        let new = |step: &&Use| matches!(step.walk, Walk::Edge { edge, .. } if grown.contains(&edge));
                        Some(
                            !steps.iter().any(new)
                                && steps.iter().any(|step| {
                                    let (a, b) = work.ends(step);
                                    a == v || b == v
                                }),
                        )
                    })?;
                    touched.push(c);
                    parted[end] = true;
                    continue;
                }
                // (Of more faces than two that neither rail is on, where
                // all but two touch the vertex only across seams of one
                // smooth surface with those: the two that do not.)
                let shy = |f: usize| {
                    (0..work.edges.len()).all(|e| {
                        !work.edges[e].ends.contains(&v)
                            || work.edges[e].smooth
                            || !beside(&work, e).contains(&f)
                    })
                };
                let ends_on = if ends_on.len() > 2 {
                    let bold: Vec<usize> = ends_on.iter().copied().filter(|f| !shy(*f)).collect();
                    let joined = bold.len() == 2 && {
                        let sheet = sheet_at(&work, v, &bold);
                        ends_on.iter().all(|f| sheet.contains(f))
                    };
                    if joined { bold } else { ends_on }
                } else {
                    ends_on
                };
                if !rolled.convex && ends_on.len() == 2 && ran_on {
                    // A blend of an inside edge, ending where two faces
                    // that are one surface run on into each other — one
                    // beside each of its own two: what it adds ends on
                    // that surface, beside both, in a face of its own —
                    // between the curve its surface meets that surface
                    // in and the two edges that met at the vertex, as far
                    // as its rails. The vertex stays.
                    let meets_at = |f: usize, g: usize| -> Option<usize> {
                        let mut found = (0..work.edges.len()).filter(|&e| {
                            let faces = beside(&work, e);
                            !blended.contains(&e)
                                && work.edges[e].ends.contains(&v)
                                && faces.contains(&f)
                                && faces.contains(&g)
                        });
                        match (found.next(), found.next()) {
                            (Some(e), None) => Some(e),
                            _ => None,
                        }
                    };
                    let beside_own = |own: usize| {
                        ends_on
                            .iter()
                            .copied()
                            .find(|c| meets_at(*c, own).is_some())
                    };
                    let (c0, c1) = (beside_own(rolled.faces[0])?, beside_own(rolled.faces[1])?);
                    if c0 == c1 {
                        return None;
                    }
                    let corner = solid.vertices[v].point;
                    let reach = station
                        .rails
                        .iter()
                        .map(|rail| rail.distance(station.at))
                        .fold(0.0, f64::max);
                    let uv = |j: usize, t: f64| rails[j].1.pcurve.point_at(t);
                    let span = (
                        rails[0].2.0.max(rails[1].2.0),
                        rails[0].2.1.min(rails[1].2.1),
                    );
                    let end_at = if end == 0 { t0 } else { t1 };
                    // Two faces that are one smooth surface, but for a
                    // seam between them or more faces between (patches
                    // of a subdivided surface, around a hole's corner):
                    // what the blend adds ends on that surface where it
                    // has none, in a face of its own ([`filled_end`]).
                    if sheet_at(&work, v, &[c0]).contains(&c1) {
                        // (Each as far across from its own rail as the
                        // blend meets it before it meets the other.)
                        let meet = |c: usize, shares: (f64, f64)| {
                            let surface = &work.faces[c].surface;
                            let wider = widened(surface, reach * 4.0)
                                .map(Arc::new)
                                .unwrap_or_else(|| crate::roll::run_on(surface, reach * 4.0));
                            Meets::new(
                                &blend.surface,
                                &uv,
                                span,
                                &wider,
                                (end_at, corner),
                                tol * 4.0,
                            )
                            .curve(shares)
                        };
                        let found = [0.5, 0.3, 0.15].into_iter().find_map(|far| {
                            Some((meet(c0, (0.0, far))?, meet(c1, (1.0 - far, 1.0))?, far))
                        });
                        let (a, b, far) = found?;
                        let (first, last) = (corners[end][0], corners[end][1]);
                        ts[end] = [a.at[0], b.at[1]];
                        let strays = a.off.max(b.off);
                        let held = tol.max(strays * 4.0) * 16.0;
                        for (at, point) in [
                            (first, a.curve.point_at(0.0)),
                            (last, b.curve.point_at(1.0)),
                        ] {
                            let vertex = &mut work.vertices[at];
                            vertex.point = point;
                            vertex.tolerance = vertex.tolerance.max(strays * 4.0);
                        }
                        for (j, c) in [(0, c0), (1, c1)] {
                            if lands(&mut work, c, corners[end][j], held)? != corners[end][j] {
                                return None;
                            }
                        }
                        let (across, in_blend) = filled_end(
                            &mut work,
                            v,
                            (c0, c1),
                            corners[end],
                            (&blend.surface, &a, &b, far),
                            held,
                        )?;
                        sections[end] = across;
                        blend_ends[end] = Some(Arc::new(in_blend));
                        touched.extend([c0, c1, work.faces.len() - 1]);
                        stay.push(v);
                        parted[end] = true;
                        continue;
                    }
                    // Two flat faces that meet at an angle there: what
                    // the blend adds is cut back to the planes of both —
                    // it ends in the first, which grows as far, and
                    // then in the second's plane beside that face, in a
                    // wall of its own; the two meet in a straight edge
                    // from the vertex, and the wall and the face the
                    // second rail is in, in an edge from the vertex to
                    // that rail's end. The vertex stays.
                    let flats = (
                        widened(&work.faces[c0].surface, reach * 4.0),
                        widened(&work.faces[c1].surface, reach * 4.0),
                    );
                    if let (Some(plane0), Some(plane1)) = flats {
                        let shared = meets_at(c0, c1)?;
                        let within = tol * 4.0;
                        let meets0 = Meets::new(
                            &blend.surface,
                            &uv,
                            span,
                            &plane0,
                            (end_at, corner),
                            within,
                        );
                        let level = crosses(&meets0, &plane1, 0.0);
                        // (Level with the first face where it ends —
                        // the edge ends where its other face touches
                        // that one: the blend meets the first face as
                        // far across as its last section does, and
                        // never comes to the second's plane as it is.
                        // It ends in that section then: the wall is in
                        // the plane square to the edge.)
                        let (plane1, out1) = match level {
                            Some(_) => (plane1, work.faces[c1].outward),
                            None => {
                                let away = rolled.away(end);
                                let (u, w) = away.any_orthonormal_pair();
                                let at = |a: f64, b: f64| corner + (u * a + w * b) * reach * 4.0;
                                let square = NurbsSurface::new(
                                    1,
                                    1,
                                    vec![0.0, 0.0, 1.0, 1.0],
                                    vec![0.0, 0.0, 1.0, 1.0],
                                    2,
                                    2,
                                    vec![
                                        at(-1.0, -1.0),
                                        at(-1.0, 1.0),
                                        at(1.0, -1.0),
                                        at(1.0, 1.0),
                                    ],
                                    None,
                                )
                                .ok()?;
                                let out = Flat::of(&square, tol)?.normal.dot(away) < 0.0;
                                (square, out)
                            }
                        };
                        let meets1 = Meets::new(
                            &blend.surface,
                            &uv,
                            span,
                            &plane1,
                            (end_at, corner),
                            within,
                        );
                        let (a, over) = match level {
                            Some(over) => (meets0.curve((0.0, over))?, over),
                            None => {
                                let reaches = |share: f64| meets0.at(share).is_some();
                                if !reaches(0.0) || reaches(1.0) {
                                    return None;
                                }
                                let (mut lo, mut hi) = (0.0, 1.0);
                                for _ in 0..40 {
                                    let middle = (lo + hi) / 2.0;
                                    if reaches(middle) {
                                        lo = middle;
                                    } else {
                                        hi = middle;
                                    }
                                }
                                // (That cut touches the last section
                                // where it leaves it: it is followed
                                // along the edge — at each place along,
                                // how far across the blend it is — not
                                // across.)
                                let (from, start, ..) = meets0.at(0.0)?;
                                let followed = |to: f64, seed: f64| -> Option<Ending> {
                                    let across = |j: usize, share: f64| {
                                        let t = if j == 0 { from } else { to };
                                        uv(0, t).lerp(uv(1, t), share)
                                    };
                                    // (Which is the blend's own (u, v)
                                    // only where its sections lie in
                                    // that evenly along the edge.)
                                    for (x, share) in [(0.3, 0.2), (0.6, 0.7)] {
                                        let t = from + (to - from) * x;
                                        let truly = uv(0, t).lerp(uv(1, t), share);
                                        let said = across(0, share).lerp(across(1, share), x);
                                        if truly.distance(said) > 1e-9 * (1.0 + truly.length()) {
                                            return None;
                                        }
                                    }
                                    let along = Meets::new(
                                        &blend.surface,
                                        &across,
                                        (0.0, 1.0),
                                        &plane0,
                                        (seed, corner),
                                        within,
                                    );
                                    *along.known.borrow_mut() =
                                        vec![(0.0, 0.0, start), (1.0, seed, start)];
                                    along.curve((0.0, 1.0))
                                };
                                let mut cut = followed(end_at, lo)?;
                                let lo = cut.at[1];
                                cut.at = [from, end_at];
                                (cut, lo)
                            }
                        };
                        let b = meets1.curve((over, 1.0))?;
                        let strays = a.off.max(b.off);
                        let held = tol.max(strays * 4.0) * 16.0;
                        // (Ended in its last section, the second rail
                        // ends where the edge does.)
                        ts[end] = [a.at[0], if level.is_some() { b.at[1] } else { end_at }];
                        let (first, last) = (corners[end][0], corners[end][1]);
                        for (at, point) in [
                            (first, a.curve.point_at(0.0)),
                            (last, b.curve.point_at(1.0)),
                        ] {
                            let vertex = &mut work.vertices[at];
                            vertex.point = point;
                            vertex.tolerance = vertex.tolerance.max(strays * 4.0);
                        }
                        // (Where the end turns from the one plane into
                        // the other: in both.)
                        let mut turn = a.curve.point_at(1.0);
                        for _ in 0..4 {
                            for plane in [&plane0, &plane1] {
                                let flat = Flat::of(plane, tol)?;
                                turn -= flat.normal * (turn - flat.origin).dot(flat.normal);
                            }
                        }
                        work.vertices.push(Vertex {
                            point: turn,
                            tolerance: held,
                            name: None,
                        });
                        let middle = work.vertices.len() - 1;
                        // The first face, laid out as far; its border
                        // parted where the first rail ends.
                        work.faces[c0].surface = Arc::new(plane0);
                        wide.push(c0);
                        if lands(&mut work, c0, first, held)? != first {
                            return None;
                        }
                        // The edge the two planes meet in, from the
                        // vertex to where the end turns.
                        let line =
                            Curve3::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![corner, turn], None)
                                .ok()?;
                        // (As nearly in them as the vertex is.)
                        let near = held.max(work.vertices[v].tolerance);
                        let in_first = Flat::of(&work.faces[c0].surface, near)?.curve(&line)?;
                        let in_wall = Flat::of(&plane1, near)?.curve(&line)?;
                        work.edges.push(Edge {
                            curve: Arc::new(line),
                            range: (0.0, 1.0),
                            ends: [v, middle],
                            tolerance: held,
                            name: None,
                            also: Vec::new(),
                            smooth: false,
                        });
                        let seam = work.edges.len() - 1;
                        let (l, s) = step_of(&work, c0, shared)?;
                        let leaves = work.ends(&work.faces[c0].loops[l][s]).0 == v;
                        let walk = Walk::Edge {
                            edge: seam,
                            reversed: leaves,
                        };
                        let at = if leaves { s } else { s + 1 };
                        work.faces[c0].loops[l].insert(
                            at,
                            Use {
                                walk,
                                pcurve: in_first,
                            },
                        );
                        // The end's first piece, in the first face.
                        work.edges.push(Edge {
                            curve: Arc::new(a.curve),
                            range: (0.0, 1.0),
                            ends: [first, middle],
                            tolerance: tol.max(strays * 1.5),
                            name: None,
                            also: Vec::new(),
                            smooth: false,
                        });
                        sections[end] = work.edges.len() - 1;
                        blend_ends[end] = Some(Arc::new(a.in_blend));
                        chord(
                            &mut work,
                            c0,
                            sections[end],
                            Arc::new(a.in_face),
                            &|work, steps| {
                                let new = |step: &&Use| matches!(step.walk, Walk::Edge { edge, .. } if edge == seam);
                                Some(
                                    !steps.iter().any(new)
                                        && steps.iter().any(|step| {
                                            let (a, b) = work.ends(step);
                                            a == v || b == v
                                        }),
                                )
                            },
                        )?;
                        // Its second piece, in the wall.
                        work.edges.push(Edge {
                            curve: Arc::new(b.curve),
                            range: (0.0, 1.0),
                            ends: [middle, last],
                            tolerance: tol.max(strays * 1.5),
                            name: None,
                            also: Vec::new(),
                            smooth: false,
                        });
                        let second = work.edges.len() - 1;
                        more[end].push((second, Arc::new(b.in_blend), false));
                        // The wall's edge with the face the second rail
                        // is in, from the vertex to that rail's end.
                        let own = rolled.faces[1];
                        let reached = work.vertices[last].point;
                        let (curve, wall_side, in_own, off) = between_two(
                            &plane1,
                            &work.faces[own].surface.clone(),
                            (corner, reached),
                            station.uv()[1],
                            within,
                        )?;
                        work.edges.push(Edge {
                            curve: Arc::new(curve),
                            range: (0.0, 1.0),
                            ends: [v, last],
                            tolerance: held.max(off * 1.5),
                            name: None,
                            also: Vec::new(),
                            smooth: false,
                        });
                        let side = work.edges.len() - 1;
                        let (l, s) = step_of(&work, own, edge)?;
                        let comes = work.ends(&work.faces[own].loops[l][s]).1 == v;
                        let walk = Walk::Edge {
                            edge: side,
                            reversed: comes,
                        };
                        let at = if comes { s + 1 } else { s };
                        work.faces[own].loops[l].insert(
                            at,
                            Use {
                                walk,
                                pcurve: Arc::new(in_own),
                            },
                        );
                        // Around the wall: with its plane's normal up, the
                        // wall on the left.
                        let (p, q, r) = (
                            b.in_face.point_at(0.0),
                            b.in_face.point_at(1.0),
                            wall_side.point_at(0.0),
                        );
                        let step = |edge: usize, reversed: bool, pcurve: Arc<Curve2>| Use {
                            walk: Walk::Edge { edge, reversed },
                            pcurve,
                        };
                        let (across, down, back) =
                            (Arc::new(b.in_face), Arc::new(wall_side), in_wall);
                        let border = if (q - p).perp_dot(r - p) > 0.0 {
                            vec![
                                step(second, false, across),
                                step(side, true, down),
                                step(seam, false, back),
                            ]
                        } else {
                            vec![
                                step(second, true, across),
                                step(seam, true, back),
                                step(side, false, down),
                            ]
                        };
                        let like = &work.faces[c1];
                        let wall = Face {
                            surface: Arc::new(plane1),
                            outward: out1,
                            loops: vec![border],
                            tolerance: like.tolerance.max(held),
                            name: Some(format!("{name}/past{end}/0/side/e3")),
                            also: Vec::new(),
                            smooth: Vec::new(),
                        };
                        work.faces.push(wall);
                        touched.extend([c0, own, work.faces.len() - 1]);
                        stay.push(v);
                        parted[end] = true;
                        continue;
                    }
                    let surface = Arc::new(stretched(&work.faces[c0].surface, reach * 4.0)?);
                    let found = Meets::new(
                        &blend.surface,
                        &uv,
                        span,
                        &surface,
                        (end_at, corner),
                        tol * 4.0,
                    )
                    .curve((0.0, 1.0))?;
                    let held = tol.max(found.off * 4.0) * 16.0;
                    for j in 0..2 {
                        ts[end][j] = found.at[j];
                        let vertex = &mut work.vertices[corners[end][j]];
                        vertex.point = found.curve.point_at(j as f64);
                        vertex.tolerance = vertex.tolerance.max(found.off * 4.0);
                    }
                    // Each of the two edges is parted where a rail ends.
                    for (j, c) in [(0, c0), (1, c1)] {
                        if lands(&mut work, c, corners[end][j], held)? != corners[end][j] {
                            return None;
                        }
                    }
                    let between = |work: &Solid, p: usize| {
                        (0..work.edges.len()).find(|&e| {
                            let ends = work.edges[e].ends;
                            ends == [v, p] || ends == [p, v]
                        })
                    };
                    let (first, last) = (corners[end][0], corners[end][1]);
                    let (n0, n1) = (between(&work, first)?, between(&work, last)?);
                    work.edges.push(Edge {
                        curve: Arc::new(found.curve),
                        range: (0.0, 1.0),
                        ends: corners[end],
                        tolerance: tol.max(found.off * 1.5),
                        name: None,
                        also: Vec::new(),
                        smooth: false,
                    });
                    let across = work.edges.len() - 1;
                    sections[end] = across;
                    blend_ends[end] = Some(Arc::new(found.in_blend));
                    // Around the new face: the first edge's piece, the
                    // other way than the face beside it walks it; then
                    // on from where that ends.
                    let (l, s) = step_of(&work, c0, n0)?;
                    let there = work.faces[c0].loops[l][s].clone();
                    let Walk::Edge { reversed, .. } = there.walk else {
                        return None;
                    };
                    let start = Use {
                        walk: Walk::Edge {
                            edge: n0,
                            reversed: !reversed,
                        },
                        pcurve: there.pcurve.clone(),
                    };
                    let it = work.edges[n1].clone();
                    let seed = found.in_face.point_at(1.0);
                    let (line, strays) = workpiece_boolean::geometry::pcurve(
                        &surface,
                        &it.curve,
                        it.range,
                        (
                            if it.ends[0] == last {
                                it.range.0
                            } else {
                                it.range.1
                            },
                            seed,
                        ),
                        tol,
                    )?;
                    if strays > held {
                        return None;
                    }
                    let other = |from: usize| Use {
                        walk: Walk::Edge {
                            edge: n1,
                            reversed: it.ends[0] != from,
                        },
                        pcurve: Arc::new(line.clone()),
                    };
                    let ends_in = Arc::new(found.in_face);
                    let section = |from: usize| Use {
                        walk: Walk::Edge {
                            edge: across,
                            reversed: first != from,
                        },
                        pcurve: ends_in.clone(),
                    };
                    let border = if work.ends(&start).1 == first {
                        vec![start, section(first), other(last)]
                    } else {
                        vec![start, other(v), section(last)]
                    };
                    let like = &work.faces[c0];
                    let cap = Face {
                        surface,
                        outward: like.outward,
                        loops: vec![border],
                        tolerance: like.tolerance.max(held),
                        name: Some(format!("{name}/past{end}/c0/near")),
                        also: Vec::new(),
                        smooth: Vec::new(),
                    };
                    work.faces.push(cap);
                    touched.extend([c0, c1, work.faces.len() - 1]);
                    stay.push(v);
                    parted[end] = true;
                    continue;
                }
                if others.len() > 2 {
                    // The edge ends where more faces than three meet:
                    // the blend, made on past its end, ends in the
                    // curves where its surface meets each of the faces
                    // between its own two, one after the other, each
                    // from the edge it shares with the one before to the
                    // edge it shares with the next.
                    let corner = solid.vertices[v].point;
                    let cannot = |because: &str| {
                        let (at, n) = (place(corner), others.len() + 1);
                        refused::<Solid>(
                            why,
                            format!(
                                "it cannot end at the corner at {at}, where {n} faces meet: {because}"
                            ),
                        )
                    };
                    if !ran_on {
                        return cannot("it cannot be made on past its end there");
                    }
                    // The faces around the corner from the first of the
                    // blend's own to the second, and the edges between.
                    let mut fan_edges: Vec<usize> = Vec::new();
                    let mut fan_faces: Vec<usize> = Vec::new();
                    let mut from = rolled.faces[0];
                    while from != rolled.faces[1] {
                        let mut next = others.iter().copied().filter(|e| {
                            !fan_edges.contains(e) && {
                                let faces = beside(&work, *e);
                                faces.len() == 2 && faces[0] != faces[1] && faces.contains(&from)
                            }
                        });
                        let (Some(e), None) = (next.next(), next.next()) else {
                            return None;
                        };
                        from = beside(&work, e).into_iter().find(|f| *f != from)?;
                        fan_edges.push(e);
                        if from != rolled.faces[1] {
                            if fan_faces.contains(&from) || from == rolled.faces[0] {
                                return None;
                            }
                            fan_faces.push(from);
                        }
                    }
                    if fan_edges.len() != others.len() || fan_faces.is_empty() {
                        return None;
                    }
                    let uv = |j: usize, t: f64| rails[j].1.pcurve.point_at(t);
                    let span = (
                        rails[0].2.0.max(rails[1].2.0),
                        rails[0].2.1.min(rails[1].2.1),
                    );
                    let end_at = if end == 0 { t0 } else { t1 };
                    let within = tol * 4.0;
                    let surfaces: Vec<Arc<NurbsSurface>> = fan_faces
                        .iter()
                        .map(|f| work.faces[*f].surface.clone())
                        .collect();
                    let meets: Vec<Meets<'_>> = surfaces
                        .iter()
                        .map(|third| {
                            Meets::new(&blend.surface, &uv, span, third, (end_at, corner), within)
                        })
                        .collect();
                    // Where across the blend its end goes from each face
                    // to the next: where the curve in the one comes to
                    // lie on the other.
                    // (Where that cannot be found, the likeliest why: a
                    // face there that runs on all but smoothly from one
                    // of the blend's own, which the blend's surface then
                    // only grazes.)
                    let grazed = || {
                        let normal = |f: usize| crate::roll::face_foot(&work, f, corner).1;
                        let tangent = fan_faces.iter().any(|&f| {
                            rolled
                                .faces
                                .iter()
                                .any(|&g| normal(f).cross(normal(g)).length() <= 1e-6)
                        });
                        cannot(if tangent {
                            "a face there runs on almost smoothly from one of its faces (as a \
                             seam between the patches of a subdivided surface does)"
                        } else {
                            "its end cannot be laid across the faces there"
                        })
                    };
                    let m = fan_faces.len();
                    let mut shares = vec![0.0];
                    for i in 0..m - 1 {
                        let from = *shares.last()?;
                        let Some(share) = crosses(&meets[i], &surfaces[i + 1], from) else {
                            return grazed();
                        };
                        shares.push(share);
                    }
                    shares.push(1.0);
                    let mut pieces = Vec::new();
                    for i in 0..m {
                        let Some(piece) = meets[i].curve((shares[i], shares[i + 1])) else {
                            return grazed();
                        };
                        pieces.push(piece);
                    }
                    let strays = pieces.iter().map(|p| p.off).fold(0.0, f64::max);
                    let held = tol.max(strays * 4.0) * 16.0;
                    // Nothing else of those faces' borders is as near the
                    // corner as the curves the blend ends in.
                    let reach = pieces
                        .iter()
                        .flat_map(|p| (0..=16).map(|i| p.curve.point_at(f64::from(i) / 16.0)))
                        .map(|p| p.distance(corner))
                        .fold(0.0, f64::max)
                        * 1.05
                        + tol;
                    for &c in &fan_faces {
                        for step in work.faces[c].loops.iter().flatten() {
                            let Walk::Edge { edge: e, .. } = step.walk else {
                                return None;
                            };
                            if fan_edges.contains(&e) {
                                continue;
                            }
                            let it = &work.edges[e];
                            for i in 0..=16 {
                                let t =
                                    it.range.0 + (it.range.1 - it.range.0) * f64::from(i) / 16.0;
                                if it.point(t).distance(corner) <= reach {
                                    return None;
                                }
                            }
                        }
                    }
                    // The rails end where the blend meets the first and
                    // the last of the faces; between two faces the end
                    // has a vertex, on the edge between them.
                    ts[end] = [pieces[0].at[0], pieces[m - 1].at[1]];
                    let mut at: Vec<usize> = vec![corners[end][0]];
                    for piece in &pieces[..m - 1] {
                        work.vertices.push(Vertex {
                            point: piece.curve.point_at(1.0),
                            tolerance: held,
                            name: None,
                        });
                        at.push(work.vertices.len() - 1);
                    }
                    at.push(corners[end][1]);
                    for (k, piece) in [(0, &pieces[0]), (m, &pieces[m - 1])] {
                        let vertex = &mut work.vertices[at[k]];
                        vertex.point = piece.curve.point_at(if k == 0 { 0.0 } else { 1.0 });
                        vertex.tolerance = vertex.tolerance.max(strays * 4.0);
                    }
                    // Every edge of the fan ends where the blend's end
                    // crosses it.
                    for (k, &e) in fan_edges.iter().enumerate() {
                        let to = work.vertices[at[k]].point;
                        shorten(&mut work, e, v, at[k], (to, held))?;
                    }
                    for (i, piece) in pieces.into_iter().enumerate() {
                        work.edges.push(Edge {
                            curve: Arc::new(piece.curve),
                            range: (0.0, 1.0),
                            ends: [at[i], at[i + 1]],
                            tolerance: tol.max(strays * 1.5),
                            name: None,
                            also: Vec::new(),
                            smooth: false,
                        });
                        let made = work.edges.len() - 1;
                        let in_blend = Arc::new(piece.in_blend);
                        if i == 0 {
                            sections[end] = made;
                            blend_ends[end] = Some(in_blend);
                        } else {
                            more[end].push((made, in_blend, false));
                        }
                        // In its face's loop, between the two edges of
                        // the fan.
                        let c = fan_faces[i];
                        let (l, s) = step_of(&work, c, fan_edges[i])?;
                        let (l2, s2) = step_of(&work, c, fan_edges[i + 1])?;
                        let n = work.faces[c].loops[l].len();
                        if l != l2 || n < 3 {
                            return None;
                        }
                        let (after, reversed) = if (s + 1) % n == s2 {
                            (s, false)
                        } else if (s2 + 1) % n == s {
                            (s2, true)
                        } else {
                            return None;
                        };
                        let walk = Walk::Edge {
                            edge: made,
                            reversed,
                        };
                        let pcurve = Arc::new(piece.in_face);
                        work.faces[c].loops[l].insert(after + 1, Use { walk, pcurve });
                        touched.push(c);
                    }
                    continue;
                }
                // (More faces than one that neither rail is on, around
                // fewer edges than a fan has: not one of these.)
                return None;
            }
        }
        // The two faces beside the edge: cut back to the rails.
        let mut along = [0usize; 2];
        // (A rail that rolls over onto other faces: its pieces, one in
        // each face, from its start to its end.)
        let mut chains: [Vec<usize>; 2] = [Vec::new(), Vec::new()];
        // (Each rail's line in the blend's face, and whether its edge
        // runs against the rail.)
        let mut laid = [
            (rails[0].1.pcurve.clone(), false),
            (rails[1].1.pcurve.clone(), false),
        ];
        // (A rail nothing is left of: its two ends are one point.)
        let mut short = [false; 2];
        for j in 0..2 {
            let f = rolled.faces[j];
            let walked = step_of(&work, f, edge);
            let whole = rails[j].0.clone();
            let (a, b) = (ts[0][j], ts[1][j]);
            if (b - a).abs() <= (t1 - t0) * 1e-6 && mitred == [true; 2] {
                // Nothing is left of the rail between the blends it
                // meets at its two ends: they are as wide together as
                // the face. Its two ends are one point, and the face
                // gives up the edge with nothing in its place.
                let [keep, gone] = [corners[0][j], corners[1][j]];
                let apart = work.vertices[keep]
                    .point
                    .distance(work.vertices[gone].point);
                if apart > tol * 256.0 {
                    return None;
                }
                if keep != gone {
                    for it in &mut work.edges {
                        for end in &mut it.ends {
                            if *end == gone {
                                *end = keep;
                            }
                        }
                    }
                    for at in mitre_feet.values_mut() {
                        if *at == gone {
                            *at = keep;
                        }
                    }
                    let reach = work.vertices[gone].tolerance + apart;
                    let kept = &mut work.vertices[keep];
                    kept.tolerance = kept.tolerance.max(reach);
                    corners[1][j] = keep;
                }
                for lp in &mut work.faces[f].loops {
                    lp.retain(|step| !matches!(step.walk, Walk::Edge { edge: e, .. } if e == edge));
                }
                touched.push(f);
                short[j] = true;
                continue;
            }
            if b - a <= (t1 - t0) * 1e-6 {
                return None;
            }
            if matches!(rails[j].1.walk, Walk::Pole { .. }) {
                // The face is gone, all of it within the edge: the
                // blend's face comes to a point where its rail would be.
                let steps: usize = work.faces[f].loops.iter().map(Vec::len).sum();
                if closed {
                    if steps != 1 {
                        return None;
                    }
                    dead_faces.push(f);
                } else {
                    // (Of an edge with ends, the face stays: the edge
                    // is gone from its border, which closes at the
                    // point.)
                    for lp in &mut work.faces[f].loops {
                        lp.retain(
                            |step| !matches!(step.walk, Walk::Edge { edge: e, .. } if e == edge),
                        );
                    }
                    touched.push(f);
                }
                continue;
            }
            // Another blend's rail in this face that this one's lies
            // on, all along: the two blends take the face whole between
            // them, and meet in that rail.
            let close = tol * 16.0;
            let shared = work.faces[f].loops.iter().flatten().find_map(|step| {
                let Walk::Edge { edge: g, .. } = step.walk else {
                    return None;
                };
                if g < solid.edges.len() {
                    return None;
                }
                let it = &work.edges[g];
                let mut seed = None;
                for i in 0..=4 {
                    let t = it.range.0 + (it.range.1 - it.range.0) * f64::from(i) / 4.0;
                    let p = it.point(t);
                    let hits = workpiece_boolean::geometry::on_curve(&whole, (a, b), p, close);
                    let &[at] = &hits[..] else {
                        return None;
                    };
                    if whole.point_at(at).distance(p) > close {
                        return None;
                    }
                    if i == 2 {
                        seed = Some((t, at));
                    }
                }
                Some((g, seed?))
            });
            if let Some((g, (t, at))) = shared.filter(|_| whole_faces[j].is_none()) {
                let it = &work.edges[g];
                let (pcurve, strays) = workpiece_boolean::geometry::pcurve(
                    &blend.surface,
                    &it.curve,
                    it.range,
                    (t, rails[j].1.pcurve.point_at(at)),
                    tol,
                )?;
                if strays > close {
                    return None;
                }
                let against = it.curve.derivative_at(t).1.dot(whole.derivative_at(at).1) < 0.0;
                laid[j] = (Arc::new(pcurve), against);
                along[j] = g;
                dead_faces.push(f);
                continue;
            }
            // The faces the rail is on, along it.
            const PLACES: usize = 32;
            // (Evenly along it, and hard by its two ends: it may be on
            // another face for a short way there only.)
            let place = |i: usize| match i {
                0 => a + (b - a) * 1e-6,
                i if i > PLACES => b - (b - a) * 1e-6,
                i => a + (b - a) * (i as f64 - 0.5) / PLACES as f64,
            };
            // (Past the edge's ends, the ball rolls on against a face run
            // on past its border; where the rail is there on a face that
            // runs on smoothly from it across a seam — the patch beyond
            // — it is in that one.)
            let seam_faces = |f: usize| -> Vec<usize> {
                let mut reached = vec![f];
                let mut i = 0;
                while i < reached.len() && reached.len() < 8 {
                    let at = reached[i];
                    i += 1;
                    for (e, edge) in work.edges.iter().enumerate() {
                        if !edge.smooth {
                            continue;
                        }
                        let faces = beside(&work, e);
                        if faces.len() == 2 && faces.contains(&at) {
                            let next = if faces[0] == at { faces[1] } else { faces[0] };
                            if !reached.contains(&next) {
                                reached.push(next);
                            }
                        }
                    }
                }
                reached
            };
            let past = |t: f64| t < rolled.range.0 || t > rolled.range.1;
            let on_at = |t: f64| {
                let face = rolled.station(t, None).ok().map(|s| s.faces(rolled)[j])?;
                if rolled.closed || !past(t) {
                    return Some(face);
                }
                let p = whole.point_at(t);
                let lies = |g: usize| workpiece_boolean::lies_on(&work, g, p, size * 1e-7);
                if lies(face) {
                    return Some(face);
                }
                Some(
                    seam_faces(face)
                        .into_iter()
                        .skip(1)
                        .find(|&g| lies(g))
                        .unwrap_or(face),
                )
            };
            let on: Vec<Option<usize>> = if whole_faces[j].is_some() {
                Vec::new()
            } else {
                let mut on: Vec<Option<usize>> = (0..PLACES + 2).map(|i| on_at(place(i))).collect();
                // (No blend to be had that close to an end, where a
                // round fades out: as beside it.)
                if on[0].is_none() {
                    on[0] = on[1];
                }
                if on[PLACES + 1].is_none() {
                    on[PLACES + 1] = on[PLACES];
                }
                on
            };
            if on.iter().any(|at| *at != Some(f))
                || ((parted != [false; 2] || walked.is_none()) && !on.is_empty())
            {
                // It rolls over onto faces that run on from its own
                // smoothly: a piece of it in each, from where it comes
                // over the edge between that and the one before to
                // where it goes over the next; those edges end there,
                // and each face's border gives way to its piece where
                // the blend takes it.
                let held = size * 1e-7;
                let mut pieces: Vec<(usize, f64, f64)> = Vec::new();
                let (mut from, mut now) = (a, on[0]?);
                for (i, next) in on.iter().enumerate().skip(1) {
                    let next = (*next)?;
                    if next == now {
                        continue;
                    }
                    let (mut lo, mut hi) = (place(i - 1), place(i));
                    for _ in 0..48 {
                        let mid = (lo + hi) / 2.0;
                        match on_at(mid)? {
                            at if at == now => lo = mid,
                            at if at == next => hi = mid,
                            _ => return None,
                        }
                    }
                    let over = (lo + hi) / 2.0;
                    pieces.push((now, from, over));
                    (from, now) = (over, next);
                }
                pieces.push((now, from, b));
                // (Where the ball goes from one face to the next is told
                // only roughly: the rail goes over where it comes
                // nearest the edge between the two, close by.)
                let wide = (b - a) / PLACES as f64;
                for i in 0..pieces.len() - 1 {
                    let (one, next, over) = (pieces[i].0, pieces[i + 1].0, pieces[i].2);
                    let far = |t: f64| -> f64 {
                        let p = whole.point_at(t);
                        let mut least = f64::INFINITY;
                        for e in 0..work.edges.len() {
                            let faces = beside(&work, e);
                            if !(faces.contains(&one) && faces.contains(&next)) {
                                continue;
                            }
                            let it = &work.edges[e];
                            let hits = workpiece_boolean::geometry::on_curve(
                                &it.curve,
                                it.range,
                                p,
                                size * 1e-2,
                            );
                            for hit in hits {
                                least = least.min(it.point(hit).distance(p));
                            }
                        }
                        least
                    };
                    let (mut lo, mut hi) = ((over - wide).max(a), (over + wide).min(b));
                    for _ in 0..80 {
                        let (x, y) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                        if far(x) <= far(y) {
                            hi = y;
                        } else {
                            lo = x;
                        }
                    }
                    let over = (lo + hi) / 2.0;
                    pieces[i].2 = over;
                    pieces[i + 1].1 = over;
                }
                let mut at = vec![corners[0][j]];
                for pair in pieces.windows(2) {
                    let point = whole.point_at(pair[0].2);
                    // The edge between the two faces there.
                    let mut found = None;
                    for e in 0..work.edges.len() {
                        let faces = beside(&work, e);
                        if !(faces.contains(&pair[0].0) && faces.contains(&pair[1].0)) {
                            continue;
                        }
                        let it = &work.edges[e];
                        let hits =
                            workpiece_boolean::geometry::on_curve(&it.curve, it.range, point, held);
                        if let &[hit] = &hits[..] {
                            if found.is_some() {
                                return None;
                            }
                            found = Some((e, hit));
                        }
                    }
                    let (e, hit) = found?;
                    let it = &work.edges[e];
                    let near = |v: usize| work.vertices[v].point.distance(point) <= held;
                    let vertex = if near(it.ends[0]) {
                        it.ends[0]
                    } else if near(it.ends[1]) {
                        it.ends[1]
                    } else {
                        work.vertices.push(Vertex {
                            point,
                            tolerance: held,
                            name: None,
                        });
                        let vertex = work.vertices.len() - 1;
                        part(&mut work, e, hit, vertex);
                        vertex
                    };
                    at.push(vertex);
                }
                at.push(corners[1][j]);
                let back = pieces.iter().filter(|p| p.0 == f).count() > 1;
                let mut mine: Vec<(usize, Arc<Curve2>)> = Vec::new();
                for (i, &(face, from, to)) in pieces.iter().enumerate() {
                    if to - from <= (t1 - t0) * 1e-9 {
                        return None;
                    }
                    let curve = Arc::new(whole.trimmed(from, to).ok()?);
                    let seed = |share: f64| -> Option<(f64, Point2)> {
                        let t = from + (to - from) * share;
                        let station = rolled.station(t, None).ok()?;
                        if station.faces(rolled)[j] == face {
                            return Some((t, station.uv()[j]));
                        }
                        // (Past an end, on the patch beyond the face the
                        // ball rolls on against: where on that patch.)
                        if !past(t) {
                            return None;
                        }
                        let surface = &work.faces[face].surface;
                        let ((u0, u1), (v0, v1)) = surface.domain();
                        let middle = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
                        let p = whole.point_at(t);
                        let (uv, _) = workpiece_boolean::geometry::foot(surface, p, middle);
                        (surface.point_at(uv.x, uv.y).distance(p) <= size * 1e-7).then_some((t, uv))
                    };
                    let seeds = [seed(0.25)?, seed(0.5)?, seed(0.75)?];
                    // (As closely as the face holds it — or as the blend's
                    // tool is made, which is as closely as the rail is
                    // known where the ball has rolled over an edge; or,
                    // at the least, as a round that fades out is: two
                    // millionths of the body's size.)
                    let laid =
                        |within: f64| in_face(&work.faces[face], &curve, (from, to), seeds, within);
                    let (pcurve, strays) = laid(tol)
                        .or_else(|| laid(size * 1e-7 / 16.0))
                        .or_else(|| laid(size * 2e-6 / 16.0))?;
                    work.edges.push(Edge {
                        curve,
                        range: (from, to),
                        ends: [at[i], at[i + 1]],
                        tolerance: tol.max(strays * 1.5),
                        name: None,
                        also: Vec::new(),
                        smooth: false,
                    });
                    let piece = work.edges.len() - 1;
                    // (Having left the edge's own face and come back
                    // into it: its pieces there are laid together.)
                    if face == f && walked.is_some() && back {
                        mine.push((piece, pcurve));
                        chains[j].push(piece);
                        continue;
                    }
                    // (In the edge's own face, where the edge is; in
                    // another, where its border is nearer the edge than
                    // the rail is.)
                    if face == f
                        && walked.is_some()
                        && pieces.iter().position(|p| p.0 == f) == Some(i)
                    {
                        give_way(&mut work, face, edge, piece, pcurve)?;
                        // (Its end where it meets another blend's rail on
                        // a seam that goes off from the corner: the seam
                        // ends there, and what is left of the border
                        // about the corner gives way.)
                        for (end, corner) in corners.iter().enumerate() {
                            let (x, v) = (corner[j], rolled.vertices[end]);
                            if kind(v) == Corner::Kink
                                && work.edges[piece].ends.contains(&x)
                                && !on_border_but(&work, face, x, piece)
                                && parted_at(&mut work, face, x, held)
                            {
                                closed_at(&mut work, face, x, v)?;
                            }
                        }
                    } else if face == f && !between.is_empty() {
                        // (Not beside the edge, but beside a face
                        // between that the blend takes whole: where it
                        // borders that.)
                        chord(&mut work, face, piece, pcurve, &|work, steps| {
                            Some(steps.iter().any(|step| match step.walk {
                                Walk::Edge { edge: e, .. } => {
                                    beside(work, e).iter().any(|f| between.contains(f))
                                }
                                Walk::Pole { .. } => false,
                            }))
                        })?;
                    } else {
                        let taken = |work: &Solid, steps: &[&Use]| {
                            let mut all = None;
                            for step in steps {
                                let Walk::Edge { edge: e, .. } = step.walk else {
                                    return None;
                                };
                                let it = &work.edges[e];
                                let is = rolled.takes(j, it.point(it.middle()));
                                if all.is_some_and(|a| a != is) {
                                    return None;
                                }
                                all = Some(is);
                            }
                            all
                        };
                        // (A piece that ends within the face — where it
                        // meets another blend's rail, on a patch past
                        // both their ends — is laid with that one's
                        // piece there, the two one chord across.)
                        // (An end on an edge of the face's border — a
                        // seam that goes off from the corner — parts it
                        // there.)
                        for x in work.edges[piece].ends {
                            if !on_border(&work, face, x) {
                                let _ = lands(&mut work, face, x, held);
                            }
                        }
                        let inner: Vec<usize> = work.edges[piece]
                            .ends
                            .into_iter()
                            .filter(|&x| !on_border(&work, face, x))
                            .collect();
                        // (What a blend that ends at a corner where it
                        // meets another takes of the face there is about
                        // the corner its edge came to.)
                        let about_end = |work: &Solid, steps: &[&Use]| {
                            let v = (0..2)
                                .find(|&end| work.edges[piece].ends.contains(&corners[end][j]))
                                .map(|end| rolled.vertices[end])?;
                            Some(steps.iter().any(|step| {
                                let (a, b) = work.ends(step);
                                a == v || b == v
                            }))
                        };
                        match inner[..] {
                            [] => chord(&mut work, face, piece, pcurve.clone(), &taken)
                                .or_else(|| chord(&mut work, face, piece, pcurve, &about_end))?,
                            [x] => match dangling.remove(&(face, x)) {
                                // (What the two take of it between them
                                // is about the corner their edges came
                                // to: the stretch of its border there.)
                                Some(theirs) => {
                                    let end = (0..2).find(|&end| corners[end][j] == x)?;
                                    let v = rolled.vertices[end];
                                    let about = |work: &Solid, steps: &[&Use]| {
                                        Some(steps.iter().any(|step| {
                                            let (a, b) = work.ends(step);
                                            a == v || b == v
                                        }))
                                    };
                                    chord_along(
                                        &mut work,
                                        face,
                                        &[theirs, (piece, pcurve)],
                                        &about,
                                    )?
                                }
                                None => {
                                    dangling.insert((face, x), (piece, pcurve));
                                }
                            },
                            _ => return None,
                        }
                    }
                    chains[j].push(piece);
                    touched.push(face);
                }
                if !mine.is_empty() {
                    let made = split(&mut work, f, edge, &mine, &|work, step| match step.walk {
                        Walk::Edge { edge: e, .. } => {
                            let it = &work.edges[e];
                            rolled.takes(j, it.point(it.middle()))
                        }
                        Walk::Pole { .. } => false,
                    })?;
                    touched.push(f);
                    touched.extend(made);
                }
                continue;
            }
            if let Some(seam) = whole_faces[j] {
                // The face is gone: the border it had besides is the
                // rail, and the blend's face comes up to it.
                let w = corners[0][j];
                let mut borders =
                    work.faces[f]
                        .loops
                        .iter()
                        .flatten()
                        .filter_map(|step| match step.walk {
                            Walk::Edge { edge: e, .. } if e != edge && e != seam => Some(e),
                            _ => None,
                        });
                let (Some(g), None) = (borders.next(), borders.next()) else {
                    return None;
                };
                let it = &work.edges[g];
                if it.ends != [w, w] {
                    return None;
                }
                // (It is the rail, all along; where its middle is on the
                // rail says where in the blend's face it lies.)
                let mut seed = None;
                let mut off = 0.0_f64;
                for i in 1..8 {
                    let t = it.range.0 + (it.range.1 - it.range.0) * f64::from(i) / 8.0;
                    let p = it.point(t);
                    let near = workpiece_boolean::geometry::on_curve(&whole, (a, b), p, tol * 16.0);
                    let &[at] = &near[..] else {
                        return None;
                    };
                    off = off.max(whole.point_at(at).distance(p));
                    if i == 4 {
                        seed = Some((t, at));
                    }
                }
                let (t, at) = seed?;
                if off > tol * 16.0 {
                    return None;
                }
                let (pcurve, strays) = workpiece_boolean::geometry::pcurve(
                    &blend.surface,
                    &it.curve,
                    it.range,
                    (t, rails[j].1.pcurve.point_at(at)),
                    tol,
                )?;
                if strays > tol * 16.0 {
                    return None;
                }
                let against = it.curve.derivative_at(t).1.dot(whole.derivative_at(at).1) < 0.0;
                laid[j] = (Arc::new(pcurve), against);
                let it = &mut work.edges[g];
                it.tolerance = it.tolerance.max(off.max(strays) * 1.5);
                along[j] = g;
                dead_faces.push(f);
                dead_edges.push(seam);
                continue;
            }
            let curve = Arc::new(whole.trimmed(a, b).ok()?);
            let quarter = |i: f64| -> Option<(f64, Point2)> {
                let t = a + (b - a) * i / 4.0;
                Some((
                    t,
                    rolled
                        .station(t, None)
                        .ok()
                        .filter(|s| s.faces(rolled)[j] == f)?
                        .uv()[j],
                ))
            };
            let at = [quarter(1.0)?, quarter(2.0)?, quarter(3.0)?];
            // (As closely as the face holds it, or as the blend's tool is
            // made: as a piece of it is, above.)
            let laid = |within: f64| in_face(&work.faces[f], &curve, (a, b), at, within);
            let (pcurve, strays) = laid(tol)
                .or_else(|| laid(size * 1e-7 / 16.0))
                .or_else(|| laid(size * 2e-6 / 16.0))?;
            // Whether the blend takes the point `p` of the face: by its
            // rail, which is where the blend leaves the face all along
            // (as [`Rolled::takes`] has it, without a station of its
            // own for every point asked about).
            let takes = |p: Point3| -> bool {
                let Some((t, far)) = rolled.beside(p) else {
                    return false;
                };
                // (Past an end at a corner's patch, the patch has it.)
                if (t < t0 && cornered[0]) || (t > t1 && cornered[1]) {
                    return false;
                }
                if t < t0 || t > t1 {
                    return rolled.takes(j, p);
                }
                whole.point_at(t).distance(rolled.point(t)) - far > size * 1e-7
            };
            // Nothing else of the face's border is in what the blend
            // takes of it.
            for step in work.faces[f].loops.iter().flatten() {
                let e = match step.walk {
                    Walk::Edge { edge: e, .. } => e,
                    // (A point the face comes to: as any other of its
                    // border.)
                    Walk::Pole { vertex, .. } => {
                        let p = work.vertices[vertex].point;
                        if near(p) && takes(p) {
                            return None;
                        }
                        continue;
                    }
                };
                // (Another blend's edge is its own to look at; and what
                // was laid here — a rail, a patch's side — is where it
                // is to be.)
                if blended.contains(&e) || e >= solid.edges.len() {
                    continue;
                }
                let it = &work.edges[e];
                for i in 0..=16 {
                    // (Not where it ends at one of the rail's own ends —
                    // a tip on the edge up a corner where two meet — which
                    // is on the rail as nearly as it was put there.)
                    let end = match i {
                        0 => Some(it.ends[0]),
                        16 => Some(it.ends[1]),
                        _ => None,
                    };
                    if end.is_some_and(|x| corners.iter().any(|c| c[j] == x)) {
                        continue;
                    }
                    let t = it.range.0 + (it.range.1 - it.range.0) * f64::from(i) / 16.0;
                    let p = it.point(t);
                    if near(p) && takes(p) {
                        return None;
                    }
                }
            }
            // (The rail is known as closely as it lies in the face.)
            work.edges.push(Edge {
                curve,
                range: (a, b),
                ends: [corners[0][j], corners[1][j]],
                tolerance: tol.max(strays * 1.5),
                name: None,
                also: Vec::new(),
                smooth: false,
            });
            along[j] = work.edges.len() - 1;
            let (l, s) = walked?;
            let step = &mut work.faces[f].loops[l][s];
            let Walk::Edge { reversed, .. } = step.walk else {
                return None;
            };
            *step = Use {
                walk: Walk::Edge {
                    edge: along[j],
                    reversed,
                },
                pcurve,
            };
            touched.push(f);
            // (Its end where it meets another blend's rail on a seam
            // that goes off from the corner: the seam ends there, and
            // what is left of the border about the corner gives way.)
            for (end, corner) in corners.iter().enumerate() {
                let (x, v) = (corner[j], rolled.vertices[end]);
                if kind(v) == Corner::Kink
                    && !on_border_but(&work, f, x, along[j])
                    && parted_at(&mut work, f, x, size * 1e-7)
                {
                    closed_at(&mut work, f, x, v)?;
                }
            }
        }
        // The blend's face between the rails.
        let surface = blend.surface.clone();
        let uv = |j: usize, t: f64| rails[j].1.pcurve.point_at(t);
        // (A section runs from the first rail to the second: of the
        // blend that made it.)
        let across = |t: f64, flipped: bool, (a, b): (f64, f64)| -> Option<Arc<Curve2>> {
            let ends = if flipped {
                vec![uv(1, t), uv(0, t)]
            } else {
                vec![uv(0, t), uv(1, t)]
            };
            Curve2::new(1, vec![a, a, b, b], ends, None)
                .ok()
                .map(Arc::new)
        };
        let pcurves = [
            match blend_ends[0].take() {
                Some(cut) => cut,
                None => across(t0, flipped[0], spans[0])?,
            },
            match blend_ends[1].take() {
                Some(cut) => cut,
                None => across(t1, flipped[1], spans[1])?,
            },
        ];
        let step = |edge: usize, reversed: bool, pcurve: &Arc<Curve2>| Use {
            walk: Walk::Edge { edge, reversed },
            pcurve: pcurve.clone(),
        };
        // Around it with the surface's normal up, the face on the left.
        let ring = [
            uv(0, ts[0][0]),
            uv(0, ts[1][0]),
            uv(1, ts[1][1]),
            uv(1, ts[0][1]),
        ];
        let turn: f64 = (0..4).map(|i| ring[i].perp_dot(ring[(i + 1) % 4])).sum();
        let ((p0, back0), (p1, back1)) = (&laid[0], &laid[1]);
        // An end's pieces, walked from the first rail to the second or
        // back.
        let across_end = |end: usize, forward: bool| -> Option<Vec<Use>> {
            if vanish[k][end] {
                // (The blend's face stays at the point it comes to: as
                // its tool's does, from the first rail to the second
                // or back.)
                let at = uv(0, ts[end][0]);
                let (step, range) = blend
                    .loops
                    .iter()
                    .flatten()
                    .filter_map(|step| match step.walk {
                        Walk::Pole { range, .. } => Some((step, range)),
                        Walk::Edge { .. } => None,
                    })
                    .min_by(|x, y| {
                        let far = |s: &(&Use, (f64, f64))| {
                            let (a, b) = (s.0.pcurve.point_at(s.1.0), s.0.pcurve.point_at(s.1.1));
                            a.distance(at).min(b.distance(at))
                        };
                        far(x).total_cmp(&far(y))
                    })?;
                let (a, b) = (step.pcurve.point_at(range.0), step.pcurve.point_at(range.1));
                let from_first = a.distance(at) <= b.distance(at);
                let pcurve = if from_first == forward {
                    step.pcurve.clone()
                } else {
                    Arc::new(turned(&step.pcurve, range)?)
                };
                let walk = Walk::Pole {
                    vertex: corners[end][0],
                    range,
                };
                return Some(vec![Use { walk, pcurve }]);
            }
            let mut all = vec![(sections[end], pcurves[end].clone(), flipped[end])];
            all.extend(more[end].iter().cloned());
            if !forward {
                all.reverse();
            }
            let steps = all
                .iter()
                .map(|(edge, pcurve, against)| step(*edge, *against == forward, pcurve));
            Some(steps.collect())
        };
        // A rail, walked the edge's way or against it — or, where
        // the rail is one point, the blend's face staying at it.
        let rail_step = |j: usize, forward: bool| -> Option<Vec<Use>> {
            let (pcurve, back) = if j == 0 { (p0, back0) } else { (p1, back1) };
            if short[j] {
                return Some(Vec::new());
            }
            if !chains[j].is_empty() {
                // (Its pieces one after the other, or back.)
                let mut pieces = chains[j].clone();
                if !forward {
                    pieces.reverse();
                }
                let steps = pieces.iter().map(|e| step(*e, !forward, pcurve));
                return Some(steps.collect());
            }
            let Walk::Pole { range, .. } = rails[j].1.walk else {
                return Some(vec![step(along[j], *back == forward, pcurve)]);
            };
            // (A point is stayed at with its line in (u, v) walked
            // upwards: turned around, to be walked the other way.)
            let pcurve = if forward {
                pcurve.clone()
            } else {
                Arc::new(turned(pcurve, range)?)
            };
            let walk = Walk::Pole {
                vertex: corners[0][j],
                range,
            };
            Some(vec![Use { walk, pcurve }])
        };
        let mut walk = Vec::new();
        if turn > 0.0 {
            walk.extend(rail_step(0, true)?);
            walk.extend(across_end(1, true)?);
            walk.extend(rail_step(1, false)?);
            walk.extend(across_end(0, false)?);
        } else {
            walk.extend(across_end(0, true)?);
            walk.extend(rail_step(1, true)?);
            walk.extend(across_end(1, false)?);
            walk.extend(rail_step(0, false)?);
        }
        // Its outside is where the body's is at the rails.
        let at = (uv(0, (t0 + t1) / 2.0) + uv(1, (t0 + t1) / 2.0)) / 2.0;
        let (_, du, dv) = surface.derivatives_at(at.x, at.y);
        let out = (middle.outs[0] + middle.outs[1]).dot(du.cross(dv));
        if out == 0.0 || !out.is_finite() {
            return None;
        }
        work.faces.push(Face {
            surface,
            outward: out > 0.0,
            loops: vec![walk],
            tolerance: blend.tolerance,
            name: blend.name.clone(),
            also: Vec::new(),
            smooth: Vec::new(),
        });
        touched.push(work.faces.len() - 1);
        dead_edges.push(edge);
        // (Not the vertex a round fades out at: it comes to nothing
        // there, and the vertex stays.)
        for (end, v) in rolled.vertices.into_iter().enumerate() {
            if fades[k][end].is_none() && !vanish[k][end] && !stay.contains(&v) {
                dead_vertices.push(v);
            }
        }
    }
    // The flat faces that close corners: each through the three lines
    // the blends there end in.
    for (v, sides) in &flat_sides {
        if sides.len() < 3 {
            return None;
        }
        // Around it, each side going on from the one before.
        let mut around: Vec<(usize, usize, usize)> = Vec::new();
        let [mut from, mut to] = work.edges[sides[0]].ends;
        let mut edge = sides[0];
        loop {
            around.push((edge, from, to));
            if around.len() == sides.len() {
                break;
            }
            let next = sides
                .iter()
                .copied()
                .find(|e| !around.iter().any(|a| a.0 == *e) && work.edges[*e].ends.contains(&to))?;
            let ends = work.edges[next].ends;
            (edge, from, to) = (next, to, if ends[0] == to { ends[1] } else { ends[0] });
        }
        if to != around[0].1 {
            return None;
        }
        let at = |p: usize| work.vertices[p].point;
        let origin = at(around[0].1);
        let (u, w) = (at(around[1].1) - origin, at(around[2].1) - origin);
        let normal = u.cross(w);
        if normal.length() <= tol * tol {
            return None;
        }
        // (Flat: every corner of it in the plane of the first three.)
        let (uu, uw, ww) = (u.dot(u), u.dot(w), w.dot(w));
        let uv = |p: usize| -> Option<Point2> {
            let d = at(p) - origin;
            let (du, dw) = (d.dot(u), d.dot(w));
            let det = uu * ww - uw * uw;
            let uv = Point2::new((du * ww - dw * uw) / det, (dw * uu - du * uw) / det);
            ((origin + u * uv.x + w * uv.y).distance(at(p)) <= tol * 16.0).then_some(uv)
        };
        let mut reach = (Point2::ZERO, Point2::ONE);
        for (_, from, _) in &around {
            let uv = uv(*from)?;
            reach = (reach.0.min(uv), reach.1.max(uv));
        }
        let (lo, hi) = reach;
        let place = |a: f64, b: f64| origin + u * a + w * b;
        let surface = NurbsSurface::new(
            1,
            1,
            vec![lo.x, lo.x, hi.x, hi.x],
            vec![lo.y, lo.y, hi.y, hi.y],
            2,
            2,
            vec![
                place(lo.x, lo.y),
                place(lo.x, hi.y),
                place(hi.x, lo.y),
                place(hi.x, hi.y),
            ],
            None,
        )
        .ok()?;
        // Around it from the first to the second to the third: with the
        // surface's normal up, the face on the left.
        let mut walk = Vec::new();
        for (edge, from, _) in &around {
            let ends = work.edges[*edge].ends;
            let line = Curve2::new(
                1,
                vec![0.0, 0.0, 1.0, 1.0],
                vec![uv(ends[0])?, uv(ends[1])?],
                None,
            );
            walk.push(Use {
                walk: Walk::Edge {
                    edge: *edge,
                    reversed: ends[0] != *from,
                },
                pcurve: Arc::new(line.ok()?),
            });
        }
        // (Its outside is away from the corner it is cut off, of
        // outside edges; towards it, of inside ones.)
        let convex = found.iter().find(|f| f.1.vertices.contains(v))?.1.convex;
        let towards = normal.dot(solid.vertices[*v].point - origin);
        if towards == 0.0 {
            return None;
        }
        work.faces.push(Face {
            surface: Arc::new(surface),
            outward: (towards > 0.0) == convex,
            loops: vec![walk],
            tolerance: tol,
            name: Some(format!("{id}/v{v}/start")),
            also: Vec::new(),
            smooth: Vec::new(),
        });
        touched.push(work.faces.len() - 1);
    }
    // Where a roll along a ridge touches a face, the face's border goes
    // along it, between the two rails that end there.
    for (face, edge, ends, laid) in gaps {
        let pcurve = match laid {
            Some(laid) => laid,
            None => {
                let line = work.edges[edge].curve.clone();
                Flat::of(&work.faces[face].surface, tol)?.curve(&line)?
            }
        };
        let mut put = None;
        for (l, walk) in work.faces[face].loops.iter().enumerate() {
            for s in 0..walk.len() {
                let (before, after) = (
                    work.ends(&walk[s]).1,
                    work.ends(&walk[(s + 1) % walk.len()]).0,
                );
                if before != after && (before, after) == (ends[0], ends[1]) {
                    put = Some((l, s + 1, false));
                } else if before != after && (before, after) == (ends[1], ends[0]) {
                    put = Some((l, s + 1, true));
                }
            }
        }
        let (l, s, reversed) = put?;
        work.faces[face].loops[l].insert(
            s,
            Use {
                walk: Walk::Edge { edge, reversed },
                pcurve: pcurve.clone(),
            },
        );
        touched.push(face);
    }
    if !dangling.is_empty() {
        return None;
    }
    // Every step of what was touched lies in its face where its edge
    // is, and starts where the one before it ends.
    touched.sort_unstable();
    touched.dedup();
    for &f in &touched {
        if dead_faces.contains(&f) {
            continue;
        }
        let face = &work.faces[f];
        for lp in &face.loops {
            for (s, step) in lp.iter().enumerate() {
                if let Walk::Edge { edge, .. } = step.walk {
                    let it = &work.edges[edge];
                    for i in 0..=4 {
                        let t = it.range.0 + (it.range.1 - it.range.0) * f64::from(i) / 4.0;
                        let uv = step.pcurve.point_at(t);
                        let off = face.surface.point_at(uv.x, uv.y).distance(it.point(t));
                        if off.is_nan() || off > tol * 16.0 + it.tolerance + face.tolerance {
                            return None;
                        }
                    }
                }
                let next = &lp[(s + 1) % lp.len()];
                if work.ends(step).1 != work.ends(next).0 {
                    return None;
                }
            }
        }
    }
    // A surface laid out wider is laid out as far as its face's border
    // reaches, no farther: how far a face's surface goes says how far
    // the face may be rolled on.
    wide.sort_unstable();
    wide.dedup();
    for &f in &wide {
        let mut reach: Option<(Point2, Point2)> = None;
        for step in work.faces[f].loops.iter().flatten() {
            for uv in step.pcurve.control_points() {
                reach = Some(reach.map_or((*uv, *uv), |(lo, hi)| (lo.min(*uv), hi.max(*uv))));
            }
        }
        let (lo, hi) = reach?;
        work.faces[f].surface = Arc::new(laid_out(&work.faces[f].surface, lo, hi)?);
    }
    // A face none of whose edges another face walks any more is gone:
    // the blends took it whole.
    loop {
        let mut times = vec![0usize; work.edges.len()];
        for (f, face) in work.faces.iter().enumerate() {
            if dead_faces.contains(&f) {
                continue;
            }
            for step in face.loops.iter().flatten() {
                if let Walk::Edge { edge, .. } = step.walk {
                    times[edge] += 1;
                }
            }
        }
        let alone = (0..work.faces.len()).find(|f| {
            !dead_faces.contains(f)
                && work.faces[*f]
                    .loops
                    .iter()
                    .flatten()
                    .all(|step| match step.walk {
                        Walk::Edge { edge, .. } => times[edge] == 1,
                        Walk::Pole { .. } => false,
                    })
        });
        match alone {
            Some(f) => dead_faces.push(f),
            None => break,
        }
    }
    // What no face walks any more is gone: an edge the blends took
    // whole, and the vertices only such edges ended at.
    let mut walked = vec![false; work.edges.len()];
    let mut stood = vec![false; work.vertices.len()];
    for (f, face) in work.faces.iter().enumerate() {
        if dead_faces.contains(&f) {
            continue;
        }
        for step in face.loops.iter().flatten() {
            match step.walk {
                Walk::Edge { edge, .. } => walked[edge] = true,
                Walk::Pole { vertex, .. } => stood[vertex] = true,
            }
        }
    }
    for (e, edge) in work.edges.iter().enumerate() {
        if walked[e] {
            for v in edge.ends {
                stood[v] = true;
            }
        } else if !dead_edges.contains(&e) {
            dead_edges.push(e);
        }
    }
    for (v, stood) in stood.iter().enumerate() {
        if !stood && !dead_vertices.contains(&v) {
            dead_vertices.push(v);
        }
    }
    // Without what is no more.
    let mut vertex_at = vec![usize::MAX; work.vertices.len()];
    let mut edge_at = vec![usize::MAX; work.edges.len()];
    let mut out = Solid::default();
    for (v, vertex) in work.vertices.iter().enumerate() {
        if !dead_vertices.contains(&v) {
            vertex_at[v] = out.vertices.len();
            out.vertices.push(vertex.clone());
        }
    }
    for (e, edge) in work.edges.iter().enumerate() {
        if dead_edges.contains(&e) {
            continue;
        }
        let mut edge = edge.clone();
        for end in &mut edge.ends {
            *end = vertex_at[*end];
            if *end == usize::MAX {
                return None;
            }
        }
        edge_at[e] = out.edges.len();
        out.edges.push(edge);
    }
    for (f, face) in work.faces.iter().enumerate() {
        if dead_faces.contains(&f) {
            continue;
        }
        let mut face = face.clone();
        for step in face.loops.iter_mut().flatten() {
            match &mut step.walk {
                Walk::Edge { edge, .. } => {
                    *edge = edge_at[*edge];
                    if *edge == usize::MAX {
                        return None;
                    }
                }
                Walk::Pole { vertex, .. } => {
                    *vertex = vertex_at[*vertex];
                    if *vertex == usize::MAX {
                        return None;
                    }
                }
            }
        }
        face.smooth = face
            .smooth
            .iter()
            .map(|e| edge_at[*e])
            .filter(|e| *e != usize::MAX)
            .collect();
        out.faces.push(face);
    }
    // And sound, as the kernel's own checker sees it.
    let mut scratch = Topo::new();
    workpiece_boolean::write(&mut scratch, &out, "blended").ok()?;
    scratch.validate().ok()?;
    Some(out)
}
