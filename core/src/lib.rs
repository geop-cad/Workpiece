//! The modelling core.
//!
//! * [`world`]: everything a part is made of — topology, datums, profiles,
//!   and instances of other parts.
//! * [`reference`](mod@reference): stable references into the world, and their resolution.
//! * [`operation`]: the trait every modelling operation implements.
//! * [`builder`]: what operations are applied to.
//! * [`widgets`] and [`handles`]: what an operation shows while its
//!   arguments are edited; handles are dragged with pick [`ray`]s.
//! * [`hotkey`]: the keys that press buttons.
//! * [`measure`]: the numbers of arguments, plain or formulas over the
//!   part's parameters.
//! * [`pose`]: rigid placements as dual quaternions.
//! * [`files`]: the files the program reads and writes, on disk or (in a
//!   browser) in memory.

extern crate self as workpiece_core;

pub mod arguments;
pub mod beside;
pub mod builder;
pub mod cancel;
pub mod files;
pub mod handles;
pub mod hotkey;
pub mod keep;
pub mod kept;
pub mod math;
pub mod measure;
pub mod memo;
pub mod operation;
pub mod playback;
pub mod pose;
pub mod ray;
pub mod reference;
pub mod registry;
pub mod unit;
pub mod widgets;
pub mod world;

pub use arguments::{Arguments, Choices};
pub use builder::{Builder, Cache, Read, Standalone, Trace};
pub use cancel::{Activity, Cancel, Cancelled, Stopped};
pub use hotkey::{Hotkey, Key};
pub use keep::Keep;
pub use math::Axis;
pub use measure::{Measure, Parameters};
pub use memo::Memo;
pub use operation::{Attempted, Made, Shape, Step};
pub use operation::{
    Edit, EditContext, EditVisualization, Kept, NoParts, Operation, Parts, Pinned, Placement,
};
pub use pose::Pose;
pub use ray::{Projection, Ray};
pub use reference::{
    Anything, EdgesOf, FaceOrBody, PlaneOrAxis, Position, Reference, ReferenceKind, Refers,
    Resolve, ResolveError, SketchOrBody, Sketched, Source, Targets,
};
pub use registry::{
    AnyEdit, AnyEditState, AnyOperation, IconOf, Menu, Registry, Tool, ToolContext,
};
pub use unit::Unit;
pub use widgets::{Widget, WidgetHandler};
pub use workpiece_derive::Arguments;
pub use world::World;

/// Whether work can be spread over threads: everywhere but in a browser,
/// where a build runs on the one thread there is (between frames).
pub const HAS_THREADS: bool = !cfg!(target_arch = "wasm32");

/// How many threads to work on at once where work is shared out (the
/// views of a drawing, the pictures of assembly instructions): the
/// processors there are, or what `WORKPIECE_THREADS` says — fewer, where
/// each holds much of a big model in memory and memory is short.
pub fn threads() -> usize {
    let processors = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    std::env::var("WORKPIECE_THREADS")
        .ok()
        .and_then(|n| n.trim().parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(processors)
}
