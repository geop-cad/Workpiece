//! What a solid passes through where the sheet its contour sweeps
//! folds back inside it, runs along a hollow edge, or comes back over
//! itself: the sheet trimmed to where it is the boundary.
//!
//! The pieces that may bound it are those that do where nothing folds
//! (the pieces of the solid's faces that trail where it starts and lead
//! where it stops, and the sheet its contour sweeps), less what is
//! inside for certain: the stretches of the contour where it folds
//! ([`super::folds`]) and along hollow edges sweep nothing that bounds
//! it, and are left out. What is left crosses itself — the sheet on
//! either side of a fold, the turns of a screw that come back over one
//! another, a piece where it stops through the sheet before it — so it
//! is swept in patches (along the motion no more than a quarter turn
//! each, too short to come back over itself), and each patch is cut
//! where the others cross it, all of them at once, sewn into one sheet
//! ([`workpiece_boolean::cut_apart`]): where it crosses two that meet
//! along an edge, the two curves run on into each other there.
//!
//! Of the pieces, a piece bounds what the solid passes through where
//! one side of it is passed by the solid at no instant: a point just
//! off it each way, put back where the solid was at each of many
//! instants, and asked whether the solid holds it. Each piece is asked
//! at a few places spread over it. The patches are cut first only where
//! their crossings run from edges, which is quick; should a piece then
//! answer both ways (a crossing closed on itself, inside it, was not
//! looked for), they are cut again, looking for those too. The pieces
//! kept are sewn whole.
//!
//! [`trimmed`] takes any sheet in patches, with the pieces either end:
//! it asks nothing of how they were swept.

use std::sync::Arc;

use anyhow::{Context, ensure};
use workpiece_boolean::model::Face;
use workpiece_boolean::{Holder, Solid, cut_by};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::Curve3;

use super::{Contour, Motion, Twist, carried, folds, outline, shared, within};

/// How far apart, for the size of it all, the pieces of the sheet are
/// sewn together across.
pub(super) const SEWN: f64 = 1e-6;

/// How many instants along the motion a point is asked about.
const INSTANTS: usize = 2048;

/// What `start` (the solid where it starts) passes through under the
/// steady `motion`, its contour `contour` under `twist`, with the sheet
/// trimmed (see the module's doc); `pieces` are the pieces of its faces,
/// each with whether it leads.
pub(super) fn trimmed_steady(
    start: &Solid,
    contour: &Contour,
    twist: &Twist,
    motion: &Motion,
    pieces: Vec<(bool, Solid)>,
    size: f64,
    id: &str,
) -> anyhow::Result<Solid> {
    // The contour less where it folds, and less its hollow edges.
    let mut kept: Vec<Curve3> = Vec::new();
    for piece in &contour.all {
        let (a, b) = piece.domain();
        let crossing = contour.crossings.iter().find(|c| {
            let (x, y) = c.curve.domain();
            c.curve.point_at(x).distance(piece.point_at(a)) <= size * 1e-9
                && c.curve.point_at(y).distance(piece.point_at(b)) <= size * 1e-9
                && c.curve
                    .point_at((x + y) / 2.0)
                    .distance(piece.point_at((a + b) / 2.0))
                    <= size * 1e-9
        });
        match crossing {
            Some(c) if c.pcurve.is_some() => {
                let face = &start.faces[c.face];
                let pcurve = c.pcurve.as_ref().context("a curve in (u, v)")?;
                // (The stretches are along the curve across the face,
                // which runs as the piece does but over its own
                // parameters.)
                let (x, y) = c.curve.domain();
                for (s, t) in sewn_over(
                    folds::unfolded_stretches(face, pcurve, twist, size),
                    &c.curve,
                    size,
                ) {
                    // (A stretch no longer than the sheets are sewn
                    // across sweeps nothing that can be told from the
                    // sheet beside it: where the fold ends at a crossing
                    // of the contour, it is one by a hair either side.)
                    let far = [0.5, 1.0].map(|f| {
                        c.curve
                            .point_at(s + (t - s) * f)
                            .distance(c.curve.point_at(s))
                    });
                    if far[0].max(far[1]) <= size * SEWN {
                        continue;
                    }
                    // (Nor does one that runs from where it crosses another
                    // curve of the contour, inside the face, no farther
                    // than the contour is followed in a step: there the
                    // two roots cross, the bend is nothing, and beside it
                    // it is told no better than that.)
                    let inner = |k: usize| contour.ends[c.ends[k]].inside;
                    let from_inner = (inner(0) && s <= x + (y - x) * 1e-12)
                        || (inner(1) && t >= y - (y - x) * 1e-12);
                    let whole = s <= x + (y - x) * 1e-12 && t >= y - (y - x) * 1e-12;
                    if from_inner && !whole && far[0].max(far[1]) <= size / super::STEPS {
                        continue;
                    }
                    kept.push(if whole {
                        piece.clone()
                    } else {
                        c.curve.trimmed(s, t)?
                    });
                }
            }
            Some(c) => {
                // (Across a flat face: the piece is the curve itself.)
                let face = &start.faces[c.face];
                for (s, t) in folds::unfolded_flat_stretches(face, &c.curve, twist, size) {
                    if (t - s) <= (b - a) * 1e-9 {
                        continue;
                    }
                    let whole = s <= a + (b - a) * 1e-12 && t >= b - (b - a) * 1e-12;
                    kept.push(if whole {
                        piece.clone()
                    } else {
                        c.curve.trimmed(s, t)?
                    });
                }
            }
            None => {
                if !folds::hollow_along(start, twist, piece) {
                    kept.push(piece.clone());
                }
            }
        }
    }
    // (Of pieces that sweep one sheet, the one behind sweeps it.)
    let (kept, ahead) = shared::behind(kept, twist, motion, size);
    // The patches that may bound it.
    let mut patches: Vec<Solid> = Vec::new();
    let steps = quarters(motion);
    for k in 0..steps {
        let (s0, s1) = (k as f64 / steps as f64, (k + 1) as f64 / steps as f64);
        let at = motion.from_start(s0);
        let here: Vec<Curve3> = kept
            .iter()
            .map(|c| placed(c, &|p| at.of(p)))
            .collect::<anyhow::Result<_>>()?;
        let part = part_of(motion, s0, s1)
            .context("only a steady motion's sheet is carried a part at a time")?;
        for (n, surface) in carried(&here, &part, size)?.into_iter().enumerate() {
            let mut patch = crate::surface::whole(&Arc::new(surface), &format!("{id}/t{k}s{n}"))?;
            // (It runs on smoothly, tangent, into the pieces of the
            // solid's faces along the contour where it starts and
            // stops, and into the patches before and after it: along
            // those edges it crosses nothing of them.)
            shared::smooth_along(&mut patch);
            patches.push(patch);
        }
    }
    // Past where the motion stops, as far as the pieces ahead go: what
    // of it they sweep is told by where they go.
    let mut past: Vec<(Solid, Vec<Curve3>)> = Vec::new();
    let last = motion.from_start(1.0);
    for (n, (piece, ahead)) in kept.iter().zip(ahead).enumerate() {
        if ahead.is_empty() {
            continue;
        }
        let on = shared::on_past(piece, &ahead, twist, motion, size)?;
        let part = part_of(motion, 1.0, 1.0 + on)
            .context("only a steady motion's sheet is carried a part at a time")?;
        let here = placed(piece, &|p| last.of(p))?;
        for (k, surface) in carried(&[here], &part, size)?.into_iter().enumerate() {
            let mut patch = crate::surface::whole(&Arc::new(surface), &format!("{id}/on{n}s{k}"))?;
            shared::smooth_along(&mut patch);
            past.push((patch, ahead.clone()));
        }
    }
    let mut ends: Vec<Solid> = Vec::new();
    if !motion.closes() {
        let last = motion.from_start(1.0);
        for (leads, mut sheet) in pieces {
            // (Along the curves of the contour across it, it runs on
            // smoothly into the sheet.)
            let across: Vec<usize> = (0..sheet.edges.len())
                .filter(|&e| {
                    contour
                        .crossings
                        .iter()
                        .any(|c| Arc::ptr_eq(&c.curve, &sheet.edges[e].curve))
                })
                .collect();
            for face in &mut sheet.faces {
                face.smooth = across.clone();
            }
            ends.push(if leads {
                sheet.moved(&|p| last.of(p))?
            } else {
                sheet
            });
        }
    }
    let past: Vec<(Solid, Past<'_>)> = past
        .into_iter()
        .map(|(patch, ahead)| {
            let told: Past<'_> =
                Box::new(move |p| shared::swept_ahead(p, &ahead, twist, motion, size));
            (patch, told)
        })
        .collect();
    trimmed_past(start, motion, patches, ends, past, size, id)
}

/// What `start` (the solid where it starts) passes through under
/// `motion`, bounded by what of `sheet` and `ends` bounds it: `sheet`
/// what its contour sweeps, in patches none of which comes back over
/// itself; `ends` the pieces of its faces that trail where it starts
/// and, placed where it stops, those that lead there. Each is cut where
/// the others cross it, and of the pieces those are kept one side of
/// which the solid passes at no instant; they are sewn whole. A face's
/// `smooth` edges (along which it runs on, tangent, into another: the
/// sheet into the ends along the contour, a patch into the next) spare
/// the two the search for crossings no edge reaches.
#[allow(dead_code)] // (Its callers sweep their sheets some other way.)
pub(super) fn trimmed(
    start: &Solid,
    motion: &Motion,
    sheet: Vec<Solid>,
    ends: Vec<Solid>,
    size: f64,
    id: &str,
) -> anyhow::Result<Solid> {
    trimmed_past(start, motion, sheet, ends, Vec::new(), size, id)
}

/// Of a point of a patch of the sheet swept on past where the motion
/// stops, whether it is on what the motion sweeps.
type Past<'a> = Box<dyn Fn(Point3) -> bool + 'a>;

/// [`trimmed`], with patches of the sheet swept on past where the
/// motion stops (see [`shared`]): of those, a piece is kept where it
/// also is on what the motion sweeps, as each says.
fn trimmed_past(
    start: &Solid,
    motion: &Motion,
    sheet: Vec<Solid>,
    ends: Vec<Solid>,
    past: Vec<(Solid, Past<'_>)>,
    size: f64,
    id: &str,
) -> anyhow::Result<Solid> {
    let mut patches = sheet;
    patches.extend(ends);
    let mut told: Vec<Option<Past<'_>>> = patches.iter().map(|_| None).collect();
    for (patch, on) in past {
        patches.push(patch);
        told.push(Some(on));
    }
    // Cut where they meet — first where the crossings run from edges
    // only, then, should a piece then not be wholly in or out, also
    // where they close on themselves away from every edge.
    let holder = Holder::new(start);
    let places: Vec<_> = (0..=INSTANTS)
        .map(|k| motion.from_start(k as f64 / INSTANTS as f64).inverse())
        .collect();
    let (lo, hi) = start.extent();
    let passed = |p: Point3| {
        places.iter().any(|back| {
            let q = back.of(p);
            (0..3).all(|d| q[d] > lo[d] && q[d] < hi[d]) && holder.holds(q) == Some(true)
        })
    };
    let mut refused = None;
    for everywhere in [false, true] {
        let made = cut_all(&patches, size, everywhere)
            .and_then(|pieces| bounding(&pieces, &told, &passed, size))
            .and_then(|kept| crate::surface::knitted(&kept, id));
        match made {
            Ok(made) => return Ok(made),
            Err(why) => refused = Some(why),
        }
    }
    Err(refused.context("nothing was cut")?)
}

/// `patches` cut where they meet: each against all the others near it
/// at once, sewn into one sheet, so that where it crosses two of them
/// that meet along an edge, the curves run on into each other there.
/// With `everywhere`, crossings no edge reaches are looked for too.
fn cut_all(patches: &[Solid], size: f64, everywhere: bool) -> anyhow::Result<Vec<Solid>> {
    let pad = size * 1e-7;
    let near = |x: &Solid, y: &Solid| {
        let ((alo, ahi), (blo, bhi)) = (x.extent(), y.extent());
        (0..3).all(|d| alo[d] <= bhi[d] + pad && blo[d] <= ahi[d] + pad)
    };
    let mut cut: Vec<Solid> = Vec::with_capacity(patches.len());
    for (i, patch) in patches.iter().enumerate() {
        let others: Vec<Solid> = patches
            .iter()
            .enumerate()
            .filter(|&(j, other)| j != i && near(patch, other))
            .map(|(_, other)| other.clone())
            .collect();
        if others.is_empty() {
            cut.push(patch.clone());
            continue;
        }
        let (others, _) = workpiece_boolean::stitched(&others, size * SEWN)?;
        let pieces = cut_by(patch, &others, everywhere).map_err(|why| {
            anyhow::anyhow!("where the swept sheet crosses itself is not found: {why}")
        })?;
        cut.push(pieces);
    }
    Ok(cut)
}

/// Of the pieces of `patches`, those one side of which the solid never
/// passes (`passed` says whether it does a point), and which are on
/// what the motion sweeps where a patch says (`told`), each a sheet of
/// its own; of pieces that lie on one another, one. Refused if a piece
/// is not wholly one or the other: asked at several places, it answers
/// both ways.
fn bounding(
    patches: &[Solid],
    told: &[Option<Past<'_>>],
    passed: &dyn Fn(Point3) -> bool,
    size: f64,
) -> anyhow::Result<Vec<Solid>> {
    let mut kept: Vec<Solid> = Vec::new();
    for (patch, told) in patches.iter().zip(told) {
        for (f, face) in patch.faces.iter().enumerate() {
            let points = inner_points(patch, face);
            // Asked a millionth of the size off it, each way; and should
            // that not answer one way all over, a hundred times nearer:
            // a sliver between surfaces that all but touch (a crossing
            // that runs into an outline's cusp beside the contour) is
            // thinner than that, and from as far off a point beside it
            // is past the surface on the other side of it.
            let answer = |off: f64| {
                let mut bounds = None;
                for (p, normal) in &points {
                    let here = (!passed(*p + *normal * off) || !passed(*p - *normal * off))
                        && told.as_ref().is_none_or(|on| on(*p));
                    if *bounds.get_or_insert(here) != here {
                        return Err(*p);
                    }
                }
                Ok(bounds)
            };
            let bounds = answer(size * 1e-6)
                .or_else(|_| answer(size * 1e-8))
                .map_err(|p| {
                    anyhow::anyhow!(
                        "a piece of the swept sheet is not cut where it crosses itself (near {p})"
                    )
                })?;
            // (Where two pieces of the contour sweep one sheet over part
            // of each, their patches lie on each other there, and each
            // is cut where the other's edges lie in it: of two pieces
            // that lie on each other, one is kept.)
            let again = || {
                kept.iter().any(|k| {
                    points
                        .iter()
                        .all(|(p, _)| workpiece_boolean::lies_on(k, 0, *p, size * SEWN))
                })
            };
            if bounds == Some(true) && !again() {
                kept.push(crate::surface::faces_of(patch, &[f]));
            }
        }
    }
    ensure!(
        !kept.is_empty(),
        "nothing of the swept sheet bounds what the solid passes through"
    );
    Ok(kept)
}

/// `stretches` of `curve` (where what it sweeps does not fold) run on
/// over what is between them, and to its ends, where that is no longer
/// than the sheets are sewn across: a fold so short sweeps nothing that
/// can be told from the sheet beside it, and a stretch that ended short
/// of the curve's end by as much (beside a pole, where how the face
/// bends is told no closer) would leave its sheet's edge off the pieces
/// of the solid's faces it is sewn to.
fn sewn_over(stretches: Vec<(f64, f64)>, curve: &Curve3, size: f64) -> Vec<(f64, f64)> {
    let (x, y) = curve.domain();
    let short = |a: f64, b: f64| {
        [0.5, 1.0]
            .map(|f| curve.point_at(a + (b - a) * f).distance(curve.point_at(a)))
            .into_iter()
            .fold(0.0, f64::max)
            <= size * SEWN
    };
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (s, t) in stretches {
        match out.last_mut() {
            Some(last) if short(last.1, s) => last.1 = t,
            _ => out.push((s, t)),
        }
    }
    if let Some(first) = out.first_mut()
        && first.0 > x
        && short(x, first.0)
    {
        first.0 = x;
    }
    if let Some(last) = out.last_mut()
        && last.1 < y
        && short(last.1, y)
    {
        last.1 = y;
    }
    out
}

/// Into how many pieces a motion is cut so that none comes back over
/// itself: a quarter turn at most.
fn quarters(motion: &Motion) -> usize {
    match motion {
        Motion::Screw { from, to, .. } => ((to - from).abs() / std::f64::consts::FRAC_PI_2 - 1e-9)
            .ceil()
            .max(1.0) as usize,
        _ => 1,
    }
}

/// The part of a steady motion from the instant `s0` to `s1`, from
/// where it places the solid at `s0`.
fn part_of(motion: &Motion, s0: f64, s1: f64) -> Option<Motion> {
    Some(match motion {
        Motion::Slide { by } => Motion::Slide {
            by: *by * (s1 - s0),
        },
        Motion::Screw {
            origin,
            axis,
            from,
            to,
            rise,
        } => {
            // (Seen from where it is at `s0`, its axis is where it was:
            // a screw moves its own axis along itself.)
            let at = |s: f64| from + (to - from) * s;
            Motion::Screw {
                origin: *origin,
                axis: *axis,
                from: 0.0,
                to: at(s1) - at(s0),
                rise: *rise,
            }
        }
        both @ Motion::Both(..) => both.clone(),
        Motion::Turning { .. } | Motion::Sliding { .. } => return None,
    })
}

/// `curve` with every control point taken by the rigid `to`.
fn placed(curve: &Curve3, to: &dyn Fn(Point3) -> Point3) -> anyhow::Result<Curve3> {
    Ok(Curve3::new(
        curve.degree(),
        curve.knots().to_vec(),
        curve.control_points().iter().map(|p| to(*p)).collect(),
        Some(curve.weights().to_vec()),
    )?)
}

/// Points well inside `face` (of `sheet`), each with its normal there:
/// of a grid over the (u, v) its loops span, the point inside them
/// farthest from them, then of those at least a third as far, each
/// farthest from the ones taken — a few, spread over it. A sliver no
/// point of the grid falls in (a strip between two crossings that run
/// side by side) is looked at on finer grids until one does.
fn inner_points(sheet: &Solid, face: &Face) -> Vec<(Point3, Point3)> {
    let loops = outline(sheet, face);
    let ((u0, u1), (v0, v1)) = face.surface.domain();
    let (su, sv) = (1.0 / (u1 - u0), 1.0 / (v1 - v0));
    let apart = |p: Point2, q: Point2| Point2::new((q.x - p.x) * su, (q.y - p.y) * sv).length();
    let (mut lo, mut hi) = (Point2::new(u1, v1), Point2::new(u0, v0));
    for q in loops.iter().flatten() {
        (lo, hi) = (lo.min(*q), hi.max(*q));
    }
    let mut inside: Vec<(f64, Point2)> = Vec::new();
    let mut steps = 48_u32;
    while inside.is_empty() && steps <= 48 * 64 && lo.x < hi.x && lo.y < hi.y {
        for i in 1..steps {
            for j in 1..steps {
                let uv = Point2::new(
                    lo.x + (hi.x - lo.x) * f64::from(i) / f64::from(steps),
                    lo.y + (hi.y - lo.y) * f64::from(j) / f64::from(steps),
                );
                if within(&loops, uv) {
                    let clear = loops
                        .iter()
                        .flatten()
                        .map(|q| apart(uv, *q))
                        .fold(f64::MAX, f64::min);
                    inside.push((clear, uv));
                }
            }
        }
        steps *= 4;
    }
    let Some(&(most, first)) = inside.iter().max_by(|x, y| x.0.total_cmp(&y.0)) else {
        return Vec::new();
    };
    inside.retain(|x| x.0 >= most / 3.0);
    let mut taken = vec![first];
    while taken.len() < 5 {
        let next = inside
            .iter()
            .map(|x| {
                (
                    taken
                        .iter()
                        .map(|t| apart(*t, x.1))
                        .fold(f64::MAX, f64::min),
                    x.1,
                )
            })
            .max_by(|x, y| x.0.total_cmp(&y.0));
        match next {
            Some((far, uv)) if far > 0.0 => taken.push(uv),
            _ => break,
        }
    }
    taken
        .into_iter()
        .filter_map(|uv| {
            let (p, du, dv) = face.surface.derivatives_at(uv.x, uv.y);
            Some((p, du.cross(dv).try_normalize()?))
        })
        .collect()
}
