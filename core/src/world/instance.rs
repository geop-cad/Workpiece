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
    /// From where its step is shown (see [`ShownFrom`]).
    #[serde(skip_serializing_if = "ShownFrom::is_auto")]
    pub view: ShownFrom,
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

/// From where a placed part's step is shown in assembly instructions.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(from = "ShownFromRead")]
pub enum ShownFrom {
    /// From where the step before it is.
    Previous,
    /// From where what it puts in shows best.
    #[default]
    Auto,
    /// From a named view of the part it is placed in.
    Named(String),
    /// From where the 3D view was when it was taken, in the frame of the
    /// part it is placed in.
    Taken(crate::world::Viewpoint),
}

impl ShownFrom {
    /// Whether it is shown from where it shows best.
    pub fn is_auto(&self) -> bool {
        *self == ShownFrom::Auto
    }

    /// The view it says, of the views of the part it is placed in
    /// (`views`): one taken, or one named that the part has. None where
    /// it says none (from the step before, or where it shows best).
    pub fn view_in(
        &self,
        views: &std::collections::BTreeMap<String, crate::world::Viewpoint>,
    ) -> Option<crate::world::Viewpoint> {
        match self {
            ShownFrom::Taken(view) => Some(*view),
            ShownFrom::Named(name) => views.get(name).copied(),
            ShownFrom::Previous | ShownFrom::Auto => None,
        }
    }
}

/// [`ShownFrom`] as it is read: as it is written, or as a view alone (a
/// view taken, as files said before there was a choice).
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum ShownFromRead {
    Now(ShownFromTagged),
    Taken(crate::world::Viewpoint),
}

#[derive(serde::Deserialize)]
enum ShownFromTagged {
    Previous,
    Auto,
    Named(String),
    Taken(crate::world::Viewpoint),
}

impl From<ShownFromRead> for ShownFrom {
    fn from(read: ShownFromRead) -> Self {
        match read {
            ShownFromRead::Now(ShownFromTagged::Previous) => ShownFrom::Previous,
            ShownFromRead::Now(ShownFromTagged::Auto) => ShownFrom::Auto,
            ShownFromRead::Now(ShownFromTagged::Named(name)) => ShownFrom::Named(name),
            ShownFromRead::Now(ShownFromTagged::Taken(view)) | ShownFromRead::Taken(view) => {
                ShownFrom::Taken(view)
            }
        }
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
    /// z, from its +z side). `either`: the other way along it too, and
    /// then any that is found, where that goes through less (a way that
    /// is a mate's axis, which says nothing of which side it comes
    /// from, nor that it is the way in: a motor slid in from above
    /// before it is screwed to its wall).
    Own {
        /// The points.
        points: Vec<Point3>,
        /// Whether the way back along it, or another, may be taken.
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

#[cfg(test)]
mod shown_from_tests {
    use super::*;

    #[test]
    fn where_a_step_is_shown_from_is_read_as_written_and_as_a_view_alone() {
        let view = crate::world::Viewpoint {
            right: crate::math::Point3::X,
            up: crate::math::Point3::Y,
            towards: crate::math::Point3::Z,
            orthographic: true,
            at: None,
        };
        for shown in [
            ShownFrom::Previous,
            ShownFrom::Auto,
            ShownFrom::Named("front".into()),
            ShownFrom::Taken(view),
        ] {
            let text = serde_json::to_string(&shown).unwrap();
            assert_eq!(serde_json::from_str::<ShownFrom>(&text).unwrap(), shown);
        }
        let alone = serde_json::to_string(&view).unwrap();
        assert_eq!(
            serde_json::from_str::<ShownFrom>(&alone).unwrap(),
            ShownFrom::Taken(view)
        );
    }
}
