//! Cables and wire harnesses.
//!
//! A [`Port`] step says where on a part a cable plugs in: a frame, its z
//! the way the cable leaves, and the connector it takes. A [`Cable`] step
//! of an assembly runs a cable from a port on one placed part to a port
//! on another, routed by points on the surfaces it lies on and through
//! the holes it goes through (a point picked on the rim of a hole is the
//! hole's centre). It is cut to length as the assembly stands when it is
//! made, with some slack; as the parts move, it keeps that length and
//! bends with them (see [`workpiece_core::world::cable`]).
//!
//! Routing, while a cable is edited: click a segment of it, then a point
//! on a surface; the cable goes through there, and the new segment after
//! it is the one picked next, so a route is clicked along in order.

mod cable;
mod hit;
mod port;

pub use cable::{Cable, CableArgs, CableState, PortRef, Via};
pub use hit::{Hit, hit};
pub use port::{Port, PortArgs, ports_in};

/// Tells `r` of this crate's operations: their kinds, the tools that
/// add them, and their icons.
pub fn register(r: &mut workpiece_core::Registry) {
    use workpiece_core::Tool;
    r.kind::<Port>("port");
    r.kind::<Cable>("cable");
    r.icon("port", include_str!("../icons/port.svg"));
    r.icon("cable", include_str!("../icons/cable.svg"));
    r.tool(Tool {
        tab: "Assembly",
        group: "Cables",
        label: "Port",
        icon: "port",
        key: 'O',
        hint: "Where a cable plugs in: pick a frame, a hole's rim or a face of the part; say the connector it takes",
        small: false,
        make: |cx| {
            Port {
                id: (cx.fresh_id)("port"),
                args: PortArgs::default(),
            }
            .into()
        },
    });
    r.tool(Tool {
        tab: "Assembly",
        group: "Cables",
        label: "Cable",
        icon: "cable",
        key: 'W',
        hint: "A cable from one port to another: pick its ends, then click a segment of it and a point on a surface to route it there",
        small: false,
        make: |cx| {
            Cable {
                id: (cx.fresh_id)("cable"),
                args: CableArgs::default(),
            }
            .into()
        },
    });
}
