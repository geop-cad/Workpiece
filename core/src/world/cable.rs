//! Ports and cables.
//!
//! A **port** is where a cable may be plugged in: a frame on a part, its
//! z the way the cable leaves it, with the connector it takes. A
//! **cable** runs from one port to another, through the points it is
//! routed by (on a surface it lies on, or through the centre of a hole
//! or a clip it goes through), each on a part placed in the world the
//! cable is of.
//!
//! A cable has the length it was made with, span by span: when the parts
//! it is on move, its spans keep their lengths, bowing out as their ends
//! come together and straightening as they go apart, and never bending
//! tighter than the cable may (its least bend radius) while they can
//! help it. So a cable across a joint bends as the joint turns, and is
//! drawn where the parts are, not where they were when it was made.

use std::collections::BTreeMap;

use crate::Pose;
use crate::math::Point3;

use super::World;
use super::harness::Colouring;

/// Where a cable may be plugged in (see the module's documentation).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Port {
    /// Its frame, in the part's coordinates: z the way the cable leaves.
    pub frame: Pose,
    /// The connector it takes (`M12 A-coded 5-pin`, `M8 4-pin`, …).
    pub connector: String,
    /// How far a cable plugged in goes straight out of it before it may
    /// bend: the length of the connector and its boot.
    pub lead: f64,
    /// Its pins, where they are said, in the connector's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<super::wiring::Pin>,
    /// How long a lead of its own it has, the connector at its end (a
    /// servo's): none where the connector is on the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<f64>,
}

impl Port {
    /// A port at `frame` that takes `connector`, a cable free to bend
    /// right out of it, its pins not said.
    pub fn new(frame: Pose, connector: impl Into<String>) -> Self {
        Self {
            frame,
            connector: connector.into(),
            lead: 0.0,
            pins: Vec::new(),
            tail: None,
        }
    }
}

/// What a point a cable is routed by is on.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Through {
    /// A port, by its name in the world of the part it is on.
    Port(String),
    /// A surface it lies on, the point already off it by half the
    /// cable's thickness, its normal `normal`.
    Surface {
        /// The surface's normal there, out of the part.
        normal: Point3,
    },
    /// The centre of a hole or an arc it goes through, along `axis`.
    Centre {
        /// The axis of the hole.
        axis: Point3,
    },
}

/// A point a cable is routed by.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CablePoint {
    /// The placed parts it is on, from the cable's world down; empty for
    /// that world itself.
    pub instance: Vec<String>,
    /// Where, in the coordinates of the world of the last of them.
    pub at: Point3,
    /// What it is on.
    pub through: Through,
    /// Of a port, the pins its conductors go to, by their places: it ends
    /// at the middle of them. None said: at the middle of the port.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<usize>,
}

/// A cable: from a port, by points, to a port (see the module's
/// documentation).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cable {
    /// Its points, the first and the last ports.
    pub points: Vec<CablePoint>,
    /// The length of each span between two points, as it was made.
    pub lengths: Vec<f64>,
    /// How thick it is.
    pub diameter: f64,
    /// How tight it may bend: its least bend radius.
    pub bend_radius: f64,
    /// How much longer than the shortest smooth way it is cut, as the
    /// assembly stands when it is first laid (a fraction).
    pub slack: f64,
    /// Its colour, as a screen has it.
    pub colour: [u8; 3],
    /// What it is: its type, its conductors (`4 × 0.75 mm², shielded`).
    pub kind: String,
    /// What it is called on a parts list and a label.
    pub label: String,
    /// The connectors at its ends: how thick and how long each is.
    pub plugs: [Plug; 2],
    /// The wire of a harness it is, if it is one (see [`Wired`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wired: Option<Wired>,
}

/// What a cable has that is a wire of a harness: which it is, and how
/// it is coloured. Such a wire is fitted to its bend radius: of the ways
/// through its points it takes the shortest that bends no tighter, and
/// on a surface it runs along it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Wired {
    /// The harness, by the name of its step.
    pub harness: String,
    /// The wire, by its id there.
    pub wire: String,
    /// Its conductors' colours.
    pub conductors: Vec<Colouring>,
    /// Its jacket's, if it has one.
    pub jacket: Option<Colouring>,
}

/// A connector at an end of a cable.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plug {
    /// What it is (`M12 A-coded 5-pin, straight`).
    pub name: String,
    /// How thick it is.
    pub diameter: f64,
    /// How long it is, from where it plugs in.
    pub length: f64,
}

/// A piece of a connector's hull, along the cable from where it plugs
/// in (its mating face at 0): a round piece (a nut, a body, a sleeve) or
/// a block (a housing), `width` across one way and `height` the other.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HullPiece {
    /// A round piece of `radius`, from `from` to `to` along the cable.
    Round {
        /// Its radius.
        radius: f64,
        /// Where it starts.
        from: f64,
        /// Where it ends.
        to: f64,
    },
    /// A block, `width` × `height` across, from `from` to `to` along it.
    Block {
        /// Across, one way.
        width: f64,
        /// Across, the other way.
        height: f64,
        /// Where it starts.
        from: f64,
        /// Where it ends.
        to: f64,
    },
}

impl HullPiece {
    /// Where it ends along the cable.
    pub fn end(&self) -> f64 {
        match *self {
            HullPiece::Round { to, .. } | HullPiece::Block { to, .. } => to,
        }
    }

    /// How far it reaches out from the cable's axis.
    pub fn reach(&self) -> f64 {
        match *self {
            HullPiece::Round { radius, .. } => radius,
            HullPiece::Block { width, height, .. } => 0.5 * libm::hypot(width, height),
        }
    }
}

/// The hull of the connector a plug's name says, where it is one there is
/// a hull of: its mating face at 0, along the cable away from where it
/// plugs in. The makers' outlines (housing, nut, body, boot), simplified:
///
/// - JST GH 8-pin housing (`GHR-08V-S`, the servo drive's EtherCAT/STO), 1.25
///   pitch: 11.75 × 4.25, 6 long, the wires' sleeve behind it;
/// - FASTON 6.3 insulated receptacle (TE `3-350816-2`, `4-520448-2` and the
///   like, the servo drive's supply): 7.8 × 3.6 metal, its insulation sleeve;
/// - M8 straight cable socket: Ø10 knurled nut, Ø9.5 body, 37 long;
/// - M12 straight cable socket: Ø14.5 nut, Ø14 body, 50 long;
/// - RJ45 plug with its boot: 11.7 × 8, 21 long, the boot behind;
/// - wire-end ferrules (`ferrule 0.5 / 1.5 / 2.5 mm²`): the sleeve and its
///   collar;
/// - a conduit fitting (`conduit fitting M20 NW10`): its nut, body and the
///   corrugated tube's clamp.
pub fn connector_hull(name: &str) -> Option<Vec<HullPiece>> {
    use HullPiece::{Block, Round};
    let n = name.to_ascii_lowercase();
    let round = |radius: f64, from: f64, to: f64| Round { radius, from, to };
    let block = |width: f64, height: f64, from: f64, to: f64| Block {
        width,
        height,
        from,
        to,
    };
    Some(if n.contains("ghr-08v") || n.contains("jst gh") {
        vec![block(11.75, 4.25, 0.0, 6.0), round(2.0, 6.0, 11.0)]
    } else if n.contains("faston") || n.contains("350816") || n.contains("520448") {
        vec![block(7.8, 3.6, 0.0, 11.0), round(2.7, 11.0, 21.0)]
    } else if n.contains("m12") {
        vec![
            round(7.25, 0.0, 12.0),
            round(7.0, 12.0, 44.0),
            round(4.0, 44.0, 50.0),
        ]
    } else if n.contains("m8") {
        vec![
            round(5.0, 0.0, 9.5),
            round(4.75, 9.5, 31.0),
            round(3.0, 31.0, 37.0),
        ]
    } else if n.contains("rj45") {
        vec![block(11.7, 8.0, 0.0, 21.0), block(9.0, 7.0, 21.0, 31.0)]
    } else if n.contains("conduit fitting") {
        vec![
            round(12.0, 0.0, 7.0),
            round(10.0, 7.0, 17.0),
            round(8.0, 17.0, 24.0),
        ]
    } else if n.contains("ferrule") {
        let (sleeve, collar) = if n.contains("2.5") {
            (1.1, 2.4)
        } else if n.contains("1.5") {
            (0.9, 2.0)
        } else {
            (0.55, 1.45)
        };
        vec![round(sleeve, 0.0, 8.0), round(collar, 8.0, 14.0)]
    } else {
        return None;
    })
}

/// Where a cable goes through one of its points, as the parts are now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Passing {
    /// Where, in the cable's world.
    pub at: Point3,
    /// The way it must run there, if it must: a port's z, a hole's axis.
    pub along: Option<Point3>,
    /// How far it goes straight from there before it may bend: a port's
    /// lead.
    pub lead: f64,
    /// The normal of the surface it lies on there, if it lies on one.
    pub normal: Option<Point3>,
}

/// How a cable lies now: its centre line, and where it bends tighter
/// than it may.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Laid {
    /// Its centre line, from the first port to the last, in the cable's
    /// world's coordinates.
    pub line: Vec<Point3>,
    /// The parts of `line` that bend tighter than the cable may, as
    /// ranges of its points.
    pub too_tight: Vec<std::ops::Range<usize>>,
    /// The tightest bend's radius.
    pub tightest: f64,
    /// Its spans that are pulled tighter than their length (their ends
    /// have gone further apart than it): by how much, each.
    pub stretched: Vec<(usize, f64)>,
    /// How long it is.
    pub length: f64,
}

/// Where the placed part at `instance` (names from `world` down) is in
/// `world`, as it is now; `None` if it is not there.
pub fn placed_at(world: &World, instance: &[String]) -> Option<Pose> {
    let (mut within, mut pose) = (world, Pose::IDENTITY);
    for name in instance {
        let placed = within.instances.get(name)?;
        pose = pose * placed.pose;
        within = &placed.world;
    }
    Some(pose)
}

/// The world of the placed part at `instance` (names from `world`
/// down).
pub fn world_at<'a>(world: &'a World, instance: &[String]) -> Option<&'a World> {
    let mut within = world;
    for name in instance {
        within = &within.instances.get(name)?.world;
    }
    Some(within)
}

/// How many points each span of a cable is drawn of.
const ALONG: usize = 24;

impl Cable {
    /// Where its points are in `world` (the cable's), as the parts are
    /// now, with the way the cable must leave each (a port's z, a hole's
    /// axis) if it must: `None` if a part it is on is gone.
    pub fn points_in(&self, world: &World) -> Option<Vec<Passing>> {
        self.points
            .iter()
            .map(|p| {
                let pose = placed_at(world, &p.instance)?;
                let at = pose.transform_point(p.at);
                Some(match &p.through {
                    Through::Port(name) => {
                        let port = world_at(world, &p.instance)?.ports.get(name)?;
                        let frame = pose * port.frame;
                        let z = frame.rotation() * Point3::Z;
                        let pins: Vec<[f64; 2]> = p
                            .pins
                            .iter()
                            .filter_map(|k| port.pins.get(*k).map(|pin| pin.at))
                            .collect();
                        let middle = |c: usize| {
                            pins.iter().map(|at| at[c]).sum::<f64>() / pins.len().max(1) as f64
                        };
                        Passing {
                            at: at + frame.transform_vector(Point3::new(middle(0), middle(1), 0.0)),
                            along: Some(z),
                            lead: port.lead,
                            normal: None,
                        }
                    }
                    Through::Centre { axis } => Passing {
                        at,
                        along: Some(pose.transform_vector(*axis)),
                        lead: 0.0,
                        normal: None,
                    },
                    // On a surface: its axis there, off it by its radius
                    // (it lies on it, clipped there).
                    Through::Surface { normal } => {
                        let normal = pose.transform_vector(*normal).normalize_or_zero();
                        Passing {
                            at: at + normal * (self.diameter / 2.0),
                            along: None,
                            lead: 0.0,
                            normal: Some(normal),
                        }
                    }
                })
            })
            .collect()
    }

    /// How it lies in `world` as the parts are now (see the module's
    /// documentation): `None` if a part it is on is gone.
    pub fn laid(&self, world: &World) -> Option<Laid> {
        let points = self.points_in(world)?;
        Some(self.laid_through(&points))
    }

    /// How it lies through `points` (as [`points_in`](Self::points_in)
    /// gives them).
    pub fn laid_through(&self, points: &[Passing]) -> Laid {
        let mut laid = Laid {
            tightest: f64::INFINITY,
            ..Laid::default()
        };
        if points.len() < 2 {
            laid.line = points.iter().map(|p| p.at).collect();
            return laid;
        }
        let n = points.len();
        let ways = self.ways_through(points);
        for k in 0..n - 1 {
            // A port's lead: straight out of it first.
            let (mut a, ta, lead_a) = (points[k].at, ways[k], points[k].lead);
            let (mut b, tb, lead_b) = (points[k + 1].at, ways[k + 1], points[k + 1].lead);
            if lead_a > 0.0 {
                laid.line.push(a);
                a += ta * lead_a;
            }
            let tail = (lead_b > 0.0).then_some(b);
            if lead_b > 0.0 {
                b -= tb * lead_b;
            }
            let length =
                self.lengths.get(k).copied().unwrap_or(f64::NAN).max(0.0) - lead_a - lead_b;
            let (span, stretch) = self.span(a, ta, b, tb, length);
            if stretch > 1e-6 {
                laid.stretched.push((k, stretch));
            }
            for p in span {
                if laid.line.last().is_none_or(|q| q.distance(p) > 1e-9) {
                    laid.line.push(p);
                }
            }
            if let Some(tail) = tail {
                laid.line.push(tail);
            }
        }
        // Where it bends tighter than it may: by the circle through each
        // three points in a row.
        let line = &laid.line;
        let mut start = None;
        for k in 1..line.len().saturating_sub(1) {
            let r = bend(line[k - 1], line[k], line[k + 1]);
            laid.tightest = laid.tightest.min(r);
            let tight = r < self.bend_radius * (1.0 - 1e-3);
            match (tight, start) {
                (true, None) => start = Some(k),
                (false, Some(s)) => {
                    laid.too_tight.push(s..k);
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            laid.too_tight.push(s..line.len());
        }
        laid.length = line.windows(2).map(|w| w[0].distance(w[1])).sum();
        laid
    }

    /// The lengths its spans have, laid through `points` as they are now
    /// with `slack` (a fraction: 0.05 is five in a hundred) more than
    /// the shortest smooth way: what it is made with. Only a span between
    /// two placed parts (of the assembly the cable is in: the first of
    /// their instances differ) gets the slack: one that stays on one part
    /// (out of a port to its gland) never moves, and lies as it is.
    pub fn lengths_for(&self, points: &[Passing], slack: f64) -> Vec<f64> {
        let ways = self.ways_through(points);
        (0..points.len().saturating_sub(1))
            .map(|k| {
                let (lead_a, lead_b) = (points[k].lead, points[k + 1].lead);
                let a = points[k].at + ways[k] * lead_a;
                let b = points[k + 1].at - ways[k + 1] * lead_b;
                let (line, _) = self.span(a, ways[k], b, ways[k + 1], f64::NAN);
                let moves = match (self.points.get(k), self.points.get(k + 1)) {
                    (Some(p), Some(q)) => p.instance.first() != q.instance.first(),
                    _ => true,
                };
                length_of(&line) * (1.0 + if moves { slack } else { 0.0 }) + lead_a + lead_b
            })
            .collect()
    }
}

impl Cable {
    /// The way it runs through each of `points`; a wire of a harness runs
    /// along the surfaces it lies on.
    fn ways_through(&self, points: &[Passing]) -> Vec<Point3> {
        let mut ways = ways(points);
        if self.wired.is_some() {
            for (way, point) in ways.iter_mut().zip(points) {
                if let Some(n) = point.normal {
                    *way = way
                        .reject_from_normalized(n)
                        .try_normalize()
                        .unwrap_or(*way);
                }
            }
        }
        ways
    }

    /// Its span from `a` (leaving along `ta`) to `b` (arriving along
    /// `tb`), `length` long; see [`span`] and [`fitted`].
    fn span(
        &self,
        a: Point3,
        ta: Point3,
        b: Point3,
        tb: Point3,
        length: f64,
    ) -> (Vec<Point3>, f64) {
        match self.wired {
            Some(_) => fitted(Ends { a, ta, b, tb }, length, self.bend_radius),
            None => span(a, ta, b, tb, length, self.bend_radius),
        }
    }
}

/// The way a cable runs through each of `points`: a port's out of it
/// (into it, at the last), a hole's along its axis the way the cable
/// goes, a surface's from the point before to the one after.
fn ways(points: &[Passing]) -> Vec<Point3> {
    let n = points.len();
    (0..n)
        .map(|k| {
            let (at, along) = (points[k].at, points[k].along);
            let from = if k > 0 { points[k - 1].at } else { at };
            let to = if k + 1 < n { points[k + 1].at } else { at };
            // The way it runs through a point it turns at: between the way
            // in and the way out (not from the point before straight to
            // the one after, which points back where the cable turns
            // round sharply, as at a point out beside the others).
            let free = ((to - at).normalize_or_zero() + (at - from).normalize_or_zero())
                .try_normalize()
                .unwrap_or_else(|| (to - from).normalize_or_zero());
            match along {
                Some(z) if k == 0 => z.normalize_or_zero(),
                Some(z) if k + 1 == n => -z.normalize_or_zero(),
                Some(z) => {
                    // A hole's axis, the way the cable goes through it.
                    let z = z.normalize_or_zero();
                    if z.dot(free) < 0.0 { -z } else { z }
                }
                None => free,
            }
        })
        .collect()
}

/// The radius of the circle through `a`, `b` and `c` (infinite for three
/// in a line).
fn bend(a: Point3, b: Point3, c: Point3) -> f64 {
    let (u, v) = (b - a, c - b);
    let w = c - a;
    let area2 = u.cross(v).length();
    if area2 <= 1e-15 * u.length() * v.length() {
        return f64::INFINITY;
    }
    u.length() * v.length() * w.length() / (2.0 * area2)
}

/// A cubic Bézier from `a` leaving along `ta` to `b` arriving along `tb`,
/// its handles `s` long (at `a` and at `b`), sampled. Bowed out (`bow`,
/// across): split in two halves at its middle, the middle and the control
/// points either side of it pushed out together — so that it still leaves
/// and arrives the ways it must, and is the same curve with no bow.
fn bezier(a: Point3, ta: Point3, b: Point3, tb: Point3, s: [f64; 2], bow: Point3) -> Vec<Point3> {
    let cubic = |a: Point3, p1: Point3, p2: Point3, b: Point3, n: usize| {
        (0..=n).map(move |i| {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            a * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + b * (t * t * t)
        })
    };
    let (p1, p2) = (a + ta * s[0], b - tb * s[1]);
    if bow.length_squared() < 1e-18 {
        return cubic(a, p1, p2, b, ALONG).collect();
    }
    let l1 = (a + p1) * 0.5;
    let l2 = (a + p1 * 2.0 + p2) * 0.25 + bow;
    let m = (a + p1 * 3.0 + p2 * 3.0 + b) * 0.125 + bow;
    let r1 = (p1 + p2 * 2.0 + b) * 0.25 + bow;
    let r2 = (p2 + b) * 0.5;
    let mut line: Vec<Point3> = cubic(a, l1, l2, m, ALONG / 2).collect();
    line.extend(cubic(m, r1, r2, b, ALONG / 2).skip(1));
    line
}

fn length_of(line: &[Point3]) -> f64 {
    line.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// A span from `a` (leaving along `ta`) to `b` (arriving along `tb`) as
/// long as `length`: its handles grown, and its middle bowed out once
/// they are as long as they may usefully be, until it is that long. With
/// no length to keep (not a number), its natural shape. Also how much
/// longer than `length` it is where its ends are too far apart for it.
fn span(
    a: Point3,
    ta: Point3,
    b: Point3,
    tb: Point3,
    length: f64,
    bend_radius: f64,
) -> (Vec<Point3>, f64) {
    let chord = a.distance(b);
    let natural = natural_handle(chord, ta, tb);
    let _ = bend_radius;
    let at = |s: f64, bow: Point3| bezier(a, ta, b, tb, [s; 2], bow);
    let shortest = at(natural, Point3::ZERO);
    if !length.is_finite() || length <= 0.0 {
        return (shortest, 0.0);
    }
    let least = length_of(&shortest);
    if (least - length).abs() <= 1e-6 * length.max(1.0) {
        // (As long as it was cut: its natural shape, as it was laid.)
        return (shortest, 0.0);
    }
    if least >= length {
        // Too far apart: as straight as it goes (its handles short).
        let straight = at(chord / 6.0, Point3::ZERO);
        let over = (length_of(&straight) - length).max(0.0);
        return (straight, over);
    }
    // Longer handles first, up to half the chord's length (longer, the
    // curve folds back on itself: a cusp where it is nearly straight).
    let longest = (chord * 0.5).max(natural);
    let long = at(longest, Point3::ZERO);
    if length_of(&long) >= length {
        let (mut lo, mut hi) = (natural, longest);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if length_of(&at(mid, Point3::ZERO)) < length {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        return (at(0.5 * (lo + hi), Point3::ZERO), 0.0);
    }
    // Then a bow, across the chord: the way the ends' directions point
    // apart (sideways out of the chord), or down if they say nothing.
    let along = (b - a).normalize_or(Point3::Z);
    let side = (ta - tb).reject_from_normalized(along);
    let side = side
        .try_normalize()
        .or_else(|| (-Point3::Z).reject_from_normalized(along).try_normalize())
        .unwrap_or_else(|| along.any_orthonormal_vector());
    let (mut lo, mut hi) = (0.0, length.max(chord));
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        if length_of(&at(longest, side * mid)) < length {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (at(longest, side * (0.5 * (lo + hi))), 0.0)
}

/// How long the handles are that make a span as near an arc of a circle
/// as a cubic comes: 2/3 tan(θ/4) / sin(θ/2) of the chord, θ how far its
/// way turns (a third of the chord when it goes straight, two thirds
/// round a half turn): its bend spread evenly, not crowded into its ends.
fn natural_handle(chord: f64, ta: Point3, tb: Point3) -> f64 {
    let turn = crate::math::angle_between(ta, tb);
    let turn = if turn.is_finite() {
        turn.clamp(1e-3, 3.0)
    } else {
        1e-3
    };
    chord * (2.0 / 3.0) * libm::tan(turn / 4.0) / libm::sin(turn / 2.0)
}

/// The radius of the tightest bend of `line`.
fn tightest(line: &[Point3]) -> f64 {
    line.windows(3)
        .map(|w| bend(w[0], w[1], w[2]))
        .fold(f64::INFINITY, f64::min)
}

/// The shape of a span that is fitted: a cubic with handles this long,
/// or two of them that meet beside the chord.
#[derive(Clone, Copy)]
struct Form {
    /// Its handles at its two ends.
    handles: [f64; 2],
    /// Where its two halves meet, off the chord's middle, and how long
    /// their handles are there: a wire that turns back between ports
    /// nearer to each other than twice its bend radius swings out wider
    /// than they are, which one cubic cannot.
    over: Option<(Point3, f64)>,
}

/// The ends of a span: where it leaves and which way, where it arrives
/// and which way.
#[derive(Clone, Copy)]
struct Ends {
    a: Point3,
    ta: Point3,
    b: Point3,
    tb: Point3,
}

impl Ends {
    /// The way a span swings out that is longer than it need be: the way
    /// its ends point, both; else up, across the chord.
    fn side(&self) -> Point3 {
        let along = (self.b - self.a).normalize_or(Point3::Z);
        (self.ta - self.tb)
            .reject_from_normalized(along)
            .try_normalize()
            .or_else(|| Point3::Z.reject_from_normalized(along).try_normalize())
            .unwrap_or_else(|| along.any_orthonormal_vector())
    }

    /// The span of the shape `form`, bowed out by `bow`.
    fn line(&self, form: &Form, bow: Point3) -> Vec<Point3> {
        let Ends { a, ta, b, tb } = *self;
        let Some((off, handle)) = form.over else {
            return bezier(a, ta, b, tb, form.handles, bow);
        };
        let way = (b - a).normalize_or(ta);
        let middle = (a + b) * 0.5 + off + bow;
        let mut line = bezier(a, ta, middle, way, [form.handles[0], handle], Point3::ZERO);
        line.extend(
            bezier(middle, way, b, tb, [handle, form.handles[1]], Point3::ZERO)
                .into_iter()
                .skip(1),
        );
        line
    }
}

/// A span as [`span`], but fitted to the bend radius: its natural shape
/// where that bends no tighter; else, of the shapes other handles make,
/// the shortest that does not — or, where all of them do, the one that
/// bends the least. With a length to keep that is more than it needs, it
/// grows from there: by its handles, or bowed out, whichever bends less.
fn fitted(ends: Ends, length: f64, bend_radius: f64) -> (Vec<Point3>, f64) {
    let Ends { a, ta, b, tb } = ends;
    let chord = a.distance(b);
    let natural = natural_handle(chord, ta, tb);
    // (A little over what is allowed: the sampled line is told by it.)
    let wanted = bend_radius * 1.02;
    let mut form = Form {
        handles: [natural; 2],
        over: None,
    };
    let mut line = ends.line(&form, Point3::ZERO);
    let mut radius = tightest(&line);
    if radius < wanted {
        let mut least = f64::INFINITY;
        let mut consider = |tried: Form| {
            let shape = ends.line(&tried, Point3::ZERO);
            let (r, long) = (tightest(&shape), length_of(&shape));
            let better = if r >= wanted {
                long < least
            } else {
                least.is_infinite() && r > radius
            };
            if better {
                if r >= wanted {
                    least = long;
                }
                (form, radius, line) = (tried, r, shape);
            }
        };
        let turns = [0.5, 0.8, 1.2, 1.7, 2.3, 3.0, 4.0, 5.5].map(|f| f * bend_radius);
        let mut lengths: Vec<f64> = [0.5, 0.75, 1.0, 1.5, 2.0, 3.0]
            .iter()
            .map(|f| f * natural)
            .chain(turns)
            .collect();
        lengths.sort_by(f64::total_cmp);
        for &first in &lengths {
            for &last in &lengths {
                consider(Form {
                    handles: [first, last],
                    over: None,
                });
            }
        }
        // (Out of the way it turns, by so many bend radii.)
        let side = ends.side();
        for far in [1.0, 1.5, 2.0, 2.5, 3.0, 3.6, 4.5, 6.0] {
            for handle in turns {
                for middle in turns {
                    consider(Form {
                        handles: [handle; 2],
                        over: Some((side * (far * bend_radius), middle)),
                    });
                }
            }
        }
    }
    let least = length_of(&line);
    if !length.is_finite() || length <= 0.0 || (least - length).abs() <= 1e-6 * length.max(1.0) {
        return (line, 0.0);
    }
    // The shape of `grown`, from 0 (shorter than `length`) to `most`
    // (longer), that is as long.
    let cut = |grown: &dyn Fn(f64) -> Vec<Point3>, most: f64| -> Option<Vec<Point3>> {
        if length_of(&grown(most)) < length {
            return None;
        }
        let (mut lo, mut hi) = (0.0, most);
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if length_of(&grown(mid)) < length {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Some(grown(0.5 * (lo + hi)))
    };
    if least > length {
        // Its ends have gone apart: towards as straight as it goes.
        let short = chord / 6.0;
        let towards = |f: f64| {
            let form = Form {
                handles: form.handles.map(|h| short + (h - short) * f),
                over: form.over.map(|(off, h)| (off * f, short + (h - short) * f)),
            };
            ends.line(&form, Point3::ZERO)
        };
        let straight = towards(0.0);
        let over = length_of(&straight) - length;
        return if over >= 0.0 {
            (straight, over)
        } else {
            (cut(&towards, 1.0).unwrap_or(line), 0.0)
        };
    }
    let by_handles = cut(
        &|f| {
            let form = Form {
                handles: form.handles.map(|h| h * (1.0 + f)),
                ..form
            };
            ends.line(&form, Point3::ZERO)
        },
        3.0,
    );
    let side = ends.side();
    let by_bow = cut(&|f| ends.line(&form, side * f), length.max(chord));
    match (by_handles, by_bow) {
        (Some(x), Some(y)) => (if tightest(&x) >= tightest(&y) { x } else { y }, 0.0),
        (Some(x), None) | (None, Some(x)) => (x, 0.0),
        (None, None) => (line, 0.0),
    }
}

/// The cables of a world, by name.
pub type Cables = BTreeMap<String, Cable>;

#[cfg(test)]
mod tests {
    use super::*;

    fn cable(points: Vec<CablePoint>, lengths: Vec<f64>) -> Cable {
        Cable {
            points,
            lengths,
            diameter: 6.0,
            bend_radius: 30.0,
            slack: 0.05,
            colour: [20, 20, 20],
            kind: String::new(),
            label: String::new(),
            plugs: [
                Plug {
                    name: String::new(),
                    diameter: 10.0,
                    length: 20.0,
                },
                Plug {
                    name: String::new(),
                    diameter: 10.0,
                    length: 20.0,
                },
            ],
            wired: None,
        }
    }

    fn passing(at: [f64; 3], along: Option<Point3>, lead: f64, normal: Option<Point3>) -> Passing {
        Passing {
            at: Point3::from_array(at),
            along,
            lead,
            normal,
        }
    }

    fn wire(bend_radius: f64) -> Cable {
        Cable {
            bend_radius,
            diameter: 2.0,
            wired: Some(Wired {
                harness: "h".into(),
                wire: "w".into(),
                conductors: vec![Colouring::default()],
                jacket: None,
            }),
            ..cable(Vec::new(), Vec::new())
        }
    }

    #[test]
    fn a_wire_of_a_harness_bends_no_tighter_than_it_may_where_there_is_room() {
        // Two ports side by side facing the same way, apart and near each
        // other; one that faces away from the other.
        let (up, x) = (Some(Point3::Z), Point3::X);
        let cases = [
            (
                passing([0.0; 3], up, 5.0, None),
                passing([60.0, 0.0, 0.0], up, 5.0, None),
            ),
            (
                passing([0.0; 3], up, 5.0, None),
                passing([12.0, 0.0, 0.0], up, 5.0, None),
            ),
            (
                passing([0.0; 3], Some(-x), 0.0, None),
                passing([40.0, 0.0, 0.0], up, 0.0, None),
            ),
            (
                passing([0.0; 3], Some(-x), 3.0, None),
                passing([50.0, 0.0, 0.0], Some(x), 3.0, None),
            ),
        ];
        for (k, (from, to)) in cases.iter().enumerate() {
            let c = wire(9.0);
            let laid = c.laid_through(&[*from, *to]);
            assert!(laid.too_tight.is_empty(), "case {k}: {}", laid.tightest);
            // It leaves each port the way that looks.
            let way = (laid.line[1] - laid.line[0]).normalize();
            assert!(way.dot(from.along.unwrap()) > 0.98, "case {k}");
            // Cut longer, it still lies as long as it is, and no worse.
            let lengths = c.lengths_for(&[*from, *to], 0.1);
            let longer = Cable {
                lengths: lengths.clone(),
                ..c
            };
            let laid = longer.laid_through(&[*from, *to]);
            assert!((laid.length - lengths[0]).abs() < 1e-3 * lengths[0]);
        }
    }

    #[test]
    fn a_wire_of_a_harness_runs_along_the_surfaces_it_lies_on() {
        let n = Some(Point3::Z);
        let c = wire(6.0);
        let laid = c.laid_through(&[
            passing([0.0, 0.0, 30.0], Some(-Point3::Z), 2.0, None),
            passing([30.0, 0.0, 1.0], None, 0.0, n),
            passing([80.0, 20.0, 1.0], None, 0.0, n),
            passing([110.0, 20.0, 30.0], Some(-Point3::Z), 2.0, None),
        ]);
        // Between its two points on the face it stays on the face.
        let on = laid
            .line
            .iter()
            .filter(|p| p.x > 30.0 && p.x < 80.0)
            .map(|p| (p.z - 1.0).abs())
            .fold(0.0, f64::max);
        assert!(on < 1e-9, "{on}");
    }

    #[test]
    fn a_span_keeps_its_length_as_its_ends_come_together_and_go_apart() {
        let c = cable(Vec::new(), vec![300.0]);
        for d in [100.0, 200.0, 280.0] {
            let points = [
                Passing {
                    at: Point3::ZERO,
                    along: Some(Point3::X),
                    lead: 0.0,
                    normal: None,
                },
                Passing {
                    at: Point3::new(d, 0.0, 0.0),
                    along: Some(-Point3::X),
                    lead: 0.0,
                    normal: None,
                },
            ];
            let laid = c.laid_through(&points);
            assert!((laid.length - 300.0).abs() < 0.5, "{d}: {}", laid.length);
            assert!(laid.stretched.is_empty());
        }
        // Further apart than it is long: straight, and said to be.
        let points = [
            Passing {
                at: Point3::ZERO,
                along: Some(Point3::X),
                lead: 0.0,
                normal: None,
            },
            Passing {
                at: Point3::new(400.0, 0.0, 0.0),
                along: Some(-Point3::X),
                lead: 0.0,
                normal: None,
            },
        ];
        let laid = c.laid_through(&points);
        assert_eq!(laid.stretched.len(), 1);
    }

    #[test]
    fn a_cable_leaves_a_port_straight_and_is_told_where_it_bends_too_tight() {
        let c = cable(Vec::new(), vec![400.0]);
        let points = [
            Passing {
                at: Point3::ZERO,
                along: Some(Point3::Z),
                lead: 20.0,
                normal: None,
            },
            Passing {
                at: Point3::new(150.0, 0.0, 0.0),
                along: Some(Point3::Z),
                lead: 20.0,
                normal: None,
            },
        ];
        let laid = c.laid_through(&points);
        // Straight up out of the first port for its lead.
        assert!(laid.line[1].abs_diff_eq(Point3::new(0.0, 0.0, 20.0), 1e-9));
        assert!((laid.length - 400.0).abs() < 1.0, "{}", laid.length);
        // A U-turn of 150 between two ports facing up: no bend under a
        // radius of 30 needed.
        assert!(laid.tightest > 20.0, "{}", laid.tightest);
    }
}
