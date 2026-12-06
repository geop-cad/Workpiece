//! Where two pieces of the contour sweep one sheet: each point of one
//! lies on the path a point of the other takes, a little way on.
//!
//! Under a steady motion every point keeps to one path (a circle about
//! a turn's axis, a helix about a screw's, a line along a slide), and
//! two points on one path sweep the same curve, one a little ahead of
//! the other. A solid that is the same either side of a plane through a
//! turn's axis has a contour the same either side too, and its two
//! halves sweep one surface of revolution: a rod's end turned about a
//! line through the rod, a cone's base. Made twice the sheet would lie
//! on itself, which nothing can cut apart; it is made once.
//!
//! Of two such pieces, the one behind (from whose points the other is
//! a way `s(t)` on, less than all of the motion) sweeps the sheet from
//! where it starts as far as the motion goes and on by `s(t)`: as far
//! as the one ahead goes. The one ahead sweeps nothing more and is left
//! out. The sheet the one behind sweeps on, past where the motion stops,
//! is made exactly (the motion carried on a little farther than the one
//! ahead goes) and cut where the pieces of the solid beside the one
//! ahead, where it stops, cross it: of it, what the one ahead sweeps is
//! kept, and what is past that is not.

use anyhow::Context;
use workpiece_boolean::Solid;
use workpiece_core::math::Point3;
use workpiece_core::world::topo::Curve3;

use super::{Motion, Twist};

/// How many places along a piece are asked whether they are on the
/// paths of another's.
const PLACES: usize = 32;

/// Of the pieces of the contour `pieces`, those that sweep a sheet no
/// other sweeps over (see the module's doc), and of each the pieces it
/// is behind: which sweep a sheet it sweeps too, a little way on.
pub(super) fn behind(
    pieces: Vec<Curve3>,
    twist: &Twist,
    motion: &Motion,
    size: f64,
) -> (Vec<Curve3>, Vec<Vec<Curve3>>) {
    let n = pieces.len();
    let mut left_out = vec![false; n];
    let mut ahead_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    let most = if motion.closes() { f64::INFINITY } else { 1.0 };
    for b in 0..n {
        let (lo, hi) = pieces[b].domain();
        // Of each place along it, the pieces on whose paths it is.
        let on: Vec<Vec<usize>> = (0..PLACES)
            .map(|k| {
                let p = pieces[b].point_at(lo + (hi - lo) * (k as f64 + 0.5) / PLACES as f64);
                (0..n)
                    .filter(|&a| {
                        a != b
                            && !left_out[a]
                            && on_paths(twist, motion, &pieces[a], p, true, size)
                                .is_some_and(|(_, s)| s >= 0.0 && s <= most * (1.0 + 1e-9))
                    })
                    .collect()
            })
            .collect();
        let all_on = on.iter().all(|at| !at.is_empty());
        // (Each place is told to the piece that most of them are on: a
        // piece it meets at an end is beside it there, within any
        // tolerance of its sheet for a little way, but is not what
        // sweeps it — a ring's meridian beside its top circle.)
        let count = |a: usize| on.iter().filter(|at| at.contains(&a)).count();
        let mut by: Vec<usize> = Vec::new();
        for at in &on {
            if let Some(&a) = at.iter().max_by_key(|&&a| count(a))
                && !by.contains(&a)
            {
                by.push(a);
            }
        }
        if all_on {
            left_out[b] = true;
            for a in by {
                ahead_of[a].push(b);
            }
        }
    }
    let mut kept = Vec::new();
    let mut ahead = Vec::new();
    for (k, piece) in pieces.iter().enumerate() {
        if left_out[k] {
            continue;
        }
        kept.push(piece.clone());
        ahead.push(
            ahead_of[k]
                .iter()
                .filter(|_| !motion.closes())
                .map(|&b| pieces[b].clone())
                .collect(),
        );
    }
    (kept, ahead)
}

/// How far on past where the motion stops `piece` sweeps, so that its
/// sheet reaches as far as the pieces `ahead` of it go (see [`behind`]):
/// a little farther than the farthest of them is from it, in instants.
/// Refused where they are not ahead of all of it.
pub(super) fn on_past(
    piece: &Curve3,
    ahead: &[Curve3],
    twist: &Twist,
    motion: &Motion,
    size: f64,
) -> anyhow::Result<f64> {
    let (lo, hi) = piece.domain();
    let mut most = 0.0_f64;
    // (At its ends it meets the pieces ahead, by a hair either way.)
    for k in 1..PLACES {
        let p = piece.point_at(lo + (hi - lo) * k as f64 / PLACES as f64);
        let s = ahead
            .iter()
            .filter_map(|c| on_paths(twist, motion, c, p, false, size))
            .map(|(_, s)| s)
            .filter(|s| (0.0..=1.0 + 1e-9).contains(s))
            .reduce(f64::min);
        let s = s.context(
            "two pieces of the contour sweep one sheet over only part of one of them: that is not \
             made",
        )?;
        most = most.max(s);
    }
    Ok(most * 1.25)
}

/// Whether the point `p`, on the sheet a piece behind the pieces
/// `ahead` sweeps on past where the motion stops, is on what they sweep
/// themselves: on the path of a point of one, no farther on than the
/// motion goes.
pub(super) fn swept_ahead(
    p: Point3,
    ahead: &[Curve3],
    twist: &Twist,
    motion: &Motion,
    size: f64,
) -> bool {
    ahead.iter().any(|c| {
        on_paths(twist, motion, c, p, true, size).is_some_and(|(_, s)| (0.0..=1.0).contains(&s))
    })
}

/// Of the place `t` of `curve` whose path passes through `p`, the place
/// and how far on along it (in instants of `motion`, which `twist` says
/// how it moves) `p` is from it — or, not `forward`, how far on `curve`
/// is from `p`. None where no point's path comes within a millionth of
/// `size` of it.
fn on_paths(
    twist: &Twist,
    motion: &Motion,
    curve: &Curve3,
    p: Point3,
    forward: bool,
    size: f64,
) -> Option<(f64, f64)> {
    let (lo, hi) = curve.domain();
    let off = |t: f64| -> (f64, f64) {
        let q = curve.point_at(t);
        let (from, to) = if forward { (q, p) } else { (p, q) };
        let s = how_far(twist, from, to);
        (motion.from_start(s).of(from).distance(to), s)
    };
    const N: usize = 128;
    let at = |k: usize| lo + (hi - lo) * k as f64 / N as f64;
    let best = (0..=N).min_by(|x, y| off(at(*x)).0.total_cmp(&off(at(*y)).0))?;
    let (mut a, mut b) = (at(best.saturating_sub(1)), at((best + 1).min(N)));
    for _ in 0..80 {
        let (x, y) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
        if off(x).0 < off(y).0 {
            b = y;
        } else {
            a = x;
        }
    }
    let t = (a + b) / 2.0;
    let (gap, s) = off(t);
    (gap <= size * super::trim::SEWN).then_some((t, s))
}

/// How far on (in instants) `twist` takes `from` along its path to
/// where it comes nearest `to`: along a turn, the angle between them
/// about its axis, from none to once round; along a screw, as the
/// rise between them says, to the turn nearest; along a slide, as far
/// along it as `to` is.
fn how_far(twist: &Twist, from: Point3, to: Point3) -> f64 {
    let rate = twist.spin.length();
    if rate == 0.0 {
        let along = twist.shift.length_squared();
        return if along > 0.0 {
            (to - from).dot(twist.shift) / along
        } else {
            0.0
        };
    }
    let axis = twist.spin / rate;
    let (q, p) = (from - twist.origin, to - twist.origin);
    let (q_out, p_out) = (
        q.reject_from_normalized(axis),
        p.reject_from_normalized(axis),
    );
    let angle = libm::atan2(axis.dot(q_out.cross(p_out)), q_out.dot(p_out));
    let rise = twist.shift.dot(axis) / rate;
    let tau = std::f64::consts::TAU;
    let turned = if rise.abs() <= 1e-12 * (q.length() + p.length() + 1.0) {
        angle.rem_euclid(tau)
    } else {
        let up = (p - q).dot(axis) / rise;
        angle + tau * ((up - angle) / tau).round()
    };
    turned / rate
}

/// `sheet` (a patch of a sheet the contour sweeps, `u` along the
/// contour and `v` along the motion) with its edges along the contour,
/// where it starts and stops, smooth: there it runs on, tangent, into
/// what is beside it.
pub(super) fn smooth_along(sheet: &mut Solid) {
    use workpiece_boolean::model::Walk;
    for face in &mut sheet.faces {
        face.smooth = face
            .loops
            .iter()
            .flatten()
            .filter_map(|step| match step.walk {
                Walk::Edge { edge, .. } => {
                    let (a, b) = step.pcurve.domain();
                    let (p, q) = (step.pcurve.point_at(a), step.pcurve.point_at(b));
                    ((p.y - q.y).abs() <= 1e-12 * (1.0 + p.y.abs())).then_some(edge)
                }
                Walk::Pole { .. } => None,
            })
            .collect();
    }
}
