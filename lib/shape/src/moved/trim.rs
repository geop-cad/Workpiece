//! What a solid passes through where the sheet its contour sweeps
//! folds back inside it, or runs along a hollow edge: the sheet trimmed
//! to where it is the boundary.
//!
//! The pieces that may bound it are those that do where nothing folds
//! (the pieces of the solid's faces that trail where it starts and lead
//! where it stops, and the sheet its contour sweeps), less what is
//! inside for certain: the stretches of the contour where it folds
//! ([`super::folds`]) and along hollow edges sweep nothing that bounds
//! it, and are left out. What is left crosses itself — the sheet on
//! either side of a fold, the turns of a screw that come back over one
//! another, a piece where it stops through the sheet before it — so it
//! is cut a patch at a time (the sheet along the motion in pieces of no
//! more than a quarter turn, each too short to come back over itself)
//! where the patches meet, by [`workpiece_boolean::cut_apart`]. Of the
//! pieces, a piece bounds what the solid passes through where one side
//! of it is passed by the solid at no instant: a point just off it each
//! way, put back where the solid was at each of many instants, and
//! asked whether the solid holds it. The pieces kept are sewn whole.

use std::sync::Arc;

use anyhow::{Context, ensure};
use workpiece_boolean::model::{Face, Walk};
use workpiece_boolean::{Holder, Solid, cut_apart};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::Curve3;

use super::{Contour, Motion, Twist, carried, folds, outline, within};

/// How many instants along the motion a point is asked about.
const INSTANTS: usize = 2048;

/// What `start` (the solid where it starts) passes through under
/// `motion`, its contour `contour` under `twist`, with the sheet
/// trimmed (see the module's doc); `pieces` are the pieces of its faces,
/// each with whether it leads.
pub(super) fn trimmed(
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
                for (s, t) in folds::unfolded_stretches(face, pcurve, twist, size) {
                    if std::env::var("WP_DEBUG_MOVED").is_ok() { eprintln!("STRETCH piece {:?}..{:?} dom {:?} cdom {:?} stretch {s}..{t} at {:?}..{:?}", piece.point_at(a), piece.point_at(b), (a,b), (x,y), c.curve.point_at(s), c.curve.point_at(t)); }
                    if (t - s) <= (y - x) * 1e-9 {
                        continue;
                    }
                    let whole = s <= x + (y - x) * 1e-12 && t >= y - (y - x) * 1e-12;
                    kept.push(if whole {
                        piece.clone()
                    } else {
                        c.curve.trimmed(s, t)?
                    });
                }
            }
            _ => {
                if !folds::hollow_along(start, twist, piece) {
                    kept.push(piece.clone());
                }
            }
        }
    }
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
        let part = part_of(motion, s0, s1);
        for (n, surface) in carried(&here, &part, size)?.into_iter().enumerate() {
            let mut patch = crate::surface::whole(&Arc::new(surface), &format!("{id}/t{k}s{n}"))?;
            // (It runs on smoothly, tangent, into the pieces of the
            // solid's faces along the contour where it starts and
            // stops, and into the patches before and after it: along
            // those edges it crosses nothing of them.)
            for face in &mut patch.faces {
                let along: Vec<usize> = face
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
                face.smooth = along;
            }
            patches.push(patch);
        }
    }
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
            patches.push(if leads {
                sheet.moved(&|p| last.of(p))?
            } else {
                sheet
            });
        }
    }
    // Cut where they meet: each against all the others near it at
    // once, sewn into one sheet, so that where it crosses two of them
    // that meet along an edge, the curves run on into each other there.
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
        let clock = std::time::Instant::now();
        let n_others = others.len();
        let (others, _) = workpiece_boolean::stitched(&others, size * 1e-6)?;
        let [x, _] = cut_apart(patch, &others).map_err(|why| {
            anyhow::anyhow!("where the swept sheet crosses itself is not found: {why}")
        })?;
        if std::env::var("WP_DEBUG_MOVED").is_ok() {
            eprintln!("CUT {} -> {} against {n_others} in {:?}", patch.faces[0].name.as_deref().unwrap_or("?"), x.faces.len(), clock.elapsed());
        }
        cut.push(x);
    }
    let patches = cut;
    // The pieces one side of which the solid never passes.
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
    let off = size * 1e-6;
    let mut bounding: Vec<Solid> = Vec::new();
    for patch in &patches {
        for f in 0..patch.faces.len() {
            let face = &patch.faces[f];
            let Some((p, normal)) = inner_point(patch, face) else {
                continue;
            };
            if !passed(p + normal * off) || !passed(p - normal * off) {
                bounding.push(crate::surface::faces_of(patch, &[f]));
            }
        }
    }
    if std::env::var("WP_DEBUG_MOVED").is_ok() {
        let total: usize = patches.iter().map(|p| p.faces.len()).sum();
        eprintln!(
            "TRIMDBG kept contour {} patches {} pieces {} bounding {}",
            kept.len(),
            patches.len(),
            total,
            bounding.len()
        );
        for (k, b) in bounding.iter().enumerate() {
            let f = &b.faces[0];
            let (p, _) = inner_point(b, f).unwrap_or((Point3::ZERO, Point3::ZERO));
            eprintln!("  kept {k} {:?} at {p:?}", f.name);
        }
        if let Ok((all, closed)) = workpiece_boolean::stitched(&bounding, size * 1e-6) {
            let mut times = vec![0; all.edges.len()];
            for step in all.faces.iter().flat_map(|f| f.loops.iter().flatten()) {
                if let Walk::Edge { edge, .. } = step.walk {
                    times[edge] += 1;
                }
            }
            eprintln!("  closed {closed}");
            for (e, t) in times.iter().enumerate() {
                if *t != 2 {
                    let ed = &all.edges[e];
                    let (a, b) = ed.range;
                    eprintln!(
                        "  free({t}) {:?} .. {:?} {:?}",
                        ed.curve.point_at(a),
                        ed.curve.point_at(b),
                        ed.name
                    );
                }
            }
        }
    }
    ensure!(
        !bounding.is_empty(),
        "nothing of the swept sheet bounds what the solid passes through"
    );
    crate::surface::knitted(&bounding, id)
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
fn part_of(motion: &Motion, s0: f64, s1: f64) -> Motion {
    match motion {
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
    }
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

/// A point well inside `face` (of `sheet`), with its normal there: the
/// point of a grid over its (u, v) inside its loops farthest from them.
fn inner_point(sheet: &Solid, face: &Face) -> Option<(Point3, Point3)> {
    let loops = outline(sheet, face);
    let ((u0, u1), (v0, v1)) = face.surface.domain();
    let (su, sv) = (1.0 / (u1 - u0), 1.0 / (v1 - v0));
    let mut best: Option<(f64, Point2)> = None;
    for i in 1..48 {
        for j in 1..48 {
            let uv = Point2::new(
                u0 + (u1 - u0) * f64::from(i) / 48.0,
                v0 + (v1 - v0) * f64::from(j) / 48.0,
            );
            if !within(&loops, uv) {
                continue;
            }
            let near = loops
                .iter()
                .flatten()
                .map(|q| Point2::new((q.x - uv.x) * su, (q.y - uv.y) * sv).length())
                .fold(f64::MAX, f64::min);
            if best.is_none_or(|(d, _)| near > d) {
                best = Some((near, uv));
            }
        }
    }
    let (_, uv) = best?;
    let (p, du, dv) = face.surface.derivatives_at(uv.x, uv.y);
    let normal = du.cross(dv).try_normalize()?;
    Some((p, normal))
}
