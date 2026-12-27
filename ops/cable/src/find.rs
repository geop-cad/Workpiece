//! The way of a cable found by itself: from port to port round the parts
//! of the assembly (and the cables that lie there already), bent no
//! tighter than it may be, by as few points as do.
//!
//! First a way is looked for from cell to cell of a grid over the
//! assembly, clear of what is solid, that turns little; then points of it
//! are given to the cable one by one — whichever helps the most of how
//! the cable then lies — until it lies clear, and they are moved about
//! and taken away again as long as it lies the better for it.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use workpiece_core::math::Point3;
use workpiece_core::world::Cable;
use workpiece_core::world::cable::{CablePoint, Passing, Spans, Through, across};
use workpiece_core::{Pose, World};

use crate::through::{Body, GIVES, bodies, fine, pressed};

/// How many points a way found has, at most.
const MOST: usize = 14;

/// The directions from a cell of the grid to those about it.
fn around() -> Vec<([i32; 3], Point3)> {
    let mut out = Vec::new();
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                if (x, y, z) != (0, 0, 0) {
                    let way = Point3::new(f64::from(x), f64::from(y), f64::from(z));
                    out.push(([x, y, z], way));
                }
            }
        }
    }
    out
}

/// Of the cells `COARSE` wide, the bodies whose surface goes through each,
/// with the triangles there.
type Skins = HashMap<[i32; 3], Vec<(u16, Vec<[Point3; 3]>)>>;

/// What is known of a cell: the bodies that are all of it, and of those
/// whose surface goes through it, which of its small cubes are solid.
struct Block {
    all_of: Vec<u16>,
    part_of: Vec<(u16, Vec<Cube>)>,
}

/// What a small cube is of a body.
#[derive(Clone, Copy, PartialEq)]
enum Cube {
    Open,
    Solid,
    /// The body's surface goes through it: to be asked for by itself.
    Surface,
    /// Not looked at yet.
    Unknown,
}

/// What is solid where, asked of each small cube once.
struct Solid<'a> {
    there: &'a [Body],
    holders: Vec<workpiece_boolean::Holder<'a>>,
    /// The parts the cable is plugged into, and from where to where its
    /// connector is in them.
    own: [(Option<String>, Point3, f64); 2],
    known: RefCell<HashMap<[i32; 3], Block>>,
    /// The bodies whose surface goes through a cell `COARSE` wide, each with
    /// what of it does: in any other, a body is all of the cell or none.
    skins: Skins,
    /// The other cables, by cells `CELL` wide: points of each, and how
    /// thick it is.
    cables: HashMap<[i32; 3], Vec<(Point3, f64)>>,
}

const CELL: f64 = 12.0;

/// How far past its plug a wire may lie in the one plugged
/// in beside it, in millimetres.
pub(crate) const PINS: f64 = 6.0;

/// How fine what is solid is told, in millimetres.
const FINE: f64 = 0.6;

/// How many small cubes a cell of [`Skins`] is wide, and how wide that is.
const CUBES: i32 = 8;
const COARSE: f64 = FINE * CUBES as f64;

/// How far a surface may be from the triangles it is drawn of.
const SAG: f64 = 0.2;

/// Goes through `triangles` in pieces no larger than `size`: the box about
/// a large one is mostly not it.
fn in_pieces(triangles: &[[Point3; 3]], size: f64, piece: &mut dyn FnMut([Point3; 3])) {
    let mut open = triangles.to_vec();
    while let Some([a, b, c]) = open.pop() {
        let sides = [a.distance(b), b.distance(c), c.distance(a)];
        let longest = sides.iter().copied().fold(0.0, f64::max);
        if longest <= size {
            piece([a, b, c]);
        } else if longest == sides[0] {
            let m = (a + b) / 2.0;
            open.extend([[a, m, c], [m, b, c]]);
        } else if longest == sides[1] {
            let m = (b + c) / 2.0;
            open.extend([[a, b, m], [a, m, c]]);
        } else {
            let m = (c + a) / 2.0;
            open.extend([[a, b, m], [m, b, c]]);
        }
    }
}

/// The cells `size` wide that the box about `piece`, `more` larger all
/// round, is in.
fn cells([a, b, c]: [Point3; 3], more: f64, size: f64) -> impl Iterator<Item = [i32; 3]> {
    let lo = cell(a.min(b).min(c) - more, size);
    let hi = cell(a.max(b).max(c) + more, size);
    (lo[0]..=hi[0]).flat_map(move |x| {
        (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z]))
    })
}

/// The cells that the surfaces of `there` go through, each with whose. (Of
/// a body whose surface is not known: anywhere about it, by no triangles.)
fn skins(there: &[Body]) -> Skins {
    let mut out = Skins::new();
    for (k, body) in there.iter().enumerate() {
        let Ok(k) = u16::try_from(k) else { break };
        let Some(skin) = &body.skin else {
            let (lo, hi) = body.placed_box();
            for key in cells([lo, hi, hi], 0.0, COARSE) {
                out.entry(key).or_default().push((k, Vec::new()));
            }
            continue;
        };
        in_pieces(skin, COARSE, &mut |piece| {
            for key in cells(piece, SAG, COARSE) {
                let of = out.entry(key).or_default();
                match of.last_mut() {
                    Some((last, pieces)) if *last == k => pieces.push(piece),
                    _ => of.push((k, vec![piece])),
                }
            }
        });
    }
    out
}

/// The middle of the cell `key` of those `size` wide.
fn middle(key: [i32; 3], size: f64) -> Point3 {
    let [x, y, z] = key.map(|c| (f64::from(c) + 0.5) * size);
    Point3::new(x, y, z)
}

/// Where the small cube `at` of a cell (from 0 each way) is among all of
/// it; `None` past it.
fn index(at: [i32; 3]) -> Option<usize> {
    let within = at.iter().all(|c| (0..CUBES).contains(c));
    within.then(|| ((at[0] * CUBES + at[1]) * CUBES + at[2]) as usize)
}

fn cell(p: Point3, size: f64) -> [i32; 3] {
    [p.x, p.y, p.z].map(|c| (c / size).floor() as i32)
}

impl Solid<'_> {
    /// Whether the body `k` is at `p`.
    fn has(&self, k: u16, p: Point3) -> bool {
        let k = usize::from(k);
        self.there[k].has(&self.holders[k], p)
    }

    /// What there is in the cell `key`.
    fn block(&self, key: [i32; 3]) -> Block {
        let none = Vec::new();
        let near = self.skins.get(&key).unwrap_or(&none);
        let p = middle(key, COARSE);
        let all = 0..u16::try_from(self.there.len()).unwrap_or(u16::MAX);
        let far = all.filter(|k| near.iter().all(|(n, _)| n != k));
        let first = key.map(|c| c * CUBES);
        let part_of = near.iter().map(|(k, pieces)| {
            let mut cubes = vec![Cube::Unknown; (CUBES * CUBES * CUBES) as usize];
            in_pieces(pieces, FINE, &mut |piece| {
                for at in cells(piece, 0.0, FINE) {
                    if let Some(i) = index([0, 1, 2].map(|d| at[d] - first[d])) {
                        cubes[i] = Cube::Surface;
                    }
                }
            });
            if pieces.is_empty() {
                cubes.fill(Cube::Surface);
            }
            // (Those the surface is not between are the same: one of them
            // is asked for all.)
            for (i, at) in cells([Point3::ZERO; 3], COARSE / 2.0, FINE)
                .map(|at| at.map(|c| c + CUBES / 2))
                .filter_map(|at| Some((index(at)?, at)))
            {
                if cubes[i] != Cube::Unknown {
                    continue;
                }
                let here = middle([0, 1, 2].map(|d| first[d] + at[d]), FINE);
                let is = match self.has(*k, here) {
                    true => Cube::Solid,
                    false => Cube::Open,
                };
                let mut open = vec![at];
                cubes[i] = is;
                while let Some(at) = open.pop() {
                    for d in 0..3 {
                        for by in [-1, 1] {
                            let mut next = at;
                            next[d] += by;
                            if let Some(j) = index(next).filter(|j| cubes[*j] == Cube::Unknown) {
                                cubes[j] = is;
                                open.push(next);
                            }
                        }
                    }
                }
            }
            (*k, cubes)
        });
        Block {
            all_of: far.filter(|k| self.has(*k, p)).collect(),
            part_of: part_of.collect(),
        }
    }

    /// The body that the small cube `p` is in is of, of those that `counts`.
    fn body_at(&self, p: Point3, counts: &dyn Fn(u16) -> bool) -> Option<u16> {
        let (coarse, fine) = (cell(p, COARSE), cell(p, FINE));
        let mut known = self.known.borrow_mut();
        let block = known.entry(coarse).or_insert_with(|| self.block(coarse));
        let whole = block.all_of.iter().copied().find(|k| counts(*k));
        if whole.is_some() || block.part_of.is_empty() {
            return whole;
        }
        let i = index([0, 1, 2].map(|d| fine[d] - coarse[d] * CUBES))?;
        let mut parts = block.part_of.iter_mut();
        parts.find_map(|(k, cubes)| {
            if cubes[i] == Cube::Surface {
                cubes[i] = match self.has(*k, middle(fine, FINE)) {
                    true => Cube::Solid,
                    false => Cube::Open,
                };
            }
            (cubes[i] == Cube::Solid && counts(*k)).then_some(*k)
        })
    }

    /// Whether the small cube `p` is in is solid.
    fn at(&self, p: Point3) -> bool {
        let off = self.own.each_ref().map(|(_, at, _)| p.distance(*at));
        self.at_off(p, off)
    }

    /// The same, of a cable that is `off` from its two ends there, along
    /// it: one that comes back into the part it is plugged into is in it.
    fn at_off(&self, p: Point3, off: [f64; 2]) -> bool {
        self.body_at(p, &|k| self.counts(k, off)).is_some()
    }

    /// Whether the body `k` is in the way `off` from the two ends: not
    /// where the cable is plugged into it.
    fn counts(&self, k: u16, off: [f64; 2]) -> bool {
        let part = &self.there[usize::from(k)].part;
        let mut ends = self.own.iter().zip(off);
        !ends.any(|((own, _, reach), off)| own.as_ref() == Some(part) && off <= *reach)
    }

    /// The part whose material the small cube `p` is in is, if there is
    /// one, of a cable that is `off` from its two ends there.
    fn part_at(&self, p: Point3, off: [f64; 2]) -> Option<&str> {
        let k = self.body_at(p, &|k| self.counts(k, off))?;
        Some(&self.there[usize::from(k)].part)
    }

    /// Whether a ball of `radius` about `p` meets what is solid.
    fn meets(&self, p: Point3, radius: f64) -> bool {
        const D: f64 = 0.577;
        self.at(p)
            || [Point3::X, Point3::Y, Point3::Z]
                .iter()
                .any(|d| self.at(p + *d * radius) || self.at(p - *d * radius))
            || (0..8).any(|k| {
                let sign = |bit: i32| if k & bit == 0 { D } else { -D };
                self.at(p + Point3::new(sign(1), sign(2), sign(4)) * radius)
            })
    }

    /// Whether a cable `diameter` thick whose middle is at `p` lies in
    /// another: more than against it, by `share` of what they are thick.
    /// (Not where it is plugged in: the pins there are as near as they are.)
    fn in_cable(&self, p: Point3, diameter: f64, share: f64) -> bool {
        if self
            .own
            .iter()
            .any(|(_, at, reach)| p.distance(*at) <= reach + PINS)
        {
            return false;
        }
        let [x, y, z] = cell(p, CELL);
        (-1..=1).any(|i| {
            (-1..=1).any(|j| {
                (-1..=1).any(|k| {
                    self.cables
                        .get(&[x + i, y + j, z + k])
                        .is_some_and(|there| {
                            there
                                .iter()
                                .any(|(q, thick)| p.distance(*q) < (diameter + thick) / 2.0 * share)
                        })
                })
            })
        })
    }
}

/// A place of the search: the least it can cost, what it has cost, where
/// it is and which way it came.
struct Open {
    least: f64,
    cost: f64,
    at: ([i32; 3], usize),
}

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Open {
    // (The least first; told apart by where they are, so that the same
    // way is found every time.)
    fn cmp(&self, other: &Self) -> Ordering {
        let by_least = other.least.total_cmp(&self.least);
        by_least.then_with(|| other.at.cmp(&self.at))
    }
}

/// From where to where a cable is to find its way, and how it leaves and
/// comes in.
struct Ends {
    a: Point3,
    ta: Point3,
    b: Point3,
    tb: Point3,
}

/// The shortest way that turns little from cell to cell of a grid of
/// cells `size` wide, clear of what is solid; `None` where there is none.
fn on_grid(
    solid: &Solid<'_>,
    ends: &Ends,
    (diameter, bend): (f64, f64),
    size: f64,
    (lo, hi): (Point3, Point3),
    wanted: &dyn Fn() -> bool,
) -> Option<Vec<Point3>> {
    let ways = around();
    let place = |c: [i32; 3]| {
        let [x, y, z] = c.map(|c| (f64::from(c) + 0.5) * size);
        Point3::new(x, y, z)
    };
    let nearest = |way: Point3| {
        (0..ways.len()).max_by(|a, b| {
            let along = |k: &usize| ways[*k].1.normalize().dot(way);
            along(a).total_cmp(&along(b))
        })
    };
    let (start, goal) = (cell(ends.a, size), cell(ends.b, size));
    let first = nearest(ends.ta)?;
    // (How it is in a cell: none, clear, or clear but close to something.)
    let mut cells: HashMap<[i32; 3], Option<f64>> = HashMap::new();
    let radius = diameter / 2.0;
    let near = |p: Point3| p.distance(ends.a).min(p.distance(ends.b)) < size;
    let mut dear = |c: [i32; 3]| {
        *cells.entry(c).or_insert_with(|| {
            let p = place(c);
            if near(p) {
                return Some(1.5);
            }
            if p.cmplt(lo).any()
                || p.cmpgt(hi).any()
                || solid.meets(p, radius)
                || solid.in_cable(p, diameter, 0.9)
            {
                return None;
            }
            Some(if solid.meets(p, radius + 2.0) {
                1.5
            } else {
                1.0
            })
        })
    };
    let turn = |a: Point3, b: Point3| {
        let c = a.normalize().dot(b.normalize());
        (c > -0.01).then_some(bend * (1.0 - c) * 1.2)
    };
    /// A place of the grid, and the way it was come to by.
    type At = ([i32; 3], usize);
    let mut best: HashMap<At, (f64, Option<At>)> = HashMap::new();
    let mut open = BinaryHeap::new();
    best.insert((start, first), (0.0, None));
    open.push(Open {
        least: 0.0,
        cost: 0.0,
        at: (start, first),
    });
    let mut looked = 0;
    while let Some(Open { cost, at, .. }) = open.pop() {
        if best.get(&at).is_some_and(|b| b.0 < cost) {
            continue;
        }
        looked += 1;
        if looked > 1_500_000 || looked % 4096 == 0 && !wanted() {
            return None;
        }
        let (c, came) = at;
        if c == goal {
            let mut line = Vec::new();
            let mut here = Some(at);
            while let Some(h) = here {
                line.push(place(h.0));
                here = best.get(&h).and_then(|b| b.1);
            }
            line.reverse();
            return Some(line);
        }
        for (k, (by, way)) in ways.iter().enumerate() {
            let Some(turned) = turn(ways[came].1, *way) else {
                continue;
            };
            let next = [c[0] + by[0], c[1] + by[1], c[2] + by[2]];
            let Some(dear) = dear(next) else { continue };
            let mut cost = cost + way.length() * size * dear + turned;
            if next == goal {
                match turn(*way, ends.tb) {
                    Some(turned) => cost += turned,
                    None => continue,
                }
            }
            let to = (next, k);
            if best.get(&to).is_none_or(|b| cost < b.0 - 1e-9) {
                best.insert(to, (cost, Some(at)));
                open.push(Open {
                    least: cost + place(next).distance(place(goal)) * 1.1,
                    cost,
                    at: to,
                });
            }
        }
    }
    None
}

/// What the points of a way are looked for from: its corners, the best
/// there are so far, or none.
#[derive(Clone, Copy)]
enum From {
    /// With what the way is told by them to, in cells.
    Corners(f64),
    Best,
    Nothing,
}

/// How a cable lies that goes by some points: how bad that is, and
/// whether it is in nothing and bends no tighter than it may.
#[derive(Clone, Copy, PartialEq)]
struct Lies {
    bad: f64,
    clear: bool,
}

/// The points in the open that lead `cable` — as it goes from port to
/// port of `world`, by none — round the parts and the other cables: none
/// where it lies clear by itself. Fails where no way is found.
pub fn find(world: &World, cable: &Cable, name: &str) -> anyhow::Result<Vec<Point3>> {
    find_while(world, cable, name, &|| true)
}

/// The same, given up once it is no longer `wanted`.
pub(crate) fn find_while(
    world: &World,
    cable: &Cable,
    name: &str,
    wanted: &dyn Fn() -> bool,
) -> anyhow::Result<Vec<Point3>> {
    let mut why = None;
    // (The small cubes a way is looked for by are told coarsely, and a gap
    // it only just goes through is shut by them if it is kept well off what
    // is solid: nearer then. Whether it is in anything is told by the bodies
    // themselves each time.)
    for off in [0.2, 0.0, -0.2] {
        match found_off(world, cable, name, off, wanted)? {
            Ok(way) => return Ok(way),
            Err(tight) => why = why.or(Some(tight)),
        }
    }
    Err(why.unwrap_or_else(|| anyhow::anyhow!("no way was found")))
}

/// The points of a way that keeps `off` what is solid, as the small cubes
/// tell it; or, where the best there is does not lie clear, why not.
fn found_off(
    world: &World,
    cable: &Cable,
    name: &str,
    off: f64,
    wanted: &dyn Fn() -> bool,
) -> anyhow::Result<Result<Vec<Point3>, anyhow::Error>> {
    let (world, mut cable) = (&settled(world), cable.clone());
    let (Some(from), Some(to)) = (cable.points.first().cloned(), cable.points.last().cloned())
    else {
        anyhow::bail!("it goes from nowhere to nowhere");
    };
    cable.points = vec![from.clone(), to.clone()];
    cable.lengths = Vec::new();
    let Some([start, end]) = cable
        .points_in(world)
        .and_then(|p| <[Passing; 2]>::try_from(p).ok())
    else {
        anyhow::bail!("a part it goes to is not placed");
    };
    let mut there = Vec::new();
    bodies(world, "", Pose::IDENTITY, &mut there);
    let (mut lo, mut hi) = (start.at.min(end.at), start.at.max(end.at));
    for body in &there {
        let (l, h) = body.placed_box();
        (lo, hi) = (lo.min(l), hi.max(h));
    }
    let room = Point3::splat(cable.bend_radius * 2.0 + cable.diameter);
    let (lo, hi) = (lo - room, hi + room);
    let mut cables: HashMap<[i32; 3], Vec<(Point3, f64)>> = HashMap::new();
    for (_, other) in world.cables.iter().filter(|(n, _)| *n != name) {
        let Some(laid) = other.laid(world) else {
            continue;
        };
        for (p, _) in fine(&laid.line, 1.5) {
            let key = cell(p, CELL);
            cables.entry(key).or_default().push((p, other.diameter));
        }
    }
    let of = |p: &CablePoint| matches!(p.through, Through::Port(_)).then(|| p.instance.join("/"));
    let own = [(&from, &start, 0), (&to, &end, 1)]
        .map(|(point, passing, k)| (of(point), passing.at, cable.plugged(k)));
    let solid = Solid {
        holders: there.iter().map(Body::holder).collect(),
        there: &there,
        own,
        known: RefCell::default(),
        skins: skins(&there),
        cables,
    };
    let (ta, tb) = (
        start.along.unwrap_or(Point3::Z).normalize_or(Point3::Z),
        -end.along.unwrap_or(Point3::Z).normalize_or(Point3::Z),
    );
    let ends = Ends {
        a: start.at + ta * start.lead,
        ta,
        b: end.at - tb * end.lead,
        tb,
    };
    let reach = cable.reach();
    // (As short as it goes while a way is looked for, which is told much
    // quicker; as long as it will be cut once there is one.)
    let slack = std::cell::Cell::new(0.0);
    let kept = RefCell::new(Spans::default());
    // How far from what is solid it is kept, over what it may be pressed in.
    let margin = std::cell::Cell::new(off);
    // How it lies by `via`.
    let lay = |via: &[Point3]| {
        let mut passing = vec![start];
        passing.extend(via.iter().map(|at| Passing {
            at: *at,
            along: None,
            lead: 0.0,
            normal: None,
        }));
        passing.push(end);
        let mut tried = cable.clone();
        let open = |at: Point3| CablePoint {
            instance: Vec::new(),
            at,
            through: Through::Surface {
                normal: Point3::ZERO,
            },
            pins: Vec::new(),
        };
        tried.points = std::iter::once(from.clone())
            .chain(via.iter().map(|at| open(*at)))
            .chain([to.clone()])
            .collect();
        let mut kept = kept.borrow_mut();
        if slack.get() > 0.0 {
            tried.lengths = tried.lengths_keeping(&passing, slack.get(), &mut kept);
        }
        tried.laid_keeping(&passing, &mut kept)
    };
    // (Left where it is as bad as `most`: how much worse is not asked.)
    let lies_within = |via: &[(f64, Point3)], most: f64| -> Lies {
        if !wanted() {
            // (Whatever is still tried is over at once.)
            return Lies {
                bad: f64::INFINITY,
                clear: false,
            };
        }
        let laid = lay(&via.iter().map(|v| v.1).collect::<Vec<_>>());
        let tight: f64 = laid
            .too_tight
            .iter()
            .map(|range| {
                let part = &laid.line[range.start..range.end.min(laid.line.len())];
                part.windows(2)
                    .map(|w| w[0].distance(w[1]))
                    .sum::<f64>()
                    .max(1.0)
            })
            .sum();
        let sharper = (cable.bend_radius / laid.tightest.max(0.1) - 1.0).max(0.0);
        let bends = tight * 8.0
            + if tight > 0.0 { sharper * 60.0 } else { 0.0 }
            + laid.length
            + via.len() as f64 * 6.0;
        let (mut through, mut close) = (0.0, 0.0);
        let bad = |through: f64, close: f64| through * 40.0 + close * 0.7 + bends;
        let (points, along): (Vec<Point3>, Vec<f64>) = fine(&laid.line, 1.5).into_iter().unzip();
        let length = along.last().copied().unwrap_or(0.0);
        let (pressed_in, about) = (
            pressed(&cable, margin.get() - GIVES),
            pressed(&cable, margin.get() + 0.5),
        );
        for ((p, along), [u, v]) in points.iter().zip(&along).zip(across(&points)) {
            if bad(through, close) >= most {
                break;
            }
            let off = [*along, length - along];
            let meets = |outline: &[[f64; 2]]| {
                solid.at_off(*p, off)
                    || outline
                        .iter()
                        .any(|[a, b]| solid.at_off(*p + u * *a + v * *b, off))
            };
            if meets(&pressed_in) || solid.in_cable(*p, cable.diameter, 0.6) {
                through += 1.5;
            } else if meets(&about) || solid.in_cable(*p, cable.diameter, 0.95) {
                close += 1.5;
            }
        }
        Lies {
            bad: bad(through, close),
            clear: through == 0.0 && tight == 0.0,
        }
    };
    let lies = |via: &[(f64, Point3)]| lies_within(via, f64::INFINITY);
    // Whether it is in nothing by `via` as [`crate::through`] tells it: by the
    // bodies themselves, not the small cubes a way is looked for by.
    let truly = |via: &[(f64, Point3)]| {
        let laid = lay(&via.iter().map(|v| v.1).collect::<Vec<_>>());
        let (points, along): (Vec<Point3>, Vec<f64>) = fine(&laid.line, 1.0).into_iter().unzip();
        let length = along.last().copied().unwrap_or(0.0);
        let outline = pressed(&cable, -GIVES);
        let mut all = points.iter().zip(&along).zip(across(&points));
        !all.any(|((p, along), [u, v])| {
            let off = [*along, length - along];
            (0..there.len() as u16).any(|k| {
                let has = |p: Point3| solid.has(k, p);
                solid.counts(k, off)
                    && (has(*p) || outline.iter().any(|[a, b]| has(*p + u * *a + v * *b)))
            })
        })
    };
    // What it runs through first by `via`, and where.
    let blocked = |via: &[Point3]| {
        let laid = lay(via);
        let (points, along): (Vec<Point3>, Vec<f64>) = fine(&laid.line, 1.5).into_iter().unzip();
        let length = along.last().copied().unwrap_or(0.0);
        let outline = pressed(&cable, margin.get() - GIVES);
        let mut all = points.iter().zip(&along).zip(across(&points));
        all.find_map(|((p, along), [u, v])| {
            let to_ends = [*along, length - along];
            let round = outline.iter().map(|[a, b]| u * *a + v * *b);
            let mut round = std::iter::once(Point3::ZERO).chain(round);
            let hit = round.find(|off| solid.at_off(*p + *off, to_ends));
            let what = match hit {
                Some(off) => solid.part_at(*p + off, to_ends)?.to_owned(),
                None if solid.in_cable(*p, cable.diameter, 0.6) => "another wire".to_owned(),
                None => return None,
            };
            Some((what, *p))
        })
    };
    let mut via: Vec<(f64, Point3)> = Vec::new();
    let mut now = lies(&via);
    if now.clear {
        slack.set(cable.slack);
        if lies(&via).clear && truly(&via) {
            return Ok(Ok(Vec::new()));
        }
        slack.set(0.0);
        now.clear = false;
    }
    let start_as = now;
    // (Not right where it is plugged in: it could not bend to there.)
    let roomy = |p: Point3| {
        let off = cable.bend_radius * 0.8;
        p.distance(ends.a) > off && p.distance(ends.b) > off
    };
    let size = (cable.diameter * 0.7).clamp(2.0, 4.0);
    let measures = (reach[0] + reach[1], cable.bend_radius);
    let mut best = (Vec::new(), now);
    let mut any = false;
    // What each try came to: gone over once more if none is clear.
    let mut tries: Vec<(Vec<(f64, Point3)>, Lies)> = Vec::new();
    // (A finer grid finds other ways, and narrower ones.)
    for size in [size, (size * 0.7).max(1.6)] {
        if best.1.clear {
            break;
        }
        let Some(way) = on_grid(&solid, &ends, measures, size, (lo, hi), wanted) else {
            continue;
        };
        any = true;
        let line = fine(&way, size);
        let whole = line.last().map_or(1.0, |p| p.1).max(1.0);
        // The way's own corners first; then, where that does not do, points of
        // it one by one: that which helps most.
        for from in [
            From::Corners(1.2),
            From::Corners(0.7),
            From::Best,
            From::Nothing,
        ] {
            if best.1.clear {
                break;
            }
            (via, now) = match from {
                From::Corners(off) => {
                    let mut via = simplified(&line, size * off);
                    via.retain(|v| roomy(v.1));
                    let mut now = lies(&via);
                    settle(&mut via, &mut now, &[12.0, 6.0, 2.5, 1.0], &lies_within);
                    tries.push((via.clone(), now));
                    if now.bad < best.1.bad {
                        best = (via, now);
                    }
                    continue;
                }
                From::Best => best.clone(),
                From::Nothing => (Vec::new(), start_as),
            };
            let mut in_vain = 0;
            while !now.clear && via.len() < MOST && in_vain < 2 {
                let n = ((whole / 8.0) as usize).clamp(6, 28);
                let tried = (1..n).filter_map(|k| {
                    let s = whole * k as f64 / n as f64;
                    let p = line.iter().find(|p| p.1 >= s)?;
                    let near = |v: &(f64, Point3)| v.1.distance(p.0) < cable.diameter;
                    if !roomy(p.0) || via.iter().any(near) {
                        return None;
                    }
                    let mut with = via.clone();
                    with.push((p.1, p.0));
                    with.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let lies = lies(&with);
                    Some((with, lies))
                });
                let Some((with, then)) = tried.min_by(|a, b| a.1.bad.total_cmp(&b.1.bad)) else {
                    break;
                };
                (via, now) = (with, then);
                settle(&mut via, &mut now, &[6.0, 2.5, 1.0], &lies_within);
                in_vain += 1;
                if now.bad < best.1.bad {
                    (best, in_vain) = ((via.clone(), now), 0);
                }
            }
            tries.push((via, now));
        }
    }
    // As near as that a hair makes the difference: the likeliest first.
    if !best.1.clear {
        tries.push(best.clone());
        tries.sort_by(|a, b| a.1.bad.total_cmp(&b.1.bad));
        for (mut via, mut now) in tries {
            settle(&mut via, &mut now, &[3.0, 1.0, 0.3, 0.1], &lies_within);
            if now.bad < best.1.bad {
                best = (via, now);
            }
            if best.1.clear {
                break;
            }
        }
    }
    anyhow::ensure!(wanted(), "it is not looked for any more");
    anyhow::ensure!(
        any,
        "there is no way {:.1} wide from one end to the other: make an opening for it",
        cable.diameter
    );
    (via, now) = best;
    // Fewer do as well, or better.
    let mut k = 0;
    while k < via.len() {
        let mut without = via.clone();
        without.remove(k);
        let mut then = lies(&without);
        if !then.clear {
            settle(&mut without, &mut then, &[5.0, 2.0], &lies_within);
        }
        if then.clear && (then.bad < now.bad || !now.clear) {
            (via, now, k) = (without, then, 0);
        } else {
            k += 1;
        }
    }
    settle(&mut via, &mut now, &[4.0, 1.5, 0.5], &lies_within);
    if cable.slack > 0.0 {
        slack.set(cable.slack);
        now = lies(&via);
        if !now.clear {
            settle(&mut via, &mut now, &[4.0, 1.5, 0.5], &lies_within);
        }
    }
    // (Farther off, where the cubes were too coarse to tell.)
    for more in [0.3, 0.7] {
        if !now.clear || truly(&via) {
            break;
        }
        margin.set(off + more);
        now = lies(&via);
        settle(&mut via, &mut now, &[4.0, 1.5, 0.5, 0.2], &lies_within);
    }
    now.clear &= truly(&via);
    if !now.clear {
        let points: Vec<Point3> = via.iter().map(|v| v.1).collect();
        let sharp = || {
            let laid = lay(&points);
            let k = laid.too_tight.first()?.start;
            let p = laid.line.get(k)?;
            Some(format!(
                " (the best there is bends to {:.1} at [{:.0}, {:.0}, {:.0}])",
                laid.tightest, p.x, p.y, p.z
            ))
        };
        let worst = blocked(&points).map_or_else(
            || sharp().unwrap_or_default(),
            |(what, p)| {
                format!(
                    " (the best there is runs through {what} at [{:.0}, {:.0}, {:.0}])",
                    p.x, p.y, p.z
                )
            },
        );
        return Ok(Err(anyhow::anyhow!(
            "no way was found that lies clear and bends no tighter than {:.1}{worst}: make more room \
             for it, or take a thinner wire",
            cable.bend_radius
        )));
    }
    // (To a tenth, or finer, where it lies as well so.)
    let rounded = |to: f64| -> Vec<(f64, Point3)> {
        let all = via.iter();
        all.map(|(s, p)| (*s, (*p * to).round() / to)).collect()
    };
    let via = [10.0, 100.0, 1000.0]
        .into_iter()
        .map(&rounded)
        .find(|via| lies(via).clear && truly(via))
        .unwrap_or(via);
    Ok(Ok(via.into_iter().map(|(_, p)| p).collect()))
}

/// `world` with its parts where they stand to a millionth of a millimetre,
/// and its cables as long. Mates leave a part a hair off, another each time
/// it is put in; a wall that is just as far as the wire needs would be in
/// the way one time and not the next, and the way found another.
fn settled(world: &World) -> World {
    let mut world = world.clone();
    let to = |v: f64, by: f64| (v * by).round() / by;
    for instance in world.instances.values_mut() {
        let (at, mut turned) = (instance.pose.translation(), instance.pose.rotation());
        for part in [&mut turned.x, &mut turned.y, &mut turned.z, &mut turned.w] {
            *part = to(*part, 1e8);
        }
        let turned = turned.normalize();
        let at = Point3::new(to(at.x, 1e6), to(at.y, 1e6), to(at.z, 1e6));
        instance.pose = Pose::from_rotation_translation(turned, at);
    }
    for cable in world.cables.values_mut() {
        for length in &mut cable.lengths {
            *length = to(*length, 1e6);
        }
    }
    world
}

/// The corners of `line` (each point with how far along it is), but its
/// ends: those without which it would be off by more than `off`.
fn simplified(line: &[(Point3, f64)], off: f64) -> Vec<(f64, Point3)> {
    let mut out = Vec::new();
    let mut open = vec![(0, line.len().saturating_sub(1))];
    while let Some((a, b)) = open.pop() {
        if b <= a + 1 {
            continue;
        }
        let (p, q) = (line[a].0, line[b].0);
        let way = (q - p).normalize_or_zero();
        let from = |k: usize| {
            (line[k].0 - p)
                .reject_from(if way == Point3::ZERO { Point3::X } else { way })
                .length()
        };
        let far = (a + 1..b).max_by(|x, y| from(*x).total_cmp(&from(*y)));
        if let Some(k) = far.filter(|k| from(*k) > off) {
            out.push((line[k].1, line[k].0));
            open.extend([(a, k), (k, b)]);
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Moves the points `via` about by `steps`, as long as the cable lies the
/// better for it.
#[allow(clippy::type_complexity)]
fn settle(
    via: &mut [(f64, Point3)],
    now: &mut Lies,
    steps: &[f64],
    lies: &dyn Fn(&[(f64, Point3)], f64) -> Lies,
) {
    let ways: Vec<Point3> = around()
        .into_iter()
        .map(|(_, way)| way.normalize())
        .collect();
    for step in steps {
        for _ in 0..8 {
            let mut moved = false;
            for k in 0..via.len() {
                for way in &ways {
                    let was = via[k].1;
                    via[k].1 = was + *way * *step;
                    let then = lies(via, now.bad);
                    if then.bad < now.bad - 1e-6 {
                        *now = then;
                        moved = true;
                    } else {
                        via[k].1 = was;
                    }
                }
            }
            if !moved {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use workpiece_core::world::Instance;

    #[test]
    fn parts_a_hair_off_stand_where_they_stood_for_a_way_that_is_looked_for() {
        let placed = |hair: f64| {
            let turned = workpiece_core::math::rotation(Point3::Z, 0.7 + hair);
            let at = Point3::new(25.5 - hair, hair, 51.8 + hair);
            let mut world = World::new();
            world.instances.insert(
                "servo".into(),
                Instance {
                    pose: Pose::from_rotation_translation(turned, at),
                    world: Default::default(),
                    fixed: true,
                    assembling: Default::default(),
                },
            );
            settled(&world).instances["servo"].pose
        };
        let is = placed(0.0);
        assert!(is.translation().distance(Point3::new(25.5, 0.0, 51.8)) < 1e-9);
        for hair in [1e-12, -1e-10, 5e-10, -1e-9] {
            assert_eq!(placed(hair), is, "{hair}");
        }
        // (More than that is another place.)
        assert_ne!(placed(1e-4), is);
    }
}
