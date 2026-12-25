//! Checks an assembly's cables in many poses: `cargo run --release -p
//! workpiece-ui --example cable_check -- part.wpc [poses] [report.json]`.
//!
//! The assembly is built, then posed: straight (every joint at 0), and
//! `poses` more (64 by default) with every joint that turns at a place
//! drawn from its range (the same ones every run). In each pose each
//! cable is laid as the app lays it, and the check says, cable by cable:
//! - how tight it bends, against what it may (and where it is tighter);
//! - whether it is pulled tighter than its length (a span too short);
//! - whether it runs through a solid of the assembly (its centre line
//!   inside a body for 6 mm or more, its ends' plugs and leads aside) or
//!   touches one (closer to a face than half its radius);
//! - whether it runs through another cable (their centre lines closer than
//!   half their radii together), or is pressed hard into it (closer than
//!   three quarters: a bundle's cables lie against
//!   each other, which is not this; nor is a cable inside a conduit).
//!
//! It prints a line for each kind of trouble found, the worst cases first,
//! and how many poses were clean; with a third argument it writes all of it
//! as JSON. `CABLE_POSE="joint=deg,joint=deg"` checks that one pose alone;
//! `CABLE_SPREAD` (0.6) is how much of each joint's range the poses take.

use std::collections::BTreeMap;

/// Where the lines along an axis, one through each column of cells, cross
/// a body's faces.
type Columns = std::collections::HashMap<(i32, i32), Vec<f64>>;

use workpiece_core::math::Point3;
use workpiece_core::{Pose, World};
use workpiece_ops_drawing::quick;
use workpiece_ops_instances::assembly::posed;
use workpiece_part::{Part, Workspace};

/// A body of a placed part: its triangles and their box, in the part's
/// own coordinates.
struct Body {
    tris: Vec<[Point3; 3]>,
    /// Each triangle's outward normal (its corners' together).
    norms: Vec<Point3>,
    lo: Point3,
    hi: Point3,
    /// Its triangles by the cells of a grid over its box they reach into
    /// (`CELL` wide): where to look for the faces near a point.
    cells: std::collections::HashMap<(i32, i32, i32), Vec<u32>>,
    /// Where a line along z through the middle of each column of cells
    /// (x, y) crosses its faces, in order: what is inside it there, as
    /// stretches between a crossing and the next.
    columns: [std::sync::OnceLock<Columns>; 3],
}

/// The grid's cells' size (mm).
const CELL: f64 = 6.0;

fn cell(p: Point3) -> (i32, i32, i32) {
    (
        (p.x / CELL).floor() as i32,
        (p.y / CELL).floor() as i32,
        (p.z / CELL).floor() as i32,
    )
}

impl Body {
    fn index(&mut self) {
        for (k, t) in self.tris.iter().enumerate() {
            let (lo, hi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
            let (a, b) = (cell(lo), cell(hi));
            for x in a.0..=b.0 {
                for y in a.1..=b.1 {
                    for z in a.2..=b.2 {
                        self.cells.entry((x, y, z)).or_default().push(k as u32);
                    }
                }
            }
        }
    }

    /// Whether `p`, far from its faces, is inside it: by the crossings of
    /// the line along z through its column's middle.
    fn inside_far(&self, p: Point3) -> bool {
        // (Along each of the three axes: the most of them deciding, so
        // that a crack between faces' triangles, which fools one line,
        // does not decide.)
        let votes = (0..3).filter(|&axis| self.inside_along(axis, p)).count();
        votes >= 2
    }

    /// Whether `p` is inside by the crossings of the line along `axis`
    /// (0, 1, 2: x, y, z) through the middle of its column of cells.
    fn inside_along(&self, axis: usize, p: Point3) -> bool {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        let columns = self.columns[axis].get_or_init(|| {
            let mut over: std::collections::HashMap<(i32, i32), std::collections::BTreeSet<u32>> =
                Default::default();
            for (c, tris) in &self.cells {
                let c = [c.0, c.1, c.2];
                over.entry((c[a], c[b]))
                    .or_default()
                    .extend(tris.iter().copied());
            }
            let mut columns: std::collections::HashMap<(i32, i32), Vec<f64>> = Default::default();
            for (key, tris) in over {
                let mut o = [0.0; 3];
                o[a] = (key.0 as f64 + 0.5) * CELL;
                o[b] = (key.1 as f64 + 0.5) * CELL;
                o[axis] = self.lo.to_array()[axis] - 1.0;
                let o = Point3::from_array(o);
                let mut along: Vec<f64> = tris
                    .iter()
                    .filter_map(|&k| crossing(o, axis, &self.tris[k as usize]))
                    .collect();
                along.sort_by(f64::total_cmp);
                along.dedup_by(|x, y| (*x - *y).abs() < 1e-7);
                columns.insert(key, along);
            }
            columns
        });
        let c = cell(p);
        let c = [c.0, c.1, c.2];
        let at = p.to_array()[axis];
        columns
            .get(&(c[a], c[b]))
            .is_some_and(|zs| zs.iter().filter(|z| **z < at).count() % 2 == 1)
    }

    /// The face nearest `p` within `reach`: its distance, and whether `p`
    /// is on its inside (behind it, as its corners turn).
    fn nearest(&self, p: Point3, reach: f64) -> Option<(f64, bool)> {
        let n = (reach / CELL).ceil() as i32;
        let c = cell(p);
        let mut best: Option<(f64, usize)> = None;
        let mut seen = std::collections::HashSet::new();
        for x in c.0 - n..=c.0 + n {
            for y in c.1 - n..=c.1 + n {
                for z in c.2 - n..=c.2 + n {
                    for &k in self.cells.get(&(x, y, z)).map_or(&[][..], |v| &v[..]) {
                        if !seen.insert(k) {
                            continue;
                        }
                        let d = distance_to(p, &self.tris[k as usize]);
                        if d <= reach && best.is_none_or(|b| d < b.0) {
                            best = Some((d, k as usize));
                        }
                    }
                }
            }
        }
        best.map(|(d, k)| {
            let t = &self.tris[k];
            // (Behind the face: inside, by its outward normal; off a corner
            // or an edge, by the way from the nearest point.)
            let centre = (t[0] + t[1] + t[2]) / 3.0;
            (d, self.norms[k].dot(p - centre) < 0.0 && d > 1e-6)
        })
    }
}

/// The bodies of each part placed at the top of the assembly.
struct Solids {
    by_instance: BTreeMap<String, Vec<Body>>,
}

impl Solids {
    fn of(world: &World) -> Self {
        let mut by_instance = BTreeMap::new();
        for (name, instance) in &world.instances {
            let mut shape = quick::Shape::default();
            quick::shape(&instance.world, Pose::IDENTITY, &mut shape);
            let mut bodies: Vec<Body> = (0..shape.solids)
                .map(|_| Body {
                    tris: Vec::new(),
                    norms: Vec::new(),
                    lo: Point3::splat(f64::INFINITY),
                    hi: Point3::splat(f64::NEG_INFINITY),
                    cells: Default::default(),
                    columns: Default::default(),
                })
                .collect();
            for (k, (t, normals)) in shape.triangles.iter().enumerate() {
                let Some(body) = shape.owners.get(k).and_then(|o| bodies.get_mut(*o)) else {
                    continue;
                };
                body.tris.push(*t);
                body.norms.push(normals[0] + normals[1] + normals[2]);
                for p in t {
                    body.lo = body.lo.min(*p);
                    body.hi = body.hi.max(*p);
                }
            }
            bodies.retain(|b| !b.tris.is_empty());
            for body in &mut bodies {
                body.index();
            }
            by_instance.insert(name.clone(), bodies);
        }
        Self { by_instance }
    }
}

/// Where a ray from `o` along `d` crosses the triangle, if it does (at a
/// distance > 0).
fn crosses(o: Point3, d: Point3, t: &[Point3; 3]) -> bool {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return false;
    }
    let inv = 1.0 / det;
    let s = o - t[0];
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    e2.dot(q) * inv > 1e-9
}

/// Where the line along +`axis` from `o` crosses the triangle, if it
/// does: how far along that axis.
fn crossing(o: Point3, axis: usize, t: &[Point3; 3]) -> Option<f64> {
    let mut d = [0.0; 3];
    d[axis] = 1.0;
    let d = Point3::from_array(d);
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - t[0];
    let u = s.dot(p) * inv;
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| o.to_array()[axis] + e2.dot(q) * inv)
}

/// Whether `p` is inside the closed body: by how many times rays from it
/// cross its faces (three rays, the most of them deciding: a crack where
/// faces' triangles do not quite meet fools one, seldom two).
fn inside(body: &Body, p: Point3) -> bool {
    if p.cmplt(body.lo).any() || p.cmpgt(body.hi).any() {
        return false;
    }
    let ways = [
        Point3::new(0.5773, 0.5774, 0.5773),
        Point3::new(-0.6123, 0.3536, 0.7072),
        Point3::new(0.1, -0.7, -0.7072),
    ];
    let odd = ways
        .iter()
        .filter(|d| body.tris.iter().filter(|t| crosses(p, **d, t)).count() % 2 == 1)
        .count();
    odd >= 2
}

/// How far `p` is from the triangle.
fn distance_to(p: Point3, t: &[Point3; 3]) -> f64 {
    // (Ericson, Real-Time Collision Detection, 5.1.5.)
    let (a, b, c) = (t[0], t[1], t[2]);
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return p.distance(a);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return p.distance(b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return p.distance(a + ab * (d1 / (d1 - d3)));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return p.distance(c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return p.distance(a + ac * (d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return p.distance(b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    p.distance(a + ab * (vb * denom) + ac * (vc * denom))
}

/// The nearest two segments `a0 a1` and `b0 b1` come.
#[allow(dead_code)]
fn segments(a0: Point3, a1: Point3, b0: Point3, b1: Point3) -> f64 {
    let (d1, d2, r) = (a1 - a0, b1 - b0, a0 - b0);
    let (a, e, f) = (d1.dot(d1), d2.dot(d2), d2.dot(r));
    let (s, t) = if a <= 1e-12 && e <= 1e-12 {
        (0.0, 0.0)
    } else if a <= 1e-12 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = d1.dot(r);
        if e <= 1e-12 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s = if denom > 1e-12 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t)
        }
    };
    (a0 + d1 * s).distance(b0 + d2 * t)
}

/// Points along `line` no further apart than `step`, leaving out `skip`
/// at either end (a port's lead, where the cable leaves a solid).
fn along(line: &[Point3], step: f64, skip: f64) -> Vec<Point3> {
    let total: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut out = Vec::new();
    let mut at = 0.0;
    for w in line.windows(2) {
        let len = w[0].distance(w[1]);
        let n = (len / step).ceil().max(1.0) as usize;
        for k in 0..n {
            let s = at + len * k as f64 / n as f64;
            if s > skip && s < total - skip {
                out.push(w[0] + (w[1] - w[0]) * (k as f64 / n as f64));
            }
        }
        at += len;
    }
    out
}

/// Which of the cable's points `p` is nearest: "point k (instance)".
fn near_point(cable: &workpiece_core::world::Cable, world: &World, p: Point3) -> String {
    cable.points_in(world).map_or(String::new(), |points| {
        let (k, d) = points
            .iter()
            .enumerate()
            .map(|(k, q)| (k, q.at.distance(p)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, 0.0));
        let who = cable
            .points
            .get(k)
            .map_or(String::new(), |q| q.instance.join("/"));
        format!("{d:.0} from point {k} ({who})")
    })
}

#[derive(Default, Clone)]
struct Trouble {
    pose: usize,
    cable: String,
    kind: String,
    with: String,
    how: f64,
}

/// A small generator of the same numbers every run (SplitMix64).
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let usage = || anyhow::anyhow!("cable_check <part.wpc> [poses] [report.json]");
    let path = args.next().ok_or_else(usage)?;
    let count: usize = args.next().map_or(Ok(64), |n| n.parse())?;
    let report = args.next();
    let started = std::time::Instant::now();
    let part = Part::from_text(&std::fs::read_to_string(&path)?)?;
    let parts =
        workpiece_part::file_set::read_placed(&path, Some(part.read_at(&path)), &|_| false)?;
    let workspace = Workspace::new(parts);
    let world = workspace.build(&path)?;
    eprintln!(
        "built in {:.1} s: {} cables",
        started.elapsed().as_secs_f64(),
        world.cables.len()
    );
    let solids = Solids::of(&world);
    eprintln!(
        "{} bodies to check against",
        solids.by_instance.values().map(Vec::len).sum::<usize>()
    );
    // The joints that turn, and how far.
    let joints: Vec<(String, f64, f64)> = world
        .joints
        .iter()
        .filter(|j| j.kind.turns())
        .map(|j| {
            let (lo, hi) = j
                .limits
                .angle
                .unwrap_or((-std::f64::consts::PI, std::f64::consts::PI));
            (j.name.clone(), lo.to_degrees(), hi.to_degrees())
        })
        .collect();
    let mut poses: Vec<BTreeMap<String, f64>> = Vec::new();
    if let Ok(said) = std::env::var("CABLE_POSE") {
        let mut pose = BTreeMap::new();
        for item in said.split(',').filter(|s| !s.is_empty()) {
            let (name, deg) = item.split_once('=').ok_or_else(usage)?;
            pose.insert(name.trim().to_owned(), deg.trim().parse()?);
        }
        poses.push(pose);
    } else {
        poses.push(joints.iter().map(|j| (j.0.clone(), 0.0)).collect());
        // (Within `CABLE_SPREAD` of each joint's range about its middle: the
        // whole range reaches poses where the arm runs into itself, which
        // its controller does not let it.)
        let spread: f64 = std::env::var("CABLE_SPREAD")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.6);
        let mut numbers = Numbers(7);
        for _ in 0..count {
            poses.push(
                joints
                    .iter()
                    .map(|(name, lo, hi)| {
                        let mid = (lo + hi) / 2.0;
                        let half = (hi - lo) / 2.0 * spread;
                        (name.clone(), mid - half + 2.0 * half * numbers.next())
                    })
                    .collect(),
            );
        }
    }
    let mut troubles: Vec<Trouble> = Vec::new();
    let mut clean = 0;
    for (n, pose) in poses.iter().enumerate() {
        let (w, solved) = posed(&world, pose);
        let mut found = Vec::new();
        if !solved.converged {
            // (Its parts are not where the pose puts them: what the cables do
            // there says nothing.)
            eprintln!("pose {n}: not solved, left out");
            troubles.push(Trouble {
                pose: n,
                kind: "pose not solved".into(),
                ..Trouble::default()
            });
            continue;
        }
        let mut lines: Vec<(String, Vec<Point3>, f64)> = Vec::new();
        for (name, cable) in &w.cables {
            let Some(laid) = cable.laid(&w) else {
                continue;
            };
            if laid.tightest < cable.bend_radius * 0.999 {
                // (Where: by the point of its way nearest the tightest bend.)
                let line = &laid.line;
                let mut at = (f64::INFINITY, Point3::ZERO);
                for k in 1..line.len().saturating_sub(1) {
                    let (a, b, c) = (line[k - 1], line[k], line[k + 1]);
                    let (u, v, w) = (b - a, c - b, c - a);
                    let area = u.cross(v).length();
                    if area > 1e-15 * u.length() * v.length() {
                        let r = u.length() * v.length() * w.length() / (2.0 * area);
                        if r < at.0 {
                            at = (r, b);
                        }
                    }
                }
                let near = cable.points_in(&w).map_or(String::new(), |points| {
                    let (k, d) = points
                        .iter()
                        .enumerate()
                        .map(|(k, p)| (k, p.at.distance(at.1)))
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .unwrap_or((0, 0.0));
                    let who = cable
                        .points
                        .get(k)
                        .map_or(String::new(), |p| p.instance.join("/"));
                    format!(
                        "{:.0} allowed, {d:.0} from point {k} ({who})",
                        cable.bend_radius
                    )
                });
                found.push(Trouble {
                    pose: n,
                    cable: name.clone(),
                    kind: "bends too tight".into(),
                    with: near,
                    how: laid.tightest,
                });
            }
            for (span, by) in &laid.stretched {
                found.push(Trouble {
                    pose: n,
                    cable: name.clone(),
                    kind: "pulled tight".into(),
                    with: format!("span {span}"),
                    how: *by,
                });
            }
            let r = cable.diameter / 2.0;
            // Through a solid, or against one.
            let mut hit: BTreeMap<String, (usize, f64)> = BTreeMap::new();
            let mut first_at: BTreeMap<String, Point3> = BTreeMap::new();
            // (Not where it plugs in: its plug, and its lead into or out of what it plugs into.)
            for p in along(&laid.line, 2.0, 24.0) {
                for (instance, bodies) in &solids.by_instance {
                    let Some(placed) = w.instances.get(instance) else {
                        continue;
                    };
                    let local = placed.pose.inverse().transform_point(p);
                    for body in bodies {
                        let near = Point3::splat(r);
                        if local.cmplt(body.lo - near).any() || local.cmpgt(body.hi + near).any() {
                            continue;
                        }
                        // (Near a face: inside if behind it. Far from every face:
                        // counted by rays, the rare deep case.)
                        // (Behind the nearest face is not enough where faces meet
                        // at an edge, round a bore's mouth: the rays decide, and
                        // how deep it is says how far in.)
                        let mut depth = 0.0;
                        let through = match body.nearest(local, 12.0) {
                            Some((d, true)) => {
                                depth = d;
                                d > 0.2 && inside(body, local)
                            }
                            Some((d, _)) => {
                                if d < r * 0.5 {
                                    let e = hit
                                        .entry(format!("{instance}: against"))
                                        .or_insert((0, f64::INFINITY));
                                    e.0 += 1;
                                    e.1 = e.1.min(d);
                                    first_at.entry(format!("{instance}: against")).or_insert(p);
                                }
                                false
                            }
                            None => body.inside_far(local) && inside(body, local),
                        };
                        if through {
                            let e = hit
                                .entry(format!("{instance}: through"))
                                .or_insert((0, 0.0));
                            e.0 += 1;
                            e.1 = e.1.max(depth);
                            first_at.entry(format!("{instance}: through")).or_insert(p);
                        }
                    }
                }
            }
            for (with, (points, d)) in hit {
                // (A point or two: the faces' triangles cut a round a little inside it.)
                if with.ends_with("through") && points < 3 {
                    continue;
                }
                found.push(Trouble {
                    pose: n,
                    cable: name.clone(),
                    kind: if with.ends_with("through") {
                        "through a solid"
                    } else {
                        "against a solid"
                    }
                    .into(),
                    with: format!(
                        "{}{}",
                        with.rsplit_once(':')
                            .map_or(with.clone(), |w| w.0.to_owned()),
                        first_at.get(&with).map_or(String::new(), |p| format!(
                            ", {}",
                            near_point(cable, &w, *p)
                        ))
                    ),
                    how: if d.is_finite() && d > 0.0 {
                        d
                    } else {
                        points as f64 * 2.0
                    },
                });
            }
            lines.push((name.clone(), along(&laid.line, 1.5, 0.0), r));
        }
        // Through one another: their points (1.5 apart) by the cells of a
        // grid, each against those of the others in the cells around.
        let mut grid: std::collections::HashMap<(i32, i32, i32), Vec<(usize, Point3)>> =
            Default::default();
        for (i, (_, points, _)) in lines.iter().enumerate() {
            for p in points {
                grid.entry(cell(*p)).or_default().push((i, *p));
            }
        }
        let mut nearest_of: BTreeMap<(usize, usize), (f64, Point3)> = BTreeMap::new();
        for (i, (_, points, ra)) in lines.iter().enumerate() {
            for p in points {
                let c = cell(*p);
                for x in c.0 - 1..=c.0 + 1 {
                    for y in c.1 - 1..=c.1 + 1 {
                        for z in c.2 - 1..=c.2 + 1 {
                            for (j, q) in grid.get(&(x, y, z)).map_or(&[][..], |v| &v[..]) {
                                if *j <= i {
                                    continue;
                                }
                                let d = p.distance(*q);
                                let rb = lines[*j].2;
                                // (One inside the other, as cables in a conduit: not through it.)
                                let within = d + ra.min(rb) <= ra.max(rb) + 0.5;
                                if d < (ra + rb) * 0.75 && !within {
                                    let e =
                                        nearest_of.entry((i, *j)).or_insert((f64::INFINITY, *p));
                                    if d < e.0 {
                                        *e = (d, *p);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        for ((i, j), (nearest, at)) in nearest_of {
            let (a, b) = (&lines[i], &lines[j]);
            let near = w
                .cables
                .get(&a.0)
                .map_or(String::new(), |c| near_point(c, &w, at));
            {
                found.push(Trouble {
                    pose: n,
                    cable: a.0.clone(),
                    // (Closer than half their radii together: one runs through the
                    // other. Closer than three quarters: pressed hard into it.)
                    kind: if nearest < (a.2 + b.2) * 0.5 {
                        "through a cable"
                    } else {
                        "pressed into a cable"
                    }
                    .into(),
                    with: format!("{}, {near}", b.0),
                    how: nearest,
                });
            }
        }
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for t in &found {
            *kinds.entry(t.kind.as_str()).or_default() += 1;
        }
        eprintln!(
            "pose {n}: {kinds:?}, {:.1} s",
            started.elapsed().as_secs_f64()
        );
        if found.is_empty() {
            clean += 1;
        }
        troubles.extend(found);
    }
    // What was found, by kind and cable: in how many poses, the worst.
    let mut by: BTreeMap<(String, String, String), (usize, f64)> = BTreeMap::new();
    for t in &troubles {
        let e = by
            .entry((t.kind.clone(), t.cable.clone(), t.with.clone()))
            .or_insert((
                0,
                if t.kind == "pulled tight" || t.kind == "through a solid" {
                    0.0
                } else {
                    f64::INFINITY
                },
            ));
        e.0 += 1;
        e.1 = if t.kind == "pulled tight" || t.kind == "through a solid" {
            e.1.max(t.how)
        } else {
            e.1.min(t.how)
        };
    }
    let mut rows: Vec<_> = by.into_iter().collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.1.0));
    for ((kind, cable, with), (poses_hit, worst)) in &rows {
        println!(
            "{kind:<16} {cable:<22} {with:<28} in {poses_hit:>3} of {} poses, worst {worst:.1}",
            poses.len()
        );
    }
    println!(
        "{clean} of {} poses clean; {:.1} s",
        poses.len(),
        started.elapsed().as_secs_f64()
    );
    if let Some(out) = report {
        let json = serde_json::json!({
            "poses": poses,
            "clean": clean,
            "troubles": troubles.iter().map(|t| serde_json::json!({
                "pose": t.pose, "cable": t.cable, "kind": t.kind, "with": t.with, "how": t.how,
            })).collect::<Vec<_>>(),
        });
        std::fs::write(out, serde_json::to_string_pretty(&json)?)?;
    }
    Ok(())
}
