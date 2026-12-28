//! Curves fitted through points with known directions: the curve of an
//! edge in a face's (u, v), and what both need — where a point of space
//! is on a surface, and which way in (u, v) a direction of space goes.

use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::nurbs::NurbsCurve;
use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface};

use crate::solve::{At, Over, closest};

/// `nodes` (parameter, (u, v) and way on of each, for [`NurbsCurve::hermite`]) with
/// the way on at a node where `surface` folds and the curve runs away
/// in (u, v) — many times faster than it goes from node to node there —
/// taken from the nodes beside it instead: a cubic through it with the
/// way it is given would swing far out past its neighbours. So too where
/// the way on would carry it many times across the whole surface before
/// the next node, as beside a point the surface all but comes to.
pub(crate) fn unfold(surface: &NurbsSurface, nodes: &mut [(f64, Point2, Point2)]) {
    let n = nodes.len();
    let ((u0, u1), (v0, v1)) = surface.domain();
    for i in 0..n {
        let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1));
        let chord = (nodes[b].1 - nodes[a].1) / (nodes[b].0 - nodes[a].0);
        let d = nodes[i].2;
        let h = (nodes[i].0 - nodes[a].0).max(nodes[b].0 - nodes[i].0);
        let wild = (d.x * h).abs() > (u1 - u0) * 8.0 || (d.y * h).abs() > (v1 - v0) * 8.0;
        if wild || d.length() > chord.length() * 8.0 && surface.folds(nodes[i].1) {
            nodes[i].2 = chord;
        }
    }
}

/// Where on `surface` the point nearest to `p` is, near `guess`.
pub(crate) fn foot(surface: &NurbsSurface, p: Point3, guess: Point2) -> (Point2, f64) {
    let (u, v) = surface.domain();
    let (_, y, _, q) = closest(&At(p), &Over(surface, [u, v]), [0.0; 2], guess.to_array());
    (Point2::from_array(y), q.distance(p))
}

/// A curve in the (u, v) of a surface, with how far its image in space
/// strays from what it stands for.
pub(crate) struct Fitted {
    /// The curve.
    pub curve: Curve2,
    /// The largest distance seen between its image and the curve in
    /// space.
    pub off: f64,
    /// How far the curve in space itself is from the surface, where it
    /// was looked at: no fit strays less. (0 where that was not asked.)
    pub apart: f64,
}

/// The curve in (u, v) that `at` describes over `[t0, t1]`: `at(t, near)`
/// gives the (u, v) at `t` (looked for near `near`, the (u, v) of a
/// neighbour) and its derivative. Nodes are added until the fit is
/// within `target`, on the surface, of what `at` gives between them (as
/// far as that can be had). `turns` is how many times it goes around.
/// `space(t)` is the curve in space the fit
/// stands for; how far its image strays from that is reported.
#[allow(clippy::too_many_arguments)]
pub(crate) fn fit(
    surface: &NurbsSurface,
    space: &dyn Fn(f64) -> Point3,
    at: &dyn Fn(f64, Point2) -> (Point2, Point2),
    seed: (f64, Point2),
    (t0, t1): (f64, f64),
    breaks: &[f64],
    turns: usize,
    target: f64,
) -> Option<Fitted> {
    if t1 <= t0 {
        return None;
    }
    // The first nodes: the ends, the curve's own breaks, and a few
    // between — more are added where the fit needs them — found
    // outwards from the seed.
    let mut ts = vec![t0, t1];
    ts.extend(breaks.iter().copied().filter(|&t| t > t0 && t < t1));
    ts.sort_by(f64::total_cmp);
    ts.dedup_by(|a, b| (*a - *b).abs() <= 1e-12 * (t1 - t0));
    // (A curve that goes around many times, a thread's edge, has them
    // as near each other on each of its turns: from further away the
    // foot found may be another turn's.)
    let per = ((8 / (ts.len() - 1)).clamp(1, 4)).max((8 * turns).div_ceil(ts.len() - 1));
    let mut first: Vec<f64> = Vec::new();
    for pair in ts.windows(2) {
        for k in 0..per {
            first.push(pair[0] + (pair[1] - pair[0]) * k as f64 / per as f64);
        }
    }
    first.push(t1);
    let from = first
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - seed.0).abs().total_cmp(&(b.1 - seed.0).abs()))?
        .0;
    let mut nodes: Vec<(f64, Point2, Point2)> =
        vec![(0.0, Point2::ZERO, Point2::ZERO); first.len()];
    // From node to node: each foot is looked for from the one before.
    // Where that loses the curve (on a surface that waves, the foot of
    // a point a long way on is not found from here), in short steps
    // instead, each looked for from where the last two say it will be.
    const STEPS: usize = 32;
    let gap = |t: f64, uv: Point2| surface.point_at(uv.x, uv.y).distance(space(t));
    let ((u0, u1), (v0, v1)) = surface.domain();
    let (low, high) = (Point2::new(u0, v0), Point2::new(u1, v1));
    let walk = |from: f64, to: f64, start: Point2| {
        let begun = gap(from, start);
        let whole = at(to, start);
        if gap(to, whole.0) <= begun * 16.0 + target * 1e3 {
            return whole;
        }
        let (mut before, mut near, mut off) = (start, start, begun);
        let mut found = whole;
        for i in 1..=STEPS {
            let t = from + (to - from) * i as f64 / STEPS as f64;
            let ahead = (near + (near - before)).clamp(low, high);
            found = at(t, ahead);
            let mut now = gap(t, found.0);
            // (Further off than it was: from the last foot itself.)
            if now.is_nan() || now > off * 4.0 + target {
                let again = at(t, near);
                let other = gap(t, again.0);
                if other < now || !now.is_finite() {
                    (found, now) = (again, other);
                }
            }
            (before, near, off) = (near, found.0, now);
        }
        found
    };
    let (uv, d) = at(first[from], seed.1);
    nodes[from] = (first[from], uv, d);
    for k in from + 1..first.len() {
        let (uv, d) = walk(first[k - 1], first[k], nodes[k - 1].1);
        nodes[k] = (first[k], uv, d);
    }
    for k in (0..from).rev() {
        let (uv, d) = walk(first[k + 1], first[k], nodes[k + 1].1);
        nodes[k] = (first[k], uv, d);
    }
    unfold(surface, &mut nodes);
    let on = |uv: Point2| surface.point_at(uv.x, uv.y);
    let mut curve = NurbsCurve::hermite(&nodes)?;
    // A curve that is not quite on the surface has feet that the
    // directions given do not quite follow; nothing is gained by
    // fitting them closer than a small part of how far off it is.
    let apart = nodes
        .iter()
        .map(|n| on(n.1).distance(space(n.0)))
        .fold(0.0, f64::max);
    // And the directions are then taken from the feet themselves, node
    // to node (but at the curve's own breaks): with directions the feet
    // do not follow, the fit closes in on them only a node at a time.
    let loose = apart > target * 100.0;
    let target = target.max(apart * 0.1);
    // How far the fit is, on the surface, from where it should be: its
    // image against the foot of the curve's point. (A point as near
    // the surface as the fit comes at its end has its foot straight
    // down the surface's normal there: what of the way between the two
    // lies along the surface is how far apart they are, with no foot
    // looked for.)
    let astray = |curve: &Curve2, t: f64| {
        let uv = curve.point_at(t);
        if !loose {
            let (s, su, sv) = surface.derivatives_at(uv.x, uv.y);
            let off = s - space(t);
            let n = su.cross(sv);
            if off.length() <= target * 64.0 && n.length() > 1e-6 * su.length() * sv.length() {
                return off.reject_from(n).length();
            }
        }
        on(uv).distance(on(at(t, uv).0))
    };
    let follow = |nodes: &mut Vec<(f64, Point2, Point2)>| {
        if !loose {
            return;
        }
        for i in 1..nodes.len() - 1 {
            if ts.iter().any(|t| *t == nodes[i].0) {
                continue;
            }
            let (h0, h1) = (nodes[i].0 - nodes[i - 1].0, nodes[i + 1].0 - nodes[i].0);
            let before = (nodes[i].1 - nodes[i - 1].1) / h0;
            let after = (nodes[i + 1].1 - nodes[i].1) / h1;
            nodes[i].2 = before * (h1 / (h0 + h1)) + after * (h0 / (h0 + h1));
        }
    };
    if loose {
        follow(&mut nodes);
        curve = NurbsCurve::hermite(&nodes)?;
    }
    // The nearest each stretch has been to its curve, and how many
    // times running it was then halved for nothing, by where it starts:
    // a stretch that is no nearer for having been halved twice over (the
    // feet themselves are no smoother than that, where a curve runs
    // along the surface's edge or off it) is left as it is.
    let mut was: Vec<(f64, f64, u8)> = Vec::new();
    // The stretches found near enough, by where they start: between two
    // nodes the fit is theirs alone, so they stay so (unless the
    // directions are taken from the neighbours, which change).
    let mut settled: std::collections::HashSet<u64> = std::collections::HashSet::new();
    for _ in 0..12 {
        let mut more = Vec::new();
        let mut now: Vec<(f64, f64, u8)> = Vec::new();
        for pair in nodes.windows(2) {
            let (a, b) = (pair[0].0, pair[1].0);
            if !loose && settled.contains(&a.to_bits()) {
                now.push((a, 0.0, 0));
                continue;
            }
            // (A fit whose image is within half the target of the curve
            // in space is within the target of the curve's feet: no
            // foot need be looked for to know the stretch is near
            // enough.)
            let near = !loose
                && [0.25, 0.5, 0.75].into_iter().all(|f| {
                    let t = a + (b - a) * f;
                    on(curve.point_at(t)).distance(space(t)) <= target * 0.5
                });
            if near {
                now.push((a, 0.0, 0));
                settled.insert(a.to_bits());
                continue;
            }
            let worst = [0.25, 0.5, 0.75]
                .into_iter()
                .map(|f| astray(&curve, a + (b - a) * f))
                .fold(0.0, f64::max);
            // The stretch this one is a half of.
            let (best, idle) = was
                .iter()
                .rev()
                .find(|w| w.0 <= a)
                .map_or((f64::INFINITY, 0), |w| (w.1, w.2));
            let idle = if worst < best * 0.9 { 0 } else { idle + 1 };
            if worst > target && idle < 2 && (b - a) > 1e-9 * (t1 - t0) {
                let t = (a + b) / 2.0;
                let (uv, d) = at(t, (pair[0].1 + pair[1].1) / 2.0);
                more.push((t, uv, d));
                let best = best.min(worst);
                now.extend([(a, best, idle), (t, best, idle)]);
            } else {
                now.push((a, 0.0, 0));
                settled.insert(a.to_bits());
            }
        }
        if more.is_empty() || nodes.len() > 4096 {
            break;
        }
        was = now;
        nodes.extend(more);
        nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
        follow(&mut nodes);
        unfold(surface, &mut nodes);
        curve = NurbsCurve::hermite(&nodes)?;
    }
    let mut off = 0.0_f64;
    for pair in nodes.windows(2) {
        for f in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let t = pair[0].0 + (pair[1].0 - pair[0].0) * f;
            off = off.max(on(curve.point_at(t)).distance(space(t)));
        }
    }
    Some(Fitted { curve, off, apart })
}

/// How many times around `curve` goes, as its control points turn: 1 for
/// any that goes around once at most. (What it turns one way and back
/// again does not count.)
pub fn turns(curve: &Curve3) -> usize {
    let points = curve.control_points();
    // (Not as many points as a second turn takes.)
    if points.len() < 8 {
        return 1;
    }
    let mut turned = Point3::ZERO;
    let mut last: Option<Point3> = None;
    for pair in points.windows(2) {
        let Some(leg) = (pair[1] - pair[0]).try_normalize() else {
            continue;
        };
        if let Some(last) = last {
            let about = last.cross(leg).normalize_or_zero();
            turned += about * workpiece_core::math::angle_between(last, leg);
        }
        last = Some(leg);
    }
    let around = turned.length() / std::f64::consts::TAU;
    ((around - 1e-6).ceil() as usize).clamp(1, 256)
}

/// The parameters at which `curve` may have a corner: its knots as
/// often repeated as its degree.
fn corners(curve: &Curve3) -> Vec<f64> {
    let (p, knots) = (curve.degree(), curve.knots());
    let mut out = Vec::new();
    let mut k = 0;
    while k < knots.len() {
        let same = knots[k..].iter().take_while(|x| **x == knots[k]).count();
        if same >= p {
            out.push(knots[k]);
        }
        k += same;
    }
    out
}

/// The curve in the (u, v) of `surface` under `curve` over `range`,
/// which lies on the surface: at `seed` (a parameter and its (u, v)) and
/// outwards from there, each point's foot on the surface.
pub(crate) fn project(
    surface: &NurbsSurface,
    curve: &Curve3,
    range: (f64, f64),
    seed: (f64, Point2),
    target: f64,
) -> Option<Fitted> {
    if let Some(exact) = on_flat(surface, curve, range) {
        return Some(exact);
    }
    let end = |t: f64| foot(surface, curve.point_at(t), seed.1).0;
    if let Some(line) = straight(surface, curve, range, end(range.0), end(range.1), target) {
        return Some(line);
    }
    let at = |t: f64, near: Point2| {
        let (p, d) = curve.derivative_at(t);
        let (mut uv, gap) = foot(surface, p, near);
        // (A search that ends on a point the surface collapses to, away
        // from the point looked for, was caught there: every way along
        // the collapsed side is level. From the nearest of a grid of
        // places about where it was looked for instead.)
        let collapsed = |uv: Point2| {
            let (_, su, sv) = surface.derivatives_at(uv.x, uv.y);
            let size = su.length().max(sv.length());
            su.length() <= 1e-9 * size || sv.length() <= 1e-9 * size
        };
        if gap > target * 1e3 && collapsed(uv) {
            // (About where the curve's neighbour is: the curve goes on
            // from there, not from the far side of a seam.)
            let ((u0, u1), (v0, v1)) = surface.domain();
            let reach = Point2::new(u1 - u0, v1 - v0) * 0.2;
            let (lo, hi) = (
                (near - reach).max(Point2::new(u0, v0)),
                (near + reach).min(Point2::new(u1, v1)),
            );
            const GRID: usize = 16;
            let mut best = (f64::INFINITY, uv);
            for i in 0..GRID {
                for j in 0..GRID {
                    let q = Point2::new(
                        lo.x + (hi.x - lo.x) * (i as f64 + 0.5) / GRID as f64,
                        lo.y + (hi.y - lo.y) * (j as f64 + 0.5) / GRID as f64,
                    );
                    let far = surface.point_at(q.x, q.y).distance(p);
                    if far < best.0 {
                        best = (far, q);
                    }
                }
            }
            let (again, off) = foot(surface, p, best.1);
            // (Much nearer, or the first was no worse a foot: at a
            // point the surface does collapse to, any place along the
            // collapsed side is as near, and the one found from the
            // curve's neighbour is the one that goes on from it.)
            if off < gap * 1e-3 {
                uv = again;
            }
        }
        (uv, surface.pull(uv, d))
    };
    let whole = fit(
        surface,
        &|t| curve.point_at(t),
        &at,
        seed,
        range,
        &corners(curve),
        turns(curve),
        target,
    )?;
    // (One that strays only as far as the curve itself is off the
    // surface is as near as any can be, in pieces too. But one that is
    // far off has rather lost its feet.)
    let least = Some(whole.apart * 1.01).filter(|a| *a < target * 1e3);
    if whole.off <= target.max(least.unwrap_or(0.0)) {
        return Some(whole);
    }
    // Where the surface's own parameters turn a corner (a knot of it as
    // many times over as its degree: a surface smooth in space, as the
    // patches of a subdivided one are, need not be so in its (u, v)),
    // the curve under it does too, where it crosses that line: the fit
    // is made in pieces between those places, which meet there.
    let lines = surface_corners(surface);
    let crossings = crossings(surface, curve, &whole.curve, range, &lines);
    if crossings.is_empty() {
        return Some(whole);
    }
    let mut stops = vec![range.0];
    stops.extend(crossings);
    stops.push(range.1);
    let mut pieces: Vec<Fitted> = Vec::new();
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let middle = (a + b) / 2.0;
        let near = whole.curve.point_at(middle);
        let seed = (middle, foot(surface, curve.point_at(middle), near).0);
        // (At its ends, which way it goes as it leaves them into the
        // piece: on the line itself the surface goes the way of the
        // piece on one side of it only.)
        let inside = (b - a) * 1e-7;
        let within = |t: f64, near: Point2| {
            let (uv, _) = at(t, near);
            let from = if t <= a {
                Some(a + inside)
            } else if t >= b {
                Some(b - inside)
            } else {
                None
            };
            match from {
                Some(from) => (uv, at(from, uv).1),
                None => at(t, near),
            }
        };
        pieces.push(fit(
            surface,
            &|t| curve.point_at(t),
            &within,
            seed,
            (a, b),
            &corners(curve),
            // (Its share of them.)
            (turns(curve) as f64 * (b - a) / (range.1 - range.0)).ceil() as usize,
            target,
        )?);
    }
    let joined = joined(&pieces)?;
    (joined.off < whole.off).then_some(joined).or(Some(whole))
}

/// The lines of `surface` along which its parameters may turn a
/// corner: each knot inside it that is there as many times over as the
/// surface's degree that way, or more — `(false, u)` for a line of the
/// same u, `(true, v)` for one of the same v.
fn surface_corners(surface: &NurbsSurface) -> Vec<(bool, f64)> {
    let (p, q) = surface.degrees();
    let (ku, kv) = surface.knots();
    let mut out = Vec::new();
    for (along_v, degree, knots) in [(false, p, ku), (true, q, kv)] {
        let (lo, hi) = (knots[0], knots[knots.len() - 1]);
        let mut k = 0;
        while k < knots.len() {
            let same = knots[k..].iter().take_while(|x| **x == knots[k]).count();
            if same >= degree && knots[k] > lo && knots[k] < hi {
                out.push((along_v, knots[k]));
            }
            k += same;
        }
    }
    out
}

/// Where along `range` the feet of `curve` on `surface` cross the
/// lines `lines` ([`surface_corners`]), in order: found about where
/// the fit `rough` crosses them, then where the feet themselves do.
fn crossings(
    surface: &NurbsSurface,
    curve: &Curve3,
    rough: &Curve2,
    range: (f64, f64),
    lines: &[(bool, f64)],
) -> Vec<f64> {
    const SAMPLES: usize = 256;
    let which = |uv: Point2, along_v: bool| if along_v { uv.y } else { uv.x };
    let mut out = Vec::new();
    for &(along_v, k) in lines {
        let side = |t: f64, near: Point2| {
            let uv = foot(surface, curve.point_at(t), near).0;
            (which(uv, along_v) - k, uv)
        };
        let mut before = (range.0, which(rough.point_at(range.0), along_v) - k);
        for i in 1..=SAMPLES {
            let t = range.0 + (range.1 - range.0) * i as f64 / SAMPLES as f64;
            let now = which(rough.point_at(t), along_v) - k;
            if (before.1 > 0.0) != (now > 0.0) && before.1 != 0.0 {
                // (Halved down to where the feet cross it.)
                let (mut lo, mut hi) = (before.0, t);
                let (mut at_lo, _) = side(lo, rough.point_at(lo));
                for _ in 0..60 {
                    let mid = (lo + hi) / 2.0;
                    let (at_mid, _) = side(mid, rough.point_at(mid));
                    if (at_mid > 0.0) == (at_lo > 0.0) {
                        (lo, at_lo) = (mid, at_mid);
                    } else {
                        hi = mid;
                    }
                }
                let t = (lo + hi) / 2.0;
                let span = range.1 - range.0;
                if t > range.0 + span * 1e-6 && t < range.1 - span * 1e-6 {
                    out.push(t);
                }
            }
            before = (t, now);
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() <= (range.1 - range.0) * 1e-9);
    out
}

/// Fits of pieces of a curve, one after the other, as one curve: they
/// meet (at the shared place) where one ends and the next starts.
/// `None` if they are not all polynomials of one degree.
fn joined(pieces: &[Fitted]) -> Option<Fitted> {
    let first = &pieces.first()?.curve;
    let p = first.degree();
    if pieces
        .iter()
        .any(|f| f.curve.degree() != p || f.curve.is_rational())
    {
        return None;
    }
    let mut knots = first.knots().to_vec();
    let mut points = first.control_points().to_vec();
    for piece in &pieces[1..] {
        let (k, c) = (piece.curve.knots(), piece.curve.control_points());
        // (The two ends meet halfway between where each puts it.)
        let last = points.last_mut()?;
        *last = (*last + c[0]) / 2.0;
        knots.pop();
        knots.extend(&k[p + 1..]);
        points.extend(&c[1..]);
    }
    let off = pieces.iter().map(|f| f.off).fold(0.0, f64::max);
    let curve = NurbsCurve::new(p, knots, points, None).ok()?;
    Some(Fitted {
        curve,
        off,
        apart: pieces.iter().map(|p| p.apart).fold(0.0, f64::max),
    })
}

/// The straight line in (u, v) from `from` to `to`, with the parameters
/// of `curve` over `range`, if `curve` is that line's image on
/// `surface` to within `target`: a circle around a cylinder is one, and
/// a line along it.
pub(crate) fn straight(
    surface: &NurbsSurface,
    curve: &Curve3,
    range: (f64, f64),
    from: Point2,
    to: Point2,
    target: f64,
) -> Option<Fitted> {
    let line = Curve2::new(
        1,
        vec![range.0, range.0, range.1, range.1],
        vec![from, to],
        None,
    )
    .ok()?;
    // Along one of the surface's own lines (u or v the same all along)
    // it is that line. Any other way, only where the surface is no
    // narrower one way than the other: near a point it comes to, places
    // far apart in (u, v) are close in space, and a line that is close
    // enough in space may cross its neighbours in (u, v).
    let ((u0, u1), (v0, v1)) = surface.domain();
    let own =
        (from.x - to.x).abs() <= 1e-12 * (u1 - u0) || (from.y - to.y).abs() <= 1e-12 * (v1 - v0);
    let mut off = 0.0_f64;
    let (mut least, mut most) = (f64::INFINITY, 0.0_f64);
    for k in 0..=24 {
        let t = range.0 + (range.1 - range.0) * f64::from(k) / 24.0;
        let uv = line.point_at(t);
        let (p, du, dv) = surface.derivatives_at(uv.x, uv.y);
        off = off.max(p.distance(curve.point_at(t)));
        if off > target {
            return None;
        }
        for d in [du.length() * (u1 - u0), dv.length() * (v1 - v0)] {
            (least, most) = (least.min(d), most.max(d));
        }
    }
    if !own && least <= most * 1e-3 {
        return None;
    }
    Some(Fitted {
        curve: line,
        off,
        apart: 0.0,
    })
}

/// The curve in the (u, v) of `surface` under `curve` over `range`, for
/// a surface that is a flat parallelogram, even in (u, v): there every
/// point's (u, v) is its place along the two sides, so the curve's own
/// control points, weights and knots give the curve in (u, v) exactly.
/// `None` for any other surface.
pub(crate) fn on_flat(surface: &NurbsSurface, curve: &Curve3, range: (f64, f64)) -> Option<Fitted> {
    if surface.degrees() != (1, 1) || surface.counts() != (2, 2) {
        return None;
    }
    if surface.weights().iter().any(|w| *w != 1.0) {
        return None;
    }
    let c = surface.control_points();
    // (Along u first: c[0], c[1] are at the first u; c[2], c[3] at the last.)
    let (origin, a, b) = (c[0], c[2] - c[0], c[1] - c[0]);
    let size = a.length().max(b.length());
    if (c[3] - (c[0] + a + b)).length() > size * 1e-14 {
        return None;
    }
    let (aa, ab, bb) = (a.dot(a), a.dot(b), b.dot(b));
    let det = aa * bb - ab * ab;
    if det <= aa * bb * 1e-12 {
        return None;
    }
    let ((u0, u1), (v0, v1)) = surface.domain();
    let place = |p: Point3| {
        let d = p - origin;
        let (da, db) = (d.dot(a), d.dot(b));
        Point2::new(
            u0 + (u1 - u0) * (da * bb - db * ab) / det,
            v0 + (v1 - v0) * (db * aa - da * ab) / det,
        )
    };
    let flat = Curve2::new(
        curve.degree(),
        curve.knots().to_vec(),
        curve.control_points().iter().map(|p| place(*p)).collect(),
        Some(curve.weights().to_vec()),
    )
    .ok()?
    .trimmed(range.0, range.1)
    .ok()?;
    let off = (0..=16)
        .map(|k| {
            let t = range.0 + (range.1 - range.0) * f64::from(k) / 16.0;
            let uv = flat.point_at(t);
            surface.point_at(uv.x, uv.y).distance(curve.point_at(t))
        })
        .fold(0.0, f64::max);
    Some(Fitted {
        curve: flat,
        off,
        apart: 0.0,
    })
}

/// The curve `pcurve` (the image in the (u, v) of `surface` of `other`
/// over `other_range`) with the parameters of `curve` over `range`
/// instead: the two curves are the same in space. `flipped` says they
/// run opposite ways.
#[allow(clippy::too_many_arguments)]
pub(crate) fn reparametrize(
    surface: &NurbsSurface,
    pcurve: &Curve2,
    other: &Curve3,
    other_range: (f64, f64),
    curve: &Curve3,
    range: (f64, f64),
    flipped: bool,
    target: f64,
) -> Option<Fitted> {
    // Where on `other` the point of `curve` at `t` is: by Newton from a
    // straight guess.
    let guess = |t: f64| {
        let f = (t - range.0) / (range.1 - range.0);
        let f = if flipped { 1.0 - f } else { f };
        other_range.0 + (other_range.1 - other_range.0) * f
    };
    // Exactly, where that is plain: on a flat face, or where the curve
    // is a straight line in (u, v).
    if let Some(exact) = on_flat(surface, curve, range).filter(|f| f.off <= target) {
        return Some(exact);
    }
    let (from, to) = (
        pcurve.point_at(guess(range.0)),
        pcurve.point_at(guess(range.1)),
    );
    if let Some(line) = straight(surface, curve, range, from, to, target) {
        return Some(line);
    }
    let on_other = |t: f64| {
        let (p, d) = curve.derivative_at(t);
        let mut s = guess(t);
        for _ in 0..40 {
            let (q, dq) = other.derivative_at(s);
            let step = (p - q).dot(dq) / dq.length_squared().max(f64::MIN_POSITIVE);
            let next = (s + step).clamp(other_range.0, other_range.1);
            if (next - s).abs() <= 1e-15 * (1.0 + s.abs()) {
                s = next;
                break;
            }
            s = next;
        }
        let (_, dq) = other.derivative_at(s);
        // How fast `s` moves with `t`.
        (s, d.dot(dq) / dq.length_squared().max(f64::MIN_POSITIVE))
    };
    let at = |t: f64, _: Point2| {
        let (s, speed) = on_other(t);
        let (uv, d) = pcurve.derivative_at(s);
        (uv, d * speed)
    };
    fit(
        surface,
        &|t| curve.point_at(t),
        &at,
        (range.0, Point2::ZERO),
        range,
        &corners(curve),
        turns(curve),
        target,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_1_SQRT_2;

    #[test]
    fn a_helix_is_fitted_on_its_surface_however_often_it_goes_around() {
        // A band around the z axis that climbs as it goes, eight points
        // a turn, and the curve along its middle.
        let turns_made = 9;
        let at = |k: usize, z: f64| {
            let (sin, cos) = libm::sincos(k as f64 * std::f64::consts::FRAC_PI_4);
            Point3::new(5.0 * cos, 5.0 * sin, 0.1 * k as f64 + z)
        };
        let n = 8 * turns_made + 1;
        let mut knots = vec![0.0; 3];
        knots.extend((1..n - 2).map(|k| k as f64));
        knots.extend([(n - 2) as f64; 3]);
        let rows = (0..n).flat_map(|k| [at(k, 0.0), at(k, 1.0)]).collect();
        let band = NurbsSurface::new(
            2,
            1,
            knots.clone(),
            vec![0.0, 0.0, 1.0, 1.0],
            n,
            2,
            rows,
            None,
        )
        .expect("a band");
        let middle = (0..n).map(|k| at(k, 0.5)).collect();
        let helix = Curve3::new(2, knots, middle, None).expect("a helix");
        assert_eq!(turns(&helix), turns_made);
        let range = helix.domain();
        let made =
            project(&band, &helix, range, (0.0, Point2::new(0.0, 0.5)), 1e-7).expect("fitted");
        assert!(made.off <= 1e-7, "{}", made.off);
        // (Nowhere on the turn before or after.)
        let far = made.curve.point_at(range.1 / 3.0).x - range.1 / 3.0;
        assert!(far.abs() < 1e-3, "{far}");
    }

    #[test]
    fn a_curve_onto_a_surface_whose_parameters_turn_a_corner_is_fitted_in_pieces() {
        // A flat sheet, z = 0, in two pieces along u that meet at
        // u = 0.5 (a knot there three times over): the first takes x
        // from 0 to 1, the second from 1 to 3 — smooth in space, its u
        // going half as fast past x = 1.
        let xs = [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0, 5.0 / 3.0, 7.0 / 3.0, 3.0];
        let mut points = Vec::new();
        for x in xs {
            for y in [0.0, 1.0] {
                points.push(Point3::new(x, y, 0.0));
            }
        }
        let knots = vec![0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 1.0, 1.0, 1.0, 1.0];
        let sheet = NurbsSurface::new(3, 1, knots, vec![0.0, 0.0, 1.0, 1.0], 7, 2, points, None)
            .expect("a sheet");
        // A line across it, over the corner: in (u, v) it bends there.
        let (a, b) = (Point3::new(0.2, 0.1, 0.0), Point3::new(2.8, 0.9, 0.0));
        let line = Curve3::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![a, b], None).expect("a line");
        let seed = foot(&sheet, a, Point2::new(0.5, 0.5)).0;
        let made = project(&sheet, &line, (0.0, 1.0), (0.0, seed), 1e-9).expect("fitted");
        assert!(made.off <= 1e-9, "{}", made.off);
        for k in 0..=1000 {
            let t = f64::from(k) / 1000.0;
            let uv = made.curve.point_at(t);
            let off = sheet.point_at(uv.x, uv.y).distance(line.point_at(t));
            assert!(off <= 1e-8, "{t}: {off}");
        }
    }

    #[test]
    fn a_curve_onto_where_a_surface_folds_stays_between_its_ends() {
        // A quarter turn about the z axis of the line through (1, 0, 0)
        // along y, from there out to (1, 1, 0): a flat sheet whose two
        // directions run together along u = 0, where the line is
        // nearest the axis (the unit circle).
        let w = FRAC_1_SQRT_2;
        let mut points = Vec::new();
        for y in [0.0, 1.0] {
            let p = Point3::new(1.0, y, 0.0);
            points.extend([
                p,
                Point3::new(p.x - p.y, p.x + p.y, 0.0),
                Point3::new(-p.y, p.x, 0.0),
            ]);
        }
        let sheet = NurbsSurface::new(
            1,
            2,
            vec![0.0, 0.0, 1.0, 1.0],
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            2,
            3,
            points,
            Some(vec![1.0, w, 1.0, 1.0, w, 1.0]),
        )
        .expect("a sheet");
        // From a point 1.2 out from the axis, straight to the unit
        // circle, which it crosses: in (u, v) it runs away there.
        let (a, b) = (
            Point3::new(0.6, 1.2 * 0.75_f64.sqrt(), 0.0),
            Point3::new(0.75_f64.sqrt(), 0.5, 0.0),
        );
        let line = Curve3::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![a, b], None).expect("a line");
        let seed = foot(&sheet, a, Point2::new(0.5, 0.5)).0;
        let made = project(&sheet, &line, (0.0, 1.0), (0.0, seed), 1e-9).expect("fitted");
        let end = foot(&sheet, b, seed).0;
        for k in 0..=1000 {
            let t = f64::from(k) / 1000.0;
            let uv = made.curve.point_at(t);
            assert!(
                (-1e-6..=1.0).contains(&uv.x) && uv.y >= end.y.min(seed.y) - 1e-6,
                "at {t}: {uv} (from {seed} to {end})"
            );
            assert!(sheet.point_at(uv.x, uv.y).distance(line.point_at(t)) < 1e-6);
        }
    }
}
