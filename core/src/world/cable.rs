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
    pub fn points_in(&self, world: &World) -> Option<Vec<(Point3, Option<Point3>, f64)>> {
        self.points
            .iter()
            .map(|p| {
                let pose = placed_at(world, &p.instance)?;
                let at = pose.transform_point(p.at);
                Some(match &p.through {
                    Through::Port(name) => {
                        let port = world_at(world, &p.instance)?.ports.get(name)?;
                        let z = (pose * port.frame).rotation() * Point3::Z;
                        (at, Some(z), port.lead)
                    }
                    Through::Centre { axis } => (at, Some(pose.transform_vector(*axis)), 0.0),
                    // On a surface: its axis there, off it by its radius
                    // (it lies on it, clipped there).
                    Through::Surface { normal } => (
                        at + pose.transform_vector(*normal).normalize_or_zero()
                            * (self.diameter / 2.0),
                        None,
                        0.0,
                    ),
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
    pub fn laid_through(&self, points: &[(Point3, Option<Point3>, f64)]) -> Laid {
        let mut laid = Laid {
            tightest: f64::INFINITY,
            ..Laid::default()
        };
        if points.len() < 2 {
            laid.line = points.iter().map(|p| p.0).collect();
            return laid;
        }
        let n = points.len();
        let ways = ways(points);
        for k in 0..n - 1 {
            // A port's lead: straight out of it first.
            let (mut a, ta, lead_a) = (points[k].0, ways[k], points[k].2);
            let (mut b, tb, lead_b) = (points[k + 1].0, ways[k + 1], points[k + 1].2);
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
            let (span, stretch) = span(a, ta, b, tb, length, self.bend_radius);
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
    pub fn lengths_for(&self, points: &[(Point3, Option<Point3>, f64)], slack: f64) -> Vec<f64> {
        let ways = ways(points);
        (0..points.len().saturating_sub(1))
            .map(|k| {
                let (lead_a, lead_b) = (points[k].2, points[k + 1].2);
                let a = points[k].0 + ways[k] * lead_a;
                let b = points[k + 1].0 - ways[k + 1] * lead_b;
                let (line, _) = span(a, ways[k], b, ways[k + 1], f64::NAN, self.bend_radius);
                let moves = match (self.points.get(k), self.points.get(k + 1)) {
                    (Some(p), Some(q)) => p.instance.first() != q.instance.first(),
                    _ => true,
                };
                length_of(&line) * (1.0 + if moves { slack } else { 0.0 }) + lead_a + lead_b
            })
            .collect()
    }
}

/// The way a cable runs through each of `points`: a port's out of it
/// (into it, at the last), a hole's along its axis the way the cable
/// goes, a surface's from the point before to the one after.
fn ways(points: &[(Point3, Option<Point3>, f64)]) -> Vec<Point3> {
    let n = points.len();
    (0..n)
        .map(|k| {
            let (at, along, _) = points[k];
            let from = if k > 0 { points[k - 1].0 } else { at };
            let to = if k + 1 < n { points[k + 1].0 } else { at };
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
/// its handles `s` long, sampled. Bowed out (`bow`, across): split in two
/// halves at its middle, the middle and the control points either side
/// of it pushed out together — so that it still leaves and arrives the
/// ways it must, and is the same curve with no bow.
fn bezier(a: Point3, ta: Point3, b: Point3, tb: Point3, s: f64, bow: Point3) -> Vec<Point3> {
    let cubic = |a: Point3, p1: Point3, p2: Point3, b: Point3, n: usize| {
        (0..=n).map(move |i| {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            a * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + b * (t * t * t)
        })
    };
    let (p1, p2) = (a + ta * s, b - tb * s);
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
    // Handles that make it as near an arc of a circle as a cubic comes:
    // 2/3 tan(θ/4) / sin(θ/2) of the chord, θ how far its way turns (a
    // third of the chord when it goes straight, two thirds round a half
    // turn): its bend spread evenly, not crowded into its ends.
    let turn = crate::math::angle_between(ta, tb);
    let turn = if turn.is_finite() {
        turn.clamp(1e-3, 3.0)
    } else {
        1e-3
    };
    let natural = chord * (2.0 / 3.0) * libm::tan(turn / 4.0) / libm::sin(turn / 2.0);
    let _ = bend_radius;
    let at = |s: f64, bow: Point3| bezier(a, ta, b, tb, s, bow);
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
        }
    }

    #[test]
    fn a_span_keeps_its_length_as_its_ends_come_together_and_go_apart() {
        let c = cable(Vec::new(), vec![300.0]);
        for d in [100.0, 200.0, 280.0] {
            let points = [
                (Point3::ZERO, Some(Point3::X), 0.0),
                (Point3::new(d, 0.0, 0.0), Some(-Point3::X), 0.0),
            ];
            let laid = c.laid_through(&points);
            assert!((laid.length - 300.0).abs() < 0.5, "{d}: {}", laid.length);
            assert!(laid.stretched.is_empty());
        }
        // Further apart than it is long: straight, and said to be.
        let points = [
            (Point3::ZERO, Some(Point3::X), 0.0),
            (Point3::new(400.0, 0.0, 0.0), Some(-Point3::X), 0.0),
        ];
        let laid = c.laid_through(&points);
        assert_eq!(laid.stretched.len(), 1);
    }

    #[test]
    fn a_cable_leaves_a_port_straight_and_is_told_where_it_bends_too_tight() {
        let c = cable(Vec::new(), vec![400.0]);
        let points = [
            (Point3::ZERO, Some(Point3::Z), 20.0),
            (Point3::new(150.0, 0.0, 0.0), Some(Point3::Z), 20.0),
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
