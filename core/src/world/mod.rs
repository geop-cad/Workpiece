//! The modelling world: one boundary-representation [`Topo`], plus the
//! named datums and profiles that features are built from, and the
//! instances of other parts placed in it.

pub mod annotation;
pub mod cable;
pub mod datum;
pub mod harness;
pub mod instance;
pub mod joint;
pub mod look;
mod mass;
pub mod profile;
pub mod store;
pub mod thread;
pub mod topo;
pub mod view;
pub mod visibility;
pub mod wiring;

use std::collections::{BTreeMap, BTreeSet};

pub use annotation::{
    Annotation, Callout, Characteristic, FeatureAxis, Measured, Note, Opaque, Removal, SketchOf,
};
pub use cable::{Cable, CablePoint, Plug, Port, Through, Wired};
pub use datum::{Datum, DatumAxis, DatumFrame, DatumPlane};
pub use harness::Harness;
pub use instance::{Approach, Assembling, Instance, ShownFrom};
pub use joint::{Connector, Coupling, CouplingKind, Holds, Joint, JointKind, Limits};
pub use look::{Look, Shade, Shades};
pub use mass::{MassProperties, Spread};
pub use profile::{
    AreaAnchor, AreaError, AreaPick, Profile, ProfileEdge, ProfileRegion, ProfileVertex,
};
pub use thread::Thread;
pub use topo::Topo;
pub use view::{Cutting, Sectioned, Viewpoint};
pub use visibility::{Hidden, Visibility};

/// Name of the datum frame every world starts with.
pub const ORIGIN: &str = "origin";

/// The size reference geometry is drawn at in a world that is empty or
/// small (see [`World::datum_size`]).
pub const DATUM_SIZE: f64 = 10.0;

/// Everything a part is made of. Maps are ordered so iteration (and thus
/// anything derived from it) is deterministic.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct World {
    /// The B-rep: topology, NURBS geometry and persistent names.
    pub topo: Topo,
    /// Reference geometry, by name. Starts with the global frame, [`ORIGIN`].
    pub datums: BTreeMap<String, Datum>,
    /// Profiles, by name.
    pub profiles: BTreeMap<String, Profile>,
    /// Other parts placed in this one, by name.
    pub instances: BTreeMap<String, Instance>,
    /// The joints between the instances, in the order they were made.
    pub joints: Vec<Joint>,
    /// The mechanisms between the joints: gears, racks, screws.
    pub couplings: Vec<Coupling>,
    /// What is said of the model on it — dimensions, datum features,
    /// geometric tolerances — by name.
    pub annotations: BTreeMap<String, Annotation>,
    /// How bodies and faces look that were given a look of their own,
    /// by their names (see [`Look`]).
    pub looks: BTreeMap<String, Look>,
    /// The threads that are said of faces, not cut into them, by name
    /// (see [`Thread`]).
    pub threads: BTreeMap<String, Thread>,
    /// The named views of the model, by name: how it is looked at.
    pub views: BTreeMap<String, Viewpoint>,
    /// Where the model is cut open to show its inside, by name.
    pub sections: BTreeMap<String, Cutting>,
    /// The cuts this world was opened by (a section shown in the view):
    /// its solids are cut already; what is drawn of it that is not a
    /// solid — a thread's helix — leaves out what they take away.
    pub cut_away: Vec<Cutting>,
    /// The mass properties steps ask for, by name.
    pub masses: BTreeMap<String, MassProperties>,
    /// What went wrong without failing a step, by the step it is of.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub warnings: BTreeMap<String, Vec<String>>,
    /// Where cables may be plugged in, by name (see [`Port`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ports: BTreeMap<String, Port>,
    /// The cables between the ports of what is placed in it, by name
    /// (see [`Cable`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cables: BTreeMap<String, Cable>,
    /// The wire harnesses said of it, each by the name of its diagram's
    /// step (see [`Harness`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub harnesses: BTreeMap<String, Harness>,
    /// Which placed part each component of a harness is: by
    /// [`harness::component_key`], the names of the placed parts down to
    /// it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub designated: BTreeMap<String, Vec<String>>,
    /// The bodies that are flat patterns: the part's own sheet laid out
    /// flat, to be drawn and dimensioned, not one more piece of it (see
    /// [`World::part`]), each by name with the annotations that are said
    /// of it. One that is gone may still be named.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub flat_patterns: BTreeMap<String, BTreeSet<String>>,
    /// What the part is made of, where nothing else is said: a
    /// material, by its name in the library.
    pub material: Option<String>,
    /// What a parts list calls the part where a catalogue names it: its
    /// designation (`Deep groove ball bearing 6204`).
    pub designation: Option<String>,
    /// How a section through the part treats it.
    pub sectioned: Sectioned,
    /// What the world was built from, as a number that is the same for
    /// the same program, parameters and parts, wherever the instances
    /// are placed: what is drawn of the world itself can be kept under
    /// it. Zero for a world not built by an engine.
    pub stamp: u64,
}

impl Default for World {
    fn default() -> Self {
        Self {
            topo: Topo::new(),
            datums: BTreeMap::from([(ORIGIN.to_owned(), Datum::Frame(DatumFrame::global()))]),
            profiles: BTreeMap::new(),
            instances: BTreeMap::new(),
            joints: Vec::new(),
            couplings: Vec::new(),
            annotations: BTreeMap::new(),
            looks: BTreeMap::new(),
            threads: BTreeMap::new(),
            cut_away: Vec::new(),
            views: BTreeMap::new(),
            sections: BTreeMap::new(),
            masses: BTreeMap::new(),
            warnings: BTreeMap::new(),
            ports: BTreeMap::new(),
            cables: BTreeMap::new(),
            harnesses: BTreeMap::new(),
            designated: BTreeMap::new(),
            flat_patterns: BTreeMap::new(),
            material: None,
            designation: None,
            sectioned: Sectioned::Cut,
            stamp: 0,
        }
    }
}

use crate::math::Point3;

/// What of a profile a name names (see [`World::profile_named`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfilePart<'a> {
    /// The whole sketch.
    Whole,
    /// One curve of it, by its entity's name (`e7`): all of the
    /// profile's edges of that entity.
    Curve(&'a str),
    /// One of its vertices, by its index in [`Profile::vertices`].
    Vertex(usize),
}

impl World {
    /// The profile `name` is of, and what of it it names:
    /// `"sketch1"` is the sketch's profile whole, `"sketch1/e7"` its curve
    /// `e7` (all of the profile's edges of it), `"sketch1/p3"` its vertex
    /// `p3`.
    pub fn profile_named<'a>(&self, name: &'a str) -> Option<(&Profile, ProfilePart<'a>)> {
        if let Some(whole) = self.profiles.get(name) {
            return Some((whole, ProfilePart::Whole));
        }
        let (sketch, part) = name.rsplit_once('/')?;
        let profile = self.profiles.get(sketch)?;
        if profile.edges.iter().any(|e| e.entity == part) {
            return Some((profile, ProfilePart::Curve(part)));
        }
        let vertex = profile.vertices.iter().position(|v| v.name == part)?;
        Some((profile, ProfilePart::Vertex(vertex)))
    }

    /// Whether the body `body` is a flat pattern.
    pub fn is_flat_pattern(&self, body: topo::BodyId) -> bool {
        let name = || self.topo.name_of(body);
        !self.flat_patterns.is_empty() && name().is_some_and(|n| self.flat_patterns.contains_key(n))
    }

    /// The flat pattern that what `source` names is, or is a face, an edge
    /// or a vertex of.
    pub fn flat_pattern_of(&self, source: &crate::Source) -> Option<&str> {
        let crate::Source::Topology(name) = source else {
            return None;
        };
        if self.flat_patterns.is_empty() {
            return None;
        }
        let body = self.topo.owner(self.topo.referred(name)?)?;
        self.topo
            .name_of(body)
            .filter(|n| self.flat_patterns.contains_key(*n))
    }

    /// The part itself: the world without its flat patterns and what is
    /// said of them. What is
    /// weighed, exported, rendered and placed in an assembly, and what a
    /// view of a drawing shows that names no bodies. (Under a stamp of
    /// its own: what is kept of one is not the other's.)
    pub fn part(&self) -> std::borrow::Cow<'_, World> {
        let flat: Vec<topo::BodyId> = match self.flat_patterns.is_empty() {
            true => Vec::new(),
            false => {
                let all = self.topo.bodies().ids();
                all.filter(|&b| self.is_flat_pattern(b)).collect()
            }
        };
        if flat.is_empty() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut part = self.clone();
        part.topo.remove_bodies(&flat);
        for note in part.flat_patterns.values().flatten() {
            part.annotations.remove(note);
        }
        part.flat_patterns.clear();
        if part.stamp != 0 {
            part.stamp = (part.stamp ^ 0x666c_6174)
                .wrapping_mul(0x0000_0100_0000_01b3)
                .max(1);
        }
        std::borrow::Cow::Owned(part)
    }

    /// What is said of the model as `name`: of its own annotations, or —
    /// `part/name`, by the name a part is placed under — one of a placed
    /// part's (on down), where that part is.
    pub fn said(&self, name: &str) -> Option<std::borrow::Cow<'_, Annotation>> {
        if let Some(own) = self.annotations.get(name) {
            return Some(std::borrow::Cow::Borrowed(own));
        }
        let (placed, rest) = name.split_once('/')?;
        let instance = self.instances.get(placed)?;
        let inner = instance.world.said(rest)?;
        Some(std::borrow::Cow::Owned(inner.placed(instance.pose)))
    }

    /// The box around everything it has that has a size — its bodies'
    /// vertices, its sketches' points, and what is placed in it — if
    /// there is anything.
    pub fn extent(&self) -> Option<(Point3, Point3)> {
        let mut points: Vec<Point3> = self.topo.vertices().iter().map(|v| v.1.point).collect();
        for profile in self.profiles.values() {
            let pose = profile.plane.pose();
            points.extend(
                profile
                    .vertices
                    .iter()
                    .map(|v| pose.transform_point(v.point.extend(0.0))),
            );
        }
        for instance in self.instances.values() {
            if let Some((lo, hi)) = instance.world.extent() {
                points.extend((0..8).map(|k| {
                    let corner =
                        |bit: usize, lo: f64, hi: f64| if k >> bit & 1 == 0 { lo } else { hi };
                    instance.pose.transform_point(Point3::new(
                        corner(0, lo.x, hi.x),
                        corner(1, lo.y, hi.y),
                        corner(2, lo.z, hi.z),
                    ))
                }));
            }
        }
        let first = *points.first()?;
        Some(
            points
                .iter()
                .fold((first, first), |(lo, hi), &p| (lo.min(p), hi.max(p))),
        )
    }

    /// The size its reference geometry is drawn (and picked) at: the
    /// length of a frame's arrows and half the side of a plane's square,
    /// in the world's unit. [`DATUM_SIZE`] where there is little or
    /// nothing yet, and a part of the model's size as that grows, so
    /// that datums are neither lost in a large model nor hide a small
    /// one.
    pub fn datum_size(&self) -> f64 {
        let across = self.extent().map_or(0.0, |(lo, hi)| (hi - lo).length());
        (across * 0.2).max(DATUM_SIZE)
    }

    /// A world holding only the [`ORIGIN`] frame.
    pub fn new() -> Self {
        Self::default()
    }
}

// Worlds are built on worker threads and shared with the interface.
const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<World>();
};
