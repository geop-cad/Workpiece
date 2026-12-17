//! Operations that sweep sketches into bodies: extrude, revolve, sweep and loft, rib.

mod extrude;
mod loft;
mod revolve;
mod rib;
mod sweep;
mod swept_loft;

pub use extrude::{Extent, Extrude, ExtrudeArgs};
pub use loft::{Loft, LoftArgs};
pub use revolve::{Revolve, RevolveArgs, drawn_axes};
pub use rib::{Rib, RibArgs};
pub use sweep::{Sweep, SweepArgs, Upright};
pub use swept_loft::{Rail, Role, Section, SectionEnd, SweptLoft, SweptLoftArgs};

/// Tells `r` of this crate's operations: their kinds, the tools that
/// add them, and their icons.
pub fn register(r: &mut workpiece_core::Registry) {
    use workpiece_core::Tool;
    r.kind::<Extrude>("extrude");
    r.tool(Tool {
        tab: "Modeling",
        group: "Create",
        label: "Extrude",
        icon: "extrude",
        key: 'E',
        hint: "Sweep areas of a sketch along its normal into a solid: a new body, or joined to, cut from or intersected with the others",
        small: false,
        make: |cx| ExtrudeArgs::of((cx.fresh_id)("extrude"), None, false).into(),
    });
    r.tool(Tool {
        tab: "Sheet metal",
        group: "Create",
        label: "Extrude",
        icon: "extrude",
        key: 'E',
        hint: "Sweep areas of a sketch along its normal into a solid: the plate a sheet is bent from",
        small: false,
        make: |cx| ExtrudeArgs::of((cx.fresh_id)("extrude"), None, false).into(),
    });
    r.tool(Tool {
        tab: "Surfacing",
        group: "Create",
        label: "Extrude",
        icon: "extrude",
        key: 'E',
        hint: "Sweep the curves of a sketch along its normal into a surface, its ends open or closed",
        small: false,
        make: |cx| ExtrudeArgs::of((cx.fresh_id)("surface"), None, true).into(),
    });
    r.kind::<Revolve>("revolve");
    r.tool(Tool {
        tab: "Modeling",
        group: "Create",
        label: "Revolve",
        icon: "revolve",
        key: 'R',
        hint: "Sweep areas of a sketch around an axis into a solid",
        small: false,
        make: |cx| RevolveArgs::of((cx.fresh_id)("revolve"), None, false).into(),
    });
    r.tool(Tool {
        tab: "Surfacing",
        group: "Create",
        label: "Revolve",
        icon: "revolve",
        key: 'R',
        hint: "Sweep the curves of a sketch around an axis into a surface",
        small: false,
        make: |cx| RevolveArgs::of((cx.fresh_id)("surface"), None, true).into(),
    });
    // (The step that did both: parts made with it still build.)
    r.kind::<SweptLoft>("sweep");
    r.kind::<Sweep>("sweep");
    r.kind::<Loft>("loft");
    for (tab, surface) in [("Modeling", false), ("Surfacing", true)] {
        r.tool(Tool {
            tab,
            group: "Create",
            label: "Sweep",
            icon: "sweep",
            key: 'G',
            hint: if surface {
                "Carry a section along a path into a surface: kept upright with the least twist or along an axis; along rails it turns (and scales) with them, its points on further rails following them as it changes shape"
            } else {
                "Carry a section along a path into a solid: kept upright with the least twist or along an axis; along rails it turns (and scales) with them, its points on further rails following them as it changes shape"
            },
            small: false,
            make: if surface {
                |cx| Sweep { id: (cx.fresh_id)("sweep"), args: SweepArgs { surface: true, ..Default::default() } }.into()
            } else {
                |cx| Sweep { id: (cx.fresh_id)("sweep"), args: Default::default() }.into()
            },
        });
        r.tool(Tool {
            tab,
            group: "Create",
            label: "Loft",
            icon: "loft",
            key: 'Y',
            hint: if surface {
                "A surface through sections along guide rails, held at its ends (G1, G2 to faces): points put on every section line them up, and start and end points take only a part of each"
            } else {
                "A solid through sections along guide rails, held at its ends (normal, tangent, curvature); points put on every section line them up"
            },
            small: false,
            make: if surface {
                |cx| Loft { id: (cx.fresh_id)("loft"), args: LoftArgs { surface: true, ..Default::default() } }.into()
            } else {
                |cx| Loft { id: (cx.fresh_id)("loft"), args: Default::default() }.into()
            },
        });
    }
    r.kind::<Rib>("rib");
    r.tool(Tool {
        tab: "Modeling",
        group: "Modify",
        label: "Rib",
        icon: "rib",
        key: 'r',
        hint: "A thin wall from the curves of a sketch to the body beside them, in the sketch's plane",
        small: true,
        make: |cx| Rib { id: (cx.fresh_id)("rib"), args: Default::default() }.into(),
    });
    r.icon("extrude", include_str!("../icons/extrude.svg"));
    r.icon("flip", include_str!("../icons/flip.svg"));
    r.icon("revolve", include_str!("../icons/revolve.svg"));
    r.icon("rib", include_str!("../icons/rib.svg"));
    r.icon("sweep", include_str!("../icons/sweep.svg"));
    r.icon("loft", include_str!("../icons/loft.svg"));
    r.icon("point-add", include_str!("../icons/point-add.svg"));
    r.icon("point-remove", include_str!("../icons/point-remove.svg"));
    r.icon("rail-path", include_str!("../icons/rail-path.svg"));
    r.icon("rail-guide", include_str!("../icons/rail-guide.svg"));
}
