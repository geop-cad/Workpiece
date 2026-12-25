//! A harness laid out as a diagram on a sheet: its components as boxes
//! with their ports and pins, its wires between them in their colours,
//! what is placed and routed told from what is not. True to nothing but
//! what goes where.

use std::collections::BTreeMap;

use workpiece_core::handles::Ink;
use workpiece_core::math::Point2;
use workpiece_core::operation::Facts;
use workpiece_core::world::harness::{
    Colouring, Component, ComponentPart, Harness, HarnessWire, Pattern, WireEnd,
};
use workpiece_core::{Cache, Unit};

/// The size of the sheet a diagram is on.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Paper {
    /// 297 × 210 mm.
    #[default]
    A4,
    /// 420 × 297 mm.
    A3,
    /// 594 × 420 mm.
    A2,
    /// 841 × 594 mm.
    A1,
    /// 1189 × 841 mm.
    A0,
}

impl Paper {
    /// All of them, the smallest first.
    pub const ALL: [Paper; 5] = [Paper::A4, Paper::A3, Paper::A2, Paper::A1, Paper::A0];

    /// Its width and height.
    pub fn size(self) -> [f64; 2] {
        match self {
            Paper::A4 => [297.0, 210.0],
            Paper::A3 => [420.0, 297.0],
            Paper::A2 => [594.0, 420.0],
            Paper::A1 => [841.0, 594.0],
            Paper::A0 => [1189.0, 841.0],
        }
    }
}

/// How far what is on the sheet stays from its edge.
pub(crate) const MARGIN: f64 = 8.0;
const TITLE: f64 = 11.0;
const HEADER: f64 = 5.0;
const ROW: f64 = 3.8;
/// How far apart the conductors of a wire are drawn.
const APART: f64 = 1.0;
/// How thick each is drawn.
const PEN: f64 = 0.75;

const PLACED: [u8; 3] = [196, 230, 203];
const TO_PLACE: [u8; 3] = [253, 224, 160];
const PAPER: [u8; 3] = [255, 255, 255];
const INK: [u8; 3] = [12, 14, 18];
const SHADE: [u8; 3] = [238, 240, 243];
const DOT: [u8; 3] = [150, 155, 163];

/// What of a harness is there already: which step placed or designated
/// each component, and routed each wire.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Status {
    /// By component.
    pub placed: BTreeMap<String, String>,
    /// By wire, with how long it was cut.
    pub routed: BTreeMap<String, (String, Option<f64>)>,
    /// The unit the part's lengths are in.
    pub unit: Unit,
}

impl Status {
    /// That of the harness of the step `id`.
    pub fn of(facts: &Facts, cache: &Cache, id: &str) -> Self {
        let mut status = Self {
            unit: facts.unit,
            ..Self::default()
        };
        for (what, step) in facts.carried_out.get(id).into_iter().flatten() {
            if let Some(component) = what.strip_prefix(COMPONENT) {
                status.placed.insert(component.to_owned(), step.clone());
            } else if let Some(wire) = what.strip_prefix(WIRE) {
                let length = cache
                    .get(&format!("{step}/lengths"))
                    .filter(|kept| kept.len() > 1)
                    .map(|kept| kept[1..].iter().sum());
                status
                    .routed
                    .insert(wire.to_owned(), (step.clone(), length));
            }
        }
        status
    }

    /// The length `length` in words, in the part's unit.
    pub fn length_said(&self, length: f64) -> String {
        format!("{} {}", self.length(length), self.unit.label())
    }

    /// The length `length` to about a millimetre.
    pub fn length(&self, length: f64) -> String {
        match self.unit {
            Unit::Millimetre => format!("{length:.0}"),
            Unit::Metre => format!("{length:.3}"),
            Unit::Centimetre | Unit::Inch => format!("{length:.1}"),
        }
    }
}

/// What a step that carries out a component of a harness says of it.
pub(crate) const COMPONENT: &str = "component/";
/// What a step that carries out a wire of a harness says of it.
pub(crate) const WIRE: &str = "wire/";

/// A port of a component on the sheet.
struct LaidPort {
    name: String,
    /// The middle of its header, up the sheet.
    header: f64,
    /// The middle of each pin's row; none where its pins are not said.
    pins: Vec<f64>,
}

impl LaidPort {
    /// Where the pin `pin` is, up the sheet.
    fn pin(&self, pin: usize) -> f64 {
        self.pins.get(pin).copied().unwrap_or(self.header)
    }
}

/// A component on the sheet.
struct LaidBox {
    id: String,
    lo: Point2,
    hi: Point2,
    ports: Vec<LaidPort>,
}

/// A wire on the sheet.
struct LaidWire {
    id: String,
    /// Each conductor's line.
    cores: Vec<Vec<Point2>>,
    /// The line of them all together, between where they come together
    /// and part again.
    bundle: Vec<Point2>,
    /// Where its label stands.
    label: Point2,
}

/// What of a diagram the pointer is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spot {
    /// A component, by its id.
    Component(String),
    /// A port of one, by its name; its pin, by its place, if on that.
    Port(String, String, Option<usize>),
    /// A wire, by its id.
    Wire(String),
}

/// A harness laid out on a sheet.
pub(crate) struct Diagram {
    /// The sheet's width and height.
    pub size: [f64; 2],
    boxes: Vec<LaidBox>,
    wires: Vec<LaidWire>,
}

/// About how wide `text` is, its capitals `height` high.
fn wide(text: &str, height: f64) -> f64 {
    text.chars().count() as f64 * height * 0.78
}

/// What part a component is, in words.
pub(crate) fn part_said(part: &ComponentPart) -> String {
    match part {
        ComponentPart::Any => "a part to choose".to_owned(),
        ComponentPart::Library { designation, .. } => designation.clone(),
        ComponentPart::File { path, variant } => match variant {
            Some(variant) => format!("{path} [{variant}]"),
            None => path.clone(),
        },
    }
}

/// How wide and how high the box of `component` is.
pub(crate) fn box_size(component: &Component) -> [f64; 2] {
    let mut width: f64 = 44.0;
    width = width.max(wide(&component.name, 3.0) + 24.0);
    width = width.max(wide(&part_said(&component.part), 1.9) + 8.0);
    let mut height = TITLE + 2.0;
    for port in &component.ports {
        width = width.max(wide(&port.name, 2.2) + wide(&port.connector, 1.8) + 12.0);
        height += HEADER + ROW * port.pins.len() as f64 + 1.0;
        for pin in &port.pins {
            width = width.max(wide(&pin.words(), 2.0) + 12.0);
        }
    }
    [width.min(95.0), height]
}

/// The line that goes smoothly from `a`, level, to `b`, level, each
/// leaving to the side `sides` says.
fn curve(a: Point2, b: Point2, sides: [f64; 2]) -> Vec<Point2> {
    let reach = ((b.x - a.x).abs() * 0.5)
        .max((b.y - a.y).abs() * 0.35)
        .clamp(6.0, 90.0);
    let (p, q) = (
        a + Point2::X * (sides[0] * reach),
        b + Point2::X * (sides[1] * reach),
    );
    (0..=28)
        .map(|k| {
            let t = f64::from(k) / 28.0;
            let s = 1.0 - t;
            a * (s * s * s) + p * (3.0 * s * s * t) + q * (3.0 * s * t * t) + b * (t * t * t)
        })
        .collect()
}

/// The line from `a`, level, to the lane at `lane` across the sheet, up or
/// down along it and, level, to `b`; its corners as round as `round`.
fn stepped(a: Point2, b: Point2, lane: f64, round: f64) -> Vec<Point2> {
    let corners = [Point2::new(lane, a.y), Point2::new(lane, b.y)];
    let tall = (b.y - a.y).abs();
    if tall < 0.5 {
        return curve(a, b, [1.0, 1.0].map(|s: f64| s * (lane - a.x).signum()));
    }
    let mut line = vec![a];
    for (corner, from, to) in [(corners[0], a, corners[1]), (corners[1], corners[0], b)] {
        let level = (corner.x - from.x).abs().max((corner.x - to.x).abs());
        let r = round.min(tall / 2.0).min(level);
        let (p, q) = (
            corner + (from - corner).normalize_or_zero() * r,
            corner + (to - corner).normalize_or_zero() * r,
        );
        line.extend((0..=6).map(|k| {
            let t = f64::from(k) / 6.0;
            p * (1.0 - t) * (1.0 - t) + corner * (2.0 * t * (1.0 - t)) + q * (t * t)
        }));
    }
    line.push(b);
    line.dedup_by(|a, b| a.distance(*b) < 1e-9);
    line
}

/// The point of `line` a part `t` of its length along it.
fn along(line: &[Point2], t: f64) -> Point2 {
    let long: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = long * t;
    for w in line.windows(2) {
        let step = w[0].distance(w[1]);
        if left <= step && step > 0.0 {
            return w[0] + (w[1] - w[0]) * (left / step);
        }
        left -= step;
    }
    line.last().copied().unwrap_or_default()
}

/// The lanes taken beside the boxes: by where across the sheet they start
/// (boxes about above each other share them), how far out the next one is.
type Lanes = BTreeMap<i64, f64>;

/// `line` moved to its left by `by`.
fn beside(line: &[Point2], by: f64) -> Vec<Point2> {
    (0..line.len())
        .map(|k| {
            let d = line[(k + 1).min(line.len() - 1)] - line[k.saturating_sub(1)];
            line[k] + d.perp().normalize_or_zero() * by
        })
        .collect()
}

impl Diagram {
    /// `harness` laid out on a sheet of `size`.
    pub fn of(harness: &Harness, size: [f64; 2]) -> Self {
        let boxes: Vec<LaidBox> = harness
            .components
            .iter()
            .map(|c| {
                let [w, h] = box_size(c);
                let (x, top) = (c.at[0], size[1] - c.at[1]);
                let mut y = top - TITLE;
                let ports = c
                    .ports
                    .iter()
                    .map(|port| {
                        let header = y - HEADER / 2.0;
                        let pins = (0..port.pins.len())
                            .map(|k| y - HEADER - ROW * (k as f64 + 0.5))
                            .collect();
                        y -= HEADER + ROW * port.pins.len() as f64 + 1.0;
                        LaidPort {
                            name: port.name.clone(),
                            header,
                            pins,
                        }
                    })
                    .collect();
                LaidBox {
                    id: c.id.clone(),
                    lo: Point2::new(x, top - h),
                    hi: Point2::new(x + w, top),
                    ports,
                }
            })
            .collect();
        let mut diagram = Self {
            size,
            boxes,
            wires: Vec::new(),
        };
        // (Beside the boxes, each wire up and down in a lane of its own.)
        let mut lanes = Lanes::new();
        for wire in &harness.wires {
            let cores = harness.kind(&wire.kind).map_or(1, |t| t.conductors.len());
            if let Some(laid) = diagram.wire(wire, cores.max(1), &mut lanes) {
                diagram.wires.push(laid);
            }
        }
        diagram
    }

    fn found(&self, id: &str) -> Option<&LaidBox> {
        self.boxes.iter().find(|b| b.id == id)
    }

    /// `wire`, of `cores` conductors, laid from port to port.
    fn wire(&self, wire: &HarnessWire, cores: usize, lanes: &mut Lanes) -> Option<LaidWire> {
        let boxes = [
            self.found(&wire.ends[0].component)?,
            self.found(&wire.ends[1].component)?,
        ];
        // Each end leaves its box towards the other; of two above each
        // other, both to the right.
        let middle = boxes.map(|b| (b.lo.x + b.hi.x) / 2.0);
        let apart = (boxes[0].hi.x - boxes[0].lo.x + boxes[1].hi.x - boxes[1].lo.x) / 4.0;
        let sides = if middle[1] - middle[0] > apart {
            [1.0, -1.0]
        } else if middle[0] - middle[1] > apart {
            [-1.0, 1.0]
        } else {
            [1.0, 1.0]
        };
        let edge = |which: usize| match sides[which] > 0.0 {
            true => boxes[which].hi.x,
            false => boxes[which].lo.x,
        };
        let rows = |which: usize| -> Option<Vec<f64>> {
            let end: &WireEnd = &wire.ends[which];
            let port = boxes[which].ports.iter().find(|p| p.name == end.port)?;
            Some(
                (0..cores)
                    .map(|k| match port.pins.is_empty() {
                        true => port.header - APART * (k as f64 - (cores as f64 - 1.0) / 2.0),
                        false => port.pin(end.pin(k).unwrap_or(k)),
                    })
                    .collect(),
            )
        };
        let rows = [rows(0)?, rows(1)?];
        // Where its conductors come together, beside each box.
        let knots = [0, 1].map(|which| {
            let y = rows[which].iter().sum::<f64>() / cores as f64;
            Point2::new(edge(which) + sides[which] * 6.0, y)
        });
        // Its lane: right of the box, or the two, it leaves to the right.
        let start = [0, 1]
            .into_iter()
            .filter(|which| sides[*which] > 0.0)
            .map(edge)
            .fold(f64::NEG_INFINITY, f64::max);
        // (Clear of a wider box that stands between them.)
        let (low, high) = (knots[0].y.min(knots[1].y), knots[0].y.max(knots[1].y));
        let start = self
            .boxes
            .iter()
            .filter(|b| b.lo.x < start && b.lo.y < high && b.hi.y > low)
            .filter(|b| b.hi.x < start + 30.0)
            .map(|b| b.hi.x)
            .fold(start, f64::max);
        let half = APART * cores as f64 / 2.0;
        let out = lanes.entry((start / 20.0).round() as i64).or_insert(9.0);
        let mut lane = start + *out + half;
        *out += 2.0 * half + 2.0;
        // (In the gap between two, not past its end.)
        let room = match sides {
            [1.0, 1.0] => f64::INFINITY,
            [1.0, _] => knots[1].x - half - 3.0,
            _ => knots[0].x - half - 3.0,
        };
        let bundle = if room > start + 9.0 {
            if lane > room {
                lane = start + 9.0 + (lane - start - 9.0) % (room - start - 9.0);
            }
            stepped(knots[0], knots[1], lane, half + 2.0)
        } else {
            curve(knots[0], knots[1], sides)
        };
        // (The conductors beside each other in the order they leave the
        // first port in, so that they do not cross there.)
        let cores = (0..cores)
            .map(|k| {
                let by = APART * (k as f64 - (cores as f64 - 1.0) / 2.0);
                let mut lane = beside(&bundle, -by * sides[0]);
                let ends = [
                    Point2::new(edge(0), rows[0][k]),
                    Point2::new(edge(1), rows[1][k]),
                ];
                let fan = |from: Point2, to: Point2| -> Vec<Point2> {
                    (0..8)
                        .map(|i| {
                            let t = f64::from(i) / 8.0;
                            let s = t * t * (3.0 - 2.0 * t);
                            Point2::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * s)
                        })
                        .collect()
                };
                let mut line = fan(ends[0], lane[0]);
                let mut last = fan(ends[1], lane[lane.len() - 1]);
                last.reverse();
                line.append(&mut lane);
                line.append(&mut last);
                line
            })
            .collect();
        Some(LaidWire {
            id: wire.id.clone(),
            cores,
            label: self.free_label(&bundle),
            bundle,
        })
    }

    /// Where on the wire along `bundle` its label stands clear of those of
    /// the wires laid before it: about its middle, else further along it.
    fn free_label(&self, bundle: &[Point2]) -> Point2 {
        let clear = |at: &Point2| {
            let apart = |w: &LaidWire| {
                let d = (w.label - *at).abs();
                d.x > 22.0 || d.y > 4.5
            };
            self.wires.iter().all(apart)
        };
        [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8]
            .into_iter()
            .map(|t| along(bundle, t))
            .find(clear)
            .unwrap_or_else(|| along(bundle, 0.5))
    }

    /// What is under the pointer at `at`; a wire within `reach` of it.
    pub fn spot(&self, at: Point2, reach: f64) -> Option<Spot> {
        for b in self.boxes.iter().rev() {
            // (A pin's contact stands out of the box a little.)
            if at.x < b.lo.x - 1.5 || at.x > b.hi.x + 1.5 || at.y < b.lo.y || at.y > b.hi.y {
                continue;
            }
            for port in &b.ports {
                if (at.y - port.header).abs() <= HEADER / 2.0 {
                    return Some(Spot::Port(b.id.clone(), port.name.clone(), None));
                }
                if let Some(k) = port.pins.iter().position(|y| (at.y - y).abs() <= ROW / 2.0) {
                    return Some(Spot::Port(b.id.clone(), port.name.clone(), Some(k)));
                }
            }
            return Some(Spot::Component(b.id.clone()));
        }
        self.wires
            .iter()
            .flat_map(|w| w.cores.iter().map(move |line| (&w.id, line)))
            .map(|(id, line)| (id, from_line(at, line)))
            .filter(|(_, d)| *d <= reach.max(0.8))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| Spot::Wire(id.clone()))
    }

    /// The handles of the wire `id`: for each of its ends and each
    /// conductor, a little out of the box, the place it is held by to be
    /// dragged to another pin.
    pub fn knobs(&self, id: &str) -> Vec<(usize, usize, Point2)> {
        let Some(wire) = self.wires.iter().find(|w| w.id == id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (core, line) in wire.cores.iter().enumerate() {
            // (On its way from the pin to where the conductors meet.)
            if let (Some(a), Some(b)) = (line.get(4), line.len().checked_sub(5)) {
                out.push((0, core, *a));
                out.push((1, core, line[b]));
            }
        }
        out
    }

    /// Where `spot` is on the sheet: what a line to it is drawn from.
    pub fn at(&self, spot: &Spot) -> Option<Point2> {
        match spot {
            Spot::Component(id) => {
                let b = self.found(id)?;
                Some(Point2::new((b.lo.x + b.hi.x) / 2.0, b.hi.y - TITLE / 2.0))
            }
            Spot::Port(id, name, pin) => {
                let b = self.found(id)?;
                let port = b.ports.iter().find(|p| p.name == *name)?;
                let y = pin.map_or(port.header, |k| port.pin(k));
                Some(Point2::new(b.hi.x, y))
            }
            Spot::Wire(id) => {
                let wire = self.wires.iter().find(|w| w.id == *id)?;
                Some(wire.label)
            }
        }
    }

    /// The outline of `spot`, to mark it with.
    pub fn outline(&self, spot: &Spot) -> Vec<Vec<Point2>> {
        let around = |lo: Point2, hi: Point2| {
            vec![vec![
                lo,
                Point2::new(hi.x, lo.y),
                hi,
                Point2::new(lo.x, hi.y),
                lo,
            ]]
        };
        match spot {
            Spot::Component(id) => self
                .found(id)
                .map_or(Vec::new(), |b| around(b.lo - 0.8, b.hi + 0.8)),
            Spot::Port(id, name, pin) => {
                let Some(b) = self.found(id) else {
                    return Vec::new();
                };
                let Some(port) = b.ports.iter().find(|p| p.name == *name) else {
                    return Vec::new();
                };
                let (y, half) = match pin {
                    Some(k) => (port.pin(*k), ROW / 2.0),
                    None => (port.header, HEADER / 2.0),
                };
                around(Point2::new(b.lo.x, y - half), Point2::new(b.hi.x, y + half))
            }
            Spot::Wire(id) => {
                let Some(wire) = self.wires.iter().find(|w| w.id == *id) else {
                    return Vec::new();
                };
                let half = APART * wire.cores.len() as f64 / 2.0 + 0.8;
                vec![beside(&wire.bundle, half), beside(&wire.bundle, -half)]
            }
        }
    }

    /// What is on the sheet: `harness` as it was laid out, by its
    /// `status`.
    pub fn ink(&self, harness: &Harness, status: &Status) -> Vec<Ink> {
        let mut ink = Vec::new();
        for (component, b) in harness.components.iter().zip(&self.boxes) {
            let placed = status.placed.contains_key(&component.id);
            draw_box(&mut ink, component, b, placed);
        }
        for laid in &self.wires {
            let Some(wire) = harness.wire(&laid.id) else {
                continue;
            };
            draw_wire(&mut ink, harness, wire, laid, status);
        }
        for laid in &self.wires {
            if let Some(wire) = harness.wire(&laid.id) {
                draw_label(&mut ink, wire, laid, status);
            }
        }
        ink
    }
}

/// How far `p` is from `line`.
fn from_line(p: Point2, line: &[Point2]) -> f64 {
    line.windows(2)
        .map(|w| {
            let d = w[1] - w[0];
            let t = ((p - w[0]).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0);
            p.distance(w[0] + d * t)
        })
        .fold(f64::INFINITY, f64::min)
}

fn fill(ink: &mut Vec<Ink>, lo: Point2, hi: Point2, colour: [u8; 3]) {
    let (b, d) = (Point2::new(hi.x, lo.y), Point2::new(lo.x, hi.y));
    for corners in [[lo, b, hi], [lo, hi, d]] {
        ink.push(Ink::Fill { corners, colour });
    }
}

/// A line `width` thick in `colour`; with `dashes`, only that long, that
/// far apart.
fn line(
    ink: &mut Vec<Ink>,
    points: &[Point2],
    width: f64,
    colour: [u8; 3],
    dashes: Option<[f64; 2]>,
) {
    let mut piece = |a: Point2, b: Point2| {
        let Some(way) = (b - a).try_normalize() else {
            return;
        };
        // (Squared off a little past its ends: pieces that turn meet.)
        let (across, on) = (way.perp() * (width / 2.0), way * (width * 0.2));
        let (a, b) = (a - on, b + on);
        for corners in [
            [a - across, b - across, b + across],
            [a - across, b + across, a + across],
        ] {
            ink.push(Ink::Fill { corners, colour });
        }
    };
    let Some([on, off]) = dashes else {
        for w in points.windows(2) {
            piece(w[0], w[1]);
        }
        return;
    };
    let mut gone = 0.0;
    for w in points.windows(2) {
        let length = w[0].distance(w[1]);
        let mut at = 0.0;
        while at < length {
            let phase = (gone + at).rem_euclid(on + off);
            let (drawn, left) = match phase < on {
                true => (true, on - phase),
                false => (false, on + off - phase),
            };
            let step = left.max(1e-6).min(length - at);
            if drawn {
                let along = |t: f64| w[0] + (w[1] - w[0]) * (t / length);
                piece(along(at), along(at + step));
            }
            at += step;
        }
        gone += length;
    }
}

fn text(
    ink: &mut Vec<Ink>,
    at: Point2,
    said: impl Into<String>,
    height: f64,
    along: f64,
    room: f64,
) {
    ink.push(Ink::Text {
        at,
        text: said.into(),
        height,
        anchor: [along, 0.5],
        angle: 0.0,
        room,
        preview: false,
    });
}

fn draw_box(ink: &mut Vec<Ink>, component: &Component, b: &LaidBox, placed: bool) {
    let (lo, hi) = (b.lo, b.hi);
    let width = hi.x - lo.x;
    fill(ink, lo, hi, PAPER);
    let title = Point2::new(lo.x, hi.y - TITLE);
    fill(ink, title, hi, if placed { PLACED } else { TO_PLACE });
    text(
        ink,
        Point2::new(lo.x + 2.5, hi.y - 4.0),
        &component.name,
        3.0,
        0.0,
        width - 20.0,
    );
    let status = if placed { "placed" } else { "to place" };
    text(
        ink,
        Point2::new(hi.x - 2.5, hi.y - 4.0),
        status,
        1.8,
        1.0,
        14.0,
    );
    text(
        ink,
        Point2::new(lo.x + 2.5, hi.y - 8.6),
        part_said(&component.part),
        1.9,
        0.0,
        width - 5.0,
    );
    for (port, laid) in component.ports.iter().zip(&b.ports) {
        let (y, half) = (laid.header, HEADER / 2.0);
        fill(
            ink,
            Point2::new(lo.x, y - half),
            Point2::new(hi.x, y + half),
            SHADE,
        );
        let name = wide(&port.name, 2.2);
        text(
            ink,
            Point2::new(lo.x + 2.5, y),
            &port.name,
            2.2,
            0.0,
            width * 0.6,
        );
        let mut plug = port.connector.clone();
        if port.tail.is_some() {
            plug.push_str(", on a lead");
        }
        text(
            ink,
            Point2::new(hi.x - 2.5, y),
            plug,
            1.8,
            1.0,
            (width - name.min(width * 0.6) - 7.0).max(6.0),
        );
        for (pin, y) in port.pins.iter().zip(&laid.pins) {
            text(
                ink,
                Point2::new((lo.x + hi.x) / 2.0, *y),
                pin.words(),
                2.0,
                0.5,
                width - 8.0,
            );
            for x in [lo.x, hi.x] {
                let at = Point2::new(x, *y);
                fill(ink, at - 0.6, at + 0.6, DOT);
            }
        }
    }
    let outline = |points: Vec<Point2>, width: f64| Ink::Stroke {
        points,
        width,
        dashes: Vec::new(),
        preview: false,
    };
    ink.push(outline(
        vec![lo, Point2::new(hi.x, lo.y), hi, Point2::new(lo.x, hi.y), lo],
        0.35,
    ));
    ink.push(outline(vec![title, Point2::new(hi.x, title.y)], 0.25));
}

/// A line in the colours of `colouring`, `width` thick, edged so that a
/// light one shows on the paper.
fn coloured(ink: &mut Vec<Ink>, points: &[Point2], width: f64, colouring: &Colouring, done: bool) {
    // (What is not routed yet is drawn with gaps.)
    let gaps = (!done).then_some([4.0, 1.6]);
    line(ink, points, width + 0.25, INK, gaps);
    line(ink, points, width, colouring.colour, gaps);
    let thin = width * 0.36;
    match colouring.pattern {
        Pattern::Plain => {}
        Pattern::Stripe => line(ink, points, thin, colouring.mark, gaps),
        Pattern::Spiral => line(ink, points, width * 0.7, colouring.mark, Some([1.0, 2.2])),
        Pattern::Rings => line(ink, points, width, colouring.mark, Some([0.7, 3.3])),
    }
}

fn draw_wire(
    ink: &mut Vec<Ink>,
    harness: &Harness,
    wire: &HarnessWire,
    laid: &LaidWire,
    status: &Status,
) {
    let kind = harness.kind(&wire.kind);
    let done = status.routed.contains_key(&wire.id);
    for (k, points) in laid.cores.iter().enumerate() {
        let colouring = kind
            .and_then(|t| t.conductors.get(k).copied())
            .unwrap_or_default();
        coloured(ink, points, PEN, &colouring, done);
    }
    // (A shield: a dashed line about them all.)
    if kind.is_some_and(|t| t.shielded) {
        let half = APART * laid.cores.len() as f64 / 2.0 + 0.9;
        for side in [half, -half] {
            line(ink, &beside(&laid.bundle, side), 0.3, INK, Some([1.4, 1.0]));
        }
    }
    if let Some(jacket) = kind.and_then(|t| t.jacket) {
        let width = APART * laid.cores.len() as f64 + 0.8;
        coloured(ink, &laid.bundle, width, &jacket, done);
    }
}

/// The label of `wire`, laid as `laid`, and how long it is once it is
/// routed: over all the wires.
fn draw_label(ink: &mut Vec<Ink>, wire: &HarnessWire, laid: &LaidWire, status: &Status) {
    let at = &laid.label;
    let routed = status.routed.get(&wire.id);
    let said = match routed {
        Some((_, Some(length))) => format!("{} · {}", wire.label, status.length_said(*length)),
        _ => wire.label.clone(),
    };
    let half = Point2::new(wide(&said, 2.0) / 2.0 + 1.0, 1.9);
    fill(ink, *at - half - 0.2, *at + half + 0.2, INK);
    fill(ink, *at - half, *at + half, PAPER);
    text(ink, *at, said, 2.0, 0.5, 2.0 * half.x - 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wire_goes_level_out_and_up_or_down_its_lane() {
        let (a, b) = (Point2::new(0.0, 0.0), Point2::new(60.0, 40.0));
        let line = stepped(a, b, 20.0, 4.0);
        assert_eq!((line[0], *line.last().unwrap()), (a, b));
        // (Within its corners, and never back across the sheet.)
        assert!(
            line.windows(2)
                .all(|w| w[1].x >= w[0].x - 1e-9 && w[1].y >= w[0].y - 1e-9)
        );
        assert!(along(&line, 0.5).x == 20.0);
        // Round behind both its ends, where both leave to the right.
        let line = stepped(a, Point2::new(-10.0, -30.0), 20.0, 4.0);
        let most = line.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        assert!((most - 20.0).abs() < 1e-9);
    }
}
