//! Dimensions as a person gives them: [`redimension`] says a sketch's
//! sizes anew (where a shape starts, then how wide and how high it is,
//! not where each of its sides is from the origin), adding what is
//! missing, and [`arrange`] lays their texts out where they keep clear of
//! the curves and of each other, outside the shape where they can be.

use std::collections::{BTreeMap, BTreeSet};

use workpiece_core::handles::{CanvasShape, CanvasView, Tone};
use workpiece_core::math::Point2;

use crate::draw::dimension_text;
use crate::geometry::angle;
use crate::layout::{ARROW, dimension};
use crate::model::{Constraint, DimTolerance, Id, Kind, Shape, SketchArgs, SketchAxis};

/// How many pixels wide and high the sketch itself is taken to show.
const SHOWN: Point2 = Point2::new(700.0, 480.0);
/// The first dimension line stands this far from the shape, and each
/// further one from the one before (in pixels).
const FIRST: f64 = 30.0;
const TRACK: f64 = 27.0;

/// A text's box: its middle, the way it is written in, half its size.
#[derive(Clone, Copy)]
struct Written {
    at: Point2,
    along: Point2,
    half: Point2,
}

impl Written {
    fn corners(&self) -> [Point2; 4] {
        let (u, v) = (self.along * self.half.x, self.along.perp() * self.half.y);
        [
            self.at - u - v,
            self.at + u - v,
            self.at + u + v,
            self.at - u + v,
        ]
    }

    fn over(&self, other: &Self) -> bool {
        // (Apart along one side of the one or the other, or over it.)
        let (a, b) = (self.corners(), other.corners());
        ![
            self.along,
            self.along.perp(),
            other.along,
            other.along.perp(),
        ]
        .iter()
        .any(|n| {
            let span = |c: &[Point2; 4]| {
                c.iter()
                    .map(|p| p.dot(*n))
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                        (lo.min(v), hi.max(v))
                    })
            };
            let ((a0, a1), (b0, b1)) = (span(&a), span(&b));
            a1 <= b0 || b1 <= a0
        })
    }

    fn on(&self, (p, q): (Point2, Point2)) -> bool {
        let own = |p: Point2| {
            let d = p - self.at;
            Point2::new(d.dot(self.along), d.dot(self.along.perp()))
        };
        crate::layout::crosses(own(p), own(q), Point2::ZERO, self.half)
    }
}

/// A dimension as it is laid out: its text, its dimension line and arcs,
/// and the lines out to it.
#[derive(Clone, Default)]
struct Laid {
    text: Option<Written>,
    lines: Vec<(Point2, Point2)>,
    out: Vec<(Point2, Point2)>,
}

fn laid(args: &SketchArgs, c: &Constraint, view: &CanvasView) -> Laid {
    let mut laid = Laid::default();
    let (text, upper, lower) = dimension_text(c);
    let letters = (text.chars().count() + upper.len().max(lower.len())) as f64;
    let shapes = dimension(args, c, view, Tone::Dimension);
    let along = shapes.iter().find_map(|s| match s {
        CanvasShape::Text { along, .. } => Some(*along),
        _ => None,
    });
    let radial = matches!(c.kind, Kind::Size(_) | Kind::Angle(..));
    for shape in shapes {
        match shape {
            CanvasShape::Polyline { points, .. } => {
                for pair in points.windows(2) {
                    let way = (pair[1] - pair[0]).normalize_or_zero();
                    let main = radial || along.is_some_and(|m| way.dot(m).abs() > 0.5);
                    if main { &mut laid.lines } else { &mut laid.out }.push((pair[0], pair[1]));
                }
            }
            CanvasShape::Text { at, along, .. } => {
                laid.text = Some(Written {
                    at,
                    along,
                    half: Point2::new(letters * 4.4 + 5.0, 8.0) * view.pixel,
                });
            }
            _ => {}
        }
    }
    laid
}

/// Whether two segments cross, or lie on each other: not where one only
/// ends on the other.
fn cross(a: (Point2, Point2), b: (Point2, Point2)) -> bool {
    let cut = |(p, q): (Point2, Point2)| {
        let by = (q - p) * 1e-3;
        (p + by, q - by)
    };
    let (a, b) = (cut(a), cut(b));
    crate::layout::meets(a.0, a.1, b.0, b.1)
}

/// The curves of `args` as segments, and whether each is of the profile.
fn segments(args: &SketchArgs) -> Vec<((Point2, Point2), bool)> {
    let mut out = Vec::new();
    for (&id, e) in &args.entities {
        if args.is_endless(id) || args.is_axis(id) {
            continue;
        }
        let mut run = |points: Vec<Point2>| {
            out.extend(points.windows(2).map(|w| ((w[0], w[1]), !e.construction)));
        };
        match &e.shape {
            Shape::Line(a, b) => run(vec![args.at(*a), args.at(*b)]),
            Shape::Spline { control, .. } => run(control.iter().map(|p| args.at(*p)).collect()),
            Shape::Arc { start, end, .. } => {
                if let Some((_, c, r)) = args.circle(id) {
                    let (from, to) = (angle(args.at(*start) - c), angle(args.at(*end) - c));
                    let by = (to - from).rem_euclid(std::f64::consts::TAU);
                    run((0..=16)
                        .map(|k| c + crate::geometry::unit(from + by * f64::from(k) / 16.0) * r)
                        .collect());
                }
            }
            _ => {
                if let Some((_, c, r)) = args.circle(id) {
                    let full = std::f64::consts::TAU;
                    run((0..=24)
                        .map(|k| c + crate::geometry::unit(full * f64::from(k) / 24.0) * r)
                        .collect());
                }
            }
        }
    }
    out
}

/// Where the text of dimension `c` might stand, and how unusual each
/// place is.
fn choices(
    args: &SketchArgs,
    c: &Constraint,
    (lo, hi): (Point2, Point2),
    px: f64,
) -> Vec<(Point2, f64)> {
    let mut out = Vec::new();
    let Some(d) = &c.dimension else { return out };
    let (text, upper, lower) = dimension_text(c);
    let wide = ((text.chars().count() + upper.len().max(lower.len())) as f64 * 8.8 + 10.0) * px;
    if let Some((a, b, m)) = crate::layout::measured(args, c) {
        let n = m.perp();
        let length = (b - a).dot(m);
        let corners = [lo, hi, Point2::new(lo.x, hi.y), Point2::new(hi.x, lo.y)];
        let far = |sign: f64| {
            corners
                .iter()
                .map(|p| (*p - a).dot(n) * sign)
                .fold(f64::NEG_INFINITY, f64::max)
        };
        let near = |sign: f64| (0.0_f64).max((b - a).dot(n) * sign);
        // Which side is the nearer way out.
        let mut lifts: Vec<(f64, f64)> = Vec::new();
        for sign in [1.0, -1.0] {
            let (edge, own) = (far(sign), near(sign));
            for k in 0..9 {
                let k = f64::from(k);
                let way = (edge - own).max(0.0) / px;
                lifts.push((
                    sign * (edge + (FIRST + k * TRACK) * px),
                    0.9 * k + way * 0.012,
                ));
            }
            // (In the shape, beside what it measures, is the exception.)
            for k in 0..4 {
                let lift = own + (FIRST + f64::from(k) * TRACK) * px;
                if lift < edge {
                    lifts.push((sign * lift, 5.0 + 0.9 * f64::from(k)));
                }
            }
        }
        for (lift, cost) in lifts {
            let from = a + n * lift;
            if length.abs() < wide.max(3.0 * ARROW * px) {
                // A short one has its text beside it.
                let beyond = length.abs() / 2.0 + wide / 2.0 + 2.2 * ARROW * px;
                for side in [1.0, -1.0] {
                    out.push((from + m * (length / 2.0 + side * beyond), cost + 0.6));
                }
            } else {
                for (at, more) in [(0.5, 0.0), (0.32, 0.8), (0.68, 0.8)] {
                    out.push((from + m * (length * at), cost + more));
                }
            }
        }
        return out;
    }
    match c.kind {
        Kind::Size(e) => {
            let Some((_, at, r)) = args.circle(e) else {
                return out;
            };
            // (An arc is pointed at where it is.)
            let on = |way: Point2| match args.entities[&e].shape {
                Shape::Arc { start, end, .. } => {
                    let from = angle(args.at(start) - at);
                    let whole = (angle(args.at(end) - at) - from).rem_euclid(std::f64::consts::TAU);
                    (angle(way) - from).rem_euclid(std::f64::consts::TAU) <= whole
                }
                _ => true,
            };
            for k in 0..24 {
                let way = crate::geometry::unit(std::f64::consts::TAU * f64::from(k) / 24.0);
                let slant = if k % 3 == 0 && k % 6 != 0 { 0.0 } else { 0.7 };
                let off = if on(way) { 0.0 } else { 12.0 };
                for (step, reach) in [18.0, 40.0, 66.0, 100.0, 140.0, 190.0].iter().enumerate() {
                    out.push((
                        at + way * (r + wide / 2.0 + reach * px),
                        slant + off + 0.8 * step as f64,
                    ));
                }
                if r > wide + 2.0 * ARROW * px {
                    out.push((at + way * (r * 0.55), slant + off + 2.5));
                }
            }
        }
        Kind::Angle(l1, l2) => {
            let (Some((a1, b1)), Some((a2, b2))) = (args.line(l1), args.line(l2)) else {
                return out;
            };
            let (d1, d2) = (b1 - a1, b2 - a2);
            let det = d1.perp_dot(d2);
            if det.abs() < 1e-12 {
                return out;
            }
            let meet = a1 + d1 * ((a2 - a1).perp_dot(d2) / det);
            let total = d.value.to_radians();
            for (turned, more) in [(0.0, 0.0), (std::f64::consts::PI, 3.0)] {
                for (at, off) in [(0.5, 0.0), (0.3, 0.6), (0.7, 0.6)] {
                    let way = crate::geometry::unit(angle(d1) + turned + total * at);
                    for k in 0..14 {
                        let k = f64::from(k);
                        out.push((meet + way * ((46.0 + 24.0 * k) * px), more + off + 0.5 * k));
                    }
                }
            }
        }
        _ => {
            // (Beside where it is, all round.)
            for k in 0..16 {
                let way = crate::geometry::unit(std::f64::consts::TAU * f64::from(k) / 16.0);
                for step in 0..6 {
                    let far = f64::from(step) * TRACK * px;
                    out.push((d.label + way * far, f64::from(step)));
                }
            }
        }
    }
    out
}

/// What the dimensions of a sketch are laid out around.
struct Frame {
    curves: Vec<((Point2, Point2), bool)>,
    lo: Point2,
    hi: Point2,
    view: CanvasView,
    ids: Vec<Id>,
}

impl Frame {
    fn new(args: &SketchArgs) -> Option<Self> {
        let curves = segments(args);
        let (mut lo, mut hi) = (Point2::ZERO, Point2::ZERO);
        let own: Vec<Point2> = curves
            .iter()
            .filter(|(_, own)| *own)
            .chain(&curves)
            .flat_map(|((a, b), _)| [*a, *b])
            .collect();
        if let Some(first) = own.first() {
            (lo, hi) = own
                .iter()
                .fold((*first, *first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        }
        // (A few points alone: about them, and what they are measured from.)
        let ids: Vec<Id> = args
            .constraints
            .iter()
            .filter(|(_, c)| c.dimension.is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            if let Some((a, b, _)) = crate::layout::measured(args, &args.constraints[id])
                && own.is_empty()
            {
                (lo, hi) = (lo.min(a).min(b), hi.max(a).max(b));
            }
        }
        let size = hi - lo;
        if !size.is_finite() || size.max_element() <= 0.0 {
            return None;
        }
        // (What is measured from far off: seen from further away.)
        let (mut a0, mut a1) = (lo, hi);
        for id in &ids {
            if let Some((a, b, _)) = crate::layout::measured(args, &args.constraints[id]) {
                (a0, a1) = (a0.min(a).min(b), a1.max(a).max(b));
            }
        }
        let own_px = (size / SHOWN).max_element();
        let px = ((a1 - a0) / SHOWN)
            .max_element()
            .clamp(own_px, 2.5 * own_px);
        let view = CanvasView {
            pixel: px,
            right: Point2::X,
            up: Point2::Y,
            middle: (lo + hi) / 2.0,
        };
        Some(Self {
            curves,
            lo,
            hi,
            view,
            ids,
        })
    }
}

/// How many dimension texts of `args` stand on a curve of the profile, on
/// another text or on another dimension's line, with the sketch fitted to
/// its view: none, laid out well.
pub fn overlaps(args: &SketchArgs) -> usize {
    let Some(frame) = Frame::new(args) else {
        return 0;
    };
    let all: Vec<Laid> = frame
        .ids
        .iter()
        .map(|id| laid(args, &args.constraints[id], &frame.view))
        .collect();
    let mut bad = 0;
    for (k, one) in all.iter().enumerate() {
        let Some(text) = one.text else { continue };
        let on_curve = frame.curves.iter().any(|(c, own)| *own && text.on(*c));
        let on_other = all.iter().enumerate().any(|(j, other)| {
            j != k
                && (other.text.is_some_and(|t| j > k && t.over(&text))
                    || other.lines.iter().chain(&other.out).any(|l| text.on(*l)))
        });
        bad += usize::from(on_curve || on_other);
    }
    bad
}

/// Lays the texts of all dimensions of `args` out anew: outside the shape
/// where they can be, the shorter nearer to it, each clear of the curves,
/// of the other texts and of the other dimensions' lines. Nothing but
/// where the texts stand changes. (The sizes are those of a sketch fitted
/// to its view; from nearer there is more room.)
pub fn arrange(args: &mut SketchArgs) {
    let Some(Frame {
        curves,
        lo,
        hi,
        view,
        ids,
    }) = Frame::new(args)
    else {
        return;
    };
    let (size, px) = (hi - lo, view.pixel);
    // The shortest first: they stand nearest.
    let mut order: Vec<(f64, Id)> = ids
        .iter()
        .map(|id| {
            let long = crate::layout::measured(args, &args.constraints[id])
                .map_or(0.0, |(a, b, m)| (b - a).dot(m).abs());
            (long, *id)
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut stand: BTreeMap<Id, Laid> = BTreeMap::new();
    for round in 0..4 {
        let mut moved = false;
        for &(_, id) in &order {
            let mut c = args.constraints[&id].clone();
            stand.remove(&id);
            let mut best: Option<(f64, Point2, Laid)> = None;
            let mut all = choices(args, &c, (lo, hi), px);
            all.sort_by(|a, b| a.1.total_cmp(&b.1));
            for (label, unusual) in all {
                if best.as_ref().is_some_and(|b| b.0 <= unusual) {
                    break;
                }
                if let Some(d) = &mut c.dimension {
                    d.label = label;
                }
                let new = laid(args, &c, &view);
                let cost = unusual + in_the_way(&new, &curves, &stand);
                if best.as_ref().is_none_or(|b| cost < b.0) {
                    best = Some((cost, label, new));
                }
            }
            if let Some((_, label, new)) = best {
                if let Some(d) = args.dimension_mut(id) {
                    moved |= d.label.distance(label) > 1e-9 * size.max_element();
                    d.label = label;
                }
                stand.insert(id, new);
            }
        }
        if round > 0 && !moved {
            break;
        }
    }
}

/// How much of `new` runs over the curves and over what stands there.
fn in_the_way(new: &Laid, curves: &[((Point2, Point2), bool)], stand: &BTreeMap<Id, Laid>) -> f64 {
    let mut cost = 0.0;
    for (curve, own) in curves {
        let (over, along) = if *own { (60.0, 5.0) } else { (25.0, 1.0) };
        if new.text.is_some_and(|t| t.on(*curve)) {
            cost += over;
        }
        cost += along * new.lines.iter().filter(|l| cross(**l, *curve)).count() as f64;
        cost += 0.8 * new.out.iter().filter(|l| cross(**l, *curve)).count() as f64;
    }
    for other in stand.values() {
        if let (Some(a), Some(b)) = (&new.text, &other.text)
            && a.over(b)
        {
            cost += 400.0;
        }
        for (text, of) in [(&new.text, other), (&other.text, new)] {
            if let Some(text) = text {
                cost += 60.0 * of.lines.iter().filter(|l| text.on(**l)).count() as f64;
                cost += 40.0 * of.out.iter().filter(|l| text.on(**l)).count() as f64;
            }
        }
        for a in &new.lines {
            cost += 12.0 * other.lines.iter().filter(|b| cross(*a, **b)).count() as f64;
            cost += 6.0 * other.out.iter().filter(|b| cross(*a, **b)).count() as f64;
        }
        for a in &new.out {
            cost += 6.0 * other.lines.iter().filter(|b| cross(*a, **b)).count() as f64;
        }
    }
    cost
}

/// The points that stand at one place along each axis, by what holds them
/// there: which class each point is in.
struct Classes {
    of: BTreeMap<Id, Id>,
}

impl Classes {
    fn new(args: &SketchArgs, axis: SketchAxis) -> Self {
        let mut classes = Self {
            of: args.points.keys().map(|p| (*p, *p)).collect(),
        };
        let Some(origin) = args.origin() else {
            return classes;
        };
        for c in args.constraints.values() {
            match c.kind {
                Kind::Coincident(a, b) => classes.join(a, b),
                // (Level with each other: at one place upwards.)
                Kind::Along { a, b, axis: way } if way != axis => classes.join(a, b),
                Kind::PointOn { point, entity }
                    if args.plane_axis(axis.other()) == Some(entity) =>
                {
                    classes.join(point, origin);
                }
                // (Mirror images in the axis itself are level.)
                Kind::Symmetric { a, b, line } if args.plane_axis(axis) == Some(line) => {
                    classes.join(a, b);
                }
                _ => {}
            }
        }
        classes
    }

    fn join(&mut self, a: Id, b: Id) {
        let (Some(&a), Some(&b)) = (self.of.get(&a), self.of.get(&b)) else {
            return;
        };
        for c in self.of.values_mut() {
            if *c == a {
                *c = b;
            }
        }
    }

    fn get(&self, p: Id) -> Option<Id> {
        self.of.get(&p).copied()
    }
}

/// Whether a dimension is one that may be said another way: nobody gave
/// it a name, a formula or a tolerance, and it holds.
fn plain(c: &Constraint) -> bool {
    c.dimension.as_ref().is_some_and(|d| {
        !d.driven && d.formula.is_none() && d.name.is_none() && d.tolerance == DimTolerance::General
    })
}

/// The shapes of a sketch: the points of what hangs together, without
/// what is only construction.
fn outlines(args: &SketchArgs) -> Vec<BTreeSet<Id>> {
    let mut out: Vec<BTreeSet<Id>> = Vec::new();
    for (&id, e) in &args.entities {
        let of_model = e.projected.is_some() || e.section;
        if args.is_axis(id) || args.is_endless(id) || e.construction || of_model {
            continue;
        }
        let mut points: BTreeSet<Id> = args.points_of(id).into_iter().collect();
        let (with, without): (Vec<_>, Vec<_>) =
            out.into_iter().partition(|o| !o.is_disjoint(&points));
        points.extend(with.into_iter().flatten());
        out = without;
        out.push(points);
    }
    out
}

/// A way to say how far two places along an axis are apart.
struct Link {
    weight: f64,
    a: Id,
    b: Id,
    /// They are at one place: said so, without a number.
    same: bool,
}

/// The ways to say where the classes `among` are along `axis`, the more
/// usual the lighter: how long a shape is and its sides are, then where
/// it starts, then how far on from there the rest is.
fn links(
    args: &SketchArgs,
    axis: SketchAxis,
    classes: &Classes,
    among: &BTreeSet<Id>,
    shapes: &[BTreeSet<Id>],
) -> Vec<Link> {
    let along = |p: Id| args.at(p).dot(axis.unit());
    let across = |p: Id| args.at(p).dot(axis.other().unit());
    let near = 1e-9 * args.scale();
    let Some(origin) = args.origin() else {
        return Vec::new();
    };
    let members = |class: Id| -> Vec<Id> {
        classes
            .of
            .iter()
            .filter(|(_, c)| **c == class)
            .map(|(p, _)| *p)
            .collect()
    };
    // Between two classes from the two points nearest across.
    let closest = |a: Id, b: Id, within: Option<&BTreeSet<Id>>| -> Option<(Id, Id)> {
        let mut best: Option<(f64, Id, Id)> = None;
        for p in members(a) {
            for q in members(b) {
                if within.is_some_and(|w| {
                    (!w.contains(&p) && p != origin) || (!w.contains(&q) && q != origin)
                }) {
                    continue;
                }
                let far = (across(p) - across(q)).abs();
                if best.is_none_or(|b| far < b.0 - near) {
                    best = Some((far, p, q));
                }
            }
        }
        best.map(|(_, p, q)| (p, q))
    };
    let mut out = Vec::new();
    let mut add = |weight: f64, pair: Option<(Id, Id)>| {
        if let Some((a, b)) = pair {
            let same = (along(a) - along(b)).abs() <= near;
            // (What is at one place is said to be before all else.)
            let weight = if same { -1.0 } else { weight };
            out.push(Link { weight, a, b, same });
        }
    };
    let zero = classes.get(origin);
    let mut starts: Vec<Id> = Vec::new();
    for shape in shapes {
        let mut own: Vec<Id> = shape
            .iter()
            .filter_map(|p| classes.get(*p))
            .filter(|c| among.contains(c))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        own.sort_by(|a, b| along(*a).total_cmp(&along(*b)));
        let (Some(&first), Some(&last)) = (own.first(), own.last()) else {
            continue;
        };
        // Where it starts: at the origin if it has that, else its side
        // nearest to it.
        let start = match zero.filter(|z| own.contains(z)) {
            Some(zero) => zero,
            None if along(last).abs() < along(first).abs() - near => last,
            None => first,
        };
        starts.push(start);
        add(0.5, closest(first, last, Some(shape)));
        for e in args.entities.values() {
            if let Shape::Line(a, b) = e.shape
                && !e.construction
                && shape.contains(&a)
                && let (Some(ca), Some(cb)) = (classes.get(a), classes.get(b))
                && ca != cb
                && among.contains(&ca)
                && among.contains(&cb)
            {
                // (A side that runs along the axis is as long as that.)
                let straight = (across(a) - across(b)).abs() <= near;
                add(if straight { 1.0 } else { 3.2 }, Some((a, b)));
            }
        }
        for &c in own.iter().filter(|c| **c != start) {
            add(3.0, closest(start, c, Some(shape)));
        }
    }
    // What stands either side of the origin as far: how far apart.
    let either_side = |classes: &[Id], weight: f64| -> Vec<(f64, Id, Id)> {
        let mut out = Vec::new();
        for (k, &a) in classes.iter().enumerate() {
            for &b in &classes[k + 1..] {
                if (along(a) + along(b)).abs() <= near {
                    out.push((weight, a, b));
                }
            }
        }
        out
    };
    // Where each shape starts, and lone points: from the origin, or from
    // the one before of a row.
    let mut lone: Vec<Id> = among
        .iter()
        .copied()
        .filter(|c| {
            !shapes
                .iter()
                .any(|s| s.len() > 1 && s.iter().any(|p| classes.get(*p) == Some(*c)))
        })
        .collect();
    lone.sort_by(|a, b| along(*a).total_cmp(&along(*b)));
    lone.retain(|c| Some(*c) != zero);
    for pair in lone.windows(2) {
        add(2.5, closest(pair[0], pair[1], None));
    }
    for (weight, a, b) in either_side(&starts, 1.9)
        .into_iter()
        .chain(either_side(&lone, 2.2))
    {
        add(weight, closest(a, b, None));
    }
    for &c in among {
        if let Some(zero) = zero
            && c != zero
        {
            let weight = match (starts.contains(&c), lone.contains(&c)) {
                (true, _) => 2.0,
                // (Of a row, the one nearest the origin.)
                (_, true) => 2.6 + 0.1 * along(c).abs() / args.scale(),
                _ => 4.0,
            };
            add(weight, closest(zero, c, None).map(|(_, p)| (origin, p)));
        }
    }
    // (And whatever else there is.)
    let all: Vec<Id> = among.iter().copied().collect();
    for (k, &a) in all.iter().enumerate() {
        for &b in &all[k + 1..] {
            add(9.0, closest(a, b, None));
        }
    }
    out.sort_by(|a, b| {
        let long = |l: &Link| (along(l.a) - along(l.b)).abs();
        a.weight
            .total_cmp(&b.weight)
            .then(long(a).total_cmp(&long(b)))
            .then((a.a, a.b).cmp(&(b.a, b.b)))
    });
    out
}

/// A length without the last digits' noise.
fn round(v: f64) -> f64 {
    let r = (v * 1e9).round() / 1e9;
    if (r - v).abs() <= 1e-9 { r } else { v }
}

/// Whether `new` holds as much as `old` did, without anything twice, and
/// stands where it stood.
fn as_good(old: &SketchArgs, new: &SketchArgs) -> bool {
    let (was, is) = (old.diagnose(), new.diagnose());
    is.solved && is.dof <= was.dof && is.conflicting.is_empty() && {
        let near = 1e-7 * old.scale();
        is.redundant.len() <= was.redundant.len()
            && old
                .points
                .keys()
                .filter(|p| new.points.contains_key(p))
                .all(|p| old.at(*p).distance(new.at(*p)) <= near)
    }
}

/// Says the sizes of `args` anew as a person does: a shape by where it
/// starts and how wide and high it is, its steps by how long they are, a
/// row of points by the first and how far apart they are, what is about
/// an axis as symmetric, what is equal once. What is missing until
/// nothing can move is added. Nothing moves; dimensions with a name, a
/// formula or a tolerance, and those of `keep`, stay as they are. The
/// texts are then laid out by [`arrange`].
pub fn redimension(args: &mut SketchArgs, keep: &BTreeSet<Id>) {
    angles_forward(args, keep);
    one_middle(args, keep);
    alike(args, keep);
    for axis in [SketchAxis::U, SketchAxis::V] {
        said_anew(args, axis, keep);
    }
    for axis in [SketchAxis::U, SketchAxis::V] {
        symmetric(args, axis, keep);
    }
    for axis in [SketchAxis::U, SketchAxis::V] {
        same_shapes(args, axis, keep);
    }
    // (Said anew, more of them may be held together than were.)
    one_middle(args, keep);
    complete(args);
    said_twice(args, keep);
    arrange(args);
}

/// Angles that go backwards, from the first line to the second, as those
/// from the second to the first: 10°, not −10°.
fn angles_forward(args: &mut SketchArgs, keep: &BTreeSet<Id>) {
    for (id, c) in &mut args.constraints {
        let Kind::Angle(a, b) = c.kind else { continue };
        if let Some(dimension) = &mut c.dimension
            && dimension.value < 0.0
            && dimension.formula.is_none()
            && !keep.contains(id)
        {
            dimension.value = -dimension.value;
            c.kind = Kind::Angle(b, a);
        }
    }
}

/// The middles of shapes about one place as one point: a rectangle drawn
/// about the middle of another shares it, and nothing has to hold the two
/// together.
fn one_middle(args: &mut SketchArgs, keep: &BTreeSet<Id>) {
    let of_model = args.projected_points();
    let middles: Vec<Id> = args
        .constraints
        .values()
        .filter_map(|c| match c.kind {
            Kind::Midpoint { point, .. } => Some(point),
            _ => None,
        })
        .filter(|p| args.entities_at(*p).is_empty() && !of_model.contains_key(p))
        .collect();
    let origin = args.origin();
    for p in middles {
        let [across, up] = [SketchAxis::U, SketchAxis::V].map(|axis| Classes::new(args, axis));
        let one = |q: &Id| across.of.get(q) == across.of.get(&p) && up.of.get(q) == up.of.get(&p);
        let Some(other) = args.points.keys().copied().find(|q| {
            *q != p
                && (*q < p || !args.entities_at(*q).is_empty())
                && Some(*q) != origin
                && !of_model.contains_key(q)
                && one(q)
        }) else {
            continue;
        };
        let mut new = args.clone();
        new.constraints.retain(|_, c| {
            for q in points_in(&mut c.kind) {
                if *q == p {
                    *q = other;
                }
            }
            !matches!(c.kind,
                Kind::Coincident(a, b)
                | Kind::Along { a, b, .. }
                | Kind::Distance(a, b)
                | Kind::DistanceAlong { a, b, .. } if a == b)
        });
        new.points.remove(&p);
        // (What was said of both is said once.)
        let mut said: Vec<Kind> = Vec::new();
        new.constraints.retain(|_, c| {
            let once = !said.contains(&c.kind);
            said.push(c.kind);
            once
        });
        if keep.iter().all(|id| new.constraints.contains_key(id)) && as_good(args, &new) {
            *args = new;
        }
    }
}

/// The points `kind` names, to be changed.
fn points_in(kind: &mut Kind) -> Vec<&mut Id> {
    match kind {
        Kind::Coincident(a, b)
        | Kind::Distance(a, b)
        | Kind::Along { a, b, .. }
        | Kind::DistanceAlong { a, b, .. }
        | Kind::Symmetric { a, b, .. } => vec![a, b],
        Kind::PointOn { point, .. }
        | Kind::Midpoint { point, .. }
        | Kind::PointLine { point, .. }
        | Kind::PointRound { point, .. } => vec![point],
        _ => Vec::new(),
    }
}

/// Takes away the dimensions the rest says already: a width that follows
/// from what the shape is symmetric to.
fn said_twice(args: &mut SketchArgs, keep: &BTreeSet<Id>) {
    let all: Vec<Id> = args
        .constraints
        .iter()
        .filter(|(id, c)| !keep.contains(id) && plain(c))
        .map(|(id, _)| *id)
        .collect();
    for id in all.into_iter().rev() {
        let mut new = args.clone();
        new.constraints.remove(&id);
        if as_good(args, &new) {
            *args = new;
        }
    }
}

/// Circles by their diameter, and those as large as another as equal to
/// it.
fn alike(args: &mut SketchArgs, keep: &BTreeSet<Id>) {
    // (A whole circle is given by its diameter: that is what is drilled.)
    let radii: Vec<Id> = args
        .constraints
        .iter()
        .filter(|(id, c)| {
            !keep.contains(id) && plain(c) && c.dimension.as_ref().is_some_and(|d| !d.diameter)
        })
        .filter(|(_, c)| {
            matches!(c.kind, Kind::Size(e) if args
                .entities
                .get(&e)
                .is_some_and(|e| matches!(e.shape, Shape::Circle { .. })))
        })
        .map(|(id, _)| *id)
        .collect();
    for id in radii {
        args.set_diameter(id, true);
    }
    let sizes: Vec<(Id, Id, f64, bool)> = args
        .constraints
        .iter()
        .filter(|(id, c)| !keep.contains(id) && plain(c))
        .filter_map(|(id, c)| match c.kind {
            Kind::Size(e) => {
                let d = c.dimension.as_ref()?;
                Some((*id, e, args.circle(e)?.2, d.diameter))
            }
            _ => None,
        })
        .collect();
    let mut first: Vec<(Id, f64)> = Vec::new();
    for (id, e, r, _) in sizes {
        let near = 1e-9 * args.scale();
        match first.iter().find(|(_, s)| (s - r).abs() <= near) {
            Some(&(one, _)) => {
                let mut new = args.clone();
                new.constraints.remove(&id);
                new.constrain(Kind::Equal(one, e));
                if as_good(args, &new) {
                    *args = new;
                }
            }
            None => first.push((e, r)),
        }
    }
}

/// Where things are along `axis`, said as a person does.
fn said_anew(args: &mut SketchArgs, axis: SketchAxis, keep: &BTreeSet<Id>) {
    let classes = Classes::new(args, axis);
    // The dimensions there are, as links between classes: what hangs
    // together by them is said by others, as many.
    let old: Vec<(Id, Id, Id)> = args
        .constraints
        .iter()
        .filter(|(id, c)| !keep.contains(id) && plain(c))
        .filter_map(|(id, c)| match c.kind {
            Kind::DistanceAlong { a, b, axis: way } if way == axis => {
                Some((*id, classes.get(a)?, classes.get(b)?))
            }
            _ => None,
        })
        .collect();
    if old.is_empty() {
        return;
    }
    let mut group = Classes {
        of: classes.of.values().map(|c| (*c, *c)).collect(),
    };
    for (_, a, b) in &old {
        group.join(*a, *b);
    }
    let shapes = outlines(args);
    let together: BTreeSet<Id> = old.iter().filter_map(|(_, a, _)| group.get(*a)).collect();
    for whole in together {
        let among: BTreeSet<Id> = group
            .of
            .iter()
            .filter(|(_, g)| **g == whole)
            .map(|(c, _)| *c)
            .collect();
        let gone: Vec<Id> = old
            .iter()
            .filter(|(_, a, _)| among.contains(a))
            .map(|(id, ..)| *id)
            .collect();
        let mut bare = args.clone();
        for id in &gone {
            bare.constraints.remove(id);
        }
        let mut new = bare.clone();
        let mut said = Vec::new();
        let mut tree = Classes {
            of: among.iter().map(|c| (*c, *c)).collect(),
        };
        for link in links(args, axis, &classes, &among, &shapes) {
            let (Some(ca), Some(cb)) = (classes.get(link.a), classes.get(link.b)) else {
                continue;
            };
            if tree.get(ca) == tree.get(cb) {
                continue;
            }
            tree.join(ca, cb);
            say(&mut new, axis, &link);
            said.push(link);
        }
        new.solve();
        if as_good(args, &new) {
            *args = new;
            continue;
        }
        // (Other constraints say some of it: only what is still free.)
        let mut left = bare.diagnose();
        for link in &said {
            let mut more = bare.clone();
            say(&mut more, axis, link);
            let is = more.diagnose();
            if is.solved && is.dof < left.dof && is.redundant.len() <= left.redundant.len() {
                (bare, left) = (more, is);
            }
        }
        bare.solve();
        if as_good(args, &bare) {
            *args = bare;
        }
    }
}

fn say(args: &mut SketchArgs, axis: SketchAxis, link: &Link) {
    let (a, b) = (link.a, link.b);
    if link.same {
        args.constrain(Kind::Along {
            a,
            b,
            axis: axis.other(),
        });
        return;
    }
    let long = (args.at(b) - args.at(a)).dot(axis.unit()).abs();
    let middle = (args.at(a) + args.at(b)) / 2.0;
    args.dimension(Kind::DistanceAlong { a, b, axis }, round(long), middle);
}

/// A shape as far to the one side of the origin as to the other: said to
/// be symmetric, where its width is given, not how far one side is.
fn symmetric(args: &mut SketchArgs, axis: SketchAxis, keep: &BTreeSet<Id>) {
    let Some(origin) = args.origin() else { return };
    let Some(mirror) = args.plane_axis(axis.other()) else {
        return;
    };
    let from_origin: Vec<(Id, Id)> = args
        .constraints
        .iter()
        .filter(|(id, c)| !keep.contains(id) && plain(c))
        .filter_map(|(id, c)| match c.kind {
            Kind::DistanceAlong { a, b, axis: way } if way == axis => match (a, b) {
                (a, b) if a == origin => Some((*id, b)),
                (a, b) if b == origin => Some((*id, a)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let near = 1e-9 * args.scale();
    for (id, p) in from_origin {
        let at = args.at(p);
        let image = at - axis.unit() * (2.0 * at.dot(axis.unit()));
        // Level with it and as far on the other side, the width between
        // them given already.
        let classes = Classes::new(args, axis);
        let width = |q: Id| {
            args.constraints.values().any(|c| match c.kind {
                Kind::DistanceAlong { a, b, axis: way } if way == axis => {
                    let of = [classes.get(a), classes.get(b)];
                    of.contains(&classes.get(p)) && of.contains(&classes.get(q))
                }
                _ => false,
            })
        };
        let Some(q) = args
            .points
            .keys()
            .copied()
            .find(|q| *q != p && args.at(*q).distance(image) <= near && width(*q))
        else {
            continue;
        };
        let mut new = args.clone();
        new.constraints.remove(&id);
        // (Symmetric, they are level as well.)
        let level = new.constraints.iter().find_map(|(id, c)| match c.kind {
            Kind::Along { a, b, axis: way }
                if way == axis && [(p, q), (q, p)].contains(&(a, b)) =>
            {
                Some(*id)
            }
            _ => None,
        });
        if let Some(level) = level {
            new.constraints.remove(&level);
        }
        new.constrain(Kind::Symmetric {
            a: p,
            b: q,
            line: mirror,
        });
        new.solve();
        if as_good(args, &new) {
            *args = new;
        }
    }
}

/// Shapes as wide and high as one before them: their sides are as long as
/// that one's, not dimensioned once more.
fn same_shapes(args: &mut SketchArgs, axis: SketchAxis, keep: &BTreeSet<Id>) {
    let near = 1e-9 * args.scale();
    let shapes = outlines(args);
    let size = |args: &SketchArgs, shape: &BTreeSet<Id>| {
        let (lo, hi) = shape.iter().map(|p| args.at(*p)).fold(
            (Point2::splat(f64::MAX), Point2::splat(f64::MIN)),
            |(lo, hi), p| (lo.min(p), hi.max(p)),
        );
        hi - lo
    };
    let classes = Classes::new(args, axis);
    // The side of `shape` along the axis between two places, or as long.
    let side = |args: &SketchArgs, shape: &BTreeSet<Id>, fits: &dyn Fn(Id, Id) -> bool| {
        args.entities.iter().find_map(|(id, e)| match e.shape {
            Shape::Line(a, b)
                if !e.construction
                    && shape.contains(&a)
                    && (args.at(a) - args.at(b)).dot(axis.other().unit()).abs() <= near
                    && fits(a, b) =>
            {
                Some(*id)
            }
            _ => None,
        })
    };
    let sizes: Vec<(Id, Id, Id, f64)> = args
        .constraints
        .iter()
        .filter(|(id, c)| !keep.contains(id) && plain(c))
        .filter_map(|(id, c)| match c.kind {
            Kind::DistanceAlong { a, b, axis: way } if way == axis => {
                Some((*id, a, b, c.dimension.as_ref()?.value))
            }
            _ => None,
        })
        .collect();
    let mut first: Vec<(usize, Id, f64)> = Vec::new();
    for (id, a, b, long) in sizes {
        let Some(k) = shapes.iter().position(|s| s.contains(&a) && s.contains(&b)) else {
            continue;
        };
        let ends = [classes.get(a), classes.get(b)];
        let Some(line) = side(args, &shapes[k], &|p, q| {
            let (p, q) = (classes.get(p), classes.get(q));
            p != q && ends.contains(&p) && ends.contains(&q)
        }) else {
            continue;
        };
        let twin = first.iter().find(|(j, _, l)| {
            *j != k
                && (l - long).abs() <= near
                && size(args, &shapes[*j]).distance(size(args, &shapes[k])) <= 4.0 * near
        });
        match twin {
            Some(&(_, one, _)) => {
                let mut new = args.clone();
                new.constraints.remove(&id);
                new.constrain(Kind::Equal(one, line));
                new.solve();
                if as_good(args, &new) {
                    *args = new;
                }
            }
            None => first.push((k, line, long)),
        }
    }
}

/// Adds dimensions until nothing of `args` can move: sizes of what is
/// round, then where things are, then angles.
fn complete(args: &mut SketchArgs) {
    let mut left = args.diagnose();
    if left.dof == 0 || !left.solved {
        return;
    }
    let mut take = |args: &mut SketchArgs, new: SketchArgs| {
        let is = new.diagnose();
        if is.solved && is.dof < left.dof && is.redundant.len() <= left.redundant.len() {
            *args = new;
            left = is;
        }
        left.dof == 0
    };
    let round_ones: Vec<Id> = args
        .entities
        .iter()
        .filter(|(id, e)| {
            e.projected.is_none()
                && matches!(e.shape, Shape::Circle { .. } | Shape::Arc { .. })
                && args.circle(**id).is_some()
        })
        .map(|(id, _)| *id)
        .collect();
    let mut sizes: Vec<(Id, f64)> = Vec::new();
    for e in round_ones {
        let Some((_, at, r)) = args.circle(e) else {
            continue;
        };
        let near = 1e-6 * args.scale();
        let whole = matches!(args.entities[&e].shape, Shape::Circle { .. });
        let mut new = args.clone();
        match sizes.iter().find(|(_, s)| (s - r).abs() <= near) {
            Some((one, _)) => {
                new.constrain(Kind::Equal(*one, e));
            }
            None => {
                let value = if whole { 2.0 * r } else { r };
                new.dimension_of(Kind::Size(e), round(value), at, whole);
            }
        }
        sizes.push((e, r));
        if take(args, new) {
            return;
        }
    }
    let shapes = outlines(args);
    // (What the model gives stands where it is, however many points it
    // has.)
    let of_model = args.projected_points();
    for axis in [SketchAxis::U, SketchAxis::V] {
        let classes = Classes::new(args, axis);
        let among: BTreeSet<Id> = args
            .points
            .keys()
            .filter(|p| !args.is_axis_end(**p) && !of_model.contains_key(p))
            .filter_map(|p| classes.get(*p))
            .collect();
        for link in links(args, axis, &classes, &among, &shapes) {
            let mut new = args.clone();
            say(&mut new, axis, &link);
            if take(args, new) {
                return;
            }
        }
    }
}
