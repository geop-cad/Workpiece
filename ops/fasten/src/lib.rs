//! Fasteners through a stack of parts, put in by an assembly in one step:
//! the holes they need in each of the parts, and the screws, washers and
//! nuts out of the standards ([`Fasten`]).

mod fasten;
mod stack;

pub use fasten::{End, Fasten, FastenArgs, Screw, Washers};
pub use stack::{Layer, Line, layers};

/// Tells `r` of this crate's operations: their kinds, the tools that
/// add them, and their icons.
pub fn register(r: &mut workpiece_core::Registry) {
    use workpiece_core::Tool;
    r.kind::<Fasten>("fasten");
    r.tool(Tool {
        tab: "Assembly",
        group: "Join",
        label: "Fasteners",
        icon: "fasten",
        key: 'f',
        hint: "Screw parts together: point at holes, or at a face where a screw goes, and the parts under it are found. The clearance holes, counterbores, countersinks and tapped holes are made in those parts, and the screws, washers and nuts are placed, as long as the parts are thick",
        small: false,
        make: |cx| Fasten { id: (cx.fresh_id)("fasten"), args: Default::default() }.into(),
    });
    r.icon("fasten", include_str!("../icons/fasten.svg"));
}
