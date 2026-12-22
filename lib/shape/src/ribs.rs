//! Ribs, webs and pins of a body to be hollowed that are wall all the
//! way through: thinner than two walls, they get no hollow of their own,
//! and that of the rest runs past their feet as if they were not there.
//! So the rest is hollowed without them, and that hollow taken out of the
//! whole body.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{Context, ensure};
use workpiece_boolean::model::Walk;
use workpiece_boolean::{Op, Solid, combine, lies_on, measure};
use workpiece_core::math::{Point2, Point3};

use crate::thick::opening;

/// The shell of `solid` by `shell` with what is wall right through left
/// out of it and put back after. `None` if there is no such part.
pub(crate) fn shelled_without(
    solid: &Solid,
    d: f64,
    open: &[usize],
    shell: &dyn Fn(&Solid, &[usize]) -> anyhow::Result<Solid>,
) -> Option<anyhow::Result<Solid>> {
    let parts = solid_parts(solid, d, open);
    if parts.is_empty() {
        return None;
    }
    // (All of them at once; or, where they cannot be taken off so, one,
    // and the others when the rest comes here again.)
    let all: Vec<usize> = parts.iter().flatten().copied().collect();
    let mut lots = vec![all];
    if parts.len() > 1 {
        lots.extend(parts);
    }
    let rest = lots.iter().find_map(|lot| without(solid, lot));
    let rest = rest.context("a rib of the body could not be taken off it");
    Some(rest.and_then(|rest| put_back(solid, &rest, open, shell)))
}

/// `solid` without the part that stands out of it with the faces `lot`.
fn without(solid: &Solid, lot: &[usize]) -> Option<Solid> {
    let was = measure(solid).volume;
    let less = |rest: &Solid| (0.0..was).contains(&measure(rest).volume) && !rest.is_empty();
    // (Cut off along the wall first: that is quick, and tells at once
    // where it is not for this.)
    let cut = cut_off(solid, lot).filter(less);
    cut.or_else(|| crate::heal::faces_deleted(solid, lot).ok().filter(less))
}

/// [`without`], where all of the part stands on one flat wall: cut off
/// along that, wherever else it ends (flush with an opening, say).
fn cut_off(solid: &Solid, lot: &[usize]) -> Option<Solid> {
    let edges = |f: usize| {
        let steps = solid.faces[f].loops.iter().flatten();
        steps.filter_map(|s| match s.walk {
            Walk::Edge { edge, .. } => Some(edge),
            Walk::Pole { .. } => None,
        })
    };
    let theirs: BTreeSet<usize> = lot.iter().flat_map(|f| edges(*f)).collect();
    let inside = |e: usize| opening(solid, e).is_some_and(|a| a > std::f64::consts::PI + 0.1);
    let others: Vec<usize> = (0..solid.faces.len())
        .filter(|f| !lot.contains(f))
        .collect();
    let feet: Vec<usize> = others
        .iter()
        .copied()
        .filter(|f| edges(*f).any(|e| theirs.contains(&e) && inside(e)))
        .collect();
    let &[foot] = &feet[..] else { return None };
    let on = places(solid, foot, 12);
    let &(origin, out) = on.first()?;
    let near = solid.tolerance().max(1e-9) * 4.0;
    if on
        .iter()
        .any(|(p, n)| (*p - origin).dot(out).abs() > near || n.dot(out) < 1.0 - 1e-9)
    {
        return None;
    }
    let [front, _] = crate::split::halves(solid, origin, out).ok()?;
    let on_any = |lump: &Solid, faces: &[usize]| {
        faces.iter().any(|&f| {
            places(solid, f, 5)
                .iter()
                .any(|(p, _)| (0..lump.faces.len()).any(|g| lies_on(lump, g, *p, near)))
        })
    };
    // (What else is in front of that wall stays: and nothing of it may be
    // in one piece with this.)
    let others: Vec<usize> = others.into_iter().filter(|f| *f != foot).collect();
    let mut rest = solid.clone();
    for lump in front.lumps().ok()? {
        if !on_any(&lump, lot) {
            continue;
        }
        let walls: Vec<usize> = others
            .iter()
            .copied()
            .filter(|f| !shares(solid, *f, lot))
            .collect();
        if on_any(&lump, &walls) {
            return None;
        }
        rest = combine(Op::Cut, &rest, &lump).ok()?.solid;
    }
    Some(rest)
}

/// Whether face `f` has an edge with one of `lot`.
fn shares(solid: &Solid, f: usize, lot: &[usize]) -> bool {
    let has = |f: usize, e: usize| {
        let mut steps = solid.faces[f].loops.iter().flatten();
        steps.any(|s| matches!(s.walk, Walk::Edge { edge, .. } if edge == e))
    };
    (0..solid.edges.len()).any(|e| has(f, e) && lot.iter().any(|g| has(*g, e)))
}

/// `solid` with the hollow that `shell` leaves in `rest`.
fn put_back(
    solid: &Solid,
    rest: &Solid,
    open: &[usize],
    shell: &dyn Fn(&Solid, &[usize]) -> anyhow::Result<Solid>,
) -> anyhow::Result<Solid> {
    let near = solid.tolerance().max(1e-9) * 4.0;
    // The openings, as the rest has them.
    let mut theirs = BTreeSet::new();
    for &f in open {
        for (p, _) in places(solid, f, 12) {
            theirs.extend((0..rest.faces.len()).filter(|g| lies_on(rest, *g, p, near)));
        }
    }
    let theirs: Vec<usize> = theirs.into_iter().collect();
    let made = shell(rest, &theirs)?;
    let whole = measure(rest).volume;
    let hollow = whole - measure(&made).volume;
    if hollow <= whole * 1e-9 {
        return Ok(solid.clone());
    }
    let hollows = combine(Op::Cut, rest, &made)?.solid;
    let made = combine(Op::Cut, solid, &hollows)?.solid;
    let taken = measure(solid).volume - measure(&made).volume;
    ensure!(
        (taken - hollow).abs() <= whole * 1e-6,
        "the hollow beside a rib came out as {taken}, not {hollow}"
    );
    Ok(made)
}

/// The parts of `solid` that stand out of the rest from an inside edge all
/// around, or on to an opening, and are wall right through: the faces of
/// each.
fn solid_parts(solid: &Solid, d: f64, open: &[usize]) -> Vec<Vec<usize>> {
    let n = solid.faces.len();
    let mut beside: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (f, face) in solid.faces.iter().enumerate() {
        for step in face.loops.iter().flatten() {
            if let Walk::Edge { edge, .. } = step.walk {
                beside.entry(edge).or_default().insert(f);
            }
        }
    }
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut stands = vec![false; n];
    for (&e, faces) in &beside {
        let faces: Vec<usize> = faces.iter().copied().collect();
        let &[a, b] = &faces[..] else { continue };
        if open.contains(&a) || open.contains(&b) {
            continue;
        }
        if opening(solid, e).is_some_and(|angle| angle > std::f64::consts::PI + 0.1) {
            stands[a] = true;
            stands[b] = true;
        } else {
            next[a].push(b);
            next[b].push(a);
        }
    }
    let mut parts = Vec::new();
    let mut seen = vec![false; n];
    for f in (0..n).filter(|f| !open.contains(f)) {
        if seen[f] {
            continue;
        }
        let mut part = vec![f];
        seen[f] = true;
        let mut k = 0;
        while k < part.len() {
            for &g in &next[part[k]] {
                if !std::mem::replace(&mut seen[g], true) {
                    part.push(g);
                }
            }
            k += 1;
        }
        if part.iter().any(|f| stands[*f]) {
            parts.push(part);
        }
    }
    if parts.iter().map(Vec::len).sum::<usize>() + open.len() >= n && parts.len() < 2 {
        return Vec::new();
    }
    parts.retain(|part| is_wall(solid, part, d));
    // An opening only into such a part opens nothing.
    for part in &mut parts {
        for &f in open {
            let around = beside.values().filter(|b| b.contains(&f)).flatten();
            let mut others = around.filter(|g| **g != f).peekable();
            if others.peek().is_some() && others.all(|g| part.contains(g)) {
                part.push(f);
            }
        }
    }
    parts
}

/// Whether what the faces `part` are around is wall right through: every
/// one of them moved in by `d` nearer than that to another place of them.
fn is_wall(solid: &Solid, part: &[usize], d: f64) -> bool {
    let key = |p: Point3| {
        let k = (p / d).floor().as_ivec3();
        (k.x, k.y, k.z)
    };
    let mut all: HashMap<(i32, i32, i32), Vec<Point3>> = HashMap::new();
    let mut moved = Vec::new();
    for &f in part {
        let (lo, hi) = extent(&places(solid, f, 12));
        let n = ((hi - lo).length() / (d * 0.1)).ceil().clamp(24.0, 300.0) as usize;
        for (k, (p, out)) in places(solid, f, n).into_iter().enumerate() {
            all.entry(key(p)).or_default().push(p);
            if k % 7 == 0 {
                moved.push(p - out * d);
            }
        }
    }
    !moved.is_empty()
        && moved.iter().all(|p| {
            let k = key(*p);
            (-1..=1).any(|x| {
                (-1..=1).any(|y| {
                    (-1..=1).any(|z| {
                        let near = all.get(&(k.0 + x, k.1 + y, k.2 + z));
                        near.into_iter()
                            .flatten()
                            .any(|q| q.distance(*p) < d * 0.999)
                    })
                })
            })
        })
}

fn extent(all: &[(Point3, Point3)]) -> (Point3, Point3) {
    let ends = (Point3::INFINITY, Point3::NEG_INFINITY);
    let (lo, hi) = all
        .iter()
        .fold(ends, |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
    if lo.x > hi.x {
        (Point3::ZERO, Point3::ZERO)
    } else {
        (lo, hi)
    }
}

/// Places of face `f`, of a grid of `n` by `n` over it, each with the
/// normal out of the body there.
fn places(solid: &Solid, f: usize, n: usize) -> Vec<(Point3, Point3)> {
    let face = &solid.faces[f];
    let rings: Vec<Vec<Point2>> = face
        .loops
        .iter()
        .map(|ring| {
            let steps = ring.iter().flat_map(|step| {
                let (a, b) = solid.span(step);
                (0..48).map(move |k| step.pcurve.point_at(a + (b - a) * f64::from(k) / 48.0))
            });
            steps.collect()
        })
        .collect();
    let ends = (Point2::INFINITY, Point2::NEG_INFINITY);
    let (lo, hi) = rings
        .iter()
        .flatten()
        .fold(ends, |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let mut all = Vec::new();
    for i in 0..n {
        for j in 0..n {
            let share = Point2::new((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
            let uv = lo + (hi - lo) * share;
            if crate::inset::inside(uv, &rings) {
                let at = face.surface.point_at(uv.x, uv.y);
                all.push((at, crate::inset::out_of(&face.surface, face.outward, uv)));
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use workpiece_boolean::block;

    use super::*;
    use crate::tests::faults;
    use crate::thick::shelled;

    fn boxed(corner: [f64; 3], sizes: [f64; 3]) -> Solid {
        let axes = [Point3::X, Point3::Y, Point3::Z];
        block("b", Point3::from_array(corner), axes, sizes).unwrap()
    }

    fn joined(all: &[Solid]) -> Solid {
        let mut made = all[0].clone();
        for other in &all[1..] {
            made = combine(Op::Union, &made, other).unwrap().solid;
        }
        made
    }

    /// `solid` hollowed with walls 0.6 thick, open where `open` is: a
    /// sound body with a hollow of `hollow`.
    fn hollow(solid: &Solid, open: &[[f64; 3]], hollow: f64) {
        let on = |p: &[f64; 3]| {
            let mut faces = 0..solid.faces.len();
            faces
                .find(|&f| lies_on(solid, f, Point3::from_array(*p), 1e-6))
                .unwrap()
        };
        let open: Vec<usize> = open.iter().map(on).collect();
        let made = shelled(solid, 0.6, &open).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(faults(&made), Vec::<String>::new());
        let left = measure(solid).volume - measure(&made).volume;
        assert!((left - hollow).abs() < 1e-5, "{left} is not {hollow}");
    }

    #[test]
    fn a_rib_thinner_than_two_walls_stays_solid() {
        let body = boxed([0.0; 3], [10.0, 8.0, 5.0]);
        let inside = 8.8 * 6.8 * 4.4;
        let top = [[5.0, 4.0, 5.0]];
        // Halfway up a wall, and flush with the opening.
        let rib = boxed([9.5, 3.0, 1.0], [2.5, 0.8, 3.0]);
        hollow(&joined(&[body.clone(), rib]), &top, inside);
        let rib = boxed([9.5, 3.0, 1.0], [2.5, 0.8, 4.0]);
        hollow(&joined(&[body, rib]), &top, inside);
    }

    #[test]
    fn a_pad_as_wide_as_two_walls_and_more_is_hollowed_with_the_rest() {
        let body = boxed([0.0; 3], [10.0, 8.0, 5.0]);
        let pad = boxed([9.5, 2.0, 1.0], [2.5, 3.0, 3.0]);
        let inside = 8.8 * 6.8 * 4.4 + 2.0 * 1.8 * 1.8;
        hollow(&joined(&[body, pad]), &[[5.0, 4.0, 5.0]], inside);
    }

    #[test]
    fn a_neck_thinner_than_two_walls_parts_the_hollow_in_two() {
        let solid = joined(&[
            boxed([0.0; 3], [4.0; 3]),
            boxed([3.0, 1.5, 1.5], [4.0, 1.0, 1.0]),
            boxed([6.0, 0.0, 0.0], [4.0; 3]),
        ]);
        hollow(&solid, &[], 2.0 * 2.8 * 2.8 * 2.8);
    }
}
