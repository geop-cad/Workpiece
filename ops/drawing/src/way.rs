//! The ways parts go in: for each part an assembly instructions step
//! puts in, a path from outside the assembly to its place that goes
//! through nothing that is there already — the one its step says (see
//! `Instance::approach`), or one found along its own axes or the
//! assembly's — and, where there is none, what it goes through.
//!
//! A part goes through something where a point of it crosses a face of
//! that on its way (or a point of that crosses one of the part's faces,
//! the part's way taken backwards): a straight line of travel crossed,
//! so no step of the way is skipped however thin a wall is. Faces that
//! touch are no clash: the points are taken a little inside the faces
//! they are on. Nor is what overlaps in its place by design — a screw's
//! thread in its tapped hole, a pin pressed into its bore: a point that
//! ends inside something may cross into it once.

use std::ops::Range;

use workpiece_core::Pose;
use workpiece_core::math::Point3;
use workpiece_core::world::World;

/// How far inside its face a point is taken, in mm: faces that touch,
/// or meet as near as the facets they are drawn with, do not clash.
const INSIDE: f64 = 0.1;
/// How near a sharp edge a point is not taken, in mm: there the inside
/// of one face is a hair's breadth off the next (a tapped hole's wall at
/// the rim where it meets the bore a cover fits over).
const EDGE: f64 = 0.25;
/// How many points of a part must go through a body for it to clash:
/// one or two at a hole's rim are the facets' (a screw's thread in its
/// tapped hole, a hair across the face round it), not the parts'.
const FEW: usize = 2;
/// How far beyond the assembly a part starts, in mm.
const CLEAR: f64 = 5.0;

/// The way one part goes in.
#[derive(Debug, Clone)]
pub struct Way {
    /// The part, by the name it is placed under.
    pub part: String,
    /// The bodies of it, by number in the step's picture.
    pub bodies: Range<usize>,
    /// Its path, as how far from its place it is (in the step's world):
    /// from the first, outside the assembly, to the last before its
    /// place.
    pub path: Vec<Point3>,
    /// Whether the path is the one its step says.
    pub said: bool,
    /// What it goes through on the way, if anything.
    pub clashes: Vec<Clash>,
    /// Of a part that gives way (an O-ring, a retaining ring): about
    /// which point and axis, and by how much, it is stretched (or, a
    /// ring for a bore, squeezed) on its way in — what lets it past
    /// the rim of its groove.
    pub stretch: Option<(Point3, Point3, f64)>,
}

/// Something a part goes through on its way in.
#[derive(Debug, Clone, PartialEq)]
pub struct Clash {
    /// What it goes through, by the name it is placed under (its own
    /// bodies: the assembly's name, empty).
    pub with: String,
    /// How many of the points of the two that cross into the other.
    pub points: usize,
}

/// A triangle mesh in a box tree, for counting where segments cross it.
pub(crate) struct Mesh {
    tris: Vec<[Point3; 3]>,
    owners: Vec<usize>,
    nodes: Vec<Node>,
}

struct Node {
    lo: Point3,
    hi: Point3,
    /// Children (an inner node), or the triangles from `first`, `count`
    /// of them (a leaf).
    kids: Option<(u32, u32)>,
    first: u32,
    count: u32,
}

impl Mesh {
    pub(crate) fn new(mut tris: Vec<([Point3; 3], usize)>) -> Mesh {
        let mut nodes = Vec::with_capacity(tris.len() / 2 + 1);
        if !tris.is_empty() {
            let n = tris.len();
            build(&mut tris, 0, n, &mut nodes);
        }
        let (tris, owners) = tris.into_iter().unzip();
        Mesh {
            tris,
            owners,
            nodes,
        }
    }

    /// The faces the segment from `a` to `b` crosses, each by its
    /// owner, into `out`.
    fn crossings(&self, a: Point3, b: Point3, out: &mut Vec<usize>) {
        if self.nodes.is_empty() {
            return;
        }
        let d = b - a;
        let inv = Point3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let mut stack = vec![0u32];
        while let Some(k) = stack.pop() {
            let node = &self.nodes[k as usize];
            if !hits_box(a, inv, node.lo, node.hi) {
                continue;
            }
            match node.kids {
                Some((l, r)) => {
                    stack.push(l);
                    stack.push(r);
                }
                None => {
                    for t in node.first..node.first + node.count {
                        if crosses(a, d, &self.tris[t as usize]) {
                            out.push(self.owners[t as usize]);
                        }
                    }
                }
            }
        }
    }
}

/// Of the faces a point crossed on its way (each by its owner), the
/// first owner it clashes with: each body on its own, so that leaving
/// one through a face it shares with the next counts for neither.
fn clashing(crossed: &mut [usize]) -> Option<usize> {
    crossed.sort_unstable();
    crossed
        .chunk_by(|a, b| a == b)
        .find(|run| clashes(run.len()))
        .map(|run| run[0])
}

fn build(
    tris: &mut [([Point3; 3], usize)],
    first: usize,
    end: usize,
    nodes: &mut Vec<Node>,
) -> u32 {
    let (mut lo, mut hi) = (
        Point3::splat(f64::INFINITY),
        Point3::splat(f64::NEG_INFINITY),
    );
    let (mut clo, mut chi) = (lo, hi);
    for (t, _) in &tris[first..end] {
        for p in t {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let c = (t[0] + t[1] + t[2]) / 3.0;
        clo = clo.min(c);
        chi = chi.max(c);
    }
    let here = nodes.len() as u32;
    nodes.push(Node {
        lo,
        hi,
        kids: None,
        first: first as u32,
        count: (end - first) as u32,
    });
    if end - first <= 6 {
        return here;
    }
    let span = chi - clo;
    let axis = if span.x >= span.y && span.x >= span.z {
        0
    } else if span.y >= span.z {
        1
    } else {
        2
    };
    let mid = (first + end) / 2;
    let key = |t: &([Point3; 3], usize)| (t.0[0][axis] + t.0[1][axis] + t.0[2][axis]) / 3.0;
    tris[first..end].select_nth_unstable_by(mid - first, |a, b| key(a).total_cmp(&key(b)));
    let l = build(tris, first, mid, nodes);
    let r = build(tris, mid, end, nodes);
    nodes[here as usize].kids = Some((l, r));
    here
}

fn hits_box(a: Point3, inv: Point3, lo: Point3, hi: Point3) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for k in 0..3 {
        let (p, i) = (a[k], inv[k]);
        if !i.is_finite() {
            if p < lo[k] || p > hi[k] {
                return false;
            }
            continue;
        }
        let (mut near, mut far) = ((lo[k] - p) * i, (hi[k] - p) * i);
        if near > far {
            std::mem::swap(&mut near, &mut far);
        }
        t0 = t0.max(near);
        t1 = t1.min(far);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Whether the segment from `a` along `d` (all of it) crosses the
/// triangle: its inside, not along it.
fn crosses(a: Point3, d: Point3, t: &[Point3; 3]) -> bool {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 * d.length() * e1.length() * e2.length() {
        return false;
    }
    let inv = 1.0 / det;
    let s = a - t[0];
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let w = e2.dot(q) * inv;
    w > 0.0 && w < 1.0
}

/// Points over the faces of `tris` (of the bodies `which` takes), each
/// a little inside its face: what is tested for crossing.
fn points_of<'a>(
    tris: impl Iterator<Item = (&'a [Point3; 3], usize)>,
    within: Option<(Point3, Point3)>,
) -> Vec<(Point3, usize)> {
    let mut out = Vec::new();
    // (A tiny, fixed nudge off the edges and vertices of the facets
    // that a straight line would otherwise meet exactly.)
    let nudge = Point3::new(1.3e-5, 2.9e-5, 1.7e-5);
    for (t, owner) in tris {
        let n = (t[1] - t[0]).cross(t[2] - t[0]);
        let area = n.length() / 2.0;
        if area < 1e-9 {
            continue;
        }
        let n = n / (2.0 * area);
        let c = (t[0] + t[1] + t[2]) / 3.0;
        if let Some((lo, hi)) = within
            && (c.cmplt(lo).any() || c.cmpgt(hi).any())
        {
            continue;
        }
        let mut take = |p: Point3| out.push((p - n * INSIDE + nudge, owner));
        take(c);
        // (A big facet: more of it.)
        if area > 4.0 {
            for p in t {
                take(c * 0.5 + *p * 0.5);
            }
        }
    }
    out
}

/// Of a point, by how often it crosses faces on its way: whether that
/// is a clash. Its way starts outside everything, so an even count ends
/// outside (crossing in and out on the way: a clash, unless none) and
/// an odd one inside (by design, as a thread is: once is how it got
/// there).
fn clashes(count: usize) -> bool {
    if count.is_multiple_of(2) {
        count > 0
    } else {
        count > 1
    }
}

/// The ways of the parts a step puts in: `world` is the assembly as the
/// step leaves it, `tris` and `owners` its picture's triangles (as
/// [`crate::quick::shape`] makes them), `new` the bodies the step puts
/// in.
pub(crate) fn ways(
    world: &World,
    tris: &[([Point3; 3], [Point3; 3])],
    owners: &[usize],
    new: &[Range<usize>],
    edges: &[Vec<Point3>],
    present: &dyn Fn(usize) -> bool,
) -> Vec<Way> {
    let near_edge = Edges::new(edges);
    let is_new = |b: usize| new.iter().any(|r| r.contains(&b));
    // Each placed part's bodies by number, and its pose.
    let mut at = world
        .topo
        .bodies()
        .iter()
        .filter(|(_, b)| b.kind == workpiece_core::world::topo::BodyKind::Solid)
        .count();
    let mut parts: Vec<(
        String,
        Range<usize>,
        Pose,
        &workpiece_core::world::Assembling,
    )> = Vec::new();
    let mut squeezed: Vec<Option<f64>> = Vec::new();
    for (name, instance) in &world.instances {
        let n = crate::instructions::solids(&instance.world);
        parts.push((
            name.clone(),
            at..at + n,
            instance.pose,
            &instance.assembling,
        ));
        let gives = instance.assembling.stretch || elastic(&instance.world);
        squeezed.push(gives.then(|| {
            let into_bore = instance
                .world
                .designation
                .as_deref()
                .is_some_and(|d| d.contains("for bores"));
            if into_bore { 0.9 } else { 1.12 }
        }));
        at += n;
    }
    let (names, soft) = body_names(world);
    let name_of = |b: usize| names.get(b).cloned().unwrap_or_default();
    let gives = |b: usize| soft.get(b).copied().unwrap_or(false);
    // What is there already: its box (what a part starts outside of)
    // and its faces.
    let (slo, shi) = bounds(
        tris.iter()
            .zip(owners)
            .filter(|(_, o)| !is_new(**o) && present(**o))
            .flat_map(|((t, _), _)| t.iter().copied()),
    );
    // (What gives way is in nobody's way.)
    let there: Vec<usize> = (0..tris.len())
        .filter(|&k| !is_new(owners[k]) && present(owners[k]) && !gives(owners[k]))
        .collect();
    let mut out = Vec::new();
    for (k_part, (name, range, pose, assembling)) in parts.iter().enumerate() {
        if range.is_empty() || !is_new(range.start) {
            continue;
        }
        let own: Vec<usize> = (0..tris.len())
            .filter(|&k| range.contains(&owners[k]) && !gives(owners[k]))
            .collect();
        // (A part that gives way goes in any way: along its own axis.)
        let checked = !own.is_empty();
        let own = if checked {
            own
        } else {
            (0..tris.len())
                .filter(|&k| range.contains(&owners[k]))
                .collect()
        };
        if own.is_empty() {
            continue;
        }
        let (plo, phi) = bounds(own.iter().flat_map(|&k| tris[k].0.iter().copied()));
        // How far it goes `d` before it is clear of what is there.
        let clear = |d: Point3, from: Point3| {
            let reach = corners(slo, shi)
                .map(|c| c.dot(d))
                .into_iter()
                .fold(f64::NEG_INFINITY, f64::max);
            let back = corners(plo + from, phi + from)
                .map(|c| c.dot(d))
                .into_iter()
                .fold(f64::INFINITY, f64::min);
            (reach - back + CLEAR).max(CLEAR)
        };
        let to_world = |p: Point3| pose.transform_vector(p);
        use workpiece_core::world::Approach;
        let said = !assembling.way.is_found();
        // A way that is said, its first point taken on out the way it
        // points until the part is clear of what is there.
        let cleared = |mut path: Vec<Point3>| {
            let next = path.get(1).copied().unwrap_or(Point3::ZERO);
            let d = (path[0] - next).normalize_or_zero();
            if d != Point3::ZERO {
                let first = path[0];
                path[0] = first + d * clear(d, first);
            }
            path
        };
        let mut candidates: Vec<Vec<Point3>> = Vec::new();
        // Whether, where those do not go through nothing, any other way
        // is as good.
        let mut others = false;
        match &assembling.way {
            Approach::Own { points, either } if !points.is_empty() => {
                let path: Vec<Point3> = points.iter().map(|p| to_world(*p)).collect();
                let back: Vec<Point3> = path.iter().map(|p| -*p).collect();
                candidates.push(cleared(path));
                if *either {
                    candidates.push(cleared(back));
                    others = true;
                }
            }
            Approach::Toward(d) if d.length() > 0.0 => {
                candidates.push(cleared(vec![d.normalize_or_zero()]));
            }
            Approach::Path(points) if points.len() >= 2 => {
                // (Its end nearest the part's middle is its place: the
                // path shifted there, walked from its other end.)
                let middle = (plo + phi) / 2.0;
                let mut points = points.clone();
                if points[0].distance(middle) < points[points.len() - 1].distance(middle) {
                    points.reverse();
                }
                let end = points[points.len() - 1];
                let mut path: Vec<Point3> = points.iter().map(|p| *p - end).collect();
                path.pop();
                if !path.is_empty() {
                    candidates.push(cleared(path));
                }
            }
            _ => {}
        }
        if candidates.is_empty() || others {
            // Its own axes first (its z, a screw's), then the assembly's.
            let mut ds: Vec<Point3> = Vec::new();
            for d in [
                Point3::Z,
                -Point3::Z,
                Point3::X,
                -Point3::X,
                Point3::Y,
                -Point3::Y,
            ] {
                ds.push(to_world(d).normalize_or_zero());
            }
            for d in [
                Point3::Z,
                -Point3::Z,
                Point3::X,
                -Point3::X,
                Point3::Y,
                -Point3::Y,
            ] {
                if !ds.iter().any(|e| e.dot(d) > 0.999) {
                    ds.push(d);
                }
            }
            candidates.extend(ds.into_iter().map(|d| vec![d * clear(d, Point3::ZERO)]));
        }
        // What could be in the way of any of them: the faces within the
        // boxes they sweep.
        let swept = |path: &[Point3]| {
            let mut lo = plo;
            let mut hi = phi;
            for p in path {
                lo = lo.min(plo + *p);
                hi = hi.max(phi + *p);
            }
            (lo - Point3::splat(1.0), hi + Point3::splat(1.0))
        };
        let mut best: Option<(Vec<Point3>, Vec<Clash>, usize)> = None;
        let moving = Mesh::new(own.iter().map(|&k| (tris[k].0, owners[k])).collect());
        let mut mine = points_of(own.iter().map(|&k| (&tris[k].0, owners[k])), None);
        mine.retain(|(p, _)| !near_edge.near(*p));
        for path in candidates {
            if !checked {
                best = Some((path, Vec::new(), 0));
                break;
            }
            let (lo, hi) = swept(&path);
            let near: Vec<usize> = there
                .iter()
                .copied()
                .filter(|&k| {
                    let t = &tris[k].0;
                    let (tlo, thi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
                    !(thi.cmplt(lo).any() || tlo.cmpgt(hi).any())
                })
                .collect();
            let fixed = Mesh::new(near.iter().map(|&k| (tris[k].0, owners[k])).collect());
            let mut theirs = points_of(
                near.iter().map(|&k| (&tris[k].0, owners[k])),
                Some((lo, hi)),
            );
            theirs.retain(|(p, _)| !near_edge.near(*p));
            let mut hit: Vec<(usize, usize)> = Vec::new();
            let debug = std::env::var("WORKPIECE_WAY_DEBUG").is_ok_and(|d| d == *name);
            let legs: Vec<Point3> = path.iter().copied().chain([Point3::ZERO]).collect();
            let mut crossed = Vec::new();
            for (p, _) in &mine {
                crossed.clear();
                for w in legs.windows(2) {
                    fixed.crossings(*p + w[0], *p + w[1], &mut crossed);
                }
                if let Some(who) = clashing(&mut crossed) {
                    if debug && hit.len() < 3 {
                        eprintln!(
                            "mine {p:?} crosses {crossed:?} (of {}) along {path:?}",
                            name_of(who)
                        );
                        if let Some(k) = own.iter().min_by(|a, b| {
                            let c = |k: usize| (tris[k].0[0] + tris[k].0[1] + tris[k].0[2]) / 3.0;
                            c(**a)
                                .distance_squared(*p)
                                .total_cmp(&c(**b).distance_squared(*p))
                        }) {
                            eprintln!("   from {:?} normals {:?}", tris[*k].0, tris[*k].1);
                        }
                        for w in legs.windows(2) {
                            let (a, d) = (*p + w[0], w[1] - w[0]);
                            for (t, o) in fixed.tris.iter().zip(&fixed.owners) {
                                if crosses(a, d, t) {
                                    eprintln!("   through {:?} of {}", t, name_of(*o));
                                }
                            }
                        }
                    }
                    hit.push((who, 1));
                }
            }
            for (q, whose) in &theirs {
                // (The part's way taken backwards: the point goes the
                // other way past it standing in its place.)
                crossed.clear();
                for w in legs.windows(2) {
                    moving.crossings(*q - w[0], *q - w[1], &mut crossed);
                }
                if clashing(&mut crossed).is_some() {
                    if debug && hit.len() < 24 {
                        eprintln!("theirs {q:?} of {} crosses {crossed:?}", name_of(*whose));
                    }
                    hit.push((*whose, 1));
                }
            }
            let mut by: Vec<Clash> = Vec::new();
            for (who, _) in hit {
                let with = if who == usize::MAX {
                    String::new()
                } else {
                    name_of(who)
                };
                match by.iter_mut().find(|c| c.with == with) {
                    Some(c) => c.points += 1,
                    None => by.push(Clash { with, points: 1 }),
                }
            }
            by.retain(|c| c.points > FEW);
            let total: usize = by.iter().map(|c| c.points).sum();
            by.sort_by_key(|c| std::cmp::Reverse(c.points));
            if best.as_ref().is_none_or(|(_, _, n)| total < *n) {
                best = Some((path, by, total));
            }
            if total == 0 {
                break;
            }
        }
        if let Some((path, clashes, _)) = best {
            let stretch = squeezed[k_part].map(|by| {
                // (Said of it by its step: across the way it last goes,
                // about its middle. Else, as an O-ring is, across its
                // own z, about its own origin.)
                let last = path.last().copied().unwrap_or(Point3::ZERO);
                match assembling.stretch && last.length() > 0.0 {
                    true => ((plo + phi) / 2.0, last.normalize(), by),
                    false => (pose.transform_point(Point3::ZERO), to_world(Point3::Z), by),
                }
            });
            out.push(Way {
                part: name.clone(),
                bodies: range.clone(),
                path,
                said,
                clashes,
                stretch,
            });
        }
    }
    out
}

/// The sharp edges, in cells, to tell which points are near one.
struct Edges {
    cells: std::collections::HashMap<[i64; 3], Vec<[Point3; 2]>>,
}

impl Edges {
    const CELL: f64 = 2.0;

    fn cell(p: Point3) -> [i64; 3] {
        [p.x, p.y, p.z].map(|c| (c / Self::CELL).floor() as i64)
    }

    fn new(runs: &[Vec<Point3>]) -> Edges {
        let mut cells: std::collections::HashMap<[i64; 3], Vec<[Point3; 2]>> = Default::default();
        for run in runs {
            for w in run.windows(2) {
                let n = ((w[1] - w[0]).length() / Self::CELL).ceil().max(1.0) as usize;
                let mut seen = Vec::new();
                for k in 0..=n {
                    let c = Self::cell(w[0] + (w[1] - w[0]) * (k as f64 / n as f64));
                    if !seen.contains(&c) {
                        seen.push(c);
                        cells.entry(c).or_default().push([w[0], w[1]]);
                    }
                }
            }
        }
        Edges { cells }
    }

    fn near(&self, p: Point3) -> bool {
        let c = Self::cell(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(segments) = self.cells.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) else {
                        continue;
                    };
                    for [a, b] in segments {
                        let d = *b - *a;
                        let t = if d.length_squared() > 0.0 {
                            ((p - *a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        if (*a + d * t).distance(p) < EDGE {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

/// Whether a part gives way as it goes in: an O-ring stretched over its
/// groove's rim, a retaining ring squeezed past the bore's: it goes
/// through nothing, and nothing through it.
fn elastic(world: &World) -> bool {
    world
        .designation
        .as_deref()
        .is_some_and(|d| d.starts_with("O-ring") || d.contains("retaining ring"))
}

/// The names of a world's solids, by their numbers in its picture (as
/// [`crate::quick::shape`] counts them): the path of the parts they are
/// placed in, and the body's own name; and whether each gives way (see
/// [`elastic`]).
fn body_names(world: &World) -> (Vec<String>, Vec<bool>) {
    fn walk(world: &World, prefix: &str, soft: bool, out: &mut (Vec<String>, Vec<bool>)) {
        let soft = soft || elastic(world);
        let topo = &world.topo;
        for (id, body) in topo.bodies().iter() {
            if body.kind != workpiece_core::world::topo::BodyKind::Solid {
                continue;
            }
            let own = topo.name_of(id).unwrap_or("body");
            out.0.push(if prefix.is_empty() {
                own.to_owned()
            } else {
                format!("{prefix} › {own}")
            });
            out.1.push(soft);
        }
        for (name, instance) in &world.instances {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            walk(
                &instance.world,
                &path,
                soft || instance.assembling.stretch,
                out,
            );
        }
    }
    let mut out = (Vec::new(), Vec::new());
    walk(world, "", false, &mut out);
    out
}

pub(crate) fn bounds(points: impl Iterator<Item = Point3>) -> (Point3, Point3) {
    let mut lo = Point3::splat(f64::INFINITY);
    let mut hi = Point3::splat(f64::NEG_INFINITY);
    for p in points {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    if lo.x > hi.x {
        (Point3::ZERO, Point3::ZERO)
    } else {
        (lo, hi)
    }
}

fn corners(lo: Point3, hi: Point3) -> [Point3; 8] {
    std::array::from_fn(|k| {
        Point3::new(
            if k & 1 == 0 { lo.x } else { hi.x },
            if k & 2 == 0 { lo.y } else { hi.y },
            if k & 4 == 0 { lo.z } else { hi.z },
        )
    })
}

/// Where along `path` (and on to its place) a part is at `s`: 1, the
/// first point; 0, its place (see [`workpiece_core::playback::along`]).
pub(crate) fn along(path: &[Point3], s: f64) -> Point3 {
    workpiece_core::playback::along(path, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from `lo` to `hi`, as triangles facing out.
    fn cube(lo: Point3, hi: Point3) -> Vec<[Point3; 3]> {
        let c = corners(lo, hi);
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        quads
            .iter()
            .flat_map(|q| [[c[q[0]], c[q[1]], c[q[2]]], [c[q[0]], c[q[2]], c[q[3]]]])
            .collect()
    }

    #[test]
    fn a_straight_way_through_a_wall_is_crossed() {
        let mut tris: Vec<([Point3; 3], usize)> =
            cube(Point3::new(-10.0, -10.0, 5.0), Point3::new(10.0, 10.0, 6.0))
                .into_iter()
                .map(|t| (t, 0))
                .collect();
        // (A second wall on the first, touching it.)
        tris.extend(
            cube(Point3::new(-10.0, -10.0, 6.0), Point3::new(10.0, 10.0, 8.0))
                .into_iter()
                .map(|t| (t, 1)),
        );
        let walls = Mesh::new(tris);
        let mut crossed = Vec::new();
        // A point below the walls, coming from above them: in and out of each.
        let p = Point3::new(0.3, 0.2, 0.0);
        walls.crossings(p + Point3::new(0.0, 0.0, 20.0), p, &mut crossed);
        assert_eq!(crossed.len(), 4);
        assert_eq!(clashing(&mut crossed), Some(0));
        // Ending in the lower one, by design: in through the upper, out
        // through the face they share (counts for neither), in once.
        crossed.clear();
        let q = Point3::new(0.3, 0.2, 5.5);
        walls.crossings(q + Point3::new(0.0, 0.0, 20.0), q, &mut crossed);
        assert_eq!(clashing(&mut crossed), Some(1));
        // From the side, under them: nothing.
        crossed.clear();
        walls.crossings(p + Point3::new(50.0, 0.0, 0.0), p, &mut crossed);
        assert!(crossed.is_empty());
        assert!(clashes(2) && !clashes(0) && !clashes(1) && clashes(3));
    }

    #[test]
    fn a_way_is_walked_by_its_length() {
        let path = [Point3::new(0.0, 0.0, 30.0), Point3::new(0.0, 0.0, 10.0)];
        assert_eq!(along(&path, 1.0), path[0]);
        assert_eq!(along(&path, 0.0), Point3::ZERO);
        assert!((along(&path, 0.5) - Point3::new(0.0, 0.0, 15.0)).length() < 1e-9);
    }
}
