//! Standard parts: screws, nuts, washers, pins, bearings and retaining
//! rings by their sizes.

mod standard;

pub use standard::{
    Detail, Entry, Family, Filter, SEAT, StandardKind, StandardPart, StandardPartArgs, catalogue,
    head_width, lengths, nut_height, o_ring_groove, part_world, ring_groove, seat_mate, standard,
    washer_size,
};

/// Tells `r` of this crate's operations: their kinds, the tools that
/// add them, and their icons.
pub fn register(r: &mut workpiece_core::Registry) {
    use workpiece_core::Tool;
    r.kind::<StandardPart>("standard");
    r.tool(Tool {
        tab: "Assembly",
        group: "",
        label: "Standard part",
        icon: "standard",
        key: 'n',
        hint: "Place a screw, nut, washer, pin, bearing or retaining ring out of the standards: search the catalogue or filter it by kind and size, then point at what it goes onto: it sits there by its seat (a screw by the ring under its head). More mates hold it further",
        small: false,
        make: |cx| StandardPartArgs::new((cx.fresh_id)("standard")).into(),
    });
    r.icon("standard", include_str!("../icons/standard.svg"));
}
