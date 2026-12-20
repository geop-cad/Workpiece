//! Instances: other parts' worlds placed into this one.

use std::sync::Arc;

use crate::math::Point3;
use crate::pose::Pose;
use crate::world::World;

/// Another part's built world, placed at a pose. The world is shared:
/// every instance of the same part within one build points at the same
/// world.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Instance {
    /// Where the instanced world's global frame sits in this world.
    pub pose: Pose,
    /// The instanced part's built world. (Written as which of the
    /// worlds written beside it it is: see [`crate::world::store`].)
    #[serde(with = "crate::world::store::shared")]
    pub world: Arc<World>,
    /// Whether it stays where it is put: joints move what they connect
    /// to it, never it.
    pub fixed: bool,
    /// How it is put in: the way it goes, whether it gives way on it,
    /// from where that is shown and what is said of it (see
    /// [`Assembling`]).
    #[serde(default, skip_serializing_if = "Assembling::is_plain")]
    pub assembling: Assembling,
}

/// How a placed part is put in, as its step says: what assembly
/// instructions show of it (in pictures, in a film, in the step's own
/// preview), and what is checked of its way in.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Assembling {
    /// The way it goes in.
    #[serde(skip_serializing_if = "Approach::is_found")]
    pub way: Approach,
    /// Whether it gives way as it goes in: an O-ring stretched over a
    /// rim, a spring ring squeezed into a bore. It is shown so, and
    /// goes through nothing.
    #[serde(skip_serializing_if = "is_false")]
    pub stretch: bool,
    /// From where its step is shown; from where it shows best, where
    /// none is said. In the frame of the part it is placed in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<crate::world::Viewpoint>,
    /// What is said of how it is put in, under its step's caption.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl Assembling {
    /// Whether nothing is said: its way is found, and it is shown as
    /// any part is.
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

/// The way a placed part goes in, from outside what is there to its
/// place.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Approach {
    /// Found: along its own axes, then the assembly's, the first that
    /// goes through nothing.
    #[default]
    Found,
    /// Points in its own frame, each how far from its place it is
    /// there, from the first to the last before its place; the first is
    /// taken on out the way it points until the part is clear of what
    /// is there. One point is a direction (`[0, 0, 1]`: in along its own
    /// z, from its +z side). `either`: the other way along it too,
    /// where that goes through less (a way that is a mate's axis, which
    /// says nothing of which side it comes from).
    Own {
        /// The points.
        points: Vec<Point3>,
        /// Whether the way back along it may be taken.
        either: bool,
    },
    /// A direction in the frame of the part it is placed in: it comes
    /// from that side (along it, from where it points), as far as it
    /// must to be clear.
    Toward(Point3),
    /// A path in the frame of the part it is placed in, which the part
    /// follows to its place: the end of it nearest the part is its
    /// place, and the part follows the path to there, shifted so.
    Path(Vec<Point3>),
}

impl Approach {
    /// Whether it is found.
    pub fn is_found(&self) -> bool {
        matches!(self, Approach::Found)
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A box around all the bodies of `world` (and of what is placed in
/// it), as `pose` places them: its least and greatest corner. No less
/// than they reach — it is around the control points of their faces,
/// which they lie within — and nothing, for a world without bodies.
fn reach_of(world: &World, pose: Pose, sofar: &mut Option<(Point3, Point3)>) {
    let topo = &world.topo;
    let mut take = |p: Point3| {
        let p = pose.transform_point(p);
        *sofar = Some(match *sofar {
            Some((lo, hi)) => (lo.min(p), hi.max(p)),
            None => (p, p),
        });
    };
    for (_, face) in topo.faces().iter() {
        if let Some(surface) = topo.surface(face.surface) {
            surface.control_points().iter().for_each(|p| take(*p));
        }
    }
    for (_, vertex) in topo.vertices().iter() {
        take(vertex.point);
    }
    for instance in world.instances.values() {
        reach_of(&instance.world, pose * instance.pose, sofar);
    }
}

impl World {
    /// A box around its bodies and those of what is placed in it (see
    /// [`reach_of`]), in its own coordinates: no less than they reach.
    pub fn reach(&self) -> Option<(Point3, Point3)> {
        let mut reach = None;
        reach_of(self, Pose::IDENTITY, &mut reach);
        reach
    }
}

impl Instance {
    /// A box around the part where it is placed (see [`reach_of`]):
    /// what it could touch lies within it.
    pub fn reach(&self) -> Option<(Point3, Point3)> {
        let mut reach = None;
        reach_of(&self.world, self.pose, &mut reach);
        reach
    }
}
