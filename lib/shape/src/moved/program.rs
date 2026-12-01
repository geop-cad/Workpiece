//! A program of moves: a solid moved by one motion after another, as a
//! machine tool's program moves its cutter, and what it passes through
//! all along.
//!
//! Each move takes the solid on from where the one before leaves it:
//! the first from where it is as given, each after it from where the
//! last one stops. What the solid passes through over the whole program
//! is what it passes through over each move ([`super::passed`]), joined.
//!
//! A screw of more than half a turn is taken half a turn at a time, or
//! less (each piece a move of its own): what a solid sweeps over a long
//! screw — a thread's many turns — runs into itself from one turn to
//! the next, and the pieces are joined by booleans instead.
//!
//! A program cuts its stock: the stock less all of that. Most of a real
//! program's moves are made clear of the stock, carrying the cutter from
//! one cut to the next; a move whose sweep stays out of the box around
//! the stock all along cuts nothing, and is not swept. What the others
//! sweep is joined two at a time, neighbours first, so that each
//! boolean takes two pieces of about the same size, and the stock is
//! cut once by all of it. Each move's sweep is told where it runs on
//! smoothly into the tool where the move starts and stops: there the
//! sweeps of the moves before and after it touch it, and the booleans
//! need not look along those edges for where they cross.

use anyhow::{Context, ensure};
use std::f64::consts::PI;
use workpiece_boolean::{Op, Solid, combine};
use workpiece_core::math::Point3;

use super::{Motion, Place, passed};

/// `moves` with each screw of more than half a turn taken in pieces of
/// half a turn or less.
fn shortened(moves: &[Motion]) -> Vec<Motion> {
    let mut out = Vec::with_capacity(moves.len());
    for motion in moves {
        match *motion {
            Motion::Screw {
                origin,
                axis,
                from,
                to,
                rise,
            } if rise != 0.0 && (to - from).abs() > PI => {
                // (The first from where the move starts; each after it
                // from where the last leaves the solid, as a move is.)
                let pieces = ((to - from).abs() / PI).ceil();
                let step = (to - from) / pieces;
                for k in 0..pieces as usize {
                    let a = if k == 0 { from } else { 0.0 };
                    out.push(Motion::Screw {
                        origin,
                        axis,
                        from: a,
                        to: a + step,
                        rise,
                    });
                }
            }
            _ => out.push(motion.clone()),
        }
    }
    out
}

/// Where each of `moves` starts: the placement, from where the solid is
/// as given, that each move takes it on from.
fn starts(moves: &[Motion]) -> Vec<Place> {
    let mut at = Place::STILL;
    let mut out = Vec::with_capacity(moves.len());
    for motion in moves {
        out.push(at);
        // (A motion places the solid from where it is as given: here,
        // from where the move starts.)
        at = at.then(&motion.place(1.0));
    }
    out
}

/// The box around everything `solid` passes through as `motion` moves
/// it from `from`, to a little more than it: the box around the solid
/// at as many places along the motion as keep the arcs between them
/// within a hundredth of how far its corners go.
fn swept_box(solid: (Point3, Point3), from: &Place, motion: &Motion) -> (Point3, Point3) {
    let (lo, hi) = solid;
    let corners: Vec<Point3> = (0..8)
        .map(|k| {
            Point3::new(
                if k & 1 == 0 { lo.x } else { hi.x },
                if k & 2 == 0 { lo.y } else { hi.y },
                if k & 4 == 0 { lo.z } else { hi.z },
            )
        })
        .collect();
    let (mut low, mut high) = (
        Point3::splat(f64::INFINITY),
        Point3::splat(f64::NEG_INFINITY),
    );
    let mut far = 0.0_f64;
    let first = from.then(&motion.place(0.0));
    for k in 0..=64 {
        let at = from.then(&motion.place(f64::from(k) / 64.0));
        for c in &corners {
            let p = at.of(*c);
            low = low.min(p);
            high = high.max(p);
            far = far.max(p.distance(first.of(*c)));
        }
    }
    let margin = Point3::splat(far * 1e-2 + (hi - lo).length() * 1e-9);
    (low - margin, high + margin)
}

/// Everything `tool` passes through as `moves` move it one after
/// another, named `id`: see the module's doc.
pub fn passed_in_turn(tool: &Solid, moves: &[Motion], id: &str) -> anyhow::Result<Solid> {
    ensure!(!moves.is_empty(), "there is no move");
    let pieces = sweeps(tool, moves, None, id)?;
    joined(pieces, id)?.context("the tool passes through nothing")
}

/// `stock` less everything `tool` passes through as `moves` move it one
/// after another, named `id`: see the module's doc.
pub fn cut_in_turn(
    stock: &Solid,
    tool: &Solid,
    moves: &[Motion],
    id: &str,
) -> anyhow::Result<Solid> {
    ensure!(!moves.is_empty(), "there is no move");
    let pieces = sweeps(tool, moves, Some(stock.extent()), id)?;
    match joined(pieces, id)? {
        Some(all) => Ok(combine(Op::Cut, stock, &all)
            .with_context(|| format!("cutting what {id} passes through from the stock"))?
            .solid),
        None => Ok(stock.clone()),
    }
}

/// What `tool` passes through over each of `moves` (those whose sweep
/// meets the box `within`, where it is given).
fn sweeps(
    tool: &Solid,
    moves: &[Motion],
    within: Option<(Point3, Point3)>,
    id: &str,
) -> anyhow::Result<Vec<Solid>> {
    ensure!(!tool.is_empty(), "there is no solid to move");
    let extent = tool.extent();
    let moves = shortened(moves);
    let moves = &moves[..];
    let mut out = Vec::new();
    for (k, (motion, from)) in moves.iter().zip(starts(moves)).enumerate() {
        if let Some((lo, hi)) = within {
            let (a, b) = swept_box(extent, &from, motion);
            let apart = (0..3).any(|i| a[i] > hi[i] || b[i] < lo[i]);
            if apart {
                continue;
            }
        }
        let placed = tool.moved(&|p| from.of(p))?;
        let mut swept = passed(&placed, motion, &format!("{id}/m{k}"))
            .with_context(|| format!("move {k} of {}", moves.len()))?;
        let [first, last] = [0.0, 1.0].map(|s| from.then(&motion.place(s)));
        let (first, last) = (tool.moved(&|p| first.of(p))?, tool.moved(&|p| last.of(p))?);
        smooth_at_ends(&mut swept, [&first, &last]);
        out.push(swept);
    }
    Ok(out)
}

/// `swept`, what the tool passes through over one move, told where it
/// runs on smoothly into the tool where the move starts and where it
/// stops (`ends`): along the edges of its faces off the tool that lie
/// on the tool there with the face tangent to it all along — the
/// contour, where the sheet it sweeps leaves the tool. The moves before
/// and after start and stop there with the tool there too: two sweeps
/// that meet so touch along those edges, and are not looked at for a
/// crossing along them, where the booleans would look long and find
/// nothing.
pub(crate) fn smooth_at_ends(swept: &mut Solid, ends: [&Solid; 2]) {
    use workpiece_boolean::model::Walk;
    let (lo, hi) = swept.extent();
    let tol = (hi - lo).length() * 1e-7;
    // The tool's normal at `p`, where `p` is on it at one of its ends.
    let tool_normal = |p: Point3| {
        ends.iter().find_map(|tool| {
            (0..tool.faces.len()).find_map(|g| {
                let uv = workpiece_boolean::foot_on(tool, g, p, tol)?;
                let (_, du, dv) = tool.faces[g].surface.derivatives_at(uv.x, uv.y);
                du.cross(dv).try_normalize()
            })
        })
    };
    let mut marks = Vec::new();
    for (f, face) in swept.faces.iter().enumerate() {
        // (Not the tool's own faces, where it starts and stops.)
        let ((u0, u1), (v0, v1)) = face.surface.domain();
        let middle = face.surface.point_at((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        if tool_normal(middle).is_some() {
            continue;
        }
        for step in face.loops.iter().flatten() {
            let Walk::Edge { edge, .. } = step.walk else {
                continue;
            };
            let (a, b) = swept.edges[edge].range;
            let tangent = [0.2, 0.5, 0.8].iter().all(|share| {
                let t = a + (b - a) * share;
                let uv = step.pcurve.point_at(t);
                let (p, du, dv) = face.surface.derivatives_at(uv.x, uv.y);
                match (du.cross(dv).try_normalize(), tool_normal(p)) {
                    (Some(n), Some(m)) => n.cross(m).length() <= 1e-6,
                    _ => false,
                }
            });
            if tangent && !face.smooth.contains(&edge) {
                marks.push((f, edge));
            }
        }
    }
    for (f, edge) in marks {
        swept.faces[f].smooth.push(edge);
    }
}

/// `pieces` joined, two at a time, neighbours first; `None` where there
/// are none.
fn joined(mut pieces: Vec<Solid>, id: &str) -> anyhow::Result<Option<Solid>> {
    while pieces.len() > 1 {
        let mut next = Vec::with_capacity(pieces.len().div_ceil(2));
        let mut left = pieces.into_iter();
        while let Some(a) = left.next() {
            match left.next() {
                Some(b) => next.push(
                    combine(Op::Union, &a, &b)
                        .with_context(|| format!("joining what {id} passes through"))?
                        .solid,
                ),
                None => next.push(a),
            }
        }
        pieces = next;
    }
    Ok(pieces.pop())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};
    use workpiece_boolean::{block, measure};

    /// The unit cube with a corner at `at`.
    fn cube(at: Point3) -> Solid {
        block(
            "cube",
            at,
            [Point3::X, Point3::Y, Point3::Z],
            [1.0, 1.0, 1.0],
        )
        .expect("a cube")
    }

    #[test]
    fn each_move_starts_where_the_last_stops() -> anyhow::Result<()> {
        // Slid 3 along x, then a quarter turn about the upright line
        // through (3, 2): the cube ends 2 along y of where the slide left
        // it, its sweeps an L of two slabs and a quarter ring.
        let moves = [
            Motion::Slide {
                by: Point3::X * 3.0,
            },
            Motion::turn(Point3::new(3.0, 2.0, 0.0), Point3::Z, 0.0, FRAC_PI_2),
        ];
        let made = passed_in_turn(&cube(Point3::new(0.0, -0.5, 0.0)), &moves, "l")?;
        // The slab 4 by 1, and the quarter of the ring between 1.5 and
        // 2.5 about (3.5, 2), and the corner the cube sweeps beyond it
        // as it turns: measured against the pieces joined one by one.
        let first = passed(&cube(Point3::new(0.0, -0.5, 0.0)), &moves[0], "a")?;
        let second = passed(&cube(Point3::new(3.0, -0.5, 0.0)), &moves[1], "b")?;
        let both = combine(Op::Union, &first, &second)?.solid;
        let (a, b) = (measure(&made).volume, measure(&both).volume);
        assert!((a - b).abs() < 1e-9 * b, "{a} against {b}");
        Ok(())
    }

    #[test]
    fn a_long_screw_is_taken_half_a_turn_at_a_time() -> anyhow::Result<()> {
        // A turn and a half, rising 6 a turn: in three pieces,
        // each from where the last stops, ending where the whole does.
        let screw = Motion::Screw {
            origin: Point3::ZERO,
            axis: Point3::Z,
            from: -0.5,
            to: 3.0 * PI - 0.5,
            rise: 6.0 / std::f64::consts::TAU,
        };
        let pieces = shortened(std::slice::from_ref(&screw));
        assert_eq!(pieces.len(), 3);
        let p = Point3::new(1.0, 2.0, 3.0);
        let whole = screw.place(1.0).of(p);
        let ends = starts(&pieces)
            .last()
            .copied()
            .map(|at| at.then(&pieces[2].place(1.0)).of(p))
            .context("a start")?;
        assert!(whole.distance(ends) < 1e-12, "{whole} against {ends}");
        // And swept so, the box sweeps what it does screwed whole.
        let bar = cube(Point3::new(2.0, -0.5, 0.0));
        let a = measure(&passed_in_turn(
            &bar,
            std::slice::from_ref(&screw),
            "pieces",
        )?)
        .volume;
        let b = measure(&passed(&bar, &screw, "whole")?).volume;
        assert!((a - b).abs() < 1e-6 * b, "{a} against {b}");
        Ok(())
    }

    #[test]
    fn a_move_clear_of_the_stock_is_not_swept() -> anyhow::Result<()> {
        // A cube taken across above a slab, plunged into it, slid along
        // it and taken back up: the slab loses the box the cube passes
        // through inside it, 1 deep and 3 long.
        let slab = block(
            "slab",
            Point3::new(-5.0, -5.0, -3.0),
            [Point3::X, Point3::Y, Point3::Z],
            [10.0, 10.0, 3.0],
        )?;
        let moves = [
            Motion::Slide {
                by: Point3::new(20.0, 0.0, 0.0),
            },
            Motion::Slide {
                by: Point3::new(-20.0, 0.0, 0.0),
            },
            Motion::Slide {
                by: Point3::new(0.0, 0.0, -3.0),
            },
            Motion::Slide {
                by: Point3::new(2.0, 0.0, 0.0),
            },
            Motion::Slide {
                by: Point3::new(0.0, 0.0, 3.0),
            },
        ];
        let tool = cube(Point3::new(0.0, 0.0, 2.0));
        assert_eq!(
            sweeps(&tool, &moves, Some(slab.extent()), "t")?.len(),
            3,
            "the moves above the slab are not swept"
        );
        let cut = cut_in_turn(&slab, &tool, &moves, "t")?;
        let volume = measure(&cut).volume;
        assert!((volume - (300.0 - 3.0)).abs() < 1e-9, "{volume}");
        Ok(())
    }
}
