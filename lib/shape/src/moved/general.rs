//! The sweep under a motion that does not keep doing the same: one
//! whose contour moves across the solid as it goes (a tumble, a roll,
//! a turn seen from a frame that turns or slides).
//!
//! At every instant `s` the solid's points move by a twist
//! ([`Motion::twist_at`], as seen from the solid where it starts), and
//! its contour is where `n · v = 0` for that twist, as under a steady
//! motion; but the twist changes, and the contour with it.
//!
//! A solid of flat faces is made as under a steady motion: what the
//! leading part of each face sweeps, joined by booleans. Here that part
//! changes: on a flat face `n · v` is the same affine function of the
//! place at each instant, so the part is cut off by one line across the
//! face (its characteristic line), which moves.
//!
//! The motion is cut into stretches short enough that the solid turns
//! by an eighth of a turn at most in each, so that what one stretch
//! sweeps does not come back over itself; what it sweeps is the solid
//! where the stretch starts and what the leading parts of the faces
//! sweep in it. It is cut again at every instant the characteristic
//! line of some face passes a corner of it (where the curves around the
//! leading part change) or stops and turns back across it (where what
//! it sweeps has a cusp). Between those instants the part is bounded by
//! the same curves all along: whole edges, pieces of straight edges
//! whose ends slide along them, and the characteristic line. What those
//! curves sweep is fitted as splines along the motion to a billionth of
//! the size of all of it — all of every face at once, so that an edge
//! two faces both sweep is the same surface in both. (A side the
//! characteristic line sweeps is tangent to the face's plane where it
//! starts and ends: the envelope of the plane.) Over the instants one
//! after another in which a face's part is bounded by the same curves
//! the sheets are sewn into one solid, with where the part is at the
//! first and the last instant; the booleans join those to the solid at
//! the stretch's start, and the stretches to each other, where they
//! overlap (a motion that comes back, a part sweeping where another
//! went before).
//!
//! A motion that ends where it starts, the solid on itself (as it
//! started, or turned onto itself by one of its symmetries), and moving
//! as it began, is taken round and round: where it ends is then no
//! instant two stretches meet at, there being none. Where the booleans
//! cannot tell how two of the pieces meet (they touch along edges where
//! they are tangent), the motion is cut again elsewhere in its
//! stretches, a few times, before it is refused.
//!
//! Refused: a flat face with a hole, or one whose leading part is more
//! than one piece, or is cut across a curved edge; pieces the booleans
//! cannot join however the motion is cut; any solid that is not all of
//! flat faces (its contour, curves across curved faces, is not yet
//! followed from instant to instant).

use std::sync::Arc;

use anyhow::{Context, bail, ensure};
use workpiece_boolean::model::Walk;
use workpiece_boolean::{Op, Solid, combine};
use workpiece_core::math::Point3;
use workpiece_core::world::topo::NurbsSurface;

use super::{Motion, Twist, flat, pinched, reach, sides_of, spans};

/// What `start` (a solid placed where `motion` starts) passes through
/// under `motion`, named `id`: see the module's doc.
pub(super) fn passed(start: &Solid, motion: &Motion, id: &str) -> anyhow::Result<Solid> {
    let size = reach(start, motion);
    if !start.faces.iter().all(|f| flat(&f.surface, size * 1e-9)) {
        bail!(
            "only a solid of flat faces is swept so far under a motion that moves its contour \
             across it (a tumble, a roll): the contour across a curved face is not yet followed \
             from instant to instant"
        );
    }
    by_faces(start, motion, size, id)
}

/// How many instants the motion is looked at, at least, to find where
/// a face starts or stops leading at a corner.
const LOOKS: usize = 512;

/// The longest a stretch turns the solid: an eighth of a turn.
const LONGEST_TURN: f64 = std::f64::consts::FRAC_PI_4;

/// One of the curves around the leading part of a flat face at an
/// instant: a whole step of its loop, a piece of a straight step from
/// one of its corners to where the characteristic line crosses it (or
/// from there to the next corner), or the characteristic line itself
/// between where it crosses the face's edges.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Bound {
    Whole(usize),
    From(usize),
    To(usize),
    Across(usize, usize),
}

/// A flat face's loop as its corners, the curves between them, and the
/// face's outward normal.
struct Polygon {
    normal: Point3,
    corners: Vec<Point3>,
    /// Each step's curve from its corner to the next, as it is walked
    /// (control points and weights, degree, knots).
    steps: Vec<Piece>,
    /// Whether each step is straight.
    straight: Vec<bool>,
}

/// A curve as its degree, knots, and control points with weights.
#[derive(Debug, Clone)]
struct Piece {
    degree: usize,
    knots: Vec<f64>,
    points: Vec<(Point3, f64)>,
}

impl Piece {
    fn line(a: Point3, b: Point3) -> Piece {
        Piece {
            degree: 1,
            knots: vec![0.0, 0.0, 1.0, 1.0],
            points: vec![(a, 1.0), (b, 1.0)],
        }
    }
}

/// The face `f` of `solid` as a polygon; refused if it has a hole.
fn polygon(solid: &Solid, f: usize, size: f64) -> anyhow::Result<Polygon> {
    let face = &solid.faces[f];
    ensure!(
        face.loops.len() == 1,
        "a flat face with a hole is not swept under a motion that moves its contour"
    );
    let ((u0, u1), (v0, v1)) = face.surface.domain();
    let (_, du, dv) = face
        .surface
        .derivatives_at((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let normal = du.cross(dv).normalize();
    let normal = if face.outward { normal } else { -normal };
    let mut corners = Vec::new();
    let mut steps = Vec::new();
    let mut straight = Vec::new();
    for step in &face.loops[0] {
        let Walk::Edge { edge, .. } = step.walk else {
            bail!("a flat face with a pole is not swept under a motion that moves its contour");
        };
        let curve = &solid.edges[edge].curve;
        let (a, b) = solid.span(step);
        let piece = curve.trimmed(a.min(b), a.max(b))?;
        let mut points: Vec<(Point3, f64)> = piece
            .control_points()
            .iter()
            .copied()
            .zip(piece.weights().iter().copied())
            .collect();
        let mut knots = piece.knots().to_vec();
        if a > b {
            points.reverse();
            let (lo, hi) = (knots[0], knots[knots.len() - 1]);
            knots = knots.iter().rev().map(|k| lo + hi - k).collect();
        }
        let (first, last) = (points[0].0, points[points.len() - 1].0);
        let chord = last - first;
        straight.push(
            chord.length() > 0.0
                && points
                    .iter()
                    .all(|(p, _)| (*p - first).reject_from(chord).length() <= size * 1e-9),
        );
        corners.push(first);
        steps.push(Piece {
            degree: piece.degree(),
            knots,
            points,
        });
    }
    Ok(Polygon {
        normal,
        corners,
        steps,
        straight,
    })
}

impl Polygon {
    /// `n · v` at each corner under `twist`.
    fn leads(&self, twist: &Twist) -> Vec<f64> {
        self.corners
            .iter()
            .map(|p| self.normal.dot(twist.velocity(*p)))
            .collect()
    }

    /// Where the characteristic line crosses the straight step `k`,
    /// given `n · v` at the corners.
    fn crossing(&self, k: usize, g: &[f64]) -> Point3 {
        let next = (k + 1) % self.corners.len();
        let (a, b) = (g[k], g[next]);
        let share = if a == b {
            0.5
        } else {
            (a / (a - b)).clamp(0.0, 1.0)
        };
        self.corners[k] + (self.corners[next] - self.corners[k]) * share
    }

    /// The curve `bound` at an instant whose `n · v` at the corners is
    /// `g`.
    fn piece(&self, bound: Bound, g: &[f64]) -> Piece {
        let n = self.corners.len();
        match bound {
            Bound::Whole(k) => self.steps[k].clone(),
            Bound::From(k) => Piece::line(self.corners[k], self.crossing(k, g)),
            Bound::To(k) => Piece::line(self.crossing(k, g), self.corners[(k + 1) % n]),
            Bound::Across(from, to) => Piece::line(self.crossing(from, g), self.crossing(to, g)),
        }
    }

    /// The curves around the part that leads where the corners that do
    /// are `leading`, walked the way the loop goes; none if no corner
    /// leads. Refused where that part is more than one piece, or is cut
    /// across a curved step.
    fn around(&self, leading: &[bool]) -> anyhow::Result<Vec<Bound>> {
        let n = leading.len();
        if leading.iter().all(|l| *l) {
            return Ok((0..n).map(Bound::Whole).collect());
        }
        let starts: Vec<usize> = (0..n)
            .filter(|&k| leading[k] && !leading[(k + n - 1) % n])
            .collect();
        match starts.len() {
            0 => return Ok(Vec::new()),
            1 => {}
            _ => {
                bail!("a flat face leads in more than one part at once: what it sweeps is not made")
            }
        }
        let first = starts[0];
        let mut last = first;
        while leading[(last + 1) % n] {
            last = (last + 1) % n;
        }
        let before = (first + n - 1) % n;
        ensure!(
            self.straight[before] && self.straight[last],
            "the leading part of a flat face is cut off across a curved edge: what it sweeps \
             is not made"
        );
        let mut out = vec![Bound::To(before)];
        let mut k = first;
        while k != last {
            out.push(Bound::Whole(k));
            k = (k + 1) % n;
        }
        out.push(Bound::From(last));
        out.push(Bound::Across(last, before));
        Ok(out)
    }
}

/// Where in its stretch the motion is first cut, tried one after the
/// other: where the booleans cannot tell how what one stretch sweeps
/// meets what another does (pieces that touch along their edges
/// where they are tangent), cut elsewhere.
const PHASES: [f64; 4] = [0.0, 0.5, 0.25, 0.75];

/// What a solid of flat faces passes through: the solid where it
/// starts and what the leading part of each face sweeps, stretch by
/// stretch of the motion.
fn by_faces(start: &Solid, motion: &Motion, size: f64, id: &str) -> anyhow::Result<Solid> {
    let mut first = None;
    for phase in PHASES {
        match cut_at(start, motion, size, id, phase) {
            Ok(made) => return Ok(made),
            Err(e) => {
                if first.is_none() {
                    first = Some(e);
                }
            }
        }
    }
    Err(first.unwrap_or_else(|| anyhow::anyhow!("the motion was not cut into stretches")))
}

/// [`by_faces`], the motion cut into stretches `phase` of one from where
/// it starts.
fn cut_at(
    start: &Solid,
    motion: &Motion,
    size: f64,
    id: &str,
    phase: f64,
) -> anyhow::Result<Solid> {
    // The instants looked at, and how the solid moves at each.
    let looks: Vec<f64> = (0..=LOOKS).map(|k| k as f64 / LOOKS as f64).collect();
    let twists: Vec<Twist> = looks.iter().map(|s| motion.twist_at(*s)).collect();
    // The fastest any point of the solid moves.
    let (lo, hi) = start.extent();
    let mut scale = 0.0_f64;
    for twist in &twists {
        for k in 0..8 {
            let corner = Point3::new(
                if k & 1 == 0 { lo.x } else { hi.x },
                if k & 2 == 0 { lo.y } else { hi.y },
                if k & 4 == 0 { lo.z } else { hi.z },
            );
            scale = scale.max(twist.velocity(corner).length());
        }
    }
    ensure!(scale > 0.0, "the motion does not move the solid");
    let along_itself = scale * super::LEADS;
    let round = Round {
        motion,
        end: closes(motion, start, size),
    };
    let closed = round.end.is_some();
    // (Going round, the instants a second time over, as the motion goes
    // on past its end.)
    let rounds = if closed { 2 } else { 1 };
    let over: Vec<f64> = (0..=LOOKS * rounds)
        .map(|k| k as f64 / LOOKS as f64)
        .collect();
    // Each face, and the instants one of its corners starts or stops
    // leading; none for a face that moves along itself all along (it
    // sweeps nothing a face beside it does not).
    let mut faces: Vec<(Option<Polygon>, Vec<f64>)> = Vec::new();
    for f in 0..start.faces.len() {
        let poly = polygon(start, f, size)?;
        let all: Vec<Vec<f64>> = twists.iter().map(|t| poly.leads(t)).collect();
        if all.iter().flatten().all(|g| g.abs() <= along_itself) {
            faces.push((None, Vec::new()));
            continue;
        }
        let all: Vec<Vec<f64>> = over.iter().map(|s| poly.leads(&round.twist(*s))).collect();
        let mut events = Vec::new();
        for (k, pair) in all.windows(2).enumerate() {
            for (c, (&x, &y)) in pair[0].iter().zip(&pair[1]).enumerate() {
                let k = k + 1;
                if (x > 0.0) == (y > 0.0) {
                    continue;
                }
                let (mut a, mut b) = (over[k - 1], over[k]);
                for _ in 0..60 {
                    let m = (a + b) / 2.0;
                    if (poly.leads(&round.twist(m))[c] > 0.0) == (x > 0.0) {
                        a = m;
                    } else {
                        b = m;
                    }
                }
                events.push((a + b) / 2.0);
            }
        }
        // And the instants the characteristic line stops and turns back
        // across the face, where what it sweeps has a cusp: there it is
        // swept on, but by another stretch. (Where it crosses a step at
        // one instant and the next, the share of the step it crosses at
        // stops growing or shrinking.)
        let n = poly.corners.len();
        let share = |g: &[f64], c: usize| {
            let (a, b) = (g[c], g[(c + 1) % n]);
            ((a > 0.0) != (b > 0.0)).then(|| a / (a - b))
        };
        for c in 0..n {
            for k in 2..over.len() {
                let (Some(x), Some(y), Some(z)) = (
                    share(&all[k - 2], c),
                    share(&all[k - 1], c),
                    share(&all[k], c),
                ) else {
                    continue;
                };
                if (y - x) * (z - y) >= 0.0 {
                    continue;
                }
                // (Bisected on which way it goes.)
                let rising = y > x;
                let (mut a, mut b) = (over[k - 2], over[k]);
                let h = (b - a) * 1e-4;
                let goes_up = |m: f64| {
                    let (p, q) = (
                        share(&poly.leads(&round.twist(m - h)), c),
                        share(&poly.leads(&round.twist(m + h)), c),
                    );
                    match (p, q) {
                        (Some(p), Some(q)) => q > p,
                        _ => rising,
                    }
                };
                for _ in 0..50 {
                    let m = (a + b) / 2.0;
                    if goes_up(m) == rising {
                        a = m;
                    } else {
                        b = m;
                    }
                }
                events.push((a + b) / 2.0);
            }
        }
        faces.push((Some(poly), events));
    }
    // Where the motion is cut into stretches that turn the solid no
    // more than the longest: by how far it has turned at each look.
    let mut turned = vec![0.0];
    for k in 1..looks.len() {
        let rate = (twists[k - 1].spin.length() + twists[k].spin.length()) / 2.0;
        turned.push(turned[k - 1] + rate * (looks[k] - looks[k - 1]));
    }
    let total = turned[turned.len() - 1];
    // A motion that ends where it starts, moving as it began, goes
    // round and round: its instants are taken round a circle, so that
    // where it ends is no place two stretches meet (there, what it
    // sweeps would meet itself along the curves its contour sweeps,
    // touching).

    let parts = (total / LONGEST_TURN)
        .ceil()
        .max(if closed { 3.0 } else { 1.0 }) as usize;
    let cuts: Vec<f64> = (1..parts)
        .map(|k| {
            let want = total * (k as f64 - phase) / parts as f64;
            let i = turned
                .partition_point(|t| *t < want)
                .clamp(1, looks.len() - 1);
            let (a, b) = (turned[i - 1], turned[i]);
            let share = if b > a { (want - a) / (b - a) } else { 0.0 };
            let even = looks[i - 1] + (looks[i] - looks[i - 1]) * share;
            // (Moved onto an instant a face starts or stops leading at a
            // corner, if one is near: else what is swept between the two
            // is a sliver.)
            let near = faces
                .iter()
                .flat_map(|(_, events)| events.iter().copied())
                .min_by(|x, y| (x - even).abs().total_cmp(&(y - even).abs()));
            match near {
                Some(e) if (e - even).abs() < 0.3 / parts as f64 => e,
                _ => even,
            }
        })
        .collect();
    // The stretches of the motion between those cuts: what each sweeps
    // is the solid where it starts and what the faces sweep in it.
    let bounds: Vec<f64> = if closed {
        cuts.iter().copied().chain([cuts[0] + 1.0]).collect()
    } else {
        [0.0]
            .into_iter()
            .chain(cuts.iter().copied())
            .chain([1.0])
            .collect()
    };
    let mut slabs: Vec<Vec<Solid>> = Vec::new();
    for w in bounds.windows(2) {
        let at = round.place(w[0]);
        slabs.push(vec![start.moved(&|p| at.of(p))?]);
    }
    // The motion cut at every instant any face starts or stops leading
    // at a corner, so that all the faces are swept over the same
    // stretches, fitted alike: what two faces beside each other both
    // sweep (the edge between them) is then the same surface in both.
    let (lo, hi) = (bounds[0], bounds[bounds.len() - 1]);
    let mut at: Vec<f64> = bounds
        .iter()
        .copied()
        .chain(
            faces
                .iter()
                .flat_map(|(_, events)| events.iter().copied())
                .filter(|e| *e > lo && *e < hi),
        )
        .collect();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|x, y| (*x - *y).abs() <= 1e-12);
    // What each face sweeps, run by run: over the stretches one after
    // another in which its leading part is bounded by the same curves.
    let mut runs: Vec<Option<Run>> = (0..faces.len()).map(|_| None).collect();
    let close = |run: Run, slabs: &mut Vec<Vec<Solid>>| -> anyhow::Result<()> {
        let mut sheets = run.sheets;
        sheets.extend(run.ends.into_iter().flatten());
        let name = format!("{id}/f{}/{}", run.face, slabs[run.slab].len());
        slabs[run.slab].push(
            crate::surface::knitted(&sheets, &name)
                .with_context(|| format!("what face {} sweeps from {}", run.face, run.from))?,
        );
        Ok(())
    };
    for w in at.windows(2) {
        let (a, b) = (w[0], w[1]);
        let middle = (a + b) / 2.0;
        let slab = bounds
            .partition_point(|x| *x <= middle)
            .clamp(1, slabs.len())
            - 1;
        let twist = round.twist(middle);
        let mut leading: Vec<(usize, Vec<Bound>)> = Vec::new();
        for (f, (poly, _)) in faces.iter().enumerate() {
            let Some(poly) = poly else {
                continue;
            };
            let g = poly.leads(&twist);
            let leads: Vec<bool> = g.iter().map(|x| *x > along_itself).collect();
            let around = poly.around(&leads)?;
            if !around.is_empty() {
                leading.push((f, around));
            }
        }
        let made = stretch(&faces, &leading, &round, (a, b), size, &format!("{id}/{a}"))?;
        for (f, run) in runs.iter_mut().enumerate() {
            let now = leading
                .iter()
                .position(|(g, _)| *g == f)
                .map(|k| (&leading[k].1, &made[k]));
            let goes_on = matches!((&*run, now), (Some(r), Some((around, _))) if r.slab == slab && &r.around == around);
            if !goes_on && let Some(done) = run.take() {
                close(done, &mut slabs)?;
            }
            let Some((around, (sheets, [first, last]))) = now else {
                continue;
            };
            match run {
                Some(r) => {
                    r.sheets.extend(sheets.iter().cloned());
                    r.ends[1] = last.clone();
                }
                None => {
                    *run = Some(Run {
                        face: f,
                        slab,
                        from: a,
                        around: around.clone(),
                        sheets: sheets.clone(),
                        ends: [first.clone(), last.clone()],
                    });
                }
            }
        }
    }
    for run in runs.into_iter().flatten() {
        close(run, &mut slabs)?;
    }
    // Each stretch's pieces joined, and then the stretches, two by two.
    let mut whole = Vec::new();
    for slab in slabs {
        whole.push(joined(slab)?);
    }
    joined(whole)
}

/// The union of `pieces`, joined two by two.
fn joined(mut pieces: Vec<Solid>) -> anyhow::Result<Solid> {
    while pieces.len() > 1 {
        let mut next = Vec::new();
        let mut it = pieces.into_iter();
        while let Some(a) = it.next() {
            match it.next() {
                Some(b) => next.push(
                    combine(Op::Union, &a, &b)
                        .context("what the faces sweep could not all be joined")?
                        .solid,
                ),
                None => next.push(a),
            }
        }
        pieces = next;
    }
    Ok(pieces.pop().unwrap_or_default())
}

/// A motion, and if it ends where it starts (with the solid on itself),
/// the motion again after that: at an instant past 1, as at that much
/// past 0, with the solid first placed as the motion ends.
struct Round<'a> {
    motion: &'a Motion,
    end: Option<super::Place>,
}

impl Round<'_> {
    /// How the solid's points move at `s`, as they are where it starts.
    fn twist(&self, s: f64) -> Twist {
        match &self.end {
            Some(end) if s > 1.0 => self.motion.twist_at(s - 1.0).placed(&end.inverse()),
            _ => self.motion.twist_at(s),
        }
    }

    /// How far from where it starts it places the solid at `s`.
    fn place(&self, s: f64) -> super::Place {
        match &self.end {
            Some(end) if s > 1.0 => end.then(&self.motion.from_start(s - 1.0)),
            _ => self.motion.from_start(s),
        }
    }
}

/// Where `motion` ends, if it ends where it starts as far as `solid`
/// can tell — the solid on itself (its corners where its corners are:
/// as it started, or turned about one of its symmetries) — and its
/// points move then as they did at the start: then it can go round
/// again, and what it sweeps has no ends.
fn closes(motion: &Motion, solid: &Solid, size: f64) -> Option<super::Place> {
    let end = motion.from_start(1.0);
    let on_itself = solid.vertices.iter().all(|v| {
        let to = end.of(v.point);
        solid
            .vertices
            .iter()
            .any(|w| w.point.distance(to) <= size * 1e-12)
    });
    let (first, last) = (
        motion.twist_at(0.0).placed(&end.inverse()),
        motion.twist_at(1.0),
    );
    let fast = solid
        .vertices
        .iter()
        .map(|v| first.velocity(v.point).length())
        .fold(size * 1e-9, f64::max);
    let same = solid
        .vertices
        .iter()
        .all(|v| first.velocity(v.point).distance(last.velocity(v.point)) <= fast * 1e-9);
    (on_itself && same && !solid.vertices.is_empty()).then_some(end)
}

/// What one face sweeps over stretches of the motion one after another:
/// the sheets its leading part's curves sweep, and where that part is
/// at the run's ends.
struct Run {
    face: usize,
    slab: usize,
    from: f64,
    around: Vec<Bound>,
    sheets: Vec<Solid>,
    ends: [Option<Solid>; 2],
}

/// What the parts of the flat faces `leading` (each a face of `faces`
/// and the curves around its part that leads) sweep from the instant
/// `a` to `b`, all fitted along the motion as one: of each, the sheets
/// its curves sweep, and where its part is at `a` and at `b` (none
/// where that is no more than a point or a line).
#[allow(clippy::type_complexity)]
fn stretch(
    faces: &[(Option<Polygon>, Vec<f64>)],
    leading: &[(usize, Vec<Bound>)],
    round: &Round,
    (a, b): (f64, f64),
    size: f64,
    id: &str,
) -> anyhow::Result<Vec<(Vec<Solid>, [Option<Solid>; 2])>> {
    if leading.is_empty() {
        return Ok(Vec::new());
    }
    let poly = |f: usize| faces[f].0.as_ref().expect("a face that leads");
    let shapes: Vec<Vec<Piece>> = {
        let twist = round.twist((a + b) / 2.0);
        leading
            .iter()
            .map(|(f, around)| {
                let g = poly(*f).leads(&twist);
                around
                    .iter()
                    .map(|bound| poly(*f).piece(*bound, &g))
                    .collect()
            })
            .collect()
    };
    // Along the motion: the control points of all the curves, where the
    // motion has them at each instant, fitted as one spline.
    let carrier = spans(16)?;
    let (from, to) = carrier.domain();
    let mut ring = |t: f64| -> anyhow::Result<Vec<[f64; 4]>> {
        let s = a + (b - a) * (t - from) / (to - from);
        let twist = round.twist(s);
        let place = round.place(s);
        let mut out = Vec::new();
        for (f, around) in leading {
            let g = poly(*f).leads(&twist);
            for bound in around {
                for (p, w) in poly(*f).piece(*bound, &g).points {
                    let q = place.of(p);
                    out.push([q.x, q.y, q.z, w]);
                }
            }
        }
        Ok(out)
    };
    let (degree, knots, rings) =
        crate::sweep::along(&carrier, (from, to), size * 1e-9, size, &mut ring)?;
    let nv = rings.len();
    let mut first = 0;
    let mut out = Vec::new();
    for (k, pieces) in shapes.iter().enumerate() {
        let mut sheets = Vec::new();
        let mut ends: [Vec<crate::fill::Side>; 2] = [Vec::new(), Vec::new()];
        for (j, shape) in pieces.iter().enumerate() {
            let nu = shape.points.len();
            let (mut points, mut weights) = (Vec::new(), Vec::new());
            for i in 0..nu {
                for ring in &rings {
                    let h = ring[first + i];
                    points.push(Point3::new(h[0], h[1], h[2]) / h[3]);
                    weights.push(h[3]);
                }
            }
            first += nu;
            let surface = NurbsSurface::new(
                shape.degree,
                degree,
                shape.knots.clone(),
                knots.clone(),
                nu,
                nv,
                points,
                Some(weights),
            )?;
            let sides = sides_of(&surface)?;
            for (e, side) in sides.iter().take(2).enumerate() {
                if long(side, size) {
                    ends[e].push(crate::fill::Side {
                        range: side.domain(),
                        curve: Arc::new(side.clone()),
                        across: None,
                        name: None,
                    });
                }
            }
            let name = format!("{id}/{k}/s{j}");
            // (What sweeps in its own plane is a flat face over the
            // curves around it, as under a steady motion.)
            let flat_one = if flat(&surface, size * 1e-9) && pinched(&surface) {
                let around: Vec<crate::fill::Side> = sides
                    .into_iter()
                    .filter(|c| long(c, size))
                    .map(|c| crate::fill::Side {
                        range: c.domain(),
                        curve: Arc::new(c),
                        across: None,
                        name: None,
                    })
                    .collect();
                crate::fill::flat_over(&around, &name).ok().flatten()
            } else {
                None
            };
            match flat_one {
                Some(sheet) => sheets.push(sheet),
                None if swept_nothing(&surface, size) => {}
                None => sheets.push(crate::surface::whole(&Arc::new(surface), &name)?),
            }
        }
        // Where the part is at the stretch's ends.
        let mut caps = [None, None];
        for (e, sides) in ends.iter().enumerate() {
            if area(sides) <= size * size * 1e-12 {
                continue;
            }
            let cap = crate::fill::flat_over(sides, &format!("{id}/{k}/end{e}"))?
                .context("where the leading part of a flat face is is not flat")?;
            caps[e] = Some(cap);
        }
        out.push((sheets, caps));
    }
    Ok(out)
}

/// Whether `curve` is longer than a billionth of `size`, or bends.
fn long(curve: &workpiece_core::world::topo::Curve3, size: f64) -> bool {
    let (a, b) = curve.domain();
    curve.point_at(a).distance(curve.point_at(b)) > size * 1e-9
        || curve.point_at((a + b) / 2.0).distance(curve.point_at(a)) > size * 1e-9
}

/// Whether `surface` is one curve: what a curve of no length sweeps,
/// or a curve moving along itself.
fn swept_nothing(surface: &NurbsSurface, size: f64) -> bool {
    let ((u0, u1), (v0, v1)) = surface.domain();
    (0..=8).all(|i| {
        (0..=8).all(|j| {
            let (u, v) = (
                u0 + (u1 - u0) * f64::from(i) / 8.0,
                v0 + (v1 - v0) * f64::from(j) / 8.0,
            );
            let (_, du, dv) = surface.derivatives_at(u, v);
            du.cross(dv).length() <= 1e-9 * size * size
        })
    })
}

/// The area inside `sides`, curves around a flat region (by the cross
/// products of places along them).
fn area(sides: &[crate::fill::Side]) -> f64 {
    let mut places = Vec::new();
    for side in sides {
        let (a, b) = side.range;
        for k in 0..32 {
            places.push(side.curve.point_at(a + (b - a) * f64::from(k) / 32.0));
        }
    }
    let Some(origin) = places.first().copied() else {
        return 0.0;
    };
    let mut sum = Point3::ZERO;
    for w in places.windows(2) {
        sum += (w[0] - origin).cross(w[1] - origin);
    }
    sum.length() / 2.0
}
