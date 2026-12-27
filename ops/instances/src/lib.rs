//! Operations that place other parts, one per file.

mod add_part;
pub mod assembly;
mod assembly_feature;
pub mod connector;
mod cut_parts;
mod drive;
pub mod flexible;
mod mate;
mod mechanism;
mod mirror_part;
mod pattern_part;
mod placed_part;
pub mod placing;
mod relating;
mod touching;
mod weld;

pub use add_part::{AddPart, AddPartArgs, PART_EXTENSION};
pub use assembly_feature::{AssemblyFeature, AssemblyFeatureArgs};
pub use cut_parts::{CutParts, CutPartsArgs};
pub use drive::{Drive, DriveArgs};
pub use mate::{Anchor, Mate, MateArgs, joint_fields};
pub use mechanism::{Mechanism, MechanismArgs};
pub use mirror_part::{MirrorPart, MirrorPartArgs, image};
pub use pattern_part::{PatternPart, PatternPartArgs};
pub use placing::{Hold, Mating, constraint_label, joint_name};
pub use relating::Relating;
pub use touching::{Touching, joined, touching};
pub use weld::{Weld, WeldArgs};

/// Tells `r` of this crate's operations: their kinds, the tools that
/// add them, and their icons.
pub fn register(r: &mut workpiece_core::Registry) {
    use workpiece_core::Tool;
    r.kind::<AddPart>("part");
    r.kind::<Mate>("joint");
    // (Put in with the step of the assembly it stands for: no tool.)
    r.kind::<AssemblyFeature>("assembly-feature");
    r.tool(Tool {
        tab: "Assembly",
        group: "Parts",
        label: "Add part",
        icon: "part",
        key: 'I',
        hint: "Add a part to this one: a part of this project, or a STEP file. Drag it where it goes, or mate it: a reference on what is there, one on the part, and the constraint between them; as many mates as it takes",
        small: false,
        make: |cx| AddPart { id: (cx.fresh_id)("part"), args: AddPartArgs { hold: Hold::to_pick(), ..Default::default() } }.into(),
    });
    r.kind::<Mechanism>("mechanism");
    r.tool(Tool {
        tab: "Assembly",
        group: "Join",
        label: "Mechanism",
        icon: "mechanism",
        key: 'M',
        hint: "Tie two joints together: gears at a ratio, a pinion on a rack, a screw, slides that travel together. Point at the joints in the view",
        small: false,
        make: |cx| MechanismArgs::new((cx.fresh_id)("mechanism")).into(),
    });
    r.kind::<PatternPart>("pattern");
    r.tool(Tool {
        tab: "Assembly",
        group: "Parts",
        label: "Pattern part",
        icon: "pattern",
        key: 'R',
        hint: "Repeat a placed part, each a step (a move, a turn) from the one before; the copies go where the first goes",
        small: false,
        make: |cx| PatternPart { id: (cx.fresh_id)("row"), args: Default::default() }.into(),
    });
    r.kind::<MirrorPart>("mirror");
    r.tool(Tool {
        tab: "Assembly",
        group: "Parts",
        label: "Mirror part",
        icon: "mirror",
        key: 'm',
        hint: "Place the mirror image of a placed part in a plane; it goes where the part goes",
        small: false,
        make: |cx| {
            MirrorPart {
                id: (cx.fresh_id)("mirror"),
                args: Default::default(),
            }
            .into()
        },
    });
    // (No tools for these three: files that have them open and are edited.)
    r.kind::<Drive>("drive");
    r.kind::<CutParts>("cutparts");
    r.kind::<Weld>("weld");
    r.icon(
        "assembly-feature",
        include_str!("../icons/assembly-feature.svg"),
    );
    r.icon("goes-in-auto", include_str!("../icons/goes-in-auto.svg"));
    r.icon(
        "goes-in-direction",
        include_str!("../icons/goes-in-direction.svg"),
    );
    r.icon("goes-in-path", include_str!("../icons/goes-in-path.svg"));
    r.icon(
        "goes-in-points",
        include_str!("../icons/goes-in-points.svg"),
    );
    r.icon("stretch", include_str!("../icons/stretch.svg"));
    r.icon(
        "preview-assembly",
        include_str!("../icons/preview-assembly.svg"),
    );
    r.icon("view-take", include_str!("../icons/view-take.svg"));
    r.icon("view-go", include_str!("../icons/view-go.svg"));
    r.icon("cutparts", include_str!("../icons/cutparts.svg"));
    r.icon("drive", include_str!("../icons/drive.svg"));
    r.icon("joint", include_str!("../icons/joint.svg"));
    r.icon("mechanism", include_str!("../icons/mechanism.svg"));
    r.icon("mirror", include_str!("../icons/mirror.svg"));
    r.icon("part", include_str!("../icons/part.svg"));
    r.icon("pattern", include_str!("../icons/pattern.svg"));
    r.icon("slot", include_str!("../icons/slot.svg"));
    r.icon("thread", include_str!("../icons/thread.svg"));
    r.icon("weld", include_str!("../icons/weld.svg"));
    for (name, svg) in OPTION_ICONS {
        r.icon(name, svg);
    }
}

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../icons/", $name, ".svg")))),*]
    };
}

/// The icons of the options of these operations' choices.
const OPTION_ICONS: &[(&str, &str)] = icons!(
    "body-all",
    "body-solo",
    "constraint-classic",
    "constraint-fixed",
    "constraint-free",
    "mate-add",
    "mate-flip",
    "mate-remove",
    "mech-gear",
    "mech-linear",
    "mech-rack",
    "mech-screw",
    "rel-angle",
    "rel-centred",
    "rel-coincident",
    "rel-concentric",
    "rel-distance",
    "rel-parallel",
    "rel-perpendicular",
    "rel-tangent",
    "std-all",
    "std-bearing",
    "std-nut",
    "std-pin",
    "std-ring",
    "std-screw",
    "std-seal",
    "std-washer",
);
