use std::collections::BTreeMap;

use workpiece_part::{AnyEditState, AnyOperation, Parameter, Part, Variant};

/// A change to the [`Model`](crate::Model). Everything the user does
/// becomes one of these; [`Model::update`](crate::Model::update) applies
/// it, and records changes to the workspace for undo.
///
/// Steps are addressed by *step paths*: operation ids from the active
/// part down, where every id but the last is an
/// [`AddPart`](workpiece_ops_instances::AddPart) and the next id is a step of
/// the part it places.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Make the part at this path the one being edited.
    Open(String),
    /// Parts read from files, by path: added to the workspace as saved
    /// (parts already there stay), then the part at `open`, if any, is
    /// opened.
    Load {
        /// The parts read.
        parts: BTreeMap<String, Part>,
        /// The part to open.
        open: Option<String>,
    },
    /// Add a new, empty part at this path (never saved) and open it.
    New(String),
    /// The active part becomes `part` (made elsewhere: by a script), in
    /// one change, undone as one; `placed` are the parts it places, by
    /// path, put in the workspace as they are given.
    ReplacePart {
        /// What the active part is now.
        part: Box<Part>,
        /// The parts it places, by path.
        placed: BTreeMap<String, Part>,
    },
    /// Close the active part, dropping it from the workspace unless
    /// another part places it.
    Close,
    /// The active part was written to its file as it is now.
    Saved(String),
    /// From now on, the active part is the file at this path (it is
    /// written there next).
    SaveAs(String),
    /// Show or hide a datum, body or sketch of the focused part by name,
    /// overriding whether it is hidden by default (datums that later
    /// steps use are).
    SetVisible {
        /// Its name.
        name: String,
        /// Whether to show it.
        visible: bool,
    },
    /// The focused part is made of this material from now on (`None`:
    /// of none), where its steps say nothing else.
    SetPartMaterial(Option<String>),
    /// Replace the materials of the library: what every part chooses
    /// from.
    SetLibrary {
        /// Its materials.
        materials: Vec<workpiece_part::Material>,
    },
    /// Show the panel (or, `None`, none): the materials, or the part's
    /// parameters.
    ShowPanel(Option<Panel>),
    /// The picture or the camera view that is edited is taken from
    /// where the view is now.
    TakeView,
    /// Send the camera to a named camera view of the part that shows.
    LookFrom(String),
    /// The focused part says this of itself from now on (nothing: it
    /// says it no more).
    SetProperty {
        /// The property's name.
        name: String,
        /// What the part says.
        value: String,
    },
    /// Replace the properties the parts of the workspace have.
    SetSchema {
        /// The properties.
        properties: Vec<workpiece_part::Property>,
    },
    /// The steps of the kind `kind` share this across the workspace from
    /// now on (see [`workpiece_core::Edit::shared`]): the sheet
    /// templates of drawings.
    SetShared {
        /// The kind of operation.
        kind: String,
        /// What its steps share.
        shared: serde_json::Value,
    },
    /// The pointer did this on the sheet the edited step shows in place
    /// of the model (see [`workpiece_core::handles::Board`]).
    Board(workpiece_core::handles::CanvasEvent),
    /// Stand the text of something said of the model elsewhere on it.
    MoveNote {
        /// The annotation's name in the model.
        name: String,
        /// Where its text stands now, as the model shows.
        at: [f64; 3],
        /// Whether that is it: a drag that goes on is one change.
        settled: bool,
    },
    /// The focused part's numbers are in this unit of length from now
    /// on (the numbers stay as they are).
    SetUnit(workpiece_core::Unit),
    /// Display the model this way: cut open, its parts apart.
    SetDisplay(crate::model::display::Display),
    /// Show this body of the focused part alone, the other bodies
    /// hidden — or, if it is alone already, show them all again.
    Isolate(String),
    /// Append `op` to the program of the part at `part`. Added to the
    /// focused part, it is opened for editing.
    AddOperation {
        /// The part's path.
        part: String,
        /// The new operation; its id must be free in the part.
        op: AnyOperation,
    },
    /// Replace the operation with `op`'s id in the part at `part` by `op`:
    /// what an operation's edit dialog and handles produce.
    ReplaceOperation {
        /// The part's path.
        part: String,
        /// The edited operation.
        op: AnyOperation,
    },
    /// Make a new part and add it to the focused one, then work on it
    /// where it is: for building an assembly part by part. With no path,
    /// the host asks for one and sends this again with it.
    NewPartHere(Option<String>),
    /// Replace what a step of a part keeps in the part's cache: what it
    /// worked out, set by hand (where a placed part is).
    Keep {
        /// The part's path.
        part: String,
        /// The step's id.
        id: String,
        /// Its entries from now on.
        kept: workpiece_core::Kept,
    },
    /// Move the step at this step path to position `to` of its program.
    /// Refused if that puts a step before one it uses.
    MoveOperation {
        /// The step's path.
        path: Vec<String>,
        /// Its new position.
        to: usize,
    },
    /// Stop the build that is running beside the interface: what was
    /// shown stays, and the part builds again when it is next changed
    /// (the step that takes too long removed, or made lighter).
    StopBuild,
    /// Remove the step at this step path from its program. Refused while
    /// another step uses what it makes.
    RemoveOperation(Vec<String>),
    /// Rename the step at this step path; the steps that use what it
    /// makes follow.
    RenameOperation {
        /// The step's path.
        path: Vec<String>,
        /// Its new name.
        name: String,
    },
    /// Select the step at this step path in the timeline, or none.
    SelectStep(Option<Vec<String>>),
    /// Show this tab of the ribbon.
    SetTab(Tab),
    /// Replace the parameters and the table of variants of the part at
    /// `part`.
    SetTable {
        /// The part's path.
        part: String,
        /// Its parameters, in order.
        parameters: Vec<Parameter>,
        /// Its variants.
        variants: Vec<Variant>,
    },
    /// Show the active part as this variant; `None` for the part as it is
    /// by default.
    ShowVariant(Option<String>),
    /// The edit session's new state (the tool in use, what is selected
    /// inside the edited operation): what an operation's dialog and
    /// handles produce besides edited operations. Neither saved nor
    /// undone.
    EditState(AnyEditState),
    /// Several changes at once, in order.
    Batch(Vec<Message>),
    /// Time passed, in seconds: moves the camera on, while it is on its
    /// way to a new view.
    Tick(f32),
    /// Undo the last change to the workspace.
    Undo,
    /// Redo the last undone change.
    Redo,
    /// A change that continues the one before it, if that was of the
    /// same thing: a value while it is typed or dragged in a field. Such
    /// changes are one step to undo, until [`Message::EndEdit`]. Every
    /// change not sent so is an undo step of its own.
    Continuing(Box<Message>),
    /// The user finished a continuous change (a value dragged or typed
    /// in a field, see [`Message::Continuing`]): the next one is its
    /// own undo step.
    EndEdit,
    /// Open the step at this step path for editing, focusing the part it
    /// is in.
    Edit(Vec<String>),
    /// Close the edit dialog, keeping the changes.
    FinishEdit,
    /// Show the edited step applied as it changes (and what follows it as
    /// ghosts), or not: without, large parts stay quick to edit.
    SetPreview(bool),
    /// Whether the model shows cut at the plane of a sketch that is
    /// drawn on a plane (a setting).
    SetSketchSection(bool),
    /// Whether dragging the view turns it like a turntable, about the
    /// world's up, rather than like a trackball (a setting).
    SetTurntable(bool),
    /// What a point moved or placed in the scene snaps to (a setting).
    SetSnaps(workpiece_core::handles::SnapKinds),
    /// Whether snapping is held off for now (while a key is held).
    SuspendSnaps(bool),
    /// Whether Shift is held: in a sketch, what is drawn goes free of
    /// snapping while it is.
    HoldShift(bool),
    /// Close the edit dialog, undoing every change since it opened.
    CancelEdit,
    /// Keep where the parts dragged since the Move panel opened are.
    ApplyMove,
    /// Put the parts dragged since the Move panel opened back where
    /// they were.
    CancelMove,
    /// Expand or collapse the tree node of the placed part at this step
    /// path.
    Toggle(Vec<String>),
    /// Show in the timeline only the steps of these kinds (as
    /// [`AnyOperation::kind`](workpiece_part::AnyOperation::kind) names
    /// them), of the focused part and the parts it places, as one list;
    /// none: the tree, as before.
    FilterSteps(std::collections::BTreeSet<String>),
    /// Point in the scene only at things of this kind (the selection
    /// filter: whole bodies, faces, edges, vertices, planes, ...); none:
    /// at anything, as a field that picks takes it.
    SelectOnly(Option<workpiece_core::ReferenceKind>),
    /// Something of the focused part named in its contents (a body, a
    /// sketch, a datum) was clicked there: taken as if it were pointed
    /// at in the scene — by the reference field that is picking, if it
    /// takes such a thing; else its step is selected.
    PickNamed(workpiece_core::Source),
    /// Show the placed part at this step path in color, the rest as
    /// ghosts; the empty path focuses the active part itself.
    Focus(Vec<String>),
    /// Show the focused part after only this many steps; `None` shows all.
    Scrub(Option<usize>),
    /// Start picking a reference for the edit dialog's reference field at
    /// this widget path (child indices from the dialog's root), or stop
    /// picking.
    Pick(Option<Vec<usize>>),
    /// Pick into the box of sets at this widget path, after the row
    /// given (None: the box whole, first).
    PickRow(Vec<usize>, Option<usize>),
    /// Show this in the view, highlighted over everything (what a row of
    /// the edit dialog's table under the pointer stands for), or nothing.
    Point(Option<workpiece_core::widgets::Pointed>),
    /// The step of the timeline under the pointer (its step path from the
    /// active part), or none: what it made — or the part it places —
    /// shows highlighted in the view.
    HoverStep(Option<Vec<String>>),
    /// What the gizmo of the edited step does: moves, turns or scales.
    SetGizmo(workpiece_core::handles::GizmoKind),
    /// A key of moving, turning and scaling from the keyboard.
    Transform(crate::Transform),
    /// Something happened to the pointer over the viewport.
    Pointer(Pointer),
    /// Move the camera.
    Camera(CameraMove),
    /// The viewport's size in pixels, so handles keep their size on
    /// screen.
    ViewportSize([f32; 2]),
    /// Open the context menu at this position in the viewport (where the
    /// right or middle button is held), or close it.
    ContextMenu(Option<[f32; 2]>),
    /// Empty the selection set.
    ClearSelection,
    /// Hide what is selected (or, with nothing selected, what is under
    /// the pointer): a body of the focused part, a part placed in it (the
    /// one a picked face, edge or vertex is of), or a cable.
    HideSelected,
    /// Show everything of the focused part that was hidden.
    ShowAll,
    /// Keep what is hidden now and the camera as a view of the focused
    /// part (in its file), to go back to.
    SaveView,
    /// Go back to the kept view of this name: hide what it hid, and look
    /// from where it looked.
    ApplyView(String),
    /// Forget the kept view of this name.
    ForgetView(String),
}

/// A panel that shows over the view while it is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Panel {
    /// The materials of the library, to change.
    Materials,
    /// The part's parameters and its variants.
    Parameters,
    /// What the part says of itself, and the properties parts have.
    Properties,
}

/// A tab of the ribbon: the tools of one kind of work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tab {
    /// Solids: datums, sketches, extrusions, revolutions, booleans, and
    /// subdivision surfaces.
    #[default]
    Modeling,
    /// Surfaces: the same, making sheets, and polygon meshes.
    Surfacing,
    /// Assemblies: placing parts, and their instructions.
    Assembly,
    /// Wiring: harnesses, the components and wires of them, ports and
    /// cables.
    Wiring,
    /// Annotations: datum features, dimensions and geometric tolerances
    /// said on the model, and the drawing made of them.
    Annotate,
    /// Properties: what the part is made of and how it looks, the
    /// materials, the part's parameters, and pictures of it.
    Properties,
    /// Sheet metal: plates, flanges bent up from them, and their flat
    /// patterns.
    SheetMetal,
}

impl Tab {
    /// Every tab, in order.
    pub const ALL: [Tab; 7] = [
        Tab::Modeling,
        Tab::Surfacing,
        Tab::SheetMetal,
        Tab::Annotate,
        Tab::Assembly,
        Tab::Wiring,
        Tab::Properties,
    ];

    /// Its name.
    pub fn label(self) -> &'static str {
        match self {
            Tab::Modeling => "Modeling",
            Tab::Surfacing => "Surfacing",
            Tab::Assembly => "Assembly",
            Tab::Wiring => "Wiring",
            Tab::SheetMetal => "Sheet metal",
            Tab::Annotate => "Annotate",
            Tab::Properties => "Properties",
        }
    }
}

/// Pointer input over the viewport. Positions are in pixels from the
/// viewport's top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pointer {
    /// The pointer is at `position` in a viewport of `size`: hovering
    /// finds what is under it; while a handle is dragged, it drags it.
    Moved {
        /// The pointer position.
        position: [f32; 2],
        /// The viewport size.
        size: [f32; 2],
    },
    /// The pointer left the viewport.
    Left,
    /// Cycle to the next candidate under the pointer.
    Cycle,
    /// Confirm the current candidate (left click): pick it for the
    /// reference field being picked, or select it. With `add`, toggle it in
    /// the selection set instead of selecting only it.
    Click {
        /// Add to (or remove from) the selection set.
        add: bool,
    },
    /// A second click right after one, in the same place.
    DoubleClick,
    /// The left button went down: what is under the pointer now is what a
    /// drag starting from here grabs.
    Press,
    /// A left drag starts (the pointer has moved a little since the
    /// press): on a handle pressed, it grabs it; on a placed part, it
    /// moves it as far as it may — with `outer` (Shift held), the
    /// assembly it is in instead.
    DragStart {
        /// Move what the grabbed part is in, not the part.
        outer: bool,
    },
    /// A finger's drag starts: as [`Pointer::DragStart`], but where
    /// nothing moves — a part that is held where it is — nothing is said
    /// of it: the host turns the view with the finger instead.
    TouchStart,
    /// The left drag ends.
    DragEnd,
}

/// A camera movement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CameraMove {
    /// Turn by a pointer movement in pixels: like a trackball, or like a
    /// turntable if that is set ([`Message::SetTurntable`]).
    Orbit([f32; 2]),
    /// Turn by the pointer moved from the first place to the second
    /// (pixels from the view's top left): like a ball under the pointer
    /// (see [`crate::model::Camera::arcball`]), or like a turntable if
    /// that is set.
    Turn([f32; 2], [f32; 2]),
    /// Move the view with the pointer by a movement in pixels.
    Pan([f32; 2]),
    /// Zoom by a scroll amount (positive is closer).
    Zoom(f32),
    /// Turn what is seen about the middle of the view by an angle in
    /// radians, clockwise as seen (two fingers turned on the screen).
    /// As a turntable the view stays upright: it turns about the world's
    /// up instead, the way the fingers turn it seen from above.
    Twist(f32),
    /// Look at the target from this direction (towards the eye).
    LookFrom([f32; 3]),
    /// Switch between orthographic and perspective projection.
    ToggleProjection,
    /// Back to the starting view.
    Home,
    /// Face the plane the edited step is edited in (a sketch's), square
    /// on.
    FacePlane,
}
