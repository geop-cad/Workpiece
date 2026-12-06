//! The layout of a sketch's dimensions, in the sketch's (u, v)
//! coordinates: what a drawing has of one (thin extension and dimension
//! lines, slender filled arrowheads, the value written along the line).
//!
//! It is the one place a sketch dimension is laid out: the sketcher's
//! canvas draws what it returns, and the 3D view draws the very same
//! shapes mapped through the sketch plane's frame, so that a dimension
//! stands in the model as it does in the sketch. It is pure and has no
//! camera: the view comes in as sizes (a pixel's length in the plane)
//! and the way the screen's right and up point in the plane.

use workpiece_core::handles::{CanvasShape, CanvasView, Tone};
use workpiece_core::math::Point2;

use crate::draw::dimension_text;
use crate::geometry::{angle, unit};
use crate::model::{Constraint, Id, Kind, SketchArgs};

/// The width of the thin lines, in pixels.
pub(crate) const THIN: f32 = 1.0;
/// Extension lines start this far from what they measure, and pass the
/// dimension line by this much (in pixels).
const GAP: f64 = 3.0;
const OVERSHOOT: f64 = 7.0;
/// The length of an arrowhead; dimension lines shorter than three of
/// them get their arrows outside (in pixels).
pub const ARROW: f64 = 12.0;
/// How far a dimension's text sits above its line (in pixels).
const TEXT_LIFT: f64 = 9.0;

/// The shapes of the dimension `c` of `args` in `view`, in `tone`. None
/// of them has anything but finite coordinates, and none lies farther
/// from what is measured than the dimension's own label does (and a few
/// pixels).
pub fn dimension(
    args: &SketchArgs,
    c: &Constraint,
    view: &CanvasView,
    tone: Tone,
) -> Vec<CanvasShape> {
    let mut pen = Dim {
        out: Vec::new(),
        view,
    };
    pen.dimension(args, c, tone);
    pen.out
}

struct Dim<'a> {
    out: Vec<CanvasShape>,
    view: &'a CanvasView,
}

impl Dim<'_> {
    fn px(&self, pixels: f64) -> f64 {
        pixels * self.view.pixel
    }

    fn thin(&mut self, a: Point2, b: Point2, tone: Tone) {
        self.out.push(CanvasShape::Polyline {
            points: vec![a, b],
            tone,
            width: THIN,
            dashed: false,
        });
    }

    fn line(&mut self, points: Vec<Point2>, tone: Tone) {
        if points.len() >= 2 {
            self.out.push(CanvasShape::Polyline {
                points,
                tone,
                width: THIN,
                dashed: false,
            });
        }
    }

    fn arrow(&mut self, tip: Point2, direction: Point2, tone: Tone) {
        self.out.push(CanvasShape::Arrowhead {
            tip,
            direction,
            tone,
        });
    }

    /// The direction text along `along` is written in, so it reads from
    /// the bottom or from the right of the view.
    fn reading(&self, along: Point2) -> Point2 {
        let (right, up) = (along.dot(self.view.right), along.dot(self.view.up));
        if right < -1e-6 || (right.abs() <= 1e-6 && up < 0.0) {
            -along
        } else {
            along
        }
    }

    /// A dimension's text on the line through `at` along `along`, lifted
    /// above it.
    fn text(&mut self, at: Point2, along: Point2, constraint: &Constraint, tone: Tone) {
        let along = self.reading(along);
        let (text, upper, lower) = dimension_text(constraint);
        self.out.push(CanvasShape::Text {
            at: at + along.perp() * self.px(TEXT_LIFT),
            along,
            text,
            upper,
            lower,
            tone,
            badge: false,
        });
    }

    /// A straight dimension between `a` and `b`, measured along `m`
    /// (unit), its line through `label`.
    fn linear(
        &mut self,
        a: Point2,
        b: Point2,
        m: Point2,
        c: &Constraint,
        label: Point2,
        tone: Tone,
    ) {
        let n = m.perp();
        let lift = (label - a).dot(n);
        let (a1, length) = (a + n * lift, (b - a).dot(m));
        let b1 = a1 + m * length;
        // Extension lines, from just off the feature to just past the line.
        let side = if lift < 0.0 { -1.0 } else { 1.0 };
        for (from, to) in [(a, a1), (b, b1)] {
            if from.distance(to) > self.px(GAP) {
                self.thin(
                    from + n * side * self.px(GAP),
                    to + n * side * self.px(OVERSHOOT),
                    tone,
                );
            }
        }
        // The dimension line reaches out to the text if that is beside it.
        let at = (label - a1).dot(m);
        let (lo, hi) = (length.min(0.0), length.max(0.0));
        let outside = length.abs() < self.px(3.0 * ARROW);
        let reach = if outside { self.px(1.8 * ARROW) } else { 0.0 };
        let (from, to) = (lo.min(at) - reach, hi.max(at) + reach);
        self.thin(a1 + m * from, a1 + m * to, tone);
        let out = if (length < 0.0) != outside { m } else { -m };
        self.arrow(a1, out, tone);
        self.arrow(b1, -out, tone);
        self.text(a1 + m * at, m, c, tone);
    }

    fn dimension(&mut self, args: &SketchArgs, c: &Constraint, tone: Tone) {
        let Some(d) = &c.dimension else {
            return;
        };
        let label = d.label;
        match c.kind {
            Kind::Distance(a, b) => {
                let (a, b) = (args.at(a), args.at(b));
                let m = (b - a).try_normalize().unwrap_or(Point2::X);
                self.linear(a, b, m, c, label, tone);
            }
            Kind::DistanceAlong { a, b, axis } => {
                self.linear(args.at(a), args.at(b), axis.unit(), c, label, tone);
            }
            Kind::PointLine { point, line } => {
                let (Some((a, b)), p) = (args.line(line), args.at(point)) else {
                    return;
                };
                let along = (b - a).try_normalize().unwrap_or(Point2::X);
                let foot = a + along * (p - a).dot(along);
                let m = (p - foot).try_normalize().unwrap_or(along.perp());
                // A diameter: from the point's mirror image in the axis
                // to the point.
                let from = if d.diameter { foot * 2.0 - p } else { foot };
                self.linear(from, p, m, c, label, tone);
            }
            Kind::Size(e) => {
                let Some((_, center, r)) = args.circle(e) else {
                    return;
                };
                let u = (label - center).try_normalize().unwrap_or(Point2::X);
                let reach = (label - center).length();
                let on = center + u * r;
                if d.diameter {
                    // Across the circle, an arrow at each end.
                    self.thin(center - u * r, center + u * reach.max(r), tone);
                    self.arrow(on, u, tone);
                    self.arrow(center - u * r, -u, tone);
                } else {
                    // From the center to the arc, or from outside onto it.
                    self.thin(center, center + u * reach.max(r), tone);
                    self.arrow(on, if reach > r { -u } else { u }, tone);
                }
                self.text(label, u, c, tone);
            }
            Kind::Angle(l1, l2) => self.angle(args, l1, l2, c, tone),
            Kind::Offset { a, b, .. } => {
                if let (Some((a1, a2)), Some((b1, _))) = (args.line(a), args.line(b)) {
                    // Between the lines, like a point's distance from one.
                    let along = (a2 - a1).try_normalize().unwrap_or(Point2::X);
                    let foot = a1 + along * (b1 - a1).dot(along);
                    let m = (b1 - foot).try_normalize().unwrap_or(along.perp());
                    self.linear(foot, b1, m, c, label, tone);
                } else if let (Some((_, center, r1)), Some((_, _, r2))) =
                    (args.circle(a), args.circle(b))
                {
                    // Between the circles, along the radius through the text.
                    let u = (label - center).try_normalize().unwrap_or(Point2::X);
                    self.linear(center + u * r1, center + u * r2, u, c, label, tone);
                }
            }
            _ => {}
        }
    }

    /// An angle: an arc about where the lines meet, through the text.
    fn angle(&mut self, args: &SketchArgs, l1: Id, l2: Id, c: &Constraint, tone: Tone) {
        let (Some((a1, b1)), Some((a2, b2)), Some(d)) =
            (args.line(l1), args.line(l2), c.dimension.as_ref())
        else {
            return;
        };
        let (d1, d2) = (b1 - a1, b2 - a2);
        let det = d1.perp_dot(d2);
        if det.abs() < 1e-12 {
            self.text(d.label, Point2::X, c, tone);
            return;
        }
        let meet = a1 + d1 * ((a2 - a1).perp_dot(d2) / det);
        let radius = meet.distance(d.label).max(self.px(2.0 * ARROW));
        let total = d.value.to_radians();
        // The sector from the first line's direction, or the one across
        // from it if the text is there.
        let mut from = angle(d1);
        let to_label = (angle(d.label - meet) - from).rem_euclid(std::f64::consts::TAU);
        if to_label > total
            && to_label >= std::f64::consts::PI
            && to_label <= std::f64::consts::PI + total
        {
            from += std::f64::consts::PI;
        }
        let steps = ((total.abs() / 0.05).ceil() as usize).max(2);
        let arc: Vec<Point2> = (0..=steps)
            .map(|k| meet + unit(from + total * k as f64 / steps as f64) * radius)
            .collect();
        let (start, end) = (arc[0], arc[steps]);
        self.line(arc, tone);
        self.arrow(start, -unit(from).perp(), tone);
        self.arrow(end, unit(from + total).perp(), tone);
        // Extension lines where the arc ends beyond a line.
        for ((a, b), end) in [((a1, b1), start), ((a2, b2), end)] {
            let dir = (end - meet).normalize_or_zero();
            let (sa, sb) = ((a - meet).dot(dir), (b - meet).dot(dir));
            let (lo, hi) = (sa.min(sb), sa.max(sb));
            if radius > hi {
                self.thin(
                    meet + dir * (hi + self.px(GAP)),
                    meet + dir * (radius + self.px(OVERSHOOT)),
                    tone,
                );
            } else if radius < lo {
                self.thin(
                    meet + dir * (lo - self.px(GAP)),
                    meet + dir * (radius - self.px(OVERSHOOT)),
                    tone,
                );
            }
        }
        let radial = (d.label - meet).try_normalize().unwrap_or(Point2::X);
        self.text(meet + radial * radius, radial.perp(), c, tone);
    }
}

/// The dimension `of` an annotation says a sketch's, laid out as the
/// sketcher lays it out: `None` for a sketch it has not the geometry of.
pub fn annotation(
    of: &workpiece_core::world::SketchOf,
    view: &CanvasView,
    tone: Tone,
) -> Option<Vec<CanvasShape>> {
    let args = of.geometry.get::<SketchArgs>()?;
    let constraint = args.constraints.get(&of.constraint)?;
    Some(dimension(args, constraint, view, tone))
}

/// The length of the sketch's view a spread is laid out for, in
/// pixels: about what its geometry fills of a window when fitted.
const SPREAD_VIEW: f64 = 900.0;

/// A straight dimension's ends, what it measures along (unit) and the
/// point its line is lifted from, as [`dimension`] lays it out; `None`
/// for a radius, a diameter of a circle and an angle.
fn measured(args: &SketchArgs, c: &Constraint) -> Option<(Point2, Point2, Point2)> {
    let d = c.dimension.as_ref()?;
    match c.kind {
        Kind::Distance(a, b) => {
            let (a, b) = (args.at(a), args.at(b));
            Some((a, b, (b - a).try_normalize().unwrap_or(Point2::X)))
        }
        Kind::DistanceAlong { a, b, axis } => Some((args.at(a), args.at(b), axis.unit())),
        Kind::PointLine { point, line } => {
            let (a, b) = args.line(line)?;
            let p = args.at(point);
            let along = (b - a).try_normalize().unwrap_or(Point2::X);
            let foot = a + along * (p - a).dot(along);
            let m = (p - foot).try_normalize().unwrap_or(along.perp());
            Some((if d.diameter { foot * 2.0 - p } else { foot }, p, m))
        }
        _ => None,
    }
}

/// Whether segments `a`–`b` and `c`–`d` meet (lying along each other
/// counts).
fn meets(a: Point2, b: Point2, c: Point2, d: Point2) -> bool {
    let side = |p: Point2, q: Point2, r: Point2| (q - p).perp_dot(r - p);
    let scale = (b - a).length().max((d - c).length()).max(1e-12);
    let eps = 1e-9 * scale * scale;
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    if d1.abs() <= eps && d2.abs() <= eps {
        // Along one line: whether their spans overlap.
        let m = (b - a).try_normalize().unwrap_or(Point2::X);
        let (s0, s1) = (0.0_f64, (b - a).dot(m));
        let (t0, t1) = ((c - a).dot(m), (d - a).dot(m));
        return s0.max(s1) > t0.min(t1) && t0.max(t1) > s0.min(s1);
    }
    (d1 > eps) != (d2 > eps)
        && (d1 < -eps) != (d2 < -eps)
        && (d3 > eps) != (d4 > eps)
        && (d3 < -eps) != (d4 < -eps)
}

/// Whether segment `a`–`b` passes through the box about `center` with
/// half sizes `half` (along the plane's axes).
fn crosses(a: Point2, b: Point2, center: Point2, half: Point2) -> bool {
    // Clipped against each slab in turn (Liang–Barsky).
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    let d = b - a;
    for (p, q) in [
        (-d.x, a.x - (center.x - half.x)),
        (d.x, (center.x + half.x) - a.x),
        (-d.y, a.y - (center.y - half.y)),
        (d.y, (center.y + half.y) - a.y),
    ] {
        if p.abs() < 1e-15 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

/// Lays out the texts of the dimensions `ids` of `args` where they keep
/// clear of the sketch's curves, of each other's texts and of each
/// other's lines: what a sketch made by a recipe has, whose dimensions
/// come without a place for their text. Each straight dimension's line
/// is moved off what it measures, a track at a time, the nearest free
/// track taken, its text along the line where it is free; the shortest
/// are laid first, nearest. Radii, diameters of circles and angles keep
/// their place. It is laid out for the sketch fitted to a window; at
/// other zooms the texts keep their order.
pub fn spread(args: &mut SketchArgs, ids: &[Id]) {
    // The curves, as segments (a circle's or an arc's as its square).
    let mut curves: Vec<(Point2, Point2)> = Vec::new();
    for (&id, e) in &args.entities {
        if e.construction {
            continue;
        }
        if let Some((a, b)) = args.line(id) {
            if matches!(e.shape, crate::model::Shape::Line(..)) {
                curves.push((a, b));
            }
        } else if let Some((_, c, r)) = args.circle(id) {
            let k = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(x, y)| c + Point2::new(x, y) * r);
            for i in 0..4 {
                curves.push((k[i], k[(i + 1) % 4]));
            }
        }
    }
    let (mut lo, mut hi) = (Point2::splat(f64::MAX), Point2::splat(f64::MIN));
    for &(a, b) in &curves {
        lo = lo.min(a).min(b);
        hi = hi.max(a).max(b);
    }
    if curves.is_empty() || !(hi - lo).is_finite() {
        return;
    }
    // A pixel's length, with the sketch fitted to the view.
    let px = (hi - lo).max_element().max(1e-9) / SPREAD_VIEW;
    let mut order: Vec<(f64, Id, Point2, Point2, Point2)> = ids
        .iter()
        .filter_map(|id| {
            let (a, b, m) = measured(args, args.constraints.get(id)?)?;
            Some(((b - a).dot(m).abs(), *id, a, b, m))
        })
        .collect();
    order.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
    // What is laid: the texts' boxes, and the dimension lines.
    let mut texts: Vec<(Point2, Point2)> = Vec::new();
    let mut lines: Vec<(Point2, Point2)> = Vec::new();
    let middle = (lo + hi) / 2.0;
    for (length, id, a, b, m) in order {
        let c = &args.constraints[&id];
        let (text, upper, lower) = dimension_text(c);
        let chars = (text.chars().count() + upper.len().max(lower.len())) as f64;
        // The text's box: along the line its width, across it its height
        // and the lift off the line, on either side.
        let (wide, high) = ((chars * 8.0 + 10.0) * px, (TEXT_LIFT + 10.0) * px);
        let half = (m * wide / 2.0).abs() + (m.perp() * high).abs();
        let n = m.perp();
        // Outwards first: away from the middle of the sketch.
        let out = if (a - middle).dot(n) + (b - a).dot(n) * 0.5 < 0.0 {
            -1.0
        } else {
            1.0
        };
        let step = 24.0 * px;
        let mut lifts = vec![0.0];
        for k in 1..60 {
            let k = f64::from(k);
            lifts.push(out * (k * step));
            lifts.push(-out * (k * step));
        }
        let span = b - a;
        let fractions = [0.5, 0.3, 0.7, 0.15, 0.85, 0.05, 0.95];
        let along = (span.dot(m)).abs();
        let mut chosen = None;
        // First where the line crosses no curve either; then anywhere.
        'find: for (pass, &lift) in lifts
            .iter()
            .map(|l| (0, l))
            .chain(lifts.iter().map(|l| (1, l)))
        {
            let a1 = a + n * lift;
            let b1 = a1 + m * span.dot(m);
            // A short line has its text beside it, past its end.
            let at: Vec<Point2> = if along < wide + 6.0 * ARROW * px {
                let beyond = m * (along / 2.0 + wide / 2.0 + 2.0 * ARROW * px);
                let mid = (a1 + b1) / 2.0;
                vec![mid + beyond, mid - beyond]
            } else {
                fractions.iter().map(|f| a1 + (b1 - a1) * *f).collect()
            };
            if pass == 0 {
                let inset = m * (2.0 * px) * span.dot(m).signum();
                let (p0, p1) = (a1 + inset, b1 - inset);
                if curves.iter().any(|&(c0, c1)| meets(p0, p1, c0, c1)) {
                    continue;
                }
            }
            for at in at {
                let clear = |&(p, q): &(Point2, Point2)| !crosses(p, q, at, half);
                let free = curves.iter().all(clear)
                    && lines.iter().all(clear)
                    && texts
                        .iter()
                        .all(|&(c, h)| (c - at).abs().cmpgt(h + half).any())
                    && texts.iter().all(|&(c, h)| !crosses(a1, b1, c, h));
                if free {
                    chosen = Some((at, a1, b1));
                    break 'find;
                }
            }
        }
        let _ = length;
        let (at, a1, b1) = chosen.unwrap_or_else(|| {
            let lift = *lifts.last().unwrap_or(&0.0);
            let a1 = a + n * lift;
            let b1 = a1 + m * span.dot(m);
            ((a1 + b1) / 2.0, a1, b1)
        });
        texts.push((at, half));
        lines.push((a1, b1));
        if let Some(d) = args
            .constraints
            .get_mut(&id)
            .and_then(|c| c.dimension.as_mut())
        {
            d.label = at;
        }
    }
}
