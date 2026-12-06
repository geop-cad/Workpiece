//! A solid turned about an axis that runs through a flat face of it,
//! square to the face: a spot facer turned about a line through its
//! own end.
//!
//! That face moves along itself and turns about the point of it the
//! axis runs through: what it sweeps in its plane covers some of
//! itself more than once (near that point, the turn covers it all
//! round), and the contour across the rest of the solid folds there —
//! its part nearest the axis sweeps through what the rest sweeps.
//!
//! The solid is cut in two by the plane through the axis and that
//! part of the contour, and each half is swept as it is, and the two
//! united. Each half turns about a point on an edge of that face, not
//! inside it; its contour runs along the axis where the plane cut it
//! (where nothing moves, and what leads on one side of it trails on
//! the other), and the fold is now between faces that both lead, an
//! edge of the half. Each half's sheet is trimmed as
//! [`super::passed_trimmed`] trims it, where it comes back over the
//! rest. Only through half a turn at most, so far: past that each half
//! comes back over where it starts.

use anyhow::{Context, ensure};
use workpiece_boolean::{Op, Solid, combine};
use workpiece_core::math::Point3;

use super::{Contour, Motion, Twist, contour, flat, reach, split, trim};

/// The plane `start` is cut in two by before it is swept under
/// `twist` (a point of it and its normal), if a flat face of it that
/// moves along itself turns about a point inside it.
pub(super) fn plane(
    start: &Solid,
    contour: &Contour,
    twist: &Twist,
    size: f64,
) -> Option<(Point3, Point3)> {
    let axis = twist.spin.try_normalize()?;
    if twist.shift.length() > twist.spin.length() * size * 1e-12 {
        return None;
    }
    let tol = size * 1e-9;
    let turns_inside = start.faces.iter().enumerate().any(|(f, face)| {
        if !contour.along[f] || !flat(&face.surface, tol) {
            return false;
        }
        let ((u0, u1), (v0, v1)) = face.surface.domain();
        let (on, du, dv) = face
            .surface
            .derivatives_at((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let Some(normal) = du.cross(dv).try_normalize() else {
            return false;
        };
        let across = normal.dot(axis);
        if across.abs() < 1e-9 {
            return false;
        }
        let meets = twist.origin + axis * (normal.dot(on - twist.origin) / across);
        // (Inside it, not on an edge of it: all round the point, a
        // short way off, is on the face too.)
        let (a, b) = normal.any_orthonormal_pair();
        let near = size * 1e-6;
        (0..8).all(|k| {
            let angle = std::f64::consts::TAU * f64::from(k) / 8.0;
            let off = (a * libm::cos(angle) + b * libm::sin(angle)) * near;
            workpiece_boolean::lies_on(start, f, meets + off, tol)
        })
    });
    if !turns_inside {
        return None;
    }
    // The point of the contour nearest the axis, off it.
    let mut nearest: Option<(f64, Point3)> = None;
    for c in &contour.all {
        let (a, b) = c.domain();
        for k in 0..=64 {
            let p = c.point_at(a + (b - a) * f64::from(k) / 64.0);
            let off = (p - twist.origin).reject_from_normalized(axis);
            let far = off.length();
            if far > tol && nearest.is_none_or(|n| far < n.0) {
                nearest = Some((far, off));
            }
        }
    }
    let (_, off) = nearest?;
    Some((twist.origin, axis.cross(off).try_normalize()?))
}

/// What `start` (a solid placed where `motion` starts) passes through
/// under it, named `id`: the two halves of it `plane` cuts it into,
/// each swept with its sheet trimmed, united.
pub(super) fn passed(
    start: &Solid,
    motion: &Motion,
    (origin, normal): (Point3, Point3),
    id: &str,
) -> anyhow::Result<Solid> {
    let twist = motion
        .steady()
        .context("only a slide, a turn or a screw is cut in two to be swept")?;
    // (Past half a turn, each half comes back over where it starts.)
    if let Motion::Screw { from, to, .. } = motion {
        ensure!(
            (to - from).abs() <= std::f64::consts::PI * (1.0 + 1e-12),
            "a solid turned about an axis through a flat face of it, square to it, is swept \
             through half a turn at most so far: past that, each half it is cut into for it \
             comes back over where it starts"
        );
    }
    let mut swept = Vec::with_capacity(2);
    for (k, half) in crate::split::halves(start, origin, normal)?
        .into_iter()
        .enumerate()
    {
        let size = reach(&half, motion);
        let mut contour = contour(&half, &twist, size)?;
        let pieces = split(&half, &contour, &twist, size)?;
        // (Along the axis, where the plane cut the face the axis runs
        // across, it sweeps nothing.)
        let still = |p: Point3| twist.velocity(p).length() <= twist.spin.length() * size * 1e-9;
        contour.all.retain(|c| {
            let (a, b) = c.domain();
            !(0..=8).all(|k| still(c.point_at(a + (b - a) * f64::from(k) / 8.0)))
        });
        let name = format!("{id}/h{k}");
        swept.push(trim::trimmed_steady(
            &half, &contour, &twist, motion, pieces, size, &name,
        )?);
    }
    Ok(combine(Op::Union, &swept[0], &swept[1])
        .context("the halves of what is swept could not be joined")?
        .solid)
}

#[cfg(test)]
mod tests {
    use super::super::{passed, passed_trimmed};
    use super::*;
    use std::f64::consts::{PI, TAU};
    use workpiece_boolean::measure;

    /// The rod of `radius` about the upright line through (`x`, 0),
    /// from `low` to `high`, its seam `seam` round from +x.
    fn rod(x: f64, low: f64, high: f64, radius: f64, seam: f64) -> Solid {
        use workpiece_core::world::topo::Curve3;
        let (sin, cos) = (libm::sin(seam), libm::cos(seam));
        let line = Curve3::line(
            Point3::new(x + radius * cos, radius * sin, low),
            Point3::new(x + radius * cos, radius * sin, high),
        )
        .expect("a line");
        let (origin, axis) = (Point3::new(x, 0.0, 0.0), Point3::Z);
        let side = crate::surface::revolved(&line, (0.0, 1.0), origin, axis, (0.0, TAU), "rod")
            .expect("a side");
        let mut sheets = vec![side.clone()];
        for edge in side.edges.iter().filter(|e| e.ends[0] == e.ends[1]) {
            let rim = crate::fill::Side {
                curve: edge.curve.clone(),
                range: edge.range,
                across: None,
                name: None,
            };
            sheets.push(
                crate::fill::flat_over(&[rim], "end")
                    .expect("an end")
                    .expect("flat"),
            );
        }
        crate::knitted(&sheets, "rod").expect("a rod")
    }

    const SEAM: f64 = 1.0;

    #[test]
    fn a_rod_turned_about_a_line_through_its_end_passes_through_what_its_end_sweeps()
    -> anyhow::Result<()> {
        // A rod of radius 3 about the upright line through (1.5, 0),
        // turned about the z axis by a third of a turn.
        let (r, d, turn) = (3.0, 1.5, TAU / 3.0);
        let mill = rod(d, -2.0, 4.0, r, SEAM);
        let motion = Motion::turn(Point3::ZERO, Point3::Z, 0.0, turn);
        let refused = passed(&mill, &motion, "pocket").expect_err("refused");
        assert!(
            format!("{refused:#}").contains("turns about a point"),
            "{refused:#}"
        );
        let made = passed_trimmed(&mill, &motion, "pocket")?;
        // What its end sweeps: at each distance ρ from the axis, the
        // angle the end covers there (all round within r − d of it,
        // else as far either way as the rim) and the turn's, up to all
        // round.
        let cover = |rho: f64| {
            let half = if rho <= r - d {
                PI
            } else {
                libm::acos(((rho * rho + d * d - r * r) / (2.0 * rho * d)).clamp(-1.0, 1.0))
            };
            rho * (turn + 2.0 * half).min(TAU)
        };
        // (By Simpson's rule, in s with ρ = (r + d)(1 − s²): smooth at
        // the rim, where the angle goes as a square root.)
        let steps = 200_000;
        let h = 1.0 / f64::from(steps);
        let mut area = 0.0;
        for k in 0..=steps {
            let s = f64::from(k) * h;
            let weight = if k == 0 || k == steps {
                1.0
            } else if k % 2 == 1 {
                4.0
            } else {
                2.0
            };
            let rho = (r + d) * (1.0 - s * s);
            area += weight * cover(rho) * 2.0 * (r + d) * s;
        }
        let area = area * h / 3.0;
        let volume = measure(&made).volume;
        assert!(
            (volume / (area * 6.0) - 1.0).abs() < 1e-7,
            "{volume} against {}",
            area * 6.0
        );
        Ok(())
    }
}
