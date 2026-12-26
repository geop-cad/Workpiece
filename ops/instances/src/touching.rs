//! How a placed part would be mated where it stands: the faces it lies on,
//! the holes and shafts it is in line with, and, where nothing of that
//! holds it, how far it is off what is next to it. Classic mates, as a
//! person would pick them one after the other.

use workpiece_core::math::Point3;
use workpiece_core::world::{JointKind, World};
use workpiece_core::{Axis, Pose, Source};

use crate::Anchor;
use crate::connector::{self, EdgeAt, Extent, Snap};
use crate::placing::Mating;
use crate::relating::Relating;

/// How near two things have to be to be one, in the unit of the part.
const NEAR: f64 = 1e-4;
/// How near two things are that are said to meet, for a mate to bring them
/// together: the last joint of a linkage, whose links are a hair out.
const MEETS: f64 = 0.05;
/// How near two directions have to be to be one.
const ALONG: f64 = 1e-6;

/// The mates that hold a part where it stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Touching {
    /// The mates, those that hold most first.
    pub mates: Vec<Mating>,
    /// In how many ways it can still move, held by them.
    pub free: usize,
}

/// A face something can be mated by, where it is in the assembly.
struct Face {
    /// The placed part it is in, from the assembly down.
    path: Vec<String>,
    name: String,
    frame: Pose,
    extent: Extent,
}

/// What is asked of a placed part: given it, the way to it from the assembly
/// down, and where it is there.
type Each<'a, T> = &'a dyn Fn(&World, &[String], Pose) -> Vec<T>;

/// What `each` tells of the placed part `name` of `world` and of those in
/// it: given the part, the way to it from the assembly down and its pose
/// there.
fn through<T>(world: &World, name: &str, each: Each<T>) -> Vec<T> {
    fn walk<T>(within: &World, at: Pose, path: &[String], each: Each<T>, out: &mut Vec<T>) {
        out.extend(each(within, path, at));
        for (name, instance) in &within.instances {
            let mut path = path.to_vec();
            path.push(name.clone());
            walk(&instance.world, at * instance.pose, &path, each, out);
        }
    }
    let mut out = Vec::new();
    let there = crate::flexible::standing(world, name);
    if let Some(((pose, instance), path)) = there.zip(crate::flexible::path(world, name)) {
        walk(&instance.world, pose, &path, each, &mut out);
    }
    out
}

/// The faces of the placed part `name` of `world`, and of those in it.
fn faces_of(world: &World, name: &str) -> Vec<Face> {
    through(world, name, &|within, path, at| {
        connector::mateable(within)
            .into_iter()
            .map(|(name, frame, extent)| Face {
                path: path.to_vec(),
                name,
                frame: at * frame,
                extent,
            })
            .collect()
    })
}

/// A round edge of a flat face, where it is in the assembly: what a joint
/// about an axis sits on.
struct Rim {
    path: Vec<String>,
    source: Source,
    snap: Snap,
    frame: Pose,
    /// None for a frame that is said to be a part's seat.
    radius: Option<f64>,
}

/// The rims of the placed part `name` of `world`, and of those in it.
fn rims_of(world: &World, name: &str) -> Vec<Rim> {
    through(world, name, &|within, path, at| {
        connector::rims(within)
            .into_iter()
            .map(|(face, edge, frame, radius)| Rim {
                path: path.to_vec(),
                source: Source::Topology(face),
                snap: Snap::FaceEdge {
                    edge,
                    at: EdgeAt::Centre,
                },
                frame: at * frame,
                radius: Some(radius),
            })
            .collect()
    })
}

/// The joint of `kind` that holds the placed part `step` of `world` where
/// it is, onto one of the placed parts `onto`: between two rims on one
/// axis, those that lie on each other if any do, else as far off along it
/// as they are. A standard part is held by its seat. With it, the angle
/// it is at about that axis now, in degrees.
pub fn joined(
    world: &World,
    step: &str,
    onto: &[String],
    kind: JointKind,
) -> Option<(Mating, f64)> {
    let instance = world.instances.get(step)?;
    let seat = Source::Datum("seat".to_owned());
    let own = match connector::frame(&instance.world, &seat, &Snap::Datum) {
        Ok(frame) => vec![Rim {
            path: vec![step.to_owned()],
            source: seat,
            snap: Snap::Datum,
            frame: instance.pose * frame,
            radius: None,
        }],
        Err(_) => rims_of(world, step),
    };
    let mut best: Option<(f64, Mating, f64)> = None;
    for name in onto.iter().filter(|name| *name != step) {
        for a in rims_of(world, name) {
            for b in &own {
                let (za, zb) = (a.frame.axis(Axis::Z), b.frame.axis(Axis::Z));
                let apart = b.frame.translation() - a.frame.translation();
                // (A ball turns every way: its two middles are to meet, near
                // enough for the joint to bring them together.)
                let meets = match kind {
                    JointKind::Ball => apart.length() <= MEETS,
                    _ => {
                        za.cross(zb).length() <= ALONG
                            && apart.reject_from_normalized(za).length() <= NEAR
                    }
                };
                if !meets {
                    continue;
                }
                let off = (apart.dot(za) * 1e4).round() / 1e4;
                let against = za.dot(zb) < 0.0;
                let sized = b
                    .radius
                    .zip(a.radius)
                    .map_or(0.0, |(q, r)| (q - r).abs() / q.max(r));
                let size = a.radius.unwrap_or(0.0);
                let far = off.abs()
                    + sized
                    + 1e-3 * size
                    + if against || b.radius.is_none() {
                        0.0
                    } else {
                        0.5
                    };
                if best.as_ref().is_some_and(|(b, ..)| *b <= far) {
                    continue;
                }
                let anchor = |r: &Rim, own: bool| Anchor {
                    instance: r.path[usize::from(own)..].to_vec(),
                    source: r.source.clone(),
                    snap: r.snap.clone(),
                };
                let mut mate = Mating::new(kind, anchor(&a, false), anchor(b, true));
                mate.flip_with = against;
                if kind != JointKind::Ball {
                    mate.offset = [0.0, 0.0, off];
                }
                let (x, held) = (a.frame.axis(Axis::X), mate.with_frame(b.frame));
                let x_now = held.axis(Axis::X);
                let angle = libm::atan2(x.cross(x_now).dot(za), x.dot(x_now)).to_degrees();
                if kind == JointKind::Fastened {
                    // (Half a turn is said one way.)
                    let turn = (angle * 1e4).round() / 1e4;
                    mate.turn = [0.0, 0.0, if turn == -180.0 { 180.0 } else { turn + 0.0 }];
                }
                best = Some((far, mate, angle));
            }
        }
    }
    best.map(|(_, mate, angle)| (mate, angle))
}

/// What a mate takes of a part's six ways to move: rows over how it moves
/// and how it turns about `middle`, lengths told in `size`.
fn takes(z: Point3, at: Point3, round: bool, middle: Point3, size: f64) -> Vec<[f64; 6]> {
    let (u, v) = z.any_orthonormal_pair();
    let r = (at - middle) / size;
    let moves = |d: Point3| {
        let turn = r.cross(d);
        [d.x, d.y, d.z, turn.x, turn.y, turn.z]
    };
    let turns = |d: Point3| [0.0, 0.0, 0.0, d.x, d.y, d.z];
    match round {
        true => vec![moves(u), moves(v), turns(u), turns(v)],
        false => vec![moves(z), turns(u), turns(v)],
    }
}

/// The ways to move that are taken, each square to the others.
#[derive(Default, Clone)]
struct Taken(Vec<[f64; 6]>);

impl Taken {
    /// Takes `rows` too, and says how many of them were not taken yet.
    fn take(&mut self, rows: &[[f64; 6]]) -> usize {
        let before = self.0.len();
        for row in rows {
            let mut left = *row;
            for _ in 0..2 {
                for one in &self.0 {
                    let along: f64 = left.iter().zip(one).map(|(a, b)| a * b).sum();
                    left.iter_mut().zip(one).for_each(|(a, b)| *a -= along * b);
                }
            }
            let long = left.iter().map(|a| a * a).sum::<f64>().sqrt();
            if long > 1e-3 {
                self.0.push(left.map(|a| a / long));
            }
        }
        self.0.len() - before
    }
}

/// How much of one flat face lies over another: the area their outlines'
/// boxes share, seen along the first's normal.
fn shared(a: &Face, b: &Face) -> f64 {
    let (Extent::Flat { corners: p, .. }, Extent::Flat { corners: q, .. }) = (&a.extent, &b.extent)
    else {
        return 0.0;
    };
    let back = a.frame.inverse();
    let span = |points: &mut dyn Iterator<Item = Point3>| {
        points.fold(
            [
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
            ],
            |s, p| [s[0].min(p.x), s[1].max(p.x), s[2].min(p.y), s[3].max(p.y)],
        )
    };
    let s = span(&mut p.iter().copied());
    let t = span(
        &mut q
            .iter()
            .map(|c| back.transform_point(b.frame.transform_point(*c))),
    );
    let over = |lo: f64, hi: f64| (hi - lo).max(0.0);
    over(s[0].max(t[0]), s[1].min(t[1])) * over(s[2].max(t[2]), s[3].min(t[3]))
}

/// A mate there could be, and how readily one would pick it.
struct Could {
    /// The kind of thing it is: the lower the sooner.
    rank: u8,
    score: f64,
    way: Relating,
    onto: usize,
    with: usize,
}

/// The mates between the faces `there` and those of the part, `own`.
fn could(there: &[Face], own: &[Face], near: f64) -> Vec<Could> {
    let mut out = Vec::new();
    for (i, a) in there.iter().enumerate() {
        for (k, b) in own.iter().enumerate() {
            let (za, zb) = (a.frame.axis(Axis::Z), b.frame.axis(Axis::Z));
            if za.cross(zb).length() > ALONG {
                continue;
            }
            let apart = b.frame.translation() - a.frame.translation();
            let mut add = |rank, score, way| {
                out.push(Could {
                    rank,
                    score,
                    way,
                    onto: i,
                    with: k,
                });
            };
            match (&a.extent, &b.extent) {
                (Extent::Flat { area: s, .. }, Extent::Flat { area: t, .. }) => {
                    let off = apart.dot(za);
                    let over = shared(a, b);
                    let against = za.dot(zb) < 0.0;
                    let small = s.min(*t);
                    if off.abs() <= near {
                        if against && over > 0.0 {
                            add(0, over.min(small), Relating::Coincident);
                        } else if !against {
                            // (Flush with it: the nearer the better.)
                            let far = 1.0 + apart.length();
                            add(2, small.sqrt() / far, Relating::Coincident);
                        }
                    } else {
                        // A round number, between large faces near each other.
                        let odd = ((off * 2.0).round() / 2.0 - off).abs() > 1e-6;
                        let far = 1.0 + apart.length() + if odd { 40.0 } else { 0.0 };
                        add(3, small.sqrt() / far, Relating::Distance);
                    }
                }
                (
                    Extent::Round {
                        radius: r,
                        bore: p,
                        span: s,
                    },
                    Extent::Round {
                        radius: q,
                        bore: o,
                        span: t,
                    },
                ) => {
                    if apart.reject_from_normalized(za).length() > near {
                        continue;
                    }
                    // How far one ends before the other begins.
                    let same = za.dot(zb).signum();
                    let at = apart.dot(za);
                    let ends = [at + same * t[0], at + same * t[1]];
                    let gap = ends[0].min(ends[1]).max(s[0]) - ends[0].max(ends[1]).min(s[1]);
                    let close = (r - q).abs() / r.max(*q);
                    // (A shaft in its bore, or two holes a screw goes
                    // through: not a boss about a hole far off.)
                    if gap > 3.0 || close > 0.35 {
                        continue;
                    }
                    let fits = if p == o { 0.5 } else { 1.0 };
                    let long = (s[1] - s[0]).min(t[1] - t[0]);
                    let score = fits * (1.0 - close) * r.min(*q) * libm::log1p(1.0 + long);
                    add(1, score, Relating::Concentric);
                }
                _ => {}
            }
        }
    }
    out.sort_by(|a, b| a.rank.cmp(&b.rank).then(b.score.total_cmp(&a.score)));
    out
}

/// The mates that hold the placed part `step` of `world` where it is, onto
/// the placed parts `onto` (each there before it), until it can move in no
/// more than `free` ways: what it lies on first, then what it is in line
/// with, then what it is flush with, and a distance only where it is held
/// by nothing else.
///
/// Of the kinds `only`, or, if that is empty, of any. What is said to be
/// so holds where it nearly is: the last mate of a loop of links closes it,
/// and moves them all a hair.
pub fn touching(
    world: &World,
    step: &str,
    onto: &[String],
    free: usize,
    only: &[Relating],
) -> Touching {
    let own = faces_of(world, step);
    let there: Vec<Face> = onto
        .iter()
        .filter(|name| *name != step)
        .flat_map(|name| faces_of(world, name))
        .collect();
    let middle =
        own.iter().map(|f| f.frame.translation()).sum::<Point3>() / own.len().max(1) as f64;
    let size = own
        .iter()
        .map(|f| f.frame.translation().distance(middle))
        .fold(1.0, f64::max);
    let near = if only.is_empty() { NEAR } else { MEETS };
    let mut could = could(&there, &own, near);
    could.retain(|c| only.is_empty() || only.contains(&c.way));
    let mut taken = Taken::default();
    let mut mates = Vec::new();
    while taken.0.len() < 6 - free.min(6) {
        // (Of the first kind of thing that still holds something, what
        // holds most of what is left, then what is picked most readily.)
        let mut best: Option<(usize, &Could)> = None;
        for c in &could {
            if best.is_some_and(|(_, b)| b.rank != c.rank) {
                break;
            }
            let f = &own[c.with];
            let round = matches!(f.extent, Extent::Round { .. });
            let (z, at) = (f.frame.axis(Axis::Z), f.frame.translation());
            let mut then = taken.clone();
            let more = then.take(&takes(z, at, round, middle, size));
            if more > 0 && 6 - then.0.len() >= free && best.is_none_or(|(m, _)| more > m) {
                best = Some((more, c));
            }
        }
        let Some((_, c)) = best else {
            break;
        };
        let f = &own[c.with];
        let round = matches!(f.extent, Extent::Round { .. });
        taken.take(&takes(
            f.frame.axis(Axis::Z),
            f.frame.translation(),
            round,
            middle,
            size,
        ));
        let anchor = |f: &Face, own: bool| Anchor {
            instance: f.path[usize::from(own)..].to_vec(),
            source: Source::Topology(f.name.clone()),
            snap: match f.extent {
                Extent::Round { .. } => Snap::FaceAxis,
                Extent::Flat { .. } => Snap::FaceCentre,
            },
        };
        let mate = Mating {
            onto: Some(anchor(&there[c.onto], false)),
            with: Some(anchor(f, true)),
            ..Mating::default()
        };
        mates.push(mate.relating(c.way, step, world));
    }
    Touching {
        mates,
        free: 6 - taken.0.len(),
    }
}
