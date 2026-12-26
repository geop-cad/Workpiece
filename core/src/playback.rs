//! What a step plays in the 3D view while it is edited: parts going in,
//! one step after another, as an assembly film shows them — the parts
//! come in along their ways (stretched over what they go past, where
//! they give way), settle in their places and stay a moment; then the
//! next step.

use std::sync::Arc;

use crate::math::Point3;
use crate::world::{Viewpoint, World};

/// How long a step's parts take to come in, in seconds.
pub const COMING: f64 = 1.2;
/// How long they then stay before the next step, in seconds.
pub const STAYING: f64 = 0.8;

/// What the 3D view plays while a step is edited.
#[derive(Debug, Clone)]
pub enum Playback {
    /// Steps worked out (see [`Shot`]), played from the step `from` (from
    /// 0) on, while `playing`; else that step shows with its parts in
    /// their places.
    Shots {
        /// The steps.
        shots: Arc<Vec<Shot>>,
        /// Which is played first.
        from: usize,
        /// Whether they play.
        playing: bool,
    },
    /// The part the edited step places, going in once, in the world as
    /// the step leaves it (which the interface has, and the step does
    /// not). `run` counts the times it was asked for: each new one plays
    /// it again.
    Inserting {
        /// The placed part, by the name it is placed under.
        instance: String,
        /// How many times it was asked for.
        run: u32,
    },
    /// Being worked out: said so over the view.
    Preparing,
}

/// A step as it is played: the assembly as it leaves it (in its own
/// frame: a subassembly's step shows the subassembly alone), the parts
/// it puts in and their ways, what it says and from where it is seen.
#[derive(Debug, Clone)]
pub struct Shot {
    /// The assembly as the step leaves it.
    pub world: Arc<World>,
    /// Its parts that come in.
    pub movers: Vec<Mover>,
    /// The cables it lays, by name: each from its first end on, as far as
    /// parts would have come in.
    pub laying: Vec<String>,
    /// What it says: its number and the parts it puts in.
    pub caption: String,
    /// What is said of how it is done.
    pub notes: Vec<String>,
    /// From where it is seen, in the frame of `world`.
    pub view: Viewpoint,
}

/// A part that comes in: the way it goes, and how it gives way on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Mover {
    /// The part, by the name it is placed under.
    pub instance: String,
    /// How far from its place it is along its way, in the frame of the
    /// world it is placed in: from the first point, outside, to the last
    /// before its place.
    pub path: Vec<Point3>,
    /// Of a part that gives way, about which point and axis (in the frame
    /// of the world it is placed in) and by how much it is stretched (or
    /// squeezed, under one) across the axis on its way.
    pub stretch: Option<(Point3, Point3, f64)>,
    /// What it goes through on its way, by name: nothing, if it finds a
    /// way clear.
    pub through: Vec<String>,
}

impl Mover {
    /// How far from its place it is at `out` along its way: 1, where it
    /// starts; 0, in its place.
    pub fn offset(&self, out: f64) -> Point3 {
        along(&self.path, out)
    }

    /// How much it is stretched across its axis at `out` along its way:
    /// as much as it is from the start until it is near its place, then
    /// back to its own size as it gets there.
    pub fn stretched(&self, out: f64) -> f64 {
        match self.stretch {
            Some((_, _, by)) if out > 0.0 => 1.0 + (by - 1.0) * ease((out * 4.0).min(1.0)),
            _ => 1.0,
        }
    }
}

/// Where along `path` (and on to its place) a part is at `s`: 1, the
/// first point; 0, its place. By length, so it goes at one speed.
pub fn along(path: &[Point3], s: f64) -> Point3 {
    let legs: Vec<Point3> = path.iter().copied().chain([Point3::ZERO]).collect();
    let lengths: Vec<f64> = legs.windows(2).map(|w| (w[1] - w[0]).length()).collect();
    let total: f64 = lengths.iter().sum();
    if total <= 0.0 {
        return Point3::ZERO;
    }
    let mut left = (1.0 - s.clamp(0.0, 1.0)) * total;
    for (k, l) in lengths.iter().enumerate() {
        if left <= *l {
            let t = if *l > 0.0 { left / l } else { 0.0 };
            return legs[k] + (legs[k + 1] - legs[k]) * t;
        }
        left -= l;
    }
    Point3::ZERO
}

/// Slow at both ends: what moves starts and stops gently.
pub fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where a played step is at `time` seconds into it: how far its parts
/// are out along their ways (1 at the start, 0 once they are in), and
/// whether it is over.
pub fn at(time: f64) -> (f64, bool) {
    let out = 1.0 - ease(time / COMING);
    (out.max(0.0), time >= COMING + STAYING)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_is_walked_by_its_length_and_a_part_given_way_comes_back_to_its_size() {
        let path = [Point3::new(0.0, 0.0, 30.0), Point3::new(0.0, 0.0, 10.0)];
        assert_eq!(along(&path, 1.0), path[0]);
        assert_eq!(along(&path, 0.0), Point3::ZERO);
        assert!((along(&path, 0.5) - Point3::new(0.0, 0.0, 15.0)).length() < 1e-9);
        let ring = Mover {
            instance: "o_ring".into(),
            path: path.to_vec(),
            stretch: Some((Point3::ZERO, Point3::Z, 1.2)),
            through: Vec::new(),
        };
        assert!((ring.stretched(1.0) - 1.2).abs() < 1e-12);
        assert!((ring.stretched(0.0) - 1.0).abs() < 1e-12);
        assert!(ring.stretched(0.1) < 1.2 && ring.stretched(0.1) > 1.0);
        let (out, over) = at(0.0);
        assert!((out - 1.0).abs() < 1e-12 && !over);
        let (out, over) = at(COMING + STAYING);
        assert!(out.abs() < 1e-12 && over);
    }
}
