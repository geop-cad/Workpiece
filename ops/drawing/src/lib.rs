//! Drawings of the model. A [`Drawing`] is a step of the part's
//! program: a sheet ([`Sheet`]) with views of the model as it is at
//! that step, on which what is said of the model — its dimensions,
//! datums and tolerances — is placed. [`lay::lay_out`] makes of it the
//! lines and the lettering of a drawing to ISO, for showing and as a
//! PDF file; [`quick::ThreeViews`] draws a model in three views with
//! nothing asked.

pub mod bench;
mod camera;
mod drawing;
mod instructions;
pub mod lay;
pub mod quick;
mod section;
pub mod sheet;
pub mod template;
pub mod video;
pub mod way;

pub use camera::{CameraView, CameraViewArgs, Looking};
pub use drawing::Drawing;
pub use instructions::{
    Drawn, InstructionStep, Instructions, InstructionsArgs, PerPage, Showing, StepCamera, StepNote,
    collisions, in_order, instruction_steps, shown_steps,
};
pub use section::{Along, Section, SectionArgs, opened};
pub use sheet::Sheet;
pub use template::{Template, Templates};

/// Tells `r` of this crate's operation: its kind, the tool that adds
/// it, and its icon.
pub fn register(r: &mut workpiece_core::Registry) {
    use workpiece_core::Tool;
    r.kind::<Drawing>("drawing");
    r.tool(Tool {
        tab: "Annotate",
        group: "Drawing",
        label: "Drawing",
        icon: "drawing",
        key: 'W',
        hint: "A drawing of the model as it is here: a sheet with views, on which what is said of the model — its dimensions, datums and tolerances — is placed",
        small: false,
        make: |cx| {
            let id = (cx.fresh_id)("drawing");
            // An empty sheet like the first template's: a template
            // chosen on it lays it out with its views.
            let mut like = bench::templates_of(cx.shared)
                .templates
                .first()
                .cloned()
                .unwrap_or_else(|| Template::three_views("ISO A3", sheet::Format::A3, false));
            like.views.clear();
            Drawing {
                args: Sheet::of(cx.world, cx.unit, &id, &like),
                id,
            }
            .into()
        },
    });
    r.kind::<Instructions>("instructions");
    r.tool(Tool {
        tab: "Assembly",
        group: "Instructions",
        label: "Instructions",
        icon: "instructions",
        key: 'J',
        hint: "Assembly instructions: a picture of the assembly after each step that puts parts in, one, four or nine to a page, each saying what goes in — shaded or as lines, each step from where it is best seen; written as one PDF",
        small: false,
        make: |cx| {
            Instructions {
                id: (cx.fresh_id)("instructions"),
                args: InstructionsArgs::default(),
            }
            .into()
        },
    });
    r.kind::<CameraView>("camera-view");
    r.kind::<Section>("section");
    r.tool(Tool {
        tab: "Annotate",
        group: "Views",
        label: "Camera view",
        icon: "camera-view",
        key: 'V',
        hint: "A named way of looking at the model — as the view is turned, from a side, or square onto a plane or a flat face — that the view flies to and drawings draw it from",
        small: true,
        make: |cx| {
            CameraView {
                id: (cx.fresh_id)("view"),
                args: CameraViewArgs::default(),
            }
            .into()
        },
    });
    r.tool(Tool {
        tab: "Annotate",
        group: "Views",
        label: "Section",
        icon: "section",
        key: 'X',
        hint: "Where the model is cut open to show its inside — along a plane, or along the lines of a sketch (an offset section): the view shows it cut so, and section views of drawings are of it",
        small: true,
        make: |cx| {
            Section {
                id: (cx.fresh_id)("section"),
                args: SectionArgs::default(),
            }
            .into()
        },
    });
    r.icon("drawing", include_str!("../icons/drawing.svg"));
    r.icon("instructions", include_str!("../icons/instructions.svg"));
    r.icon("step-back", include_str!("../icons/step-back.svg"));
    r.icon("step-on", include_str!("../icons/step-on.svg"));
    r.icon("sheet-arrange", include_str!("../icons/sheet-arrange.svg"));
    r.icon(
        "sheet-dimension-all",
        include_str!("../icons/sheet-dimension-all.svg"),
    );
    r.icon("take-apart", include_str!("../icons/take-apart.svg"));
    r.icon("step-earlier", include_str!("../icons/step-earlier.svg"));
    r.icon("step-later", include_str!("../icons/step-later.svg"));
    r.icon("play", include_str!("../icons/play.svg"));
    r.icon("pause", include_str!("../icons/pause.svg"));
    r.icon("camera-view", include_str!("../icons/camera-view.svg"));
    r.icon("section", include_str!("../icons/section.svg"));
    // (Of the panels that stand beside these tools.)
    r.icon("templates", include_str!("../icons/templates.svg"));
    // (Of the tools of a sheet's own workbench.)
    r.icon("sheet-detail", include_str!("../icons/sheet-detail.svg"));
    r.icon("sheet-missing", include_str!("../icons/sheet-missing.svg"));
    r.icon("sheet-back", include_str!("../icons/sheet-back.svg"));
    r.icon("properties", include_str!("../icons/properties.svg"));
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
    "proj-parallel",
    "proj-perspective",
    "section-plane",
    "section-sketch",
    "view-current",
    "view-iso",
    "view-plane",
    "view-side",
);
