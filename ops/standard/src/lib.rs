//! Standard parts: screws, nuts, washers, pins, bearings and retaining
//! rings by their sizes; and components for models, robots and their
//! electronics, with their ports: motors, servos, batteries, boards,
//! sensors, propellers, wheels, linkages.

mod components;
mod standard;

pub use standard::{
    Detail, Entry, Family, Filter, SEAT, StandardKind, StandardPart, StandardPartArgs, catalogue,
    head_width, lengths, nut_height, o_ring_groove, ports_of, ring_groove, seat_mate, standard,
    washer_size, world_of,
};

/// Tells `r` of this crate's operations: their kinds, the tools that
/// add them, and their icons.
pub fn register(r: &mut workpiece_core::Registry) {
    use workpiece_core::Tool;
    r.kind::<StandardPart>("standard");
    r.tool(Tool {
        tab: "Assembly",
        group: "Parts",
        label: "Standard part",
        icon: "standard",
        key: 'n',
        hint: "Place a screw, a nut, a bearing, a motor, a servo, a battery, a controller board, a sensor, a propeller, a wheel and so on: search the catalogue or filter it by kind and size, then point at what it goes onto: it sits there by its seat (a screw by the ring under its head). More mates hold it further",
        small: false,
        make: |cx| StandardPartArgs::new((cx.fresh_id)("standard")).into(),
    });
    r.icon("standard", include_str!("../icons/standard.svg"));
    for (name, svg) in OPTION_ICONS {
        r.icon(name, svg);
    }
}

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../icons/", $name, ".svg")))),*]
    };
}

/// The icons of the families of components.
const OPTION_ICONS: &[(&str, &str)] = icons!(
    "std-motor",
    "std-servo",
    "std-esc",
    "std-battery",
    "std-power",
    "std-board",
    "std-radio",
    "std-sensor",
    "std-light",
    "std-propeller",
    "std-wheel",
    "std-linkage",
    "std-gear",
    "std-boat",
    "std-fitting",
);
