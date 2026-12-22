//! The geometry that operations on bodies share, and nothing of the
//! operations themselves.
//!
//! * [`sweep`] turns the areas of a sketch into solids along a line or
//!   around an axis; [`swept`] sweeps outlines along any path and lofts
//!   through sections; [`paths`] reads a path out of a sketch or a curve.
//! * [`moved`] sweeps a solid under a rigid motion: everything it passes
//!   through as it is slid, turned or screwed.
//! * [`blend`] (with [`roll`]) rounds edges and cuts them off.
//! * [`thick`] offsets faces: thickening, shelling, drafting, moving;
//!   [`heal`] takes faces off and closes the body over. (Walls that bend
//!   more tightly than they are thick are moved in by `inset`, and ribs
//!   with no room for a hollow left solid by `ribs`.)
//! * [`surface`] works on sheets; [`split`] cuts by a plane; [`thread`]
//!   finds cylinders and cuts threads.
//! * [`known`] tells planes, cylinders and cones whatever surface
//!   they are made of.
//! * [`bodies`] puts a tool into the bodies there are, and [`ui`] holds
//!   the dialog fields operations on sketches share.

pub mod arcs;
pub mod blend;
pub mod bodies;
pub mod cut;
pub mod fill;
pub mod fit;
pub mod freeblend;
pub mod gn;
pub mod heal;
mod inset;
pub mod interpolate;
pub mod jet;
pub mod known;
mod local;
pub mod moved;
pub mod nsided;
pub mod on;
pub mod outline;
pub mod paths;
mod ribs;
pub mod roll;
pub mod split;
pub mod surface;
pub mod sweep;
pub mod swept;
pub mod thick;
pub mod thread;
mod tweak;
pub mod ui;
pub mod weigh;

pub use blend::{
    By, Section, Shape as BlendShape, blend_chains, blend_each, blend_faces, blend_set_back,
    blend_solid, blend_varying, chain, full_round,
};
pub use bodies::Combine;
pub use split::{halves, halves_by, section};
pub use surface::{
    between, blended_sheet, faces_of, knitted, revolved, rounded, ruled, trimmed, whole,
};
pub use thick::{
    drafted, faces_moved, faces_offset, faces_placed, faces_to_plane, thicken, thickened,
};
pub use thread::threaded;

#[cfg(test)]
mod tests;
