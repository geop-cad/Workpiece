//! What a fastener goes through: the layers of bodies along a line, found
//! where its head bears on them, all round the line.

use std::f64::consts::TAU;

use workpiece_boolean::{Holder, Solid};
use workpiece_core::math::Point3;

/// How many lines round the axis tell what is there.
const AROUND: usize = 8;
/// On how many of them material makes a layer: a hole near an edge, or a
/// slot, leaves some of them in the air.
const MOST: usize = 5;
/// In how many steps a body is looked through along the axis.
const STEPS: usize = 96;

/// Where a fastener goes: along `way` (a unit vector) through `at`, told
/// by what is `radius` off that.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// A point of the axis.
    pub at: Point3,
    /// The way the fastener goes in.
    pub way: Point3,
    /// How far off the axis the head bears.
    pub radius: f64,
}

/// A stretch of the axis with one body all round it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// Which body, as they were given.
    pub body: usize,
    /// How far along the axis it starts.
    pub from: f64,
    /// How far along it ends.
    pub to: f64,
}

impl Line {
    /// The point `t` along it.
    pub fn point(&self, t: f64) -> Point3 {
        self.at + self.way * t
    }

    /// The lines round it, `radius` off, by where each starts.
    fn around(&self, radius: f64) -> [Point3; AROUND] {
        let (a, b) = self.way.any_orthonormal_pair();
        std::array::from_fn(|k| {
            let turn = TAU * k as f64 / AROUND as f64;
            self.at + (a * libm::cos(turn) + b * libm::sin(turn)) * radius
        })
    }

    /// The stretch of it the box from `lo` to `hi` could reach: none, if it
    /// passes by.
    fn along(&self, lo: Point3, hi: Point3) -> Option<(f64, f64)> {
        let (middle, half) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
        let to = middle - self.at;
        let t = to.dot(self.way);
        let off = (to - self.way * t).length();
        (off <= half.length() + self.radius).then(|| {
            let far = half.dot(self.way.abs());
            (t - far, t + far)
        })
    }

    /// Whether nothing of `solid` is within `radius` of the axis from
    /// `from` to `to`: there is a hole for it already.
    pub(crate) fn is_free(&self, solid: &Holder<'_>, radius: f64, (from, to): (f64, f64)) -> bool {
        const DEEP: usize = 8;
        let off = [0.0, 0.5, 0.98].map(|share| self.around(radius * share));
        !(0..DEEP).any(|k| {
            let t = from + (to - from) * (k as f64 + 0.5) / DEEP as f64;
            let there = |p: &Point3| solid.holds(*p + self.way * t) != Some(false);
            off.iter().flatten().any(there)
        })
    }
}

/// The layers of `solids` along `line`, the first it comes to first.
pub fn layers(solids: &[&Solid], line: &Line) -> Vec<Layer> {
    let starts = line.around(line.radius);
    let mut all = Vec::new();
    for (body, solid) in solids.iter().enumerate() {
        let (lo, hi) = solid.extent();
        let Some((from, to)) = line.along(lo, hi) else {
            continue;
        };
        let holder = Holder::new(solid);
        let inside = |t: f64| {
            let held = |start: &&Point3| holder.holds(**start + line.way * t) == Some(true);
            starts.iter().filter(held).count() >= MOST
        };
        let step = (to - from) / STEPS as f64;
        let at = |k: usize| from + (k as f64 + 0.5) * step;
        // Where it changes between `a` and `b`, which are not alike.
        let change = |mut a: f64, mut b: f64| {
            let was = inside(a);
            for _ in 0..48 {
                let middle = (a + b) / 2.0;
                if inside(middle) == was {
                    a = middle;
                } else {
                    b = middle;
                }
            }
            (a + b) / 2.0
        };
        let mut open: Option<f64> = None;
        for k in 0..=STEPS {
            let now = k < STEPS && inside(at(k));
            match (open, now) {
                (None, true) => open = Some(change(at(k) - step, at(k))),
                (Some(since), false) => {
                    let to = change(at(k) - step, at(k));
                    all.push(Layer {
                        body,
                        from: since,
                        to,
                    });
                    open = None;
                }
                _ => {}
            }
        }
    }
    all.sort_by(|a, b| a.from.total_cmp(&b.from));
    all
}

/// Of `layers`, those a fastener takes together: from the first at `start`
/// or after it (none: the one the axis' own point is at, or nearest to,
/// and all that lie against it on either side), as long as each is no
/// more than `gap` from the last.
pub(crate) fn together(layers: &[Layer], start: Option<f64>, gap: f64) -> Vec<Layer> {
    let near = 1e-6 * (1.0 + gap);
    let away = |l: &Layer| l.from.max(-l.to).max(0.0);
    let first = match start {
        Some(start) => layers.iter().position(|l| l.to > start + near),
        None => (0..layers.len()).min_by(|a, b| away(&layers[*a]).total_cmp(&away(&layers[*b]))),
    };
    let Some(first) = first else {
        return Vec::new();
    };
    let mut stack = vec![layers[first]];
    let (mut from, mut to) = (layers[first].from, layers[first].to);
    for l in &layers[first + 1..] {
        if l.from > to + gap {
            break;
        }
        to = to.max(l.to);
        stack.push(*l);
    }
    if start.is_none() {
        for l in layers[..first].iter().rev() {
            if l.to < from - gap {
                break;
            }
            from = from.min(l.from);
            stack.insert(0, *l);
        }
    }
    stack
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slab(from: f64, to: f64) -> Solid {
        let lo = Point3::new(-10.0, -10.0, from);
        let axes = [Point3::X, Point3::Y, Point3::Z];
        workpiece_boolean::block("s", lo, axes, [20.0, 20.0, to - from]).expect("a slab")
    }

    #[test]
    fn layers_are_found_in_order_and_taken_together() {
        let all = [slab(5.0, 8.0), slab(0.0, 5.0), slab(20.0, 22.0)];
        let solids: Vec<&Solid> = all.iter().collect();
        let line = Line {
            at: Point3::new(1.0, 2.0, 8.0),
            way: -Point3::Z,
            radius: 3.0,
        };
        let found = layers(&solids, &line);
        let bodies: Vec<usize> = found.iter().map(|l| l.body).collect();
        assert_eq!(bodies, [2, 0, 1]);
        assert!(found[1].from.abs() < 1e-6 && (found[1].to - 3.0).abs() < 1e-6);
        // From the face down; and from a point of the wall both ways.
        for start in [Some(0.0), None] {
            let stack = together(&found, start, 5.0);
            assert_eq!(stack.iter().map(|l| l.body).collect::<Vec<_>>(), [0, 1]);
        }
        // Over the edge there is nothing to bear on.
        let off = Line {
            at: Point3::new(11.0, 0.0, 8.0),
            ..line
        };
        assert!(layers(&solids, &off).is_empty());
    }
}
