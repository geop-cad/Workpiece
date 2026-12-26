//! Cables and wire harnesses.
//!
//! A [`Port`] step says where on a part a wire plugs in: a frame, its z
//! the way the wire leaves, the connector that is there and its pins.
//!
//! A **harness** is said in a diagram first ([`HarnessDiagram`]): the
//! components, the types of wire, and the wires from port to port. It is
//! the one place that says what wire goes where; the model carries it
//! out. A [`HarnessPart`] places a component out of the diagram, a
//! [`Designate`] step says that a part that is there already is one, and
//! a [`HarnessWire`] routes a wire between the parts so designated. What
//! is carried out shows on the diagram ([`Operation::carries_out`]).
//!
//! A [`Cable`] step runs a cable that is in no diagram from a port on
//! one placed part to a port on another.
//!
//! Both are routed alike (see [`Via`]): by points on the surfaces they
//! lie on, off which they stay by their radius, and through the centres
//! of round edges. A piece of the wire is dragged onto one of these, and
//! gets a point there; a point on a surface may be placed by distances to
//! what is beside it, as a hole is. A cable is cut to length as the
//! assembly stands when it is made, with some slack; as the parts move,
//! it keeps that length and bends with them (see
//! [`workpiece_core::world::cable`]).
//!
//! [`Operation::carries_out`]: workpiece_core::Operation::carries_out

mod cable;
mod connector;
mod find;
mod harness;
mod hit;
mod place;
mod port;
mod route;
mod through;
mod wire;

pub use cable::{Cable, CableArgs, PortRef};
pub use find::find;
pub use harness::diagram::{Paper, Spot};
pub use harness::{Dragged, HarnessArgs, HarnessDiagram, HarnessState, Pointing, Selected};
pub use hit::{Hit, hit};
pub use place::{
    Designate, DesignateArgs, DesignateState, HarnessPart, HarnessPartArgs, HarnessPartState,
    PartFile,
};
pub use port::{Port, PortArgs, ports_in};
pub use route::{Grab, Off, RouteState, Via};
pub use through::{Met, With, through};
pub use wire::{HarnessWire, HarnessWireArgs, HarnessWireState};

/// Tells `r` of this crate's operations: their kinds, the tools that
/// add them, and their icons.
pub fn register(r: &mut workpiece_core::Registry) {
    use workpiece_core::Tool;
    r.kind::<Port>("port");
    r.kind::<Cable>("cable");
    r.icon("port", include_str!("../icons/port.svg"));
    r.icon("cable", include_str!("../icons/cable.svg"));
    r.kind::<HarnessDiagram>("harness");
    r.kind::<HarnessPart>("harness-part");
    r.kind::<Designate>("designate");
    r.kind::<HarnessWire>("harness-wire");
    r.icon("harness", include_str!("../icons/harness.svg"));
    r.icon("harness-part", include_str!("../icons/harness-part.svg"));
    r.icon("designate", include_str!("../icons/designate.svg"));
    r.icon("harness-wire", include_str!("../icons/harness-wire.svg"));
    r.icon("harness-own", include_str!("../icons/harness-own.svg"));
    r.icon(
        "harness-wire-type",
        include_str!("../icons/harness-wire-type.svg"),
    );
    r.icon(
        "wiring-connector",
        include_str!("../icons/wiring-connector.svg"),
    );
    r.icon("wiring-rule", include_str!("../icons/wiring-rule.svg"));
    r.icon("cable-route", include_str!("../icons/cable-route.svg"));
    r.icon("cable-cut", include_str!("../icons/cable-cut.svg"));
    r.tool(Tool {
        tab: "Wiring",
        group: "Harness",
        label: "Harness",
        icon: "harness",
        key: 'H',
        hint: "Say in a diagram what is wired to what: put components on a sheet, drag wires from port to port, say what wire each is",
        small: false,
        make: |cx| {
            HarnessDiagram {
                id: (cx.fresh_id)("harness"),
                args: HarnessArgs::default(),
            }
            .into()
        },
    });
    r.tool(Tool {
        tab: "Wiring",
        group: "Harness",
        label: "Place component",
        icon: "harness-part",
        key: 'h',
        hint: "Place a part out of the harness: click a component in the diagram that is still to place, then put it where it goes",
        small: false,
        make: |cx| {
            HarnessPart {
                id: (cx.fresh_id)("component"),
                args: HarnessPartArgs {
                    harness: harness::pick::last(cx.world),
                    ..HarnessPartArgs::default()
                },
            }
            .into()
        },
    });
    r.tool(Tool {
        tab: "Wiring",
        group: "Harness",
        label: "Designate",
        icon: "designate",
        key: 'D',
        hint: "Say that a part that is there already is a component of the harness: click the part, and choose which",
        small: false,
        make: |cx| {
            Designate {
                id: (cx.fresh_id)("designation"),
                args: DesignateArgs {
                    harness: harness::pick::last(cx.world),
                    ..DesignateArgs::default()
                },
            }
            .into()
        },
    });
    r.tool(Tool {
        tab: "Wiring",
        group: "Harness",
        label: "Place wire",
        icon: "harness-wire",
        key: 'L',
        hint: "Route a wire of the harness: click it in the diagram; it goes from port to port by itself, and is dragged onto the surfaces and through the holes it is to go by",
        small: false,
        make: |cx| {
            HarnessWire {
                id: (cx.fresh_id)("wire"),
                args: HarnessWireArgs {
                    harness: harness::pick::last(cx.world),
                    ..HarnessWireArgs::default()
                },
            }
            .into()
        },
    });
    r.tool(Tool {
        tab: "Wiring",
        group: "Wiring",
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
        tab: "Wiring",
        group: "Wiring",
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
