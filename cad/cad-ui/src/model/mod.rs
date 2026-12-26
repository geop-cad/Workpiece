//! The [`Model`]: the entire application state, changed only by
//! [`Message`]s, with undo.
//!
//! Besides the workspace, it holds where the user is: the active part,
//! the placed part in focus, the step being edited, the scrubber, the
//! timeline's expanded nodes, and the [`Viewport`] with what is built and
//! what is under the pointer.

pub mod camera;
pub mod display;
mod files;
pub mod focus;
pub mod gizmo;
mod history;
mod notes;
mod playback;
mod session;
mod steps;
pub mod viewport;
mod views;

pub use camera::{Camera, Transition};
pub use session::EditSession;
pub use viewport::{Gesture, Viewport};

use session::Origin;

use std::collections::{BTreeMap, BTreeSet};

use crate::snap::{DRAGGED_GRID, Reach};
use anyhow::Context;
use glam::{Vec2, Vec3};
use workpiece_core::ReferenceKind;
use workpiece_core::handles::{
    CanvasEvent, CanvasEventKind, GizmoPart, Handle, Snap, SnapKind, SnapKinds, SnapTargets,
};
use workpiece_core::math::Point3;
use workpiece_core::world::{DatumPlane, ORIGIN, Visibility};
use workpiece_core::{Pose, Ray, Source, Widget, World};
use workpiece_part::{Part, Workspace};
use workpiece_rasterize::{Scene, handles};

use crate::Message;
use crate::edit::{self, Session};
use crate::message::{CameraMove, Pointer};
use crate::picking::{self, Candidate};
use focus::locate;
use history::{EditKey, History};
use viewport::PointerAt;

/// What is under the pointer, found beside the interface: on a thread
/// of its own, so that pointing at a large assembly never holds up a
/// frame. Only the last pointer position asked about counts; an answer
/// for an earlier one is dropped.
#[derive(Debug, Clone, Default)]
struct Hovering {
    /// The thread, once one was asked.
    worker: Option<std::sync::Arc<HoverWorker>>,
    /// The number of the last question, and the pointer it was for.
    asked: u64,
    at: Option<PointerAt>,
    /// The number of the question whose answer shows.
    answered: u64,
}

/// What a hover worker is asked: the ray, in what world.
struct HoverAsk {
    world: std::sync::Arc<workpiece_core::World>,
    pose: workpiece_core::Pose,
    visibility: workpiece_core::world::Visibility,
    cut: Option<workpiece_core::world::Cutting>,
    ray: Ray,
    /// The kinds taken (none: any): the selection filter's.
    accepted: Vec<ReferenceKind>,
}

/// What the drag worker is asked: where the assembly a part is dragged
/// in leaves its parts, the part's point held at the pointer.
struct DragAsk {
    world: std::sync::Arc<World>,
    drag: workpiece_ops_instances::assembly::Drag,
}

/// A thread that answers questions beside the interface, numbered: of
/// those asked while it was busy, only the last (the others are
/// overtaken). It ends with the worker.
struct Beside<Q, A> {
    ask: std::sync::Mutex<std::sync::mpsc::Sender<(u64, Q)>>,
    answers: std::sync::Mutex<std::sync::mpsc::Receiver<(u64, A)>>,
}

impl<Q, A> std::fmt::Debug for Beside<Q, A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Beside")
    }
}

impl<Q: Send + 'static, A: Send + 'static> Beside<Q, A> {
    fn start(name: &str, answer: impl Fn(Q) -> A + Send + 'static) -> Option<Self> {
        let (ask, questions) = std::sync::mpsc::channel::<(u64, Q)>();
        let (tell, answers) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                while let Ok(mut question) = questions.recv() {
                    while let Ok(later) = questions.try_recv() {
                        question = later;
                    }
                    let (number, question) = question;
                    if tell.send((number, answer(question))).is_err() {
                        return;
                    }
                }
            })
            .ok()?;
        Some(Self {
            ask: std::sync::Mutex::new(ask),
            answers: std::sync::Mutex::new(answers),
        })
    }

    /// Asks question `number`: whether it could.
    fn put(&self, number: u64, question: Q) -> bool {
        self.ask
            .lock()
            .is_ok_and(|ask| ask.send((number, question)).is_ok())
    }

    /// The last answer there is, if any.
    fn last(&self) -> Option<(u64, A)> {
        let answers = self.answers.lock().ok()?;
        let mut last = None;
        while let Ok(answer) = answers.try_recv() {
            last = Some(answer);
        }
        last
    }

    /// The answer to question `number`, waited for (as long as `within`).
    fn wait(&self, number: u64, within: std::time::Duration) -> Option<A> {
        let answers = self.answers.lock().ok()?;
        let until = web_time::Instant::now() + within;
        loop {
            let left = until.checked_duration_since(web_time::Instant::now())?;
            match answers.recv_timeout(left) {
                Ok((n, answer)) if n == number => return Some(answer),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }
}

type HoverWorker = Beside<HoverAsk, Vec<Candidate>>;

impl HoverWorker {
    fn hover() -> Option<Self> {
        Self::start("hover", |q: HoverAsk| {
            picking::references(
                &q.world,
                q.pose,
                &q.visibility,
                q.cut.as_ref(),
                &q.ray,
                &q.accepted,
            )
        })
    }
}

/// Parts dragged beside the interface: the solve of the assembly with
/// each move of the pointer, on a thread of its own, so that a solve
/// that takes long (the pointer far past where a large assembly reaches) holds
/// up no frame.
#[derive(Debug, Clone, Default)]
struct Dragging {
    worker: Option<std::sync::Arc<Beside<DragAsk, workpiece_ops_instances::assembly::Solved>>>,
    /// The last question, and what it was of: the part moved, and the
    /// world of the assembly it is in.
    asked: u64,
    of: Option<(viewport::Moving, std::sync::Arc<World>)>,
    answered: u64,
}

/// A build running on the engine's threads.
#[derive(Debug, Clone)]
struct Pending {
    /// What stops it.
    cancel: workpiece_part::Cancel,
    /// Where what it made arrives.
    done: std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Receiver<viewport::Shown>>>,
}

/// A preview being taken on the engine's threads (see
/// [`Model::take_preview`]).
#[derive(Debug, Clone)]
pub(crate) struct Previewing {
    /// The part it is of.
    pub(crate) path: String,
    /// Where it arrives.
    pub(crate) done: std::sync::Arc<
        std::sync::Mutex<std::sync::mpsc::Receiver<Option<workpiece_part::Preview>>>,
    >,
}

/// What the user prefers: kept by the host from one session to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Whether the model shows cut at the plane of a sketch that is
    /// drawn on a plane, so what is in front of it hides nothing.
    pub sketch_section: bool,
    /// The part files opened or saved last in this workspace, most
    /// recent first (paths as the workspace has them), at most
    /// [`RECENT`].
    pub recent: Vec<String>,
    /// What a point moved or placed in the scene snaps to.
    pub snaps: workpiece_core::handles::SnapKinds,
    /// Whether dragging the view turns it like a turntable (about the
    /// world's up, staying upright) rather than freely like a trackball.
    pub turntable: bool,
}

/// How many part files [`Settings::recent`] remembers.
pub const RECENT: usize = 10;

impl Default for Settings {
    fn default() -> Self {
        Self {
            sketch_section: true,
            recent: Vec::new(),
            snaps: workpiece_core::handles::SnapKinds::default(),
            // (Upright by default: z stays up, as most parts are looked
            // at. Turning freely is a click on the toggle under the cube.)
            turntable: true,
        }
    }
}

impl Settings {
    /// Puts `path` first among the recent files.
    pub fn remember(&mut self, path: &str) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(RECENT);
    }
}

/// The entire application state.
#[derive(Debug, Clone, Default)]
pub struct Model {
    /// Every part.
    pub workspace: Workspace,
    /// The path of the part being worked on; `None` when none is.
    pub active_part: Option<String>,
    /// The parts opened, each a tab, in the order the tabs show: the
    /// active part is one of them.
    pub tabs: Vec<String>,
    /// The step being edited and what lives while it is; `None` when no
    /// step is.
    pub edit: Option<EditSession>,
    /// The edits that wait while another is made for them, the one to go
    /// back to first last: that of a step a sketch is drawn for, on a
    /// plane picked where it asked for a sketch.
    waiting: Vec<EditSession>,
    /// The placed part in focus, as a step path of `AddPart` steps from
    /// the active part; empty for the active part itself.
    pub focus: Vec<String>,
    /// The step selected in the timeline, as a step path from the active
    /// part.
    pub step: Option<Vec<String>>,
    /// The tab of the ribbon that shows.
    pub tab: crate::message::Tab,
    /// How many steps of the focused part are shown; `None` for all.
    pub scrub: Option<usize>,
    /// The expanded tree nodes of the timeline: step paths of `AddPart`
    /// steps.
    pub expanded: BTreeSet<Vec<String>>,
    /// The kinds of step the timeline shows alone, as a list of those of
    /// the focused part and the parts it places (see
    /// [`Message::FilterSteps`]); none: all, as a tree.
    pub step_filter: BTreeSet<String>,
    /// Where the focus was when a step picked from that list was opened
    /// in another part: where it goes back to when the edit is done or
    /// cancelled, the list as it was.
    pub edit_from: Option<Vec<String>>,
    /// Where the edit of a part's step for an assembly feature was asked
    /// for, while the feature is edited in its assembly, opened for that:
    /// what shows again when the edit is done or cancelled.
    pub(crate) edit_back: Option<EditBack>,
    /// The one kind of thing that can be pointed at in the scene (the
    /// selection filter: whole bodies, faces, edges, ...); none: all.
    pub select_only: Option<ReferenceKind>,
    /// The variant the active part is shown as; `None` for the part as it
    /// is by default.
    pub variant: Option<String>,
    /// What the user selected while not editing: a set, in the order
    /// selected.
    pub selection: Vec<Candidate>,
    /// The step of the timeline under the pointer, by its step path from
    /// the active part: what it made shows highlighted in the view.
    pub hover_step: Option<Vec<String>>,
    /// Where the context menu is open, in viewport pixels.
    pub context_menu: Option<[f32; 2]>,
    /// How the model is displayed: cut open, its parts apart.
    pub display: display::Display,
    /// What the user prefers about how the model is shown.
    pub settings: Settings,
    /// What the display was before a sketch was drawn on a plane, and
    /// the cut that came with the sketch (to tell whether the user
    /// changed it since): the display is put back when the sketch is
    /// left.
    sketch_section: Option<(display::Display, Option<workpiece_core::world::Cutting>)>,
    /// Datums, bodies and sketches the user hid, as (part path, name).
    pub user_hidden: BTreeSet<(String, String)>,
    /// Datums the user showed although later steps use them (which hides
    /// them by default), as (part path, name).
    pub user_shown: BTreeSet<(String, String)>,
    /// Whether edits skip the preview: the edited step is not applied
    /// (nor what follows it rebuilt) until the dialog closes. For large
    /// assemblies.
    pub preview_disabled: bool,
    /// Whether snapping is held off for now (while a key is held).
    pub snaps_held: bool,
    /// Whether Shift is held (a sketch's drawing then snaps to nothing).
    pub shift_held: bool,
    /// The size datums are drawn at, if not as large as the model makes
    /// them (see [`World::datum_size`]).
    pub datum_size: Option<f64>,
    /// Each part as last read from or written to its file, by path; a
    /// part not in here was never saved.
    pub saved: BTreeMap<String, Part>,
    /// What builds the parts, and keeps what it built.
    pub engine: workpiece_part::Engine,
    /// Whether parts are built on the engine's threads, beside the
    /// interface, if the engine has any: what they make shows when
    /// [`poll`](Self::poll) finds it done.
    pub background: bool,
    /// The build running beside the interface.
    pending: Option<Pending>,
    /// A preview on its way.
    pub(crate) previewing: Option<Previewing>,
    /// What is under the pointer, being found beside the interface.
    hovering: Hovering,
    /// Where parts dragged go, being found beside the interface.
    dragging: Dragging,
    /// Whether parts were moved by the pointer and shown where they went,
    /// not built there yet (see [`Model::show_moved`]).
    moved_unbuilt: bool,
    /// What is drawn of each world, kept while the world is the same.
    pub scenes: std::sync::Arc<workpiece_rasterize::Scenes>,
    /// The viewport.
    pub viewport: Viewport,
    /// Undo and redo for the workspace.
    history: History,
    /// Whether the message being applied continues the change before it
    /// (see [`Message::Continuing`]): a value typed or dragged in a
    /// field, which is one change to undo.
    continuing: bool,
    /// The picture that is edited, as the view last turned to where
    /// it was taken from.
    edit_shot: Option<String>,
    /// The panel that shows over the view, if one was asked for.
    pub panel: Option<crate::Panel>,
    /// What the picture that is edited is traced from, kept while the
    /// model and its materials are the same.
    pub(crate) picture_kept: PictureKept,
    /// What the user was last told that is over once said, such as what
    /// was found again of what steps referred to, and until when it shows
    /// (see [`Self::notice`]).
    pub(crate) told: Option<(String, web_time::Instant)>,
    /// Why the placed part the pointer last tried to drag did not move
    /// (or moves as it may not seem to), till the button goes down again.
    unmoved: Option<String>,
    /// The plane the edited step is edited in, as the view last turned
    /// to face it.
    edit_plane: Option<DatumPlane>,
    /// The text of a sketch's dimension that is dragged, shown where the
    /// pointer has it (see [`HeldNote`]).
    pub(crate) held_note: Option<HeldNote>,
    /// What the 3D view plays while a step is edited (see
    /// [`workpiece_core::playback`]).
    pub(crate) played: playback::Played,
    /// How the 3D view looks at the focused part, as of the message
    /// being applied: what a step's field that takes the view takes
    /// (see [`workpiece_core::Parts::camera`]).
    pub(crate) live_view:
        std::sync::Arc<std::sync::Mutex<Option<workpiece_core::world::Viewpoint>>>,
    /// Parts dragged where no step is edited, till they are kept there or
    /// put back (see [`Moved`]).
    pub(crate) moved: Option<Moved>,
    /// What was last drawn for what the pointer is at (see
    /// [`Self::hovered_scene`]).
    over: OverKept,
}

/// Where to go back to from an assembly opened to edit a feature of it
/// (see [`Model::edit_back`]).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EditBack {
    /// The part that was active.
    pub(crate) active: String,
    /// The placed part in focus in it.
    pub(crate) focus: Vec<String>,
    /// The assembly, if it got its tab for this edit: that goes again.
    pub(crate) opened: Option<String>,
}

/// Parts dragged where no step is edited: a move, kept (Apply) or put
/// back (Cancel) as a whole. What it changes is where the assemblies'
/// caches have their parts.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Moved {
    /// Each assembly whose parts were dragged, by path, with its cache
    /// as it was before the first of them.
    pub(crate) before: BTreeMap<String, workpiece_core::Cache>,
    /// The parts dragged, by their paths from the shown world down, in
    /// the order they were first.
    pub(crate) parts: Vec<Vec<String>>,
}

/// The text of a sketch's dimension that is being dragged: where it
/// stands is the sketch's, and moving it builds the sketch and every step
/// after it again, which takes long. So while it is dragged it only
/// shows where the pointer has it; once dropped, the sketch takes it and
/// is built again — once — and it shows there until that build does.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HeldNote {
    /// The annotation's name.
    pub(crate) name: String,
    /// Where its text stands, in the focused part's coordinates, in its
    /// sketch's plane.
    pub(crate) at: workpiece_core::math::Point3,
    /// Whether it was dropped, and the sketch has it.
    pub(crate) dropped: bool,
}

/// What the pointer is at, of which model: all that what is drawn for
/// it is made from.
#[derive(Debug)]
struct Over {
    world: std::sync::Arc<World>,
    before: std::sync::Arc<World>,
    pose: workpiece_core::Pose,
    picking: bool,
    marked: Vec<(Vec<String>, Source, [f32; 4])>,
}

impl PartialEq for Over {
    fn eq(&self, other: &Self) -> bool {
        // (The very worlds: they are held, so no other can be where one
        // of them was.)
        std::sync::Arc::ptr_eq(&self.world, &other.world)
            && std::sync::Arc::ptr_eq(&self.before, &other.before)
            && self.pose == other.pose
            && self.picking == other.picking
            && self.marked == other.marked
    }
}

/// What was last drawn for what the pointer is at.
#[derive(Debug, Default)]
struct OverKept(
    std::sync::Mutex<Option<(Over, std::sync::Arc<workpiece_rasterize::drawing::Drawing>)>>,
);

/// (Another model keeps its own.)
impl Clone for OverKept {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// What a picture is traced from, kept by what tells it from another.
#[derive(Default)]
pub(crate) struct PictureKept(
    pub(crate) std::sync::Mutex<Option<(u64, std::sync::Arc<workpiece_render::Scene>)>>,
);

impl std::fmt::Debug for PictureKept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PictureKept")
    }
}

/// (Another model keeps its own.)
impl Clone for PictureKept {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Model {
    /// A model over `workspace` with no part being worked on.
    pub fn new(workspace: Workspace) -> Self {
        Self {
            workspace,
            ..Self::default()
        }
    }

    /// Applies `message`. Changes to the workspace are recorded for undo;
    /// one that fails leaves the model unchanged.
    pub fn update(&mut self, message: Message) -> anyhow::Result<()> {
        let view = self.viewpoint();
        *self.live_view.lock().unwrap_or_else(|e| e.into_inner()) = Some(view);
        let done = self.apply(message);
        // What the edited step plays, as it says now.
        self.sync_playback();
        done
    }

    /// Applies `message` (see [`update`](Self::update)).
    fn apply(&mut self, message: Message) -> anyhow::Result<()> {
        // Parts dragged are kept where they are once anything else is
        // done to the model.
        if self.moved.is_some()
            && matches!(
                message,
                Message::AddOperation { .. }
                    | Message::Edit(_)
                    | Message::Open(_)
                    | Message::New(_)
                    | Message::Undo
                    | Message::Redo
                    | Message::RemoveOperation(_)
            )
        {
            self.moved = None;
        }
        // A step its tool went on to by itself, with nothing done to
        // it: turning to anything else puts the tool down.
        if self
            .edit
            .as_ref()
            .is_some_and(|e| e.origin == Origin::Again && e.untouched)
            && matches!(
                message,
                Message::AddOperation { .. }
                    | Message::Edit(_)
                    | Message::FinishEdit
                    | Message::SetTab(_)
            )
        {
            self.update(Message::CancelEdit)?;
            if message == Message::FinishEdit {
                return Ok(());
            }
        }
        // (What is moved from the keyboard is done with before anything
        // else is done.)
        if matches!(
            message,
            Message::Undo
                | Message::Redo
                | Message::Edit(_)
                | Message::FinishEdit
                | Message::CancelEdit
                | Message::SetGizmo(_)
                | Message::Open(_)
        ) {
            self.keep_keyed()?;
        }
        let rebuild = match message {
            Message::StopBuild => {
                if let Some(pending) = self.pending.take() {
                    pending.cancel.cancel();
                    self.viewport.shown.error = Some(
                        "The build was stopped: what is shown is the part as it was. \
                         Change or remove the step that takes long to build it again."
                            .to_owned(),
                    );
                }
                return Ok(());
            }
            Message::Open(path) => self.on_open(path)?,
            Message::Load { parts, open } => {
                for (path, part) in parts {
                    if !self.workspace.parts.contains_key(&path) {
                        self.saved.insert(path.clone(), part.clone());
                        self.workspace.parts.insert(path, part);
                    }
                }
                if let Some(path) = open {
                    return self.update(Message::Open(path));
                }
                true
            }
            Message::New(path) => {
                anyhow::ensure!(
                    !self.workspace.parts.contains_key(&path),
                    "{path:?} is open already"
                );
                self.workspace.parts.insert(path.clone(), Part::default());
                return self.update(Message::Open(path));
            }
            Message::ReplacePart { part, placed } => {
                let path = self.active_part.clone().context("no active part")?;
                if !self.editing().is_empty() {
                    self.update(Message::CancelEdit)?;
                }
                self.change(None, |ws| {
                    for (at, placed) in placed {
                        anyhow::ensure!(at != path, "{path} cannot place itself");
                        ws.parts.insert(at, placed);
                    }
                    *ws.part_mut(&path)? = *part;
                    Ok(())
                })?;
                true
            }
            Message::Close => self.on_close()?,
            Message::Saved(path) => {
                let part = self.workspace.part(&path)?.clone();
                self.settings.remember(&path);
                self.saved.insert(path, part);
                false
            }
            Message::SaveAs(path) => self.on_save_as(path)?,
            Message::SetVisible { name, visible } => {
                let part = self.focused_part().context("no active part")?;
                let key = (part, name);
                if visible {
                    self.user_hidden.remove(&key);
                    self.user_shown.insert(key);
                } else {
                    self.user_shown.remove(&key);
                    self.user_hidden.insert(key);
                }
                true
            }
            Message::MoveNote { name, at, settled } => self.on_move_note(name, at, settled)?,
            Message::SetPartMaterial(material) => {
                let part = self.focused_part().context("no active part")?;
                self.change(None, |ws| {
                    ws.part_mut(&part)?.material = material;
                    Ok(())
                })?;
                true
            }
            Message::SetLibrary { materials } => {
                self.change(None, |ws| {
                    ws.library.materials = materials;
                    Ok(())
                })?;
                true
            }
            Message::ShowPanel(panel) => {
                self.panel = panel;
                false
            }
            Message::TakeView => {
                let view = Some(self.stance());
                if let Some((part, mut seen)) = self.camera_view() {
                    seen.args.view = view;
                    return self.update(Message::ReplaceOperation {
                        part,
                        op: seen.into(),
                    });
                }
                let (part, mut render) = self.render().context("no picture is edited")?;
                render.args.view = view;
                return self.update(Message::ReplaceOperation {
                    part,
                    op: render.into(),
                });
            }
            Message::LookFrom(name) => {
                self.look_from(&name)?;
                false
            }
            Message::SetProperty { name, value } => {
                let part = self.focused_part().context("no active part")?;
                if let Some(property) = self.workspace.schema.get(&name) {
                    property
                        .kind
                        .check(&value)
                        .map_err(|why| anyhow::anyhow!("{name}: {why}"))?;
                }
                let key = (part.clone(), format!("property {name}"));
                self.change(Some(key), |ws| {
                    let properties = &mut ws.part_mut(&part)?.properties;
                    match value.trim() {
                        "" => drop(properties.remove(&name)),
                        value => drop(properties.insert(name, value.to_owned())),
                    }
                    Ok(())
                })?;
                false
            }
            Message::SetSchema { properties } => {
                self.change(None, |ws| {
                    ws.schema.properties = properties;
                    Ok(())
                })?;
                false
            }
            Message::SetShared { kind, shared } => {
                // (What a kind's steps share is typed or dragged as
                // their arguments are.)
                let key = ("shared".to_owned(), kind.clone());
                self.change(Some(key), |ws| {
                    ws.shared.insert(kind, shared);
                    Ok(())
                })?;
                true
            }
            Message::Board(event) => return self.board(event),
            Message::SetUnit(unit) => {
                let part = self.focused_part().context("no active part")?;
                self.change(None, |ws| {
                    ws.part_mut(&part)?.unit = unit;
                    Ok(())
                })?;
                false
            }
            Message::SetDisplay(display) => {
                self.display = display;
                true
            }
            Message::Isolate(name) => {
                let part = self.focused_part().context("no active part")?;
                let topo = &self.viewport.shown.world.topo;
                let bodies: Vec<String> = topo
                    .bodies()
                    .ids()
                    .filter_map(|b| topo.name_of(b).map(str::to_owned))
                    .collect();
                let others = || bodies.iter().filter(|b| **b != name);
                let alone = others().all(|b| self.user_hidden.contains(&(part.clone(), b.clone())));
                for body in &bodies {
                    let key = (part.clone(), body.clone());
                    if *body == name || alone {
                        self.user_hidden.remove(&key);
                    } else {
                        self.user_shown.remove(&key);
                        self.user_hidden.insert(key);
                    }
                }
                true
            }
            Message::ContextMenu(at) => {
                self.context_menu = at;
                false
            }
            Message::ClearSelection => {
                self.selection.clear();
                false
            }
            Message::HideSelected => {
                let part = self.focused_part().context("no active part")?;
                let picked: Vec<Candidate> = if self.selection.is_empty() {
                    self.viewport.hovered().cloned().into_iter().collect()
                } else {
                    self.selection.clone()
                };
                let world = self.viewport.shown.world.clone();
                for candidate in &picked {
                    if let Some(key) = hidden_key(&world, candidate) {
                        let key = (part.clone(), key);
                        self.user_shown.remove(&key);
                        self.user_hidden.insert(key);
                    }
                }
                self.selection.clear();
                self.context_menu = None;
                true
            }
            Message::ShowAll => {
                let part = self.focused_part().context("no active part")?;
                self.user_hidden.retain(|(p, _)| *p != part);
                self.context_menu = None;
                true
            }
            Message::SaveView => self.on_save_view()?,
            Message::ApplyView(name) => self.on_apply_view(name)?,
            Message::ForgetView(name) => {
                let part = self.focused_part().context("no active part")?;
                self.change(None, |ws| {
                    ws.part_mut(&part)?
                        .properties
                        .remove(&format!("{VIEW_PREFIX}{name}"));
                    Ok(())
                })?;
                true
            }
            Message::ViewportSize(size) => {
                self.viewport.size = size;
                false
            }
            Message::AddOperation { part, op } => self.on_add_operation(part, op)?,
            Message::ReplaceOperation { part, op } => self.on_replace_operation(part, op)?,
            // (Without a path it is the host's: it asks for one.)
            Message::NewPartHere(None) => self.start_new_part()?,
            Message::NewPartHere(Some(path)) => self.on_new_part_here(path)?,
            Message::Keep { part, id, kept } => {
                self.touched();
                let key = (part.clone(), format!("{id}/kept"));
                self.change(Some(key), |ws| {
                    ws.part_mut(&part)?.cache.replace(&id, kept);
                    Ok(())
                })?;
                true
            }
            Message::MoveOperation { path, to } => {
                let (part, id) = self.step_at(&path)?;
                self.finish_edit();
                self.change(None, |ws| ws.part_mut(&part)?.move_operation(&id, to))?;
                true
            }
            Message::RemoveOperation(path) => {
                let (part, id) = self.step_at(&path)?;
                self.finish_edit();
                self.change(None, |ws| ws.remove_step(&part, &id))?;
                // What was selected may be gone with it.
                self.step = None;
                self.selection.clear();
                true
            }
            Message::RenameOperation { path, name } => self.on_rename_operation(path, name)?,
            Message::SetTab(tab) => {
                self.tab = tab;
                false
            }
            Message::SelectStep(path) => {
                self.step = path;
                false
            }
            Message::SetSketchSection(on) => {
                self.settings.sketch_section = on;
                false
            }
            Message::SetTurntable(on) => {
                self.settings.turntable = on;
                false
            }
            Message::SetSnaps(snaps) => {
                self.settings.snaps = snaps;
                false
            }
            Message::SuspendSnaps(held) => {
                self.snaps_held = held;
                // (What is dragged goes where it does with it, or without.)
                if let (Some(_), Some(at)) = (self.viewport.gizmo_drag(), self.viewport.pointer) {
                    self.drag(at, at)?;
                }
                false
            }
            Message::HoldShift(held) => {
                self.shift_held = held;
                false
            }
            Message::SetPreview(on) => {
                self.preview_disabled = !on;
                true
            }
            Message::SetTable {
                part,
                parameters,
                variants,
            } => {
                self.change(None, |ws| {
                    let part = ws.part_mut(&part)?;
                    let mut names: Vec<&str> = parameters.iter().map(|p| p.name.as_str()).collect();
                    names.sort_unstable();
                    anyhow::ensure!(
                        names.windows(2).all(|w| w[0] != w[1]),
                        "two parameters have the same name"
                    );
                    part.parameters = parameters;
                    part.variants = variants;
                    Ok(())
                })?;
                // A variant that is gone no longer shows.
                let gone = self.variant.as_ref().is_some_and(|shown| {
                    !self
                        .active_part()
                        .is_some_and(|p| p.variants.iter().any(|v| v.name == *shown))
                });
                if gone {
                    self.variant = None;
                }
                true
            }
            Message::ShowVariant(variant) => {
                if let Some(name) = &variant {
                    let part = self.active_part().context("no active part")?;
                    anyhow::ensure!(
                        part.variants.iter().any(|v| v.name == *name),
                        "no variant {name:?}"
                    );
                }
                self.variant = variant;
                true
            }
            Message::EditState(state) => {
                let fields = |m: &Self| {
                    m.session().map_or_else(Vec::new, |s| {
                        edit::reference_fields(&s.visualization.dialog)
                    })
                };
                let off = |m: &Self| m.session().map(|s| s.visualization.off.clone());
                let (before, off_before) = (fields(self), off(self));
                if let Some(edit) = &mut self.edit {
                    edit.state = Some(state);
                }
                // (An empty picker that comes up, as where a sheet goes for
                // the view, is picked into next.)
                if let Some(field) = edit::brought_reference(&before, &fields(self)) {
                    self.set_picking(Some(field));
                    self.viewport.candidates.clear();
                }
                // (Drawn anew where something was taken off, or put back.)
                off(self) != off_before
            }
            Message::Batch(messages) => {
                for message in messages {
                    self.update(message)?;
                }
                false
            }
            Message::ApplyMove => {
                self.moved = None;
                false
            }
            Message::CancelMove => {
                let Some(moved) = self.moved.take() else {
                    return Ok(());
                };
                self.change(None, |ws| {
                    for (part, cache) in moved.before {
                        ws.part_mut(&part)?.cache = cache;
                    }
                    Ok(())
                })?;
                self.history.seal();
                true
            }
            Message::Tick(seconds) => {
                if let Some(transition) = &mut self.viewport.transition {
                    transition.progress += seconds / camera::TRANSITION_SECONDS;
                    self.viewport.camera = transition.camera();
                    if transition.progress >= 1.0 {
                        self.viewport.transition = None;
                    }
                }
                self.tick_playback(f64::from(seconds));
                false
            }
            Message::Undo => self.history.undo(&mut self.workspace),
            Message::Redo => self.history.redo(&mut self.workspace),
            Message::EndEdit => {
                self.history.seal();
                false
            }
            Message::Continuing(message) => {
                let was = std::mem::replace(&mut self.continuing, true);
                let done = self.update(*message);
                self.continuing = was;
                return done;
            }
            Message::Edit(path) => self.on_edit(path)?,
            Message::FinishEdit => {
                // A New part's step: the part it names made (refused,
                // the dialog still open, where it cannot be).
                let made = match (self.edit.as_ref(), self.focused_part()) {
                    (Some(edit), Some(within)) => {
                        let id = edit.path.last().cloned().unwrap_or_default();
                        self.new_part_of(&within, &id)?
                            .map(|path| (within, id, path))
                    }
                    _ => None,
                };
                // A feature of this assembly: the parts it edits have a
                // step for it from now on, if they had lost theirs.
                if let (Some(id), Some(within)) =
                    (self.editing().last().cloned(), self.focused_part())
                {
                    self.change(None, |ws| {
                        ws.put_in_missing(&within, &id);
                        Ok(())
                    })?;
                }
                // The sketch drawn for a step: on with that step, which
                // now only goes with the sketch if it is cancelled.
                self.end_edit(true)?;
                if let Some((within, id, path)) = made {
                    self.make_new_part(&within, &id, path)?;
                }
                true
            }
            Message::CancelEdit => self.on_cancel_edit()?,
            Message::Toggle(path) => {
                if !self.expanded.remove(&path) {
                    self.expanded.insert(path);
                }
                false
            }
            Message::FilterSteps(kinds) => {
                self.step_filter = kinds;
                false
            }
            Message::SelectOnly(kind) => {
                self.select_only = kind;
                self.forget_hover();
                self.viewport.candidates.clear();
                false
            }
            Message::PickNamed(source) => self.on_pick_named(source)?,
            Message::Focus(path) => {
                let active = self.active_part.as_deref().context("no active part")?;
                locate(&self.workspace, active, &path)?;
                self.finish_edit();
                self.set_focus(path);
                true
            }
            Message::Scrub(steps) => {
                self.scrub = steps;
                true
            }
            Message::PickRow(field, row) => {
                self.set_picking(Some(field));
                if let Some(edit) = &mut self.edit {
                    edit.picking_row = row;
                }
                self.viewport.candidates.clear();
                true
            }
            Message::Pick(field) => {
                self.set_picking(field);
                self.viewport.candidates.clear();
                // Picking shows the datums hidden for being used.
                true
            }
            Message::Point(pointed) => {
                if let Some(edit) = &mut self.edit {
                    edit.pointed = pointed;
                }
                false
            }
            Message::HoverStep(path) => {
                self.hover_step = path;
                false
            }
            Message::Pointer(pointer) => return self.pointer(pointer),
            Message::SetGizmo(kind) => {
                self.viewport.gizmo = kind;
                false
            }
            Message::Transform(key) => self.transform(key)?,
            Message::Camera(movement) => {
                self.camera(movement);
                false
            }
        };
        if rebuild {
            self.rebuild();
        }
        Ok(())
    }

    /// Whether there is a change to undo.
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// Whether there is an undone change to redo.
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// The part being worked on.
    pub fn active_part(&self) -> Option<&Part> {
        self.workspace.parts.get(self.active_part.as_ref()?)
    }

    /// The path of the focused part's definition: the active part, or the
    /// part placed at the focus.
    pub fn focused_part(&self) -> Option<String> {
        let active = self.active_part.as_deref()?;
        Some(locate(&self.workspace, active, &self.focus).ok()?.part)
    }

    /// What the user is told of that is no error: why a placed part that
    /// was dragged does not move, or references that were found again
    /// under another name.
    pub fn notice(&self) -> Option<String> {
        self.keyed_hint()
            .or_else(|| self.unmoved.clone())
            .filter(|why| !why.is_empty())
            .or_else(|| self.told.as_ref().map(|t| t.0.clone()))
    }

    /// Tells the user `what`, for as long as it takes to read it.
    pub(crate) fn tell(&mut self, what: String) {
        let lines = what.lines().count().clamp(1, 10) as u64;
        let long = std::time::Duration::from_secs(6 + 2 * lines);
        self.told = Some((what, web_time::Instant::now() + long));
    }

    /// How long what the user was told still shows, if anything does:
    /// whoever draws the model looks again then (it goes with
    /// [`Self::poll`]).
    pub fn told_for(&self) -> Option<std::time::Duration> {
        let (_, until) = self.told.as_ref()?;
        Some(until.saturating_duration_since(web_time::Instant::now()))
    }

    /// Why what is shown could not be built, if it could not and should
    /// be said: not for a step just added that the user has not changed
    /// yet (it is bound to lack references).
    pub fn error(&self) -> Option<String> {
        if self.edit.as_ref().is_some_and(|e| e.untouched) {
            return None;
        }
        self.viewport.shown.error.clone()
    }

    /// The edited step's dialog and handles.
    pub(crate) fn session(&self) -> Option<std::rc::Rc<Session>> {
        edit::session(self)
    }

    /// Whether the part at `path` differs from its file (or has none).
    pub fn is_dirty(&self, path: &str) -> bool {
        // The cache counts: it is where the part's next build starts.
        self.saved.get(path) != self.workspace.parts.get(path)
    }

    /// The parts the part at `path` needs to be opened again: what it
    /// places and the assemblies whose features edit it, in turn, and it —
    /// each once, a part after those it places. (A STEP file placed is no
    /// part of the workspace: it is not among them.)
    pub fn needed(&self, path: &str) -> Vec<String> {
        self.reached(path, &Part::needed_parts)
    }

    /// The part at `path` and those `next` leads to from it, in turn: each
    /// once, after those it leads to.
    fn reached(&self, path: &str, next: &dyn Fn(&Part) -> Vec<String>) -> Vec<String> {
        fn visit(
            model: &Model,
            path: &str,
            next: &dyn Fn(&Part) -> Vec<String>,
            seen: &mut BTreeSet<String>,
            out: &mut Vec<String>,
        ) {
            let Some(part) = model.workspace.parts.get(path) else {
                return;
            };
            if !seen.insert(path.to_owned()) {
                return;
            }
            for other in next(part) {
                visit(model, &other, next, seen, out);
            }
            out.push(path.to_owned());
        }
        let mut out = Vec::new();
        visit(self, path, next, &mut BTreeSet::new(), &mut out);
        out
    }

    /// Of the parts the part at `path` needs, those that differ from
    /// their files or have none: what saving it writes (with it).
    pub fn unsaved(&self, path: &str) -> Vec<String> {
        let mut unsaved = self.needed(path);
        unsaved.retain(|p| self.is_dirty(p));
        unsaved
    }

    /// Whether closing the part at `path` without saving it loses work:
    /// it differs from its file — unless it has none and is empty, as a
    /// new part starts.
    pub fn would_lose(&self, path: &str) -> bool {
        self.is_dirty(path)
            && (self.saved.contains_key(path)
                || self.workspace.parts.get(path) != Some(&Part::default()))
    }

    /// The parts of the workspace whose work is lost if the workspace
    /// goes unsaved (see [`would_lose`](Self::would_lose)).
    pub fn unsaved_all(&self) -> Vec<String> {
        let parts = self.workspace.parts.keys();
        parts.filter(|p| self.would_lose(p)).cloned().collect()
    }

    /// The tab of the part at `from`, if it has one, shows the part at
    /// `to` in its place.
    fn rename_tab(&mut self, from: &str, to: &str) {
        if from == to {
            return;
        }
        // (A tab `to` had already goes: one part, one tab.)
        self.tabs.retain(|t| t != to);
        if let Some(at) = self.tabs.iter().position(|t| t == from) {
            self.tabs[at] = to.to_owned();
        }
    }

    /// The parts of the workspace no other part places: what it is
    /// saved by, each with what it needs.
    pub fn tops(&self) -> Vec<String> {
        let placed: BTreeSet<String> = self
            .workspace
            .parts
            .values()
            .flat_map(Part::placed_parts)
            .collect();
        let parts = self.workspace.parts.keys();
        parts.filter(|p| !placed.contains(*p)).cloned().collect()
    }

    /// The parts that go when the active part is closed: it, and what it
    /// needs that no other part of the workspace does.
    pub fn closing(&self) -> Vec<String> {
        let Some(active) = self.active_part.as_deref() else {
            return Vec::new();
        };
        let mine = self.needed(active);
        // What the other parts need, those that are left when these go:
        // an assembly that edits this part stays too if it has a tab.
        let placed = self.reached(active, &Part::placed_parts);
        let stays = |p: &String| !mine.contains(p) || self.tabs.contains(p) && !placed.contains(p);
        let others: BTreeSet<String> = self
            .workspace
            .parts
            .keys()
            .filter(|p| stays(p))
            .flat_map(|p| self.needed(p))
            .collect();
        mine.into_iter().filter(|p| !others.contains(p)).collect()
    }

    /// The selected references that steps of the focused part can use:
    /// those in its own world (not in placed parts), in selection order.
    pub fn selected_sources(&self) -> Vec<Source> {
        self.selection
            .iter()
            .filter_map(|c| match c {
                Candidate::Reference { instance, source } => {
                    Some(Source::placed(instance, source.clone()))
                }
                Candidate::Handle { .. }
                | Candidate::Joint { .. }
                | Candidate::Port { .. }
                | Candidate::Cable { .. } => None,
            })
            .collect()
    }

    /// How many steps of the focused part's program are shown: up to and
    /// with the edited one, or up to the scrubber, or all. All of them
    /// while an output is edited: it is of the part whole.
    pub fn shown_steps(&self) -> usize {
        let Some(part) = self
            .focused_part()
            .and_then(|p| self.workspace.part(&p).ok())
        else {
            return 0;
        };
        let len = part.program.len();
        if self.editing().last().is_some_and(|id| part.is_output(id)) {
            return len;
        }
        let edited = self
            .editing()
            .last()
            .and_then(|id| part.program.iter().position(|op| op.id() == id));
        edited.map_or_else(|| self.scrub.unwrap_or(len).min(len), |i| i + 1)
    }

    /// The datums of the part at `part` that its shown steps refer to:
    /// used, so hidden by default (and its flat patterns, which lie over
    /// the part, once a step comes after them). Of the focused part only the steps
    /// shown count (going back in time shows what later steps hid).
    pub fn used_datums(&self, part: &str) -> BTreeSet<String> {
        let Ok(program) = self.workspace.part(part).map(|p| &p.program) else {
            return BTreeSet::new();
        };
        let steps = if self.focused_part().as_deref() == Some(part) {
            self.shown_steps()
        } else {
            program.len()
        };
        // (A frame stays: it is where things are put, again and again,
        // and one that went away once used would confuse.)
        let frame = |name: &str| {
            program
                .iter()
                .any(|op| op.id() == name && op.kind() == "AddFrame")
        };
        let laid_out = program
            .iter()
            .take(steps.saturating_sub(1))
            .filter(|op| op.kind() == "Unfold")
            .map(|op| op.id().to_owned());
        program
            .iter()
            .take(steps)
            .flat_map(|op| op.references())
            .filter_map(|source| match source {
                Source::FrameAxis { .. } => None,
                Source::Datum(name) if frame(&name) => None,
                Source::Datum(name) | Source::Profile(name) => Some(name),
                Source::Topology(_) | Source::Placed { .. } => None,
            })
            .chain(laid_out)
            .collect()
    }

    /// Whether the datum, body or sketch `name` of the part at `part` is
    /// hidden, and whether only because later steps use it.
    pub fn hidden(&self, part: &str, name: &str, used: &BTreeSet<String>) -> (bool, bool) {
        let key = (part.to_owned(), name.to_owned());
        if self.user_hidden.contains(&key) {
            return (true, false);
        }
        // The origin always shows: everything starts from it.
        let auto = name != ORIGIN && used.contains(name) && !self.user_shown.contains(&key);
        (auto, auto)
    }

    /// Whether the user hid anything of the focused part.
    pub fn anything_hidden(&self) -> bool {
        let Some(part) = self.focused_part() else {
            return false;
        };
        self.user_hidden.iter().any(|(p, _)| *p == part)
    }

    /// The views kept of the focused part (see [`Message::SaveView`]),
    /// by name.
    pub fn saved_views(&self) -> Vec<String> {
        let Some(part) = self.focused_part() else {
            return Vec::new();
        };
        self.workspace.part(&part).map_or_else(
            |_| Vec::new(),
            |p| {
                p.properties
                    .keys()
                    .filter_map(|k| k.strip_prefix(VIEW_PREFIX).map(str::to_owned))
                    .collect()
            },
        )
    }

    /// What of `world`, the world of the part at `part`, is hidden. While
    /// a reference is picked, datums hidden for being used show.
    fn visibility(&self, part: &str, world: &World) -> Visibility {
        let used = if self.picking().is_some() {
            BTreeSet::new()
        } else {
            self.used_datums(part)
        };
        let hidden = |name: &str| self.hidden(part, name, &used).0;
        let bodies = world
            .topo
            .bodies()
            .ids()
            .filter_map(|b| world.topo.name_of(b));
        // A sketch being edited shows through its canvas instead.
        let edited = self
            .editing()
            .last()
            .filter(|_| self.focused_part().as_deref() == Some(part));
        let profiles = world
            .profiles
            .keys()
            .filter(|n| hidden(n) || Some(*n) == edited);
        let wanted = if self.focused_part().as_deref() == Some(part) {
            self.wanted_kinds()
        } else {
            Vec::new()
        };
        // A frame being edited shows as its gizmo only.
        let edited_frame = edited.filter(|id| {
            self.workspace.part(part).ok().is_some_and(|p| {
                p.program
                    .iter()
                    .any(|op| op.id() == id.as_str() && op.kind() == "AddFrame")
            })
        });
        let mut visibility = Visibility {
            datums: world
                .datums
                .keys()
                .filter(|n| hidden(n) || Some(*n) == edited_frame)
                .cloned()
                .collect(),
            bodies: bodies.filter(|n| hidden(n)).map(str::to_owned).collect(),
            instances: BTreeSet::new(),
            profiles: profiles.cloned().collect(),
            shades: self.workspace.library.shades(),
            datum_size: self.datum_size,
            sketches_in_front: wanted.iter().any(|k| {
                matches!(
                    k,
                    ReferenceKind::Profile
                        | ReferenceKind::SketchCurve
                        | ReferenceKind::SketchPoint
                )
            }),
            datums_in_front: wanted.iter().any(|kind| {
                matches!(
                    kind,
                    ReferenceKind::Plane
                        | ReferenceKind::Axis
                        | ReferenceKind::Frame
                        | ReferenceKind::Point
                )
            }),
            // (Finer while zebra stripes show, as asked; as usual, the
            // same as without them, so turning them on draws nothing anew.)
            fineness: if self.display.analysis == display::Analysis::Zebra
                && self.display.zebra.fineness > 1
            {
                self.display.zebra.fineness
            } else {
                0
            },
            ..Visibility::default()
        };
        // What was hidden of placed parts and cables, by its path.
        for (p, key) in &self.user_hidden {
            if p == part
                && let Some((path, last)) = parse_hidden(key)
            {
                visibility.hide(&path, last);
            }
        }
        visibility
    }

    /// The kinds of reference the field being picked into takes, if one
    /// is.
    fn wanted_kinds(&self) -> Vec<ReferenceKind> {
        let Some(path) = &self.picking() else {
            return Vec::new();
        };
        let Some(session) = self.session() else {
            return Vec::new();
        };
        match edit::widget_at(&session.visualization.dialog, path) {
            Some(Widget::ReferenceInput(input)) => with_planes(&input.kinds()),
            Some(Widget::ReferenceList(list)) => with_planes(&list.kinds),
            _ => Vec::new(),
        }
    }

    /// The size of a pixel in model units at `at` (in the active part).
    pub(crate) fn pixel(&self, at: Point3) -> f64 {
        let height = self.viewport.size[1];
        f64::from(self.viewport.camera.pixel_size(at.as_vec3(), height))
    }

    /// The handles of the edited step, rasterized in the active part's
    /// coordinates, the same size on screen wherever they are.
    pub fn handle_scene(&self) -> Scene {
        let mut scene = Scene::default();
        if let Some(session) = self.session() {
            let pose = self.viewport.shown.pose;
            let pixel = |at| self.pixel(at);
            let right = self.viewport.camera.right().as_dvec3();
            handles::handles(
                &mut scene,
                &session.visualization.handles,
                pose,
                &pixel,
                right,
                self.viewport.camera.up().as_dvec3(),
                self.viewport.camera.target.as_dvec3(),
                // (While it is dragged, what it does shows in its place.)
                match self.viewport.gizmo_drag() {
                    Some(_) => None,
                    None => Some(self.viewport.gizmo),
                },
            );
        }
        self.draw_gizmo_drag(&mut scene);
        self.draw_snap(&mut scene);
        self.outline_picked(&mut scene);
        if let Some(pose) = self.offered_connector() {
            self.draw_connector(&mut scene, &pose);
        }
        self.draw_joints(&mut scene);
        self.draw_ports(&mut scene);
        scene
    }

    /// Where the point moved or placed snapped to, as the sketcher shows
    /// it: a dot, and the badge of what it is on beside it.
    fn draw_snap(&self, scene: &mut Scene) {
        use workpiece_rasterize::palette::PREVIEW;
        // (Only while a step is edited in the scene.)
        if !self.session().is_some_and(|s| s.space().is_some()) {
            return;
        }
        let pose = self.viewport.shown.pose;
        let right = self.viewport.camera.right();
        let up = self.viewport.camera.up();
        let label = |at: Point3, text: String| {
            let px = self.pixel(at) as f32;
            workpiece_rasterize::Label {
                position: at.as_vec3() + (up - right) * px * 14.0,
                along: right,
                text,
                upper: String::new(),
                lower: String::new(),
                color: PREVIEW,
                badge: true,
            }
        };
        if let Some(snap) = self.viewport.snapped {
            let at = pose.transform_point(snap.at);
            scene.front.vertices.push(workpiece_rasterize::Vertex {
                position: at.as_vec3(),
                size: 10.0,
                color: PREVIEW,
                pick: None,
            });
            scene.labels.push(label(at, snap.kind.badge().to_owned()));
        }
    }

    /// The joints the joint field being picked takes, or (nothing being
    /// edited) those that can be run along their travel while one is
    /// asked for, each with its kind and its frame (its first
    /// connector's) in the active part's coordinates: where it is drawn
    /// and pointed at. None while none is asked for.
    fn joint_glyphs(
        &self,
    ) -> Vec<(
        String,
        workpiece_core::world::JointKind,
        workpiece_core::Pose,
    )> {
        let shown = &self.viewport.shown;
        let (world, taken): (_, Vec<&workpiece_core::world::Joint>) = match self.session() {
            Some(session) => {
                let field = self
                    .picking()
                    .as_ref()
                    .and_then(|f| edit::widget_at(&session.visualization.dialog, f));
                let Some(Widget::JointInput(input)) = field else {
                    return Vec::new();
                };
                let taken = shown.world.joints.iter().filter(|j| input.takes(j.kind));
                (shown.world.clone(), taken.collect())
            }
            // The one to run along its travel (each where it is drawn).
            None if self.display.pointing => {
                let can = display::drivable(&shown.world);
                let taken = shown.world.joints.iter().filter(|j| can.contains(&j.name));
                (self.display.of(&shown.world), taken.collect())
            }
            None => return Vec::new(),
        };
        taken
            .into_iter()
            .filter_map(|j| {
                let at = match &j.a.instance {
                    Some(name) => workpiece_ops_instances::flexible::standing(&world, name)?.0,
                    None => workpiece_core::Pose::IDENTITY,
                };
                Some((j.name.clone(), j.kind, shown.pose * at * j.a.frame))
            })
            .collect()
    }

    /// The joints under `ray` (in the active part's coordinates) that
    /// the joint field being picked takes, nearest first: those whose
    /// glyph the pointer is on.
    fn joint_candidates(&self, ray: &workpiece_core::Ray) -> Vec<Candidate> {
        let mut found: Vec<(f64, Candidate)> = self
            .joint_glyphs()
            .into_iter()
            .filter_map(|(name, kind, frame)| {
                let o = frame.translation();
                let along = (o - ray.start()).dot(ray.direction());
                let off = (o - ray.at(along)).length() / self.pixel(o);
                (off <= JOINT_GLYPH + 6.0).then_some((off, Candidate::Joint { name, kind }))
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.into_iter().map(|(_, c)| c).collect()
    }

    /// Draws the joints the joint field being picked takes, each where
    /// it is: a ring about its axis (with arrows along it, for one that
    /// slides), the one under the pointer highlighted.
    fn draw_joints(&self, scene: &mut Scene) {
        use workpiece_rasterize::{Line, Vertex, palette};
        let hovered = match self.viewport.hovered() {
            Some(Candidate::Joint { name, .. }) => Some(name.clone()),
            _ => None,
        };
        for (name, kind, frame) in self.joint_glyphs() {
            let color = if hovered.as_ref() == Some(&name) {
                palette::HANDLE_HOVER
            } else {
                palette::REFERENCE
            };
            let width = if hovered.as_ref() == Some(&name) {
                3.5
            } else {
                2.5
            };
            let o = frame.translation();
            let pixel = self.pixel(o);
            let (x, y, z) = (
                frame.axis(workpiece_core::Axis::X),
                frame.axis(workpiece_core::Axis::Y),
                frame.axis(workpiece_core::Axis::Z),
            );
            let r = JOINT_GLYPH * pixel;
            let mut line = |a: Point3, b: Point3, w: [f32; 2]| {
                scene.front.lines.push(Line {
                    a: a.as_vec3(),
                    b: b.as_vec3(),
                    width: w,
                    color,
                    pick: None,
                });
            };
            // The ring about its axis.
            let round = |k: usize| {
                let t = std::f64::consts::TAU * k as f64 / 24.0;
                o + (x * libm::cos(t) + y * libm::sin(t)) * r
            };
            for k in 0..24 {
                line(round(k), round(k + 1), [width; 2]);
            }
            // Its axis through it; arrowheads at its ends where it
            // slides.
            let reach = z * (r * 1.8);
            line(o - reach, o + reach, [width; 2]);
            if kind.slides() {
                for end in [reach, -reach] {
                    let tip = o + end * 1.3;
                    line(o + end, tip, [width * 3.0, 0.0]);
                }
            }
            scene.front.vertices.push(Vertex {
                position: o.as_vec3(),
                size: 8.0,
                color,
                pick: None,
            });
        }
    }

    /// The ports of the field `input` under `ray` (in the active part's
    /// coordinates), nearest first: those whose marker the pointer is on;
    /// where it is on none, the nearest port of the placed part it is on
    /// — first of those that may be picked.
    fn port_candidates(
        &self,
        input: &workpiece_core::widgets::PortInput<Message>,
        ray: &workpiece_core::Ray,
    ) -> Vec<Candidate> {
        let shown = &self.viewport.shown;
        let candidate = |k: usize| {
            let offer = &input.offers[k];
            Candidate::Port {
                offer: k,
                instance: offer.instance.clone(),
                name: offer.port.clone(),
                said: offer.said.clone(),
                refused: offer.refused.clone(),
            }
        };
        let at = |k: usize| (shown.pose * input.offers[k].at).translation();
        let bad = |k: usize| input.offers[k].refused.is_some();
        let mut on: Vec<(bool, i64, usize)> = (0..input.offers.len())
            .filter_map(|k| {
                let o = at(k);
                let along = (o - ray.start()).dot(ray.direction());
                let off = (o - ray.at(along)).length() / self.pixel(o);
                (off <= PORT_GLYPH + 4.0).then_some((bad(k), off.round() as i64, k))
            })
            .collect();
        on.sort_unstable();
        if !on.is_empty() {
            return on.into_iter().map(|(_, _, k)| candidate(k)).collect();
        }
        let hits = picking::references(
            &shown.world,
            shown.pose,
            &shown.visibility,
            shown.cut.as_ref(),
            ray,
            &[],
        );
        let Some((instance, hit)) = hits.iter().find_map(|c| match c {
            Candidate::Reference { instance, source } if !instance.is_empty() => {
                let local = picking::place(ray, shown.pose.inverse())?;
                let hit = picking::hit_point(&shown.world, &local, instance, source)?;
                let placed = workpiece_core::world::cable::placed_at(&shown.world, instance)?;
                Some((instance, (shown.pose * placed).transform_point(hit)))
            }
            _ => None,
        }) else {
            return Vec::new();
        };
        let mut near: Vec<usize> = (0..input.offers.len())
            .filter(|k| {
                let of = &input.offers[*k].instance;
                !of.is_empty() && instance.starts_with(of)
            })
            .collect();
        near.sort_by(|a, b| {
            let far = |k: usize| at(k).distance(hit);
            bad(*a).cmp(&bad(*b)).then(far(*a).total_cmp(&far(*b)))
        });
        near.into_iter().map(candidate).collect()
    }

    /// Draws the ports the port field being picked offers, each where it
    /// is: a square about its middle and the way a cable leaves it; the
    /// one under the pointer highlighted, those it does not take greyed.
    fn draw_ports(&self, scene: &mut Scene) {
        use workpiece_rasterize::{Line, Vertex, palette};
        let Some(session) = self.session() else {
            return;
        };
        let field = self
            .picking()
            .as_ref()
            .and_then(|f| edit::widget_at(&session.visualization.dialog, f));
        let Some(Widget::PortInput(input)) = field else {
            return;
        };
        let hovered = match self.viewport.hovered() {
            Some(Candidate::Port { offer, .. }) => Some(*offer),
            _ => None,
        };
        for (k, offer) in input.offers.iter().enumerate() {
            let frame = self.viewport.shown.pose * offer.at;
            let (color, width) = match (hovered == Some(k), &offer.refused) {
                (true, _) => (palette::HANDLE_HOVER, 3.5),
                (false, None) => (palette::REFERENCE, 2.5),
                (false, Some(_)) => (palette::SKETCH_CONSTRUCTION, 1.5),
            };
            let o = frame.translation();
            let r = PORT_GLYPH * self.pixel(o);
            let (x, y, z) = (
                frame.axis(workpiece_core::Axis::X) * r,
                frame.axis(workpiece_core::Axis::Y) * r,
                frame.axis(workpiece_core::Axis::Z) * r,
            );
            let mut line = |a: Point3, b: Point3, w: [f32; 2]| {
                scene.front.lines.push(Line {
                    a: a.as_vec3(),
                    b: b.as_vec3(),
                    width: w,
                    color,
                    pick: None,
                });
            };
            let corners = [o - x - y, o + x - y, o + x + y, o - x + y];
            for i in 0..4 {
                line(corners[i], corners[(i + 1) % 4], [width; 2]);
            }
            line(o, o + z * 1.6, [width; 2]);
            line(o + z * 1.6, o + z * 2.3, [width * 3.0, 0.0]);
            scene.front.vertices.push(Vertex {
                position: o.as_vec3(),
                size: 7.0,
                color,
                pick: None,
            });
        }
    }

    /// The part and the id of the step at the step path `path`.
    fn step_at(&self, path: &[String]) -> anyhow::Result<(String, String)> {
        let (id, focus) = path.split_last().context("no step")?;
        let active = self.active_part.as_deref().context("no active part")?;
        let part = locate(&self.workspace, active, focus)?.part;
        Ok((part, id.clone()))
    }

    /// The text field the edited step's canvas has open, placed in the
    /// active part's coordinates.
    pub fn entry(&self) -> Option<crate::view::Entry> {
        let session = self.session()?;
        let pose = self.viewport.shown.pose;
        let (_, canvas) = session.canvas()?;
        let position = pose.transform_point(canvas.place(canvas.input.as_ref()?.at));
        let input = canvas.input.clone()?;
        Some(crate::view::Entry {
            key: input.key,
            position: position.as_vec3(),
            text: input.text,
            enter: input.on_enter,
            cancel: input.on_cancel,
        })
    }

    /// The picture that is edited, if the step that is edited is one:
    /// the part it is of, and the step.
    pub fn render(&self) -> Option<(String, workpiece_ops_appearance::Render)> {
        let part = self.focused_part()?;
        let step = self.editing().last()?;
        let op = self.workspace.part(&part).ok()?.operation(step)?;
        let render = op.downcast_ref::<workpiece_ops_appearance::Render>()?;
        Some((part, render.clone()))
    }

    /// What a unit of volume of the focused part weighs, in kilograms:
    /// by the density of what it is made of, or else by its parameter
    /// `density`, if it has one.
    pub fn density(&self) -> Option<f64> {
        let path = self.focused_part()?;
        let part = self.workspace.part(&path).ok()?;
        let material = part.material.as_ref();
        if let Some(material) = material.and_then(|m| self.workspace.library.get(m)) {
            // (A cubic unit of the part, in cubic metres.)
            let cubic = (part.unit.millimetres() / 1000.0).powi(3);
            return Some(material.density * cubic);
        }
        let values = part.resolve(self.variant.as_deref()).ok()?;
        values.get("density").copied()
    }

    /// An extrusion or a revolution just added without a sketch takes the
    /// sketch drawn last, if no step uses it yet; its field still picks
    /// (unless another has to be picked first), so a click takes another.
    fn take_last_sketch(&mut self, part: &str, added: &str) -> anyhow::Result<()> {
        let Ok(program) = self.workspace.part(part).map(|p| &p.program) else {
            return Ok(());
        };
        let Some(at) = program.iter().position(|op| op.id() == added) else {
            return Ok(());
        };
        let (added, before) = (&program[at], &program[..at]);
        if !matches!(added.kind(), "Extrude" | "Revolve") {
            return Ok(());
        }
        let Some(sketch) = before.iter().rev().find(|op| op.kind() == "Sketch") else {
            return Ok(());
        };
        let id = sketch.id().to_owned();
        let within = format!("{id}/");
        let used = before
            .iter()
            .flat_map(|op| op.references())
            .any(|s| match s {
                Source::Profile(name) => name == id,
                Source::Datum(name) => name.starts_with(&within),
                _ => false,
            });
        if used {
            return Ok(());
        }
        let Some(session) = self.session() else {
            return Ok(());
        };
        let dialog = &session.visualization.dialog;
        let Some(field) = edit::sketch_field(dialog) else {
            return Ok(());
        };
        let message = match edit::widget_at(dialog, &field) {
            // (Not over one the selection gave.)
            Some(Widget::ReferenceInput(input)) if input.value.is_none() => {
                input.set(Source::Profile(id))
            }
            _ => return Ok(()),
        };
        self.update(message)?;
        // (Taken, not chosen: the step is as new.)
        if let Some(edit) = &mut self.edit {
            edit.untouched = true;
        }
        self.pick_next();
        if let Some(edit) = self.edit.as_mut().filter(|e| e.picking.is_none()) {
            edit.picking = Some(field);
        }
        Ok(())
    }

    /// Starts picking the edited step's first reference with nothing
    /// picked, if any: the focus goes where the user has to pick.
    fn pick_next(&mut self) {
        let next = self
            .session()
            .and_then(|s| edit::first_empty_reference(&s.visualization.dialog));
        self.set_picking(next);
    }

    /// The step being edited, as a step path from the active part; empty
    /// when none is.
    pub fn editing(&self) -> &[String] {
        self.edit.as_ref().map_or(&[], |e| &e.path)
    }

    /// The edit dialog's reference field being picked, by widget path.
    pub fn picking(&self) -> Option<&Vec<usize>> {
        self.edit.as_ref()?.picking.as_ref()
    }

    /// Picks the field `field` of the edit dialog, or none; nothing
    /// while no step is edited.
    fn set_picking(&mut self, field: Option<Vec<usize>>) {
        if let Some(edit) = &mut self.edit {
            // (Another field: its rows are not those of the one before.)
            if edit.picking != field {
                edit.picking_row = None;
            }
            edit.picking = field;
        }
    }

    /// Of the box of sets picked, the row selected (see
    /// [`EditSession::picking_row`]).
    pub fn picking_row(&self) -> Option<usize> {
        self.edit.as_ref()?.picking_row
    }

    /// `kinds` (what a field takes) narrowed to the one the selection
    /// filter leaves, if the field takes that one; else as they are.
    fn narrowed(&self, kinds: Vec<ReferenceKind>) -> Vec<ReferenceKind> {
        match self.select_only {
            Some(only) if kinds.contains(&only) => vec![only],
            _ => kinds,
        }
    }

    /// What the reference field that is picking holds already, as what
    /// it would be pointed at as: shown selected in the scene while the
    /// field picks.
    pub fn picking_holds(&self) -> Vec<Candidate> {
        let Some((field, session)) = self.picking().zip(self.session()) else {
            return Vec::new();
        };
        let held: Vec<Source> = match edit::widget_at(&session.visualization.dialog, field) {
            Some(Widget::ReferenceInput(input)) => input.value.iter().cloned().collect(),
            Some(Widget::ReferenceList(list)) => list.values.clone(),
            _ => Vec::new(),
        };
        held.into_iter()
            .map(|mut source| {
                // (Of a placed part: by the instances down to it.)
                let mut instance = Vec::new();
                while let Source::Placed {
                    instance: name,
                    source: inner,
                } = source
                {
                    instance.push(name);
                    source = *inner;
                }
                Candidate::Reference { instance, source }
            })
            .collect()
    }

    /// Notes that the edited step was changed by the user: its errors
    /// are said from now on.
    fn touched(&mut self) {
        if let Some(edit) = &mut self.edit {
            edit.untouched = false;
        }
    }

    /// Leaves every edit: the one open, and those that wait for it.
    fn finish_edit(&mut self) {
        self.edit = None;
        self.waiting.clear();
        self.viewport.gesture = Gesture::Idle;
        self.viewport.snapped = None;
        self.history.seal();
    }

    /// Ends the open edit and goes back to the one that waits for it, if
    /// one does: as it was, but that — where what was made on the way
    /// stays (`made`) — it now keeps that if it is cancelled.
    fn end_edit(&mut self, made: bool) -> anyhow::Result<()> {
        let rest = std::mem::take(&mut self.waiting);
        self.finish_edit();
        self.waiting = rest;
        if let Some(mut back) = self.waiting.pop() {
            back.keeps |= made;
            back.untouched = false;
            back.picking = None;
            back.pointed = None;
            self.edit = Some(back);
            self.pick_next();
        } else if let Some(from) = self.edit_from.take() {
            // (Still there: the part it was in may have been undone.)
            let there = self
                .active_part
                .as_deref()
                .is_some_and(|active| locate(&self.workspace, active, &from).is_ok());
            if there {
                self.set_focus(from);
            }
        } else if let Some(back) = self.edit_back.take()
            && self.workspace.parts.contains_key(&back.active)
        {
            self.update(Message::Open(back.active.clone()))?;
            self.tabs.retain(|t| back.opened.as_ref() != Some(t));
            if locate(&self.workspace, &back.active, &back.focus).is_ok() {
                self.set_focus(back.focus);
            }
        }
        Ok(())
    }

    /// Focuses `path`, expanding the tree down to it and showing all of it.
    fn set_focus(&mut self, path: Vec<String>) {
        for n in 1..=path.len() {
            self.expanded.insert(path[..n].to_vec());
        }
        self.focus = path;
        self.scrub = None;
    }

    /// Applies `f` to the workspace and records the change under `key`;
    /// rolls back if `f` fails. A change that changes nothing is not
    /// recorded.
    ///
    /// The steps parts have for the features of assemblies follow (see
    /// [`Workspace::follow`]); a change after which those features would
    /// wait for each other in a circle is refused.
    fn change(
        &mut self,
        key: Option<EditKey>,
        f: impl FnOnce(&mut Workspace) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let before = self.workspace.clone();
        let done = f(&mut self.workspace).and_then(|()| {
            if self.workspace.parts != before.parts {
                self.workspace.follow_all(&before);
                self.workspace.refuse_circle(&before)?;
            }
            Ok(())
        });
        if let Err(e) = done {
            self.workspace = before;
            return Err(e);
        }
        if self.workspace != before {
            let continues = self.continuing || self.viewport.gesture.continues();
            self.history.record(before, key, continues);
        }
        Ok(())
    }

    /// Builds what the viewport shows again, after dropping a focus or an
    /// edit that no longer exists (after an undo, say).
    ///
    /// With [`background`](Self::background) on, the build runs on the
    /// engine's threads and what it makes shows once [`poll`](Self::poll)
    /// finds it done; a build still running for what the model was
    /// before is told to stop. The interface is never kept waiting: an
    /// edit can be cancelled, or its preview turned off, while a part is
    /// building.
    fn rebuild(&mut self) {
        let background = self.background && self.engine.pool().is_some();
        self.rebuild_on(background);
    }

    /// [`rebuild`](Self::rebuild), on this thread whatever the model is
    /// set to: for what must show at once and builds nothing new (a part
    /// moved by the pointer).
    fn rebuild_now(&mut self) {
        self.rebuild_on(false);
    }

    fn rebuild_on(&mut self, background: bool) {
        if let Some(pending) = self.pending.take() {
            pending.cancel.cancel();
        }
        let Some(active) = self.active_part.clone() else {
            self.viewport.shown = Default::default();
            return;
        };
        if locate(&self.workspace, &active, &self.focus).is_err() {
            self.focus.clear();
            self.finish_edit();
        }
        if !self.editing().is_empty() && self.session().is_none() {
            self.finish_edit();
        }
        // What the build is of: the model as it is now, without what it
        // shows or remembers.
        let of = Model {
            workspace: self.workspace.clone(),
            active_part: self.active_part.clone(),
            // (Its step and what is picked in it, not the session's
            // state: that is not built from.)
            edit: self.edit.as_ref().map(|edit| EditSession {
                state: None,
                pointed: None,
                ..edit.clone()
            }),
            focus: self.focus.clone(),
            scrub: self.scrub,
            variant: self.variant.clone(),
            user_hidden: self.user_hidden.clone(),
            user_shown: self.user_shown.clone(),
            display: self.display.clone(),
            settings: self.settings.clone(),
            preview_disabled: self.preview_disabled,
            datum_size: self.datum_size,
            engine: self.engine.clone(),
            scenes: self.scenes.clone(),
            ..Model::default()
        };
        // (What the edited step has taken off is of the session's state.)
        let off = self.session().map(|s| s.visualization.off.clone());
        let off = self.focused_part().zip(off.filter(|off| !off.is_empty()));
        let was = self.viewport.shown.whole_part.clone();
        let cancel = workpiece_part::Cancel::new();
        let build = {
            let cancel = cancel.clone();
            move || {
                let workspace = std::sync::Arc::new(of.workspace.clone());
                let visibility = |part: &str, world: &World| {
                    let mut visibility = of.visibility(part, world);
                    if let Some((_, off)) = off.as_ref().filter(|(edited, _)| edited == part) {
                        take_off(&mut visibility, world, off);
                    }
                    visibility
                };
                viewport::shown(
                    &of.scenes,
                    &of.engine,
                    &cancel,
                    &workspace,
                    &active,
                    &of.focus,
                    of.editing().last().map(String::as_str),
                    of.scrub,
                    !of.preview_disabled,
                    of.variant.as_deref(),
                    &visibility,
                    of.display.clone(),
                    was,
                )
            }
        };
        match self.engine.pool().filter(|_| background) {
            Some(pool) => {
                let (sender, receiver) = std::sync::mpsc::channel();
                let under = cancel.clone();
                pool.spawn(move || {
                    // Nobody waits for a build that was cancelled; one
                    // that broke is shown as that.
                    let shown = match under.run(build) {
                        Ok(shown) => shown,
                        Err(workpiece_core::Stopped::Cancelled) => return,
                        Err(broke) => viewport::Shown {
                            error: Some(format!("The part could not be shown: {broke}")),
                            ..Default::default()
                        },
                    };
                    let _ = sender.send(shown);
                });
                self.pending = Some(Pending {
                    cancel,
                    done: std::sync::Arc::new(std::sync::Mutex::new(receiver)),
                });
            }
            None => {
                let shown = build();
                self.show(shown);
            }
        }
    }

    /// Whether a build is running whose result is not shown yet.
    pub fn is_building(&self) -> bool {
        self.pending.is_some()
    }

    /// What the running build is at: each part being built, the step it
    /// is applying and how many of its steps are done, the part that told
    /// last, last. Empty while nothing builds (or a build has not got to
    /// a step yet).
    pub fn build_activity(&self) -> Vec<workpiece_core::Activity> {
        self.pending
            .as_ref()
            .map(|p| p.cancel.activity())
            .unwrap_or_default()
    }

    /// Shows what a background build made, if one is done; says whether
    /// one is still running (so that whoever draws the model looks
    /// again).
    pub fn poll(&mut self) -> bool {
        if self.told_for().is_some_and(|left| left.is_zero()) {
            self.told = None;
        }
        self.take_hovered();
        self.take_previewed();
        // (What the edited step was asked for and has come of it.)
        let session = self.session();
        if let Some(arrived) = session.and_then(|s| s.visualization.arrived.clone())
            && let Err(e) = self.update(arrived)
        {
            self.tell(format!("{e:#}"));
        }
        // (What the edited step plays may have been worked out beside.)
        if self.played.waiting() {
            self.sync_playback();
        }
        if let Err(e) = self.take_dragged(false) {
            self.tell(format!("{e:#}"));
        }
        let Some(pending) = &self.pending else {
            return false;
        };
        let done = match pending.done.lock() {
            Ok(receiver) => receiver.try_recv(),
            Err(_) => Err(std::sync::mpsc::TryRecvError::Disconnected),
        };
        match done {
            Ok(shown) => {
                self.pending = None;
                self.show(shown);
                // (Showing it may start another build.)
                self.pending.is_some()
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                false
            }
        }
    }

    /// The unit of length the focused part's numbers are in.
    pub fn unit(&self) -> workpiece_core::Unit {
        self.focused_part()
            .and_then(|part| self.workspace.part(&part).ok().map(|p| p.unit))
            .unwrap_or_default()
    }

    /// Takes what a build made: shows it, and gives what it worked out
    /// to the part.
    fn show(&mut self, shown: viewport::Shown) {
        // What the build worked out goes to the part: where its next
        // build starts. It follows from a change the user made (or from
        // the part never having been built), so it is no undo step of
        // its own; undoing that change brings the old cache back with it.
        if let (Some(cache), Some(part)) = (&shown.cache, self.focused_part())
            && let Ok(part) = self.workspace.part_mut(&part)
            && part.cache != *cache
        {
            part.cache = cache.clone();
        }
        // What a step referred to by a name that is no more, and the
        // build found again where it was: the step refers to that from
        // now on, and the user is told.
        if !shown.repaired.is_empty()
            && let Some(part) = self.focused_part()
            && let Ok(part) = self.workspace.part_mut(&part)
        {
            let mut told = Vec::new();
            for repair in &shown.repaired {
                let step = part.steps_mut().find(|op| op.id() == repair.step);
                if let Some(step) = step {
                    step.retarget(&repair.from, &repair.to);
                    told.push(format!(
                        "{}: {:?} is no more; it now refers to {:?}, which is where that was",
                        repair.step,
                        repair.from.name(),
                        repair.to.name()
                    ));
                }
            }
            if !told.is_empty() {
                self.tell(told.join("\n"));
            }
        }
        self.viewport.shown = shown;
        self.over = OverKept::default();
        self.viewport.candidates.clear();
        // (A dimension dropped shows where the build put it now.)
        if self.held_note.as_ref().is_some_and(|h| h.dropped) {
            self.held_note = None;
        }
        self.face_edit_plane();
    }

    /// Turns the view to face the plane the edited step is edited in (a
    /// sketch's), when it starts being edited there.
    fn face_edit_plane(&mut self) {
        // A picture that starts being edited shows from where it was
        // taken.
        let seen = self.camera_view();
        let shot = (self.render().map(|(_, render)| render.id))
            .or_else(|| seen.as_ref().map(|(_, view)| view.id.clone()));
        if shot != self.edit_shot {
            let taken = (self.render().and_then(|(_, render)| render.args.view))
                .or_else(|| seen.as_ref().and_then(|(_, view)| view.args.view));
            if let Some(view) = taken {
                self.fly(crate::view::camera_of(&view));
            } else if let Some((_, view)) = &seen
                && self.viewport.shown.world.views.contains_key(&view.id)
            {
                let _ = self.look_from(&view.id.clone());
            }
        }
        self.edit_shot = shot;
        let plane = edit::edit_plane(self);
        if let Some(plane) = plane.filter(|p| self.edit_plane != Some(*p)) {
            self.face(&plane);
        }
        self.edit_plane = plane;
        if self.cut_at_sketch(plane.as_ref()) {
            self.rebuild();
        }
    }

    /// Cuts the model open at the plane a sketch is drawn on, as long
    /// as it is, and puts the display back when the sketch is left;
    /// says whether the display changed. The cut takes away the side
    /// the view looks from. What the user chose meanwhile (the cut put
    /// away, another one) stays until the sketch is left.
    fn cut_at_sketch(&mut self, plane: Option<&DatumPlane>) -> bool {
        use workpiece_core::world::Cutting;
        let Some(plane) = plane.filter(|_| self.settings.sketch_section) else {
            // Left: back to what it was, unless the sketch never cut.
            return match self.sketch_section.take() {
                Some((before, _)) => std::mem::replace(&mut self.display, before) != self.display,
                None => false,
            };
        };
        let pose = self.viewport.shown.pose;
        let camera = self
            .viewport
            .transition
            .map_or(self.viewport.camera, |t| t.to);
        let normal = plane.normal();
        let toward_camera = pose.transform_vector(normal).dot(camera.back().as_dvec3());
        let normal = if toward_camera < 0.0 { -normal } else { normal };
        let cutting = Cutting::plane(plane.origin(), normal);
        match &mut self.sketch_section {
            // From one plane to the next: the cut follows, if it is
            // still the sketch's.
            Some((_, made)) => {
                if self.display.plane != *made || *made == Some(cutting.clone()) {
                    return false;
                }
                *made = Some(cutting.clone());
            }
            none => *none = Some((self.display.clone(), Some(cutting.clone()))),
        }
        self.display.cut = None;
        self.display.plane = Some(cutting);
        true
    }

    /// Sends the camera to face `plane` (of the focused part) square on,
    /// by the smallest turn that does: from the side it is seen from
    /// now, with whichever of the plane's axes is nearest to upright on
    /// the screen left upright (either way round) — nothing is turned on
    /// its head. What is horizontal in the sketch is then what the view
    /// shows as level.
    fn face(&mut self, plane: &DatumPlane) {
        let pose = self.viewport.shown.pose;
        let base = self
            .viewport
            .transition
            .map_or(self.viewport.camera, |t| t.to);
        let (origin, normal) = (
            pose.transform_point(plane.origin()),
            pose.transform_vector(plane.normal()),
        );
        // Looking at the same spot, dropped onto the plane.
        let target = base.target.as_dvec3();
        let target = target - normal * (target - origin).dot(normal);
        let (x, y) = (
            pose.transform_vector(plane.x_dir()).as_vec3(),
            pose.transform_vector(plane.y_dir()).as_vec3(),
        );
        // Of the eight ways to look at it square on, the nearest. (Seen
        // just as squarely from either side, it is seen from its front,
        // its y up.)
        let normal = normal.as_vec3();
        let mut nearest = (f32::NEG_INFINITY, base);
        for back in [normal, -normal] {
            for up in [y, -y, x, -x] {
                let to = base.facing(target.as_vec3(), back, up);
                let near = to.rotation.dot(base.rotation).abs();
                if near > nearest.0 + 1e-5 {
                    nearest = (near, to);
                }
            }
        }
        self.fly(nearest.1);
    }

    /// Sends the camera on its way to `to`.
    fn fly(&mut self, to: Camera) {
        let from = self.viewport.camera;
        self.viewport.transition = (to != from).then_some(Transition {
            from,
            to,
            progress: 0.0,
        });
    }

    /// What the pointer did on the sheet the edited step shows in place
    /// of the model: the step says what that changes. A drag is one
    /// change, ended where the button goes up.
    fn board(&mut self, event: workpiece_core::handles::CanvasEvent) -> anyhow::Result<()> {
        let message = self
            .session()
            .and_then(|session| session.visualization.board.as_ref()?.event(event));
        let dragging = matches!(event.kind, CanvasEventKind::Drag | CanvasEventKind::Release);
        let done = match message {
            Some(message) if dragging => self.update(Message::Continuing(Box::new(message))),
            Some(message) => self.update(message),
            None => Ok(()),
        };
        if event.kind == CanvasEventKind::Release {
            self.history.seal();
        }
        done
    }

    /// Sends `kind` at `at` to the edited step's canvas, if it has one
    /// and no reference is being picked. Returns whether there is a
    /// canvas to take it.
    fn canvas_event(
        &mut self,
        kind: CanvasEventKind,
        at: PointerAt,
        add: bool,
    ) -> anyhow::Result<bool> {
        if self.picking().is_some() {
            return Ok(false);
        }
        let Some(session) = self.session() else {
            return Ok(false);
        };
        let pose = self.viewport.shown.pose;
        // A space takes the event as the ray it is.
        if let Some((_, space)) = session.space() {
            let ray = self
                .ray(at)
                .and_then(|ray| picking::place(&ray, pose.inverse()));
            let Some(ray) = ray else {
                return Ok(true);
            };
            let local = pose.inverse();
            let camera = &self.viewport.camera;
            let view = workpiece_core::handles::SpaceView {
                right: local.transform_vector(camera.right().as_dvec3()),
                up: local.transform_vector(camera.up().as_dvec3()),
                pixel: self.pixel(pose.transform_point(space.anchor)),
            };
            // What the pointer snaps to: always for a space that places
            // points; else while something is dragged, from nearer by.
            let wants = space.placing || kind == CanvasEventKind::Drag;
            let (reach, fine) = match space.placing {
                true => (Reach::PLACED, 1.0),
                false => (Reach::DRAGGED, DRAGGED_GRID),
            };
            let snap = if wants {
                self.snap_at(&space.targets, &ray, None, reach)
            } else {
                None
            };
            let grid = (wants && self.snap_kinds().takes(SnapKind::Grid))
                .then(|| workpiece_core::handles::snap::grid_step(view.pixel * fine));
            self.viewport.snapped = snap;
            let message = space.event(workpiece_core::handles::SpaceEvent {
                kind,
                ray,
                add,
                view,
                snap,
                grid,
            });
            if let Some(message) = message {
                self.update(message)?;
            }
            return Ok(true);
        }
        let Some((_, canvas)) = session.canvas() else {
            return Ok(false);
        };
        let ray = self
            .ray(at)
            .and_then(|ray| picking::place(&ray, pose.inverse()));
        let Some(point) = ray.and_then(|ray| canvas.hit(&ray)) else {
            return Ok(true);
        };
        let pixel = self.pixel(pose.transform_point(canvas.place(point)));
        let right = self.viewport.camera.right().as_dvec3();
        let up = self.viewport.camera.up().as_dvec3();
        let middle = self.viewport.camera.target.as_dvec3();
        let view = handles::canvas_view(canvas, pose, right, up, pixel, middle);
        let message = canvas.event(CanvasEvent {
            kind,
            at: point,
            add,
            free: self.shift_held || self.snaps_held,
            view,
        });
        if let Some(message) = message {
            self.update(message)?;
        }
        Ok(true)
    }

    /// The name of the edited step's canvas, while it takes the pointer.
    fn canvas_name(&self) -> Option<String> {
        if self.picking().is_some() {
            return None;
        }
        let session = self.session()?;
        let canvas = session.canvas().map(|(name, _)| name.to_owned());
        canvas.or_else(|| session.space().map(|(name, _)| name.to_owned()))
    }

    /// The edited step's handles under the pointer at `at`.
    fn grips(&self, at: PointerAt) -> Vec<Candidate> {
        let (Some(session), Some(ray)) = (self.session(), self.ray(at)) else {
            return Vec::new();
        };
        let pixel = |at| self.pixel(at);
        let handles = &session.visualization.handles;
        picking::handles(
            handles,
            self.viewport.shown.pose,
            &ray,
            &pixel,
            self.viewport.gizmo,
        )
    }

    /// Whether the pointer is on one of the edited step's handles.
    fn on_grip(&self) -> bool {
        matches!(self.viewport.hovered(), Some(Candidate::Handle { .. }))
    }

    /// What is under the pointer, as a pick for a connector: what it
    /// is, and where on it the pointer is. Connectors are picked in the
    /// world as it is with the edited step: a part just added is there
    /// to be pointed at.
    pub(crate) fn picked(&self) -> Option<workpiece_core::widgets::Picked> {
        let Candidate::Reference { instance, source } = self.viewport.hovered()? else {
            return None;
        };
        let shown = &self.viewport.shown;
        let ray = picking::place(&self.ray(self.viewport.pointer?)?, shown.pose.inverse())?;
        let at = picking::hit_point(&shown.world, &ray, instance, source)?;
        // Twelve pixels, where the pointer is.
        let mut pose = shown.pose;
        let mut within = shown.world.clone();
        for name in instance {
            let placed = within.instances.get(name)?;
            pose = pose * placed.pose;
            let inner = placed.world.clone();
            within = inner;
        }
        Some(workpiece_core::widgets::Picked {
            instance: instance.clone(),
            source: source.clone(),
            at,
            near: self.pixel(pose.transform_point(at)) * 12.0,
            within,
            root: shown.world.clone(),
            whole: self.connector_field().is_some_and(|field| field.2),
        })
    }

    /// Where `picked` was pointed at in the shown world: on a placed part,
    /// where that has it.
    pub(crate) fn seen_at(&self, picked: &workpiece_core::widgets::Picked) -> Option<Point3> {
        let mut world = &*self.viewport.shown.world;
        let mut pose = Pose::IDENTITY;
        for name in &picked.instance {
            let placed = world.instances.get(name)?;
            pose = pose * placed.pose;
            world = &placed.world;
        }
        Some(pose.transform_point(picked.at))
    }

    /// The connector field being picked, if one is: what it takes, and
    /// which pair of the step's connectors it is one of, and whether it
    /// takes things as they are.
    fn connector_field(&self) -> Option<(workpiece_core::widgets::Scope, usize, bool)> {
        let session = self.session()?;
        match edit::widget_at(&session.visualization.dialog, self.picking().as_ref()?)? {
            Widget::ConnectorInput(input) => Some((input.scope.clone(), input.pair, input.whole)),
            _ => None,
        }
    }

    /// The connector the pointer offers, while a joint's connector is
    /// being picked.
    fn offered_anchor(&self) -> Option<workpiece_ops_instances::Anchor> {
        self.connector_field()?;
        workpiece_ops_instances::Anchor::picked(&self.picked()?)
    }

    /// The frame of the connector the pointer offers: where it is in
    /// the view.
    fn offered_connector(&self) -> Option<workpiece_core::Pose> {
        let shown = &self.viewport.shown;
        let frame = self.offered_anchor()?.frame_in(&shown.world).ok()?;
        Some(shown.pose * frame)
    }

    /// The part being added as it would lie with the connector the
    /// pointer offers: drawn faintly where its joint would bring it,
    /// before anything is picked. Nothing, unless the other connector of
    /// the joint is chosen already.
    pub fn joint_preview(&self) -> workpiece_rasterize::Drawing {
        let none = workpiece_rasterize::Drawing::default();
        let (Some((scope, pair, _)), Some(session)) = (self.connector_field(), self.session())
        else {
            return none;
        };
        // (Of a part of the project, or one out of the standards.)
        let op = &session.op;
        let hold = op
            .downcast_ref::<workpiece_ops_instances::AddPart>()
            .map(|add| &add.args.hold)
            .or_else(|| {
                op.downcast_ref::<workpiece_ops_standard::StandardPart>()
                    .map(|standard| &standard.args.hold)
            })
            .or_else(|| {
                op.downcast_ref::<workpiece_ops_cable::HarnessPart>()
                    .map(|part| &part.args.hold)
            });
        // (The mate whose reference is picked.)
        let mate = hold.and_then(|hold| hold.mates.get(pair));
        let (Some(mate), Some(offered)) = (mate, self.offered_anchor()) else {
            return none;
        };
        if mate.onto.is_none() && mate.with.is_none() {
            return none;
        }
        let shown = &self.viewport.shown;
        let Some(placed) = shown.world.instances.get(op.id()) else {
            return none;
        };
        // Lying some way to another, and beside other mates: where they
        // all bring it.
        if let Some(hold) =
            hold.filter(|h| h.classic() || h.mates.iter().any(|m| m.pair().is_some()))
        {
            let pose = self.picked().and_then(|picked| {
                let onto = !matches!(scope, workpiece_core::widgets::Scope::Inside(_));
                let tried = hold.with_pick(pair, onto, &picked, op.id(), None);
                tried.mates.get(pair)?.pair()?;
                workpiece_ops_instances::placing::tried(op.id(), &tried, &shown.world)
            });
            return pose.map_or(none, |pose| {
                self.scenes.draw(
                    &placed.world,
                    shown.pose * pose,
                    workpiece_rasterize::Style::Ghost,
                    &Visibility::placed(&placed.world, &self.workspace.library.shades()),
                )
            });
        }
        // The connector on the assembly, and the one on the part (told
        // from inside it): one of them chosen, the other offered.
        let on_part = matches!(scope, workpiece_core::widgets::Scope::Inside(_));
        let (onto, own) = if on_part {
            (mate.onto.clone(), Some(offered.inside()))
        } else {
            (Some(offered), mate.with.clone())
        };
        let (Some(onto), Some(own)) = (onto, own) else {
            return none;
        };
        let (Ok(onto), Ok(own)) = (onto.frame_in(&shown.world), own.frame_in(&placed.world)) else {
            return none;
        };
        let pose = shown.pose * mate.onto_frame(onto) * mate.with_frame(own).inverse();
        self.scenes.draw(
            &placed.world,
            pose,
            workpiece_rasterize::Style::Ghost,
            &Visibility::placed(&placed.world, &self.workspace.library.shades()),
        )
    }

    /// Draws the frame `pose` in `scene`, the same size on screen
    /// wherever it is: its origin, and its axes in their colours, z the
    /// longest.
    fn draw_connector(&self, scene: &mut Scene, pose: &workpiece_core::Pose) {
        use workpiece_rasterize::palette;
        let o = pose.translation();
        let pixel = self.pixel(o);
        for (axis, color, reach) in [
            (workpiece_core::Axis::X, palette::X, 26.0),
            (workpiece_core::Axis::Y, palette::Y, 26.0),
            (workpiece_core::Axis::Z, palette::Z, 44.0),
        ] {
            scene.front.lines.push(workpiece_rasterize::Line {
                a: o.as_vec3(),
                b: (o + pose.axis(axis) * (pixel * reach)).as_vec3(),
                width: [3.0, 3.0],
                color,
                pick: None,
            });
        }
        scene.front.vertices.push(workpiece_rasterize::Vertex {
            position: o.as_vec3(),
            size: 11.0,
            color: palette::HANDLE_HOVER,
            pick: None,
        });
    }

    /// What is drawn over everything for what the pointer is at: the
    /// candidate under it — one that lies behind what is in front of it
    /// (cycled to with the right button) shows through —, what the row
    /// of the dialog under it stands for (a body of the part being
    /// placed) and what the step under it made. The same scene, not
    /// made (nor sent to the graphics card) again, as long as the
    /// pointer is at the same thing of the same model: a body may be of
    /// hundreds of thousands of triangles.
    pub fn hovered_scene(&self) -> std::sync::Arc<workpiece_rasterize::drawing::Drawing> {
        let marked = self.marked();
        let shown = &self.viewport.shown;
        let of = Over {
            world: shown.world.clone(),
            before: shown.before.clone(),
            pose: shown.pose,
            picking: self.picking().is_some(),
            marked,
        };
        let mut kept = self.over.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((what, drawing)) = &*kept
            && *what == of
        {
            return drawing.clone();
        }
        let mut scene = Scene::default();
        for (instance, source, color) in &of.marked {
            self.overlay(&mut scene, instance, source, *color);
        }
        // (Ready at once, never what was marked before in its place.)
        scene.live = true;
        let mut drawing = workpiece_rasterize::drawing::Drawing::default();
        if !scene.is_empty() {
            drawing.items.push(workpiece_rasterize::drawing::Placed {
                scene: std::sync::Arc::new(scene),
                pose: workpiece_core::Pose::IDENTITY,
                instance: Vec::new(),
                base: 0,
                warp: None,
            });
        }
        let drawing = std::sync::Arc::new(drawing);
        *kept = Some((of, drawing.clone()));
        drawing
    }

    /// What [`hovered_scene`](Self::hovered_scene) draws, and in which
    /// colours.
    fn marked(&self) -> Vec<(Vec<String>, Source, [f32; 4])> {
        use workpiece_rasterize::palette;
        let mut out = Vec::new();
        if self.viewport.dragging().is_none()
            && let Some(Candidate::Reference { instance, source }) = self.viewport.hovered()
        {
            out.push((instance.clone(), source.clone(), palette::HANDLE_HOVER));
        }
        if let Some(pointed) = self.edit.as_ref().and_then(|e| e.pointed.as_ref()) {
            out.push((
                pointed.instance.clone(),
                pointed.source.clone(),
                palette::HOVER,
            ));
        }
        let made = self.made_by_hovered_step().into_iter();
        out.extend(made.map(|(instance, source)| (instance, source, palette::HOVER)));
        out
    }

    /// What the step of the timeline under the pointer stands for in the
    /// view, as references (instance path from the focused part, and
    /// source): the part it places, all of its bodies (each copy, of a
    /// pattern); else its sketch, or the bodies it made, or else the
    /// faces it made. Nothing for a step outside the focused part.
    pub(crate) fn made_by_hovered_step(&self) -> Vec<(Vec<String>, Source)> {
        use workpiece_core::world::topo::EntityId;
        const MOST: usize = 400;
        let Some(path) = &self.hover_step else {
            return Vec::new();
        };
        let Some(rel) = path.strip_prefix(self.focus.as_slice()) else {
            return Vec::new();
        };
        let Some((step, through)) = rel.split_last() else {
            return Vec::new();
        };
        // A placed part is called after the step that places it; the
        // copies of a pattern, after it with "/k".
        let named = |id: &str, name: &str| {
            name == id || name.strip_prefix(id).is_some_and(|r| r.starts_with('/'))
        };
        // The worlds of the instances `through` leads to, with their
        // instance paths.
        let mut worlds: Vec<(Vec<String>, std::sync::Arc<World>)> =
            vec![(Vec::new(), self.viewport.shown.world.clone())];
        for id in through {
            worlds = worlds
                .into_iter()
                .flat_map(|(at, world)| {
                    world
                        .instances
                        .iter()
                        .filter(|(name, _)| named(id, name))
                        .map(|(name, placed)| {
                            let mut at = at.clone();
                            at.push(name.clone());
                            (at, placed.world.clone())
                        })
                        .collect::<Vec<_>>()
                })
                .collect();
        }
        let mut out = Vec::new();
        for (at, world) in worlds {
            // The part it places: its bodies.
            let placed: Vec<_> = world
                .instances
                .iter()
                .filter(|(name, _)| named(step, name))
                .collect();
            for (name, instance) in placed {
                let mut inner = at.clone();
                inner.push(name.clone());
                let bodies = instance
                    .world
                    .topo
                    .names()
                    .iter()
                    .filter(|(_, id)| matches!(id, EntityId::Body(_)))
                    .map(|(n, _)| n.to_owned());
                out.extend(
                    bodies
                        .take(MOST)
                        .map(|n| (inner.clone(), Source::Topology(n))),
                );
            }
            if world.profiles.contains_key(step) {
                out.push((at.clone(), Source::Profile(step.clone())));
            }
            let names = world.topo.names();
            let of_kind = |body: bool| {
                let exact = names.id_of(step).map(|id| (step.as_str(), id));
                let prefix = format!("{step}/");
                exact
                    .into_iter()
                    .chain(names.with_prefix(&prefix).collect::<Vec<_>>())
                    .filter(|(_, id)| match body {
                        true => matches!(id, EntityId::Body(_)),
                        false => matches!(id, EntityId::Face(_)),
                    })
                    .map(|(n, _)| n.to_owned())
                    .take(MOST)
                    .collect::<Vec<_>>()
            };
            let bodies = of_kind(true);
            let made = if bodies.is_empty() {
                of_kind(false)
            } else {
                bodies
            };
            out.extend(made.into_iter().map(|n| (at.clone(), Source::Topology(n))));
        }
        out
    }

    /// Draws `source` of the instance at `instance` (names from the
    /// focused part down) over everything in `color`: a vertex as a dot,
    /// an edge as a thick line, a face as its outline and its area
    /// shaded, a body as all its faces so, a sketch as its curves. What
    /// is picked in the world before the edited step is found there
    /// first; a body that the step placing its part leaves out, in the
    /// part built whole. (Datums show in front of everything anyway.)
    fn overlay(&self, scene: &mut Scene, instance: &[String], source: &Source, color: [f32; 4]) {
        use workpiece_core::world::topo::{BodyId, EdgeId, FaceId, VertexId};
        let shown = &self.viewport.shown;
        let worlds = match self.picking().is_some() {
            true => [&shown.before, &shown.world],
            false => [&shown.world, &shown.before],
        };
        // The world the instance at `instance` has, and where it is.
        let within = |world: &std::sync::Arc<World>| {
            let mut pose = shown.pose;
            let mut world = world.clone();
            for name in instance {
                let placed = world.instances.get(name)?;
                pose = pose * placed.pose;
                let inner = placed.world.clone();
                world = inner;
            }
            Some((world, pose))
        };
        let has = |world: &World| match source {
            Source::Topology(name) => world.topo.lookup(name).is_some(),
            Source::Profile(name) => world.profile_named(name).is_some(),
            _ => false,
        };
        let found = worlds
            .iter()
            .filter_map(|w| within(w))
            .find(|(w, _)| has(w));
        // A body left out of the part placed: as the part has it whole.
        let found = found.or_else(|| {
            let (step, _) = instance.split_last()?;
            let (_, pose) = worlds.iter().find_map(|w| within(w))?;
            let part = self.workspace.part(&self.focused_part()?).ok()?;
            let (path, variant) = part.operation(step)?.placed()?;
            let key = (path.to_owned(), variant.map(str::to_owned));
            let whole = shown.whole.get(&key)?.clone();
            has(&whole).then_some((whole, pose))
        });
        let Some((world, pose)) = found else {
            return;
        };
        let at = |p: Point3| pose.transform_point(p).as_vec3();
        let topo = &world.topo;
        let sampled = picking::sampled(&world);
        let mut lines: Vec<Vec<Point3>> = Vec::new();
        let mut faces: Vec<FaceId> = Vec::new();
        match source {
            Source::Profile(name) => {
                use workpiece_core::world::ProfilePart;
                let Some((profile, part)) = world.profile_named(name) else {
                    return;
                };
                let plane = profile.plane.pose();
                // One vertex of it: a point.
                if let ProfilePart::Vertex(v) = part {
                    let point = profile.vertices[v].point.extend(0.0);
                    scene.vertices.vertices.push(workpiece_rasterize::Vertex {
                        position: at(plane.transform_point(point)),
                        size: 11.0,
                        color,
                        pick: None,
                    });
                }
                let edges = profile.edges.iter().filter(|e| match part {
                    ProfilePart::Whole => true,
                    ProfilePart::Curve(c) => e.entity == c,
                    ProfilePart::Vertex(_) => false,
                });
                lines.extend(edges.map(|e| {
                    let points = e.curve.polyline(e.t0, e.t1);
                    let place =
                        |p: &workpiece_core::math::Point2| plane.transform_point(p.extend(0.0));
                    points.iter().map(place).collect()
                }));
            }
            Source::Topology(name) => {
                if let Some(vertex) = topo.resolve::<VertexId>(name).and_then(|v| topo.vertex(v)) {
                    scene.vertices.vertices.push(workpiece_rasterize::Vertex {
                        position: at(vertex.point),
                        size: 11.0,
                        color,
                        pick: None,
                    });
                } else if let Some(edge) = topo.resolve::<EdgeId>(name) {
                    lines.extend(sampled.edges.get(&edge).cloned());
                } else if let Some(face) = topo.resolve::<FaceId>(name) {
                    faces.push(face);
                } else if let Some(body) = topo.resolve::<BodyId>(name) {
                    faces.extend(topo.body_faces(body).unwrap_or_default());
                }
            }
            _ => return,
        }
        // A face's outline, and its area shaded so what is behind it
        // still shows.
        let mut edges = BTreeSet::new();
        for &face in &faces {
            let Some(f) = topo.face(face) else {
                continue;
            };
            for coedge in f
                .loops
                .iter()
                .filter_map(|&l| topo.loop_(l))
                .flat_map(|l| &l.coedges)
                .filter_map(|&c| topo.coedge(c))
            {
                if let workpiece_core::world::topo::CoedgeKind::Edge { edge, .. } = coedge.kind {
                    edges.insert(edge);
                }
            }
            let shade = [color[0], color[1], color[2], 0.28];
            let mesh = sampled.faces.get(&face);
            for ([a, b, c], _) in mesh.into_iter().flat_map(|m| &m.triangles) {
                let normal = (*b - *a).cross(*c - *a).normalize_or_zero();
                let normal = pose.transform_vector(normal).as_vec3();
                scene.front.triangles.push(workpiece_rasterize::Triangle {
                    positions: [at(*a), at(*b), at(*c)],
                    normals: [normal; 3],
                    color: shade,
                    pick: None,
                    texture: [0.0; 2],
                });
            }
        }
        lines.extend(edges.iter().filter_map(|e| sampled.edges.get(e).cloned()));
        // (The handles' lines and points are drawn over everything; of
        // their triangles, those in front.)
        for pair in lines.iter().flat_map(|points| points.windows(2)) {
            scene.lines.lines.push(workpiece_rasterize::Line {
                a: at(pair[0]),
                b: at(pair[1]),
                width: [3.2; 2],
                color,
                pick: None,
            });
        }
    }

    /// Draws `lines` (in the focused part's coordinates) over the scene.
    fn draw_outline(&self, scene: &mut Scene, lines: &[Vec<Point3>], color: [f32; 4]) {
        let pose = self.viewport.shown.pose;
        let at = |p: Point3| pose.transform_point(p).as_vec3();
        for pair in lines.iter().flat_map(|points| points.windows(2)) {
            scene.lines.lines.push(workpiece_rasterize::Line {
                a: at(pair[0]),
                b: at(pair[1]),
                width: [3.2; 2],
                color,
                pick: None,
            });
        }
    }

    /// Outlines what the box of references being picked holds, from the
    /// world before the step: the edges a fillet is of are gone from
    /// the world that shows. And, all the while the step is edited,
    /// what it takes along with what is picked (a blend's tangent
    /// chains), in a colour of its own.
    fn outline_picked(&self, scene: &mut Scene) {
        let Some(session) = self.session() else {
            return;
        };
        let world = &self.viewport.shown.before;
        // (Worked out once for the session: it is kept while the world
        // before the step is the same.)
        let implied = session.implied.get_or_init(|| {
            session
                .visualization
                .implied
                .iter()
                .flat_map(|name| outline_of(world, name))
                .collect()
        });
        self.draw_outline(scene, implied, workpiece_rasterize::palette::IMPLIED);
        // What the box or field being picked into holds stays outlined
        // while it is picked into (the others' picks show as the step's
        // preview does: not as a selection).
        let Some(active) = self.picking() else {
            return;
        };
        // (Of a box of sets with a row selected, that row's.)
        let row = self.picking_row();
        let mut held: Vec<(Vec<usize>, Vec<workpiece_core::Source>)> = Vec::new();
        fn gather<M: 'static>(
            widget: &Widget<M>,
            path: &mut Vec<usize>,
            row: Option<usize>,
            out: &mut Vec<(Vec<usize>, Vec<workpiece_core::Source>)>,
        ) {
            match widget {
                Widget::ReferenceList(list) => {
                    let values = match row {
                        Some(r) if !list.set_captions.is_empty() => list.set_values(r).to_vec(),
                        _ => list.values.clone(),
                    };
                    out.push((path.clone(), values));
                }
                Widget::ReferenceInput(input) => {
                    out.push((path.clone(), input.value.iter().cloned().collect()));
                }
                _ => {}
            }
            for (k, child) in widget.children().iter().enumerate() {
                path.push(k);
                gather(child, path, row, out);
                path.pop();
            }
        }
        gather(
            &session.visualization.dialog,
            &mut Vec::new(),
            row,
            &mut held,
        );
        for (path, sources) in held {
            if &path != active {
                continue;
            }
            let lines: Vec<Vec<Point3>> = sources
                .iter()
                .filter(|s| s.instance().is_none())
                .flat_map(|s| outline_of_source(world, s))
                .collect();
            self.draw_outline(scene, &lines, workpiece_rasterize::palette::SELECTION);
        }
    }

    // ---- the viewport ---------------------------------------------------

    fn ray(&self, at: PointerAt) -> Option<Ray> {
        let [x, y] = at.position;
        let [w, h] = at.size;
        self.viewport.camera.ray(Vec2::new(x, y), Vec2::new(w, h))
    }

    fn camera(&mut self, movement: CameraMove) {
        if movement == CameraMove::FacePlane {
            if let Some(plane) = edit::edit_plane(self) {
                self.face(&plane);
            }
            return;
        }
        // Views the user asks for are flown to; from where a flight is
        // going, if one is under way.
        let mut to = self
            .viewport
            .transition
            .map_or(self.viewport.camera, |t| t.to);
        match movement {
            CameraMove::LookFrom(back) => to.look_from(Vec3::from(back)),
            CameraMove::ToggleProjection => to.orthographic = !to.orthographic,
            CameraMove::Home => {
                let extent = self.viewport.shown.world.extent();
                to.home(extent.map(|(lo, hi)| (lo.as_vec3(), hi.as_vec3())));
            }
            CameraMove::FacePlane => {}
            CameraMove::Orbit(_)
            | CameraMove::Turn(..)
            | CameraMove::Pan(_)
            | CameraMove::Zoom(_)
            | CameraMove::Twist(_) => {
                // Moving the view by hand ends a flight where it is.
                if let Some(transition) = self.viewport.transition.take() {
                    self.viewport.camera = self.viewport.camera.settled(&transition.to);
                }
                let camera = &mut self.viewport.camera;
                match movement {
                    CameraMove::Orbit([x, y]) if self.settings.turntable => {
                        camera.turntable(Vec2::new(x, y));
                    }
                    CameraMove::Orbit([x, y]) => camera.orbit(Vec2::new(x, y)),
                    CameraMove::Turn(from, to) if self.settings.turntable => {
                        camera.turntable(Vec2::from(to) - Vec2::from(from));
                    }
                    CameraMove::Turn(from, to) => {
                        let size = Vec2::from(self.viewport.size);
                        camera.arcball(Vec2::from(from), Vec2::from(to), size);
                    }
                    CameraMove::Pan([x, y]) => camera.pan(Vec2::new(x, y), self.viewport.size[1]),
                    CameraMove::Zoom(delta) => camera.zoom(delta),
                    CameraMove::Twist(angle) if self.settings.turntable => camera.swivel(angle),
                    CameraMove::Twist(angle) => camera.roll(angle),
                    _ => {}
                }
                return;
            }
        }
        self.fly(to);
    }

    fn pointer(&mut self, pointer: Pointer) -> anyhow::Result<()> {
        // While something is moved from the keyboard: a click keeps it (as
        // the button goes down; the rest of that click is nothing more),
        // the other button puts it back.
        let keyed = self.viewport.keyed.is_some();
        match pointer {
            Pointer::Press if keyed => {
                self.keep_keyed()?;
                self.viewport.spent = true;
                return Ok(());
            }
            Pointer::Click { .. } | Pointer::DoubleClick if keyed => return self.keep_keyed(),
            Pointer::Cycle if keyed => {
                self.let_go();
                self.rebuild();
                return Ok(());
            }
            Pointer::Press => self.viewport.spent = false,
            Pointer::Click { .. } | Pointer::DoubleClick | Pointer::DragEnd
                if std::mem::take(&mut self.viewport.spent) =>
            {
                return Ok(());
            }
            Pointer::DragStart { .. } | Pointer::TouchStart if self.viewport.spent => {
                return Ok(());
            }
            _ => {}
        }
        match pointer {
            Pointer::Moved { position, size } => {
                // (What was asked for where the pointer was is no answer
                // now.)
                self.forget_hover();
                self.viewport.size = size;
                let at = PointerAt { position, size };
                let from = self.viewport.pointer.replace(at);
                match self.viewport.gesture {
                    Gesture::Handle { .. } => {
                        if let Some(from) = from {
                            return self.drag(from, at);
                        }
                        return Ok(());
                    }
                    Gesture::Part(_) => return self.move_part(at),
                    Gesture::Idle | Gesture::Pressed { .. } => {}
                }
                // A canvas takes the pointer whole, but for the step's
                // other handles on it: those are grabbed first.
                if self.canvas_name().is_some() {
                    let past = self.viewport.past_grips.take();
                    self.viewport.past_grips = past.filter(|ray| self.ray(at) == Some(*ray));
                    let grips = match self.viewport.past_grips {
                        Some(_) => Vec::new(),
                        None => self.grips(at),
                    };
                    if !grips.is_empty() {
                        self.viewport.candidate = 0;
                        self.viewport.candidates = grips;
                        return Ok(());
                    }
                }
                if self.canvas_event(CanvasEventKind::Hover, at, false)? {
                    self.viewport.candidates.clear();
                    return Ok(());
                }
                self.hover(at);
            }
            Pointer::Left => {
                self.forget_hover();
                self.viewport.pointer = None;
                self.viewport.candidates.clear();
            }
            Pointer::Cycle => {
                self.settle_hover();
                let n = self.viewport.candidates.len().max(1);
                // On a canvas: past the step's handles there, if the
                // pointer is on any, then on through what the canvas has
                // under it.
                if let (Some(_), Some(at)) = (self.canvas_name(), self.viewport.pointer) {
                    if !self.on_grip() {
                        self.canvas_event(CanvasEventKind::Next, at, false)?;
                        return Ok(());
                    }
                    if self.viewport.candidate + 1 >= n {
                        self.viewport.past_grips = self.ray(at);
                        self.viewport.candidates.clear();
                        self.canvas_event(CanvasEventKind::Hover, at, false)?;
                        return Ok(());
                    }
                }
                self.viewport.candidate = (self.viewport.candidate + 1) % n;
            }
            Pointer::Click { add } => {
                self.settle_hover();
                // The pointer is at work in the scene, not the timeline.
                self.step = None;
                if let Some(at) = self.viewport.pointer
                    && !self.on_grip()
                    && self.canvas_event(CanvasEventKind::Click, at, add)?
                {
                    return Ok(());
                }
                return self.confirm(add);
            }
            Pointer::DoubleClick => {
                // A cable, double-clicked out of any step: its step opens.
                if self.session().is_none()
                    && let Some(Candidate::Cable { instance, name }) =
                        self.viewport.hovered().cloned()
                {
                    let mut path = instance;
                    path.push(name);
                    return self.update(Message::Edit(path)).map(|_| ());
                }
                if let Some(at) = self.viewport.pointer {
                    self.canvas_event(CanvasEventKind::DoubleClick, at, false)?;
                }
            }
            Pointer::Press => {
                self.settle_hover();
                if let (Some(name), Some(at), false) =
                    (self.canvas_name(), self.viewport.pointer, self.on_grip())
                {
                    self.canvas_event(CanvasEventKind::Press, at, false)?;
                    let canvas = Candidate::Handle { name, part: None };
                    self.viewport.gesture = Gesture::Pressed { on: canvas, at };
                    return Ok(());
                }
                let hovered = self.viewport.hovered().cloned();
                // What a drag moves: a handle; else something of a placed
                // part — the candidate, if it is one (cycled to, it may
                // be behind another), else the placed part in front under
                // the pointer, whatever is edited and whatever the field
                // being picked takes (a part being placed, while what it
                // goes onto is picked). (A click picks; only a drag
                // moves.)
                self.unmoved = None;
                let hovered = match hovered {
                    Some(handle @ Candidate::Handle { .. }) => Some(handle),
                    Some(placed @ Candidate::Reference { .. })
                        if placed.instance_path().is_some() =>
                    {
                        Some(placed)
                    }
                    other => self.placed_under_pointer().or(other),
                };
                self.viewport.gesture = match hovered.zip(self.viewport.pointer) {
                    Some((on, at)) => Gesture::Pressed { on, at },
                    None => Gesture::Idle,
                };
            }
            Pointer::DragStart { .. } | Pointer::TouchStart => {
                let (outer, quiet) = match pointer {
                    Pointer::DragStart { outer } => (outer, false),
                    _ => (false, true),
                };
                // What was pressed, not what is under the pointer now: by
                // the time a drag starts the pointer has moved, and hovering
                // there starts again at the first candidate.
                match std::mem::take(&mut self.viewport.gesture) {
                    Gesture::Pressed {
                        on: handle @ Candidate::Handle { .. },
                        at,
                    } => {
                        self.take_hold(handle, at);
                        // Drag from where the button went down.
                        if let Some(now) = self.viewport.pointer {
                            return self.drag(at, now);
                        }
                    }
                    // A placed part: it moves with the pointer, as far as
                    // its mates and joints let it — while a step is edited
                    // too (a part being placed is dragged where it goes).
                    Gesture::Pressed {
                        on: Candidate::Reference { instance, source },
                        at,
                    } if !instance.is_empty() => {
                        match self.grab_part(&instance, &source, at, outer) {
                            Ok((moving, note)) => {
                                self.moving_starts(&moving);
                                self.viewport.gesture = Gesture::Part(moving);
                                self.unmoved = note;
                                if let Some(now) = self.viewport.pointer {
                                    return self.move_part(now);
                                }
                            }
                            // Nothing moves: the user is told why (but
                            // where a finger turns the view instead).
                            Err(why) => self.unmoved = (!quiet).then_some(why),
                        }
                    }
                    _ => {}
                }
            }
            Pointer::DragEnd => {
                self.viewport.snapped = None;
                if let Some(ended) = self.gizmo_ended() {
                    self.update(ended)?;
                }
                self.viewport.before = None;
                // Where the last move of the pointer took the parts it
                // drags, then built there.
                self.take_dragged(true)?;
                if std::mem::take(&mut self.moved_unbuilt) {
                    self.rebuild();
                }
                let was = std::mem::take(&mut self.viewport.gesture);
                if let (Gesture::Handle { .. }, Some(at)) = (&was, self.viewport.pointer) {
                    // (Still part of the drag's change.)
                    self.viewport.gesture = was.clone();
                    let released = self.canvas_event(CanvasEventKind::Release, at, false);
                    self.viewport.gesture = Gesture::Idle;
                    released?;
                }
                if was.continues() {
                    self.history.seal();
                }
            }
        }
        Ok(())
    }

    /// A drag of `moving` starts: where no step is edited it is part
    /// of a move, which the Move panel keeps or puts back; the cache of
    /// the assembly it is in is kept as it was before the move's first
    /// drag moved anything of it.
    fn moving_starts(&mut self, moving: &viewport::Moving) {
        if self.session().is_some() {
            return;
        }
        let Ok(part) = self.workspace.part(&moving.part) else {
            return;
        };
        let cache = part.cache.clone();
        let moved = self.moved.get_or_insert_with(Moved::default);
        moved.before.entry(moving.part.clone()).or_insert(cache);
        let mut path = moving.within.clone();
        path.push(moving.instance.clone());
        if !moved.parts.contains(&path) {
            moved.parts.push(path);
        }
    }

    /// What of a placed part is under the pointer, in front, in the
    /// world that shows: what a drag that starts there moves. (Not what
    /// is behind something of the part itself; datums, drawn over
    /// everything, are looked through.)
    fn placed_under_pointer(&self) -> Option<Candidate> {
        let shown = &self.viewport.shown;
        let ray = self.ray(self.viewport.pointer?)?;
        let cut = shown.cut.as_ref();
        picking::references(&shown.world, shown.pose, &shown.visibility, cut, &ray, &[])
            .into_iter()
            .find(|c| {
                matches!(
                    c,
                    Candidate::Reference {
                        source: Source::Topology(_),
                        ..
                    }
                )
            })
            .filter(|c| c.instance_path().is_some())
    }

    /// What moves when the pointer drags `source` of the instance at
    /// `instance` (names from the shown world down), grabbed at `at`: the
    /// innermost of those instances that may move — not fixed, and left
    /// free by its mates and joints to move under a pull, in the assembly
    /// it is placed in; with `outer` (Shift held), the next that may
    /// after it. One that may not moves the assembly around it instead,
    /// up to the first that may (a part fastened in a sub-assembly drags
    /// the sub-assembly). The assembly's part keeps where it went, and
    /// that is what is undone. Nothing, if none may: why, of the
    /// innermost, is the error — fixed, held by its mates, or driven.
    /// What moves only turns about itself (its middle stays: a screw in
    /// its hole, which may look as if nothing moved) comes with a note
    /// saying so, and what Shift would move instead.
    fn grab_part(
        &self,
        instance: &[String],
        source: &Source,
        at: PointerAt,
        outer: bool,
    ) -> Result<(viewport::Moving, Option<String>), String> {
        let shown = &self.viewport.shown;
        let ray = self
            .ray(at)
            .and_then(|ray| picking::place(&ray, shown.pose.inverse()));
        let hit = ray
            .and_then(|ray| picking::hit_point(&shown.world, &ray, instance, source))
            .ok_or_else(String::new)?;
        // The worlds down the path, and where each is in the view.
        let mut worlds: Vec<&World> = vec![&shown.world];
        let mut poses = vec![shown.pose];
        for name in instance {
            let placed = worlds
                .last()
                .and_then(|w| w.instances.get(name))
                .ok_or_else(String::new)?;
            poses.push(poses[poses.len() - 1] * placed.pose);
            worlds.push(&placed.world);
        }
        let grabbed = poses[poses.len() - 1].transform_point(hit);
        let active = self.active_part.as_deref().ok_or_else(String::new)?;
        // A pull of some ten pixels, across the view.
        let step = self.pixel(grabbed) * 10.0;
        let across = [
            self.viewport.camera.right().as_dvec3(),
            self.viewport.camera.up().as_dvec3(),
        ];
        // How each level moves under the pull: not at all, only turning
        // about itself, or away.
        #[derive(Clone, Copy, PartialEq)]
        enum Moves {
            Not,
            Turns,
            Away,
        }
        let mut why = None;
        let mut levels = Vec::new();
        for level in (1..=instance.len()).rev() {
            // (What moves inside a placed assembly moves in the one its
            // joints are in too: the outermost of those.)
            let from = (0..level - 1)
                .find(|&k| {
                    let name = instance[k..level].join("/");
                    workpiece_ops_instances::flexible::inside(worlds[k]).contains(&name)
                })
                .unwrap_or(level - 1);
            let (within, name) = (worlds[from], &instance[from..level].join("/"));
            let said = instance[..level].join(" › ");
            let placed = &worlds[level - 1].instances[&instance[level - 1]];
            let stands = poses[from].inverse() * poses[level];
            if placed.fixed && from == level - 1 {
                why.get_or_insert(format!("{said} is fixed: it stays where it is put"));
                levels.push(((from, level), Moves::Not));
                continue;
            }
            // In the assembly's own coordinates: the point held, and the
            // part's middle.
            let back = poses[from].inverse();
            let local = poses[level].inverse().transform_point(grabbed);
            let middle = placed
                .world
                .extent()
                .map_or(local, |(lo, hi)| (lo + hi) / 2.0);
            let mut moves = Moves::Not;
            for d in &across {
                let drag = workpiece_ops_instances::assembly::Drag {
                    instance: name.clone(),
                    local,
                    target: back.transform_point(grabbed + *d * step),
                };
                let solved = workpiece_ops_instances::assembly::solve(within, Some(&drag));
                let Some(pose) = solved.poses.get(name) else {
                    continue;
                };

                let off = |p: Point3| pose.transform_point(p).distance(stands.transform_point(p));
                if off(middle) > step * 0.05 {
                    moves = Moves::Away;
                    break;
                }
                if off(local) > step * 0.05 {
                    moves = Moves::Turns;
                }
            }
            if moves != Moves::Away {
                let driven = within.joints.iter().any(|j| {
                    let pinned = |l: Option<(f64, f64)>| l.is_some_and(|(lo, hi)| lo == hi);
                    [&j.a.instance, &j.b.instance]
                        .into_iter()
                        .any(|i| i.as_deref() == Some(name.as_str()))
                        && (pinned(j.limits.angle) || pinned(j.limits.distance))
                });
                why.get_or_insert(match (moves, driven) {
                    (_, true) => format!("{said} is driven: a Drive step holds its joint"),
                    (Moves::Turns, false) => {
                        format!("{said} is held by its mates: it only turns about itself")
                    }
                    _ => format!("{said} is held by its mates: they leave it nothing to move"),
                });
            }
            levels.push(((from, level), moves));
        }
        // The innermost that moves; with `outer`, the one after it.
        let mut movable = levels.iter().filter(|(_, m)| *m != Moves::Not);
        if outer {
            movable.next();
        }
        let Some(&((from, level), moves)) = movable.next() else {
            return Err(why.unwrap_or_default());
        };
        // Turning about itself may show nothing (a round screw): what
        // else moves is said.
        let note = match (moves, movable.next()) {
            (Moves::Turns, Some(&((_, up), _))) => Some(format!(
                "{} only turns about itself; Shift+drag moves {}",
                instance[..level].join(" › "),
                instance[..up].join(" › ")
            )),
            (Moves::Turns, None) => why.clone(),
            _ => None,
        };
        let mut path = self.focus.clone();
        path.extend_from_slice(&instance[..from]);
        let located = locate(&self.workspace, active, &path).map_err(|e| format!("{e:#}"))?;
        // Only a part of this project keeps where its instances are.
        if !self.workspace.parts.contains_key(&located.part) {
            return Err(format!(
                "{} is in {}, which is not a part of this project",
                instance[..level].join(" › "),
                located.part
            ));
        }
        Ok((
            viewport::Moving {
                part: located.part,
                within: instance[..from].to_vec(),
                instance: instance[from..level].join("/"),
                local: poses[level].inverse().transform_point(grabbed),
                grabbed,
            },
            note,
        ))
    }

    /// Moves the grabbed part to the pointer at `at`: solves the joints
    /// of the assembly it is in with the part pulled there, and keeps
    /// where everything ended up with that assembly's part. Nothing is
    /// built again but that: the steps and what is drawn of every part
    /// are kept.
    fn move_part(&mut self, at: PointerAt) -> anyhow::Result<()> {
        let Some(moving) = self.viewport.moving().cloned() else {
            return Ok(());
        };
        // While a part is still building there is nothing to move yet.
        if self.poll() {
            return Ok(());
        }
        let shown = &self.viewport.shown;
        let Some(ray) = self.ray(at) else {
            return Ok(());
        };
        // In the plane through where it was grabbed, facing the view.
        let normal = self.viewport.camera.back().as_dvec3();
        let Some(t) = ray.intersect_plane(moving.grabbed, normal) else {
            return Ok(());
        };
        let mut world: std::sync::Arc<World> = shown.world.clone();
        let mut pose = shown.pose;
        for name in &moving.within {
            let Some(placed) = world.instances.get(name) else {
                return Ok(());
            };
            pose = pose * placed.pose;
            let inner = placed.world.clone();
            world = inner;
        }
        let drag = workpiece_ops_instances::assembly::Drag {
            instance: moving.instance.clone(),
            local: moving.local,
            target: pose.inverse().transform_point(ray.at(t)),
        };
        if self.drag_beside(&moving, &world, &drag) {
            return Ok(());
        }
        let solved = workpiece_ops_instances::assembly::solve(&world, Some(&drag));
        self.moved_to(&moving, &world, &solved)
    }

    /// Asks the drag thread where the parts go, where parts are built
    /// beside the interface and no step is edited: says whether it was
    /// asked. (What it answers shows when [`poll`](Self::poll) finds it.)
    fn drag_beside(
        &mut self,
        moving: &viewport::Moving,
        world: &std::sync::Arc<World>,
        drag: &workpiece_ops_instances::assembly::Drag,
    ) -> bool {
        if cfg!(target_arch = "wasm32") || !self.background || self.session().is_some() {
            return false;
        }
        if self.dragging.worker.is_none() {
            self.dragging.worker = Beside::start("drag", |q: DragAsk| {
                workpiece_ops_instances::assembly::solve(&q.world, Some(&q.drag))
            })
            .map(std::sync::Arc::new);
        }
        let Some(worker) = &self.dragging.worker else {
            return false;
        };
        let question = DragAsk {
            world: world.clone(),
            drag: drag.clone(),
        };
        if !worker.put(self.dragging.asked + 1, question) {
            self.dragging.worker = None;
            return false;
        }
        self.dragging.asked += 1;
        self.dragging.of = Some((moving.clone(), world.clone()));
        true
    }

    /// Shows where the drag thread put the dragged parts, if it answered
    /// the last question: with `wait`, waited for (the drag ends).
    fn take_dragged(&mut self, wait: bool) -> anyhow::Result<()> {
        let Some(worker) = self.dragging.worker.clone() else {
            return Ok(());
        };
        if self.dragging.answered == self.dragging.asked {
            return Ok(());
        }
        let asked = self.dragging.asked;
        let answer = if wait {
            worker.wait(asked, std::time::Duration::from_secs(10))
        } else {
            worker.last().filter(|(n, _)| *n == asked).map(|(_, a)| a)
        };
        let Some(solved) = answer else {
            if wait {
                self.dragging.answered = asked;
            }
            return Ok(());
        };
        self.dragging.answered = asked;
        // (Only while that part is still dragged.)
        let Some((moving, world)) = self.dragging.of.clone() else {
            return Ok(());
        };
        if self.viewport.moving() != Some(&moving) {
            return Ok(());
        }
        self.moved_to(&moving, &world, &solved)
    }

    /// The parts of the assembly `world` that `moving` drags, where
    /// `solved` puts them: kept with the part, and shown.
    fn moved_to(
        &mut self,
        moving: &viewport::Moving,
        world: &std::sync::Arc<World>,
        solved: &workpiece_ops_instances::assembly::Solved,
    ) -> anyhow::Result<()> {
        if solved.poses.is_empty() {
            return Ok(());
        }
        let key = ("move".to_owned(), moving.instance.clone());
        self.change(Some(key), |ws| {
            let part = ws.part_mut(&moving.part)?;
            let put: BTreeMap<String, workpiece_core::Pose> = solved
                .poses
                .iter()
                .map(|(name, pose)| (name.clone(), *pose))
                .collect();
            workpiece_ops_instances::assembly::keep(&mut part.cache, world, &put);
            Ok(())
        })?;
        // At once: where the parts are now, put into the world shown
        // and drawn from the scenes kept of every part; the part is built
        // again (to the same) when the drag ends. (Building it now, a step
        // at a time, takes some tens of milliseconds a move of a machine
        // arm's: the pointer would run ahead.) While a step is edited, it
        // is built now, which the edit needs.
        if self.session().is_some() || !self.show_moved(&moving.within, &solved.poses) {
            self.rebuild_now();
        }
        Ok(())
    }

    /// Shows the parts of the assembly at `within` (instances from the
    /// shown world down) where `poses` put them, in the world shown and
    /// its scene, without building it: says whether it could.
    fn show_moved(
        &mut self,
        within: &[String],
        poses: &BTreeMap<String, workpiece_core::Pose>,
    ) -> bool {
        fn moved(
            world: &World,
            within: &[String],
            poses: &BTreeMap<String, workpiece_core::Pose>,
        ) -> Option<World> {
            let mut world = world.clone();
            match within.split_first() {
                None => workpiece_ops_instances::flexible::put(&mut world, poses),
                Some((first, rest)) => {
                    let placed = world.instances.get_mut(first)?;
                    placed.world = std::sync::Arc::new(moved(&placed.world, rest, poses)?);
                }
            }
            Some(world)
        }
        let shown = &self.viewport.shown;
        let Some(world) = moved(&shown.world, within, poses) else {
            return false;
        };
        let world = std::sync::Arc::new(world);
        let scene = self.scenes.draw(
            &self.display.of(&world),
            shown.pose,
            workpiece_rasterize::Style::Normal,
            &shown.visibility,
        );
        let shown = &mut self.viewport.shown;
        if std::sync::Arc::ptr_eq(&shown.before, &shown.world) {
            shown.before = world.clone();
        }
        shown.world = world;
        shown.scene = std::sync::Arc::new(scene);
        self.moved_unbuilt = true;
        true
    }

    /// Whether anything shown is being worked out beside the interface:
    /// what is under the pointer, where dragged parts go, what an
    /// assembly measures (whoever draws looks again shortly for it).
    pub fn working_beside(&self) -> bool {
        self.pointing()
            || crate::view::inspect::measuring()
            || workpiece_ops_drawing::bench::laying_out()
            || crate::collide::looking()
            || self.working_out()
    }

    /// Whether the edited step is working out what it was asked for (a
    /// cable its way).
    pub fn working_out(&self) -> bool {
        self.session().is_some_and(|s| s.visualization.working)
    }

    /// Whether the model shown is as it is built: nothing dragged, no
    /// parts moved and not built there yet.
    pub(crate) fn at_rest(&self) -> bool {
        matches!(self.viewport.gesture, Gesture::Idle) && !self.moved_unbuilt
    }

    /// A copy to try things on: what it works out it works out itself, at
    /// once, and nothing it asks is answered to this one.
    pub fn rehearsal(&self) -> Self {
        Self {
            hovering: Hovering::default(),
            dragging: Default::default(),
            pending: None,
            background: false,
            ..self.clone()
        }
    }

    /// Whether what is under the pointer is still being found beside
    /// the interface (so that whoever draws looks again shortly; see
    /// [`poll`](Self::poll), which shows it when it is found).
    pub fn pointing(&self) -> bool {
        self.hovering.answered != self.hovering.asked
            || self.dragging.answered != self.dragging.asked
    }

    /// Shows what the hover thread found under the pointer, if it is an
    /// answer to the last question.
    fn take_hovered(&mut self) {
        let Some(worker) = &self.hovering.worker else {
            return;
        };
        let last = worker.last();
        // (Only while it is still the question: the pointer where it
        // was, resting, and nothing edited since.)
        let current = self.viewport.pointer == self.hovering.at
            && matches!(self.viewport.gesture, Gesture::Idle)
            && self.session().is_none();
        if let Some((number, found)) = last
            && number == self.hovering.asked
            && self.hovering.answered != number
        {
            self.hovering.answered = number;
            if current {
                self.viewport.candidate = 0;
                self.viewport.candidates = found;
            }
        }
    }

    /// Forgets the question the hover thread is answering: its answer is
    /// not shown.
    fn forget_hover(&mut self) {
        self.hovering.asked += 1;
        self.hovering.answered = self.hovering.asked;
    }

    /// What is under the pointer, found now, where the hover thread has
    /// not answered for where it is yet: what a click or a press acts on
    /// is what the pointer is at.
    fn settle_hover(&mut self) {
        self.take_hovered();
        if self.pointing() {
            let at = self.hovering.at;
            self.forget_hover();
            if let Some(at) = at.or(self.viewport.pointer) {
                self.hover_now(at);
            }
        }
    }

    /// Asks the hover thread what is under the pointer, where that is
    /// any reference of the shown model (nothing is edited) and parts
    /// are built beside the interface: says whether it was asked. (The
    /// candidates shown stay until it answers.)
    fn hover_beside(&mut self, at: PointerAt, ray: Ray) -> bool {
        // (Only the joints are pointed at.)
        if self.display.pointing {
            return false;
        }
        if cfg!(target_arch = "wasm32") || !self.background || self.session().is_some() {
            return false;
        }
        if self.hovering.worker.is_none() {
            self.hovering.worker = HoverWorker::hover().map(std::sync::Arc::new);
        }
        let Some(worker) = &self.hovering.worker else {
            return false;
        };
        let shown = &self.viewport.shown;
        let question = HoverAsk {
            world: shown.world.clone(),
            pose: shown.pose,
            visibility: shown.visibility.clone(),
            cut: shown.cut.clone(),
            ray,
            accepted: self.select_only.into_iter().collect(),
        };
        if !worker.put(self.hovering.asked + 1, question) {
            // (The thread is gone: found here from now on.)
            self.hovering.worker = None;
            return false;
        }
        self.hovering.asked += 1;
        self.hovering.at = Some(at);
        true
    }

    /// Finds the candidates under the pointer, on the model — beside the
    /// interface, where it can (see [`hover_beside`](Self::hover_beside)).
    fn hover(&mut self, at: PointerAt) {
        let Some(ray) = self.ray(at) else {
            return;
        };
        if self.hover_beside(at, ray) {
            return;
        }
        self.forget_hover();
        self.hover_now(at);
    }

    /// Finds the candidates under the pointer, on the model: the edited
    /// step's handles, then what the reference field being picked takes;
    /// or (not editing) any reference. Moving starts again at the first
    /// candidate: what cycling chose holds only while the pointer rests.
    pub(crate) fn hover_now(&mut self, at: PointerAt) {
        let Some(ray) = self.ray(at) else {
            return;
        };
        let shown = &self.viewport.shown;
        let candidates = match (self.session(), &self.picking()) {
            (Some(session), Some(field)) => {
                // The handles stay draggable while picking: they come
                // first.
                let pixel = |at| self.pixel(at);
                let mut handles = picking::handles(
                    &session.visualization.handles,
                    shown.pose,
                    &ray,
                    &pixel,
                    self.viewport.gizmo,
                );
                let field = edit::widget_at(&session.visualization.dialog, field);
                let references = match field {
                    // References resolve in the world before the step.
                    // (Where a sketch is asked for, a plane will do: a
                    // sketch is drawn on it first.)
                    Some(Widget::ReferenceInput(input)) => picking::references_for(
                        &shown.before,
                        shown.pose,
                        &shown.visibility,
                        shown.cut.as_ref(),
                        &ray,
                        &self.narrowed(with_planes(&input.kinds())),
                        input.placed,
                        input.on_cable.is_some(),
                    ),
                    // A connector sits on anything, of the placed
                    // parts its field takes: in the world with the
                    // edited step, where a part just added is.
                    // The joints, at their glyphs.
                    Some(Widget::JointInput(_)) => self.joint_candidates(&ray),
                    // The ports, at their markers, or by the part.
                    Some(Widget::PortInput(input)) => self.port_candidates(input, &ray),
                    Some(Widget::ConnectorInput(input)) => {
                        let mut found = picking::references(
                            &shown.world,
                            shown.pose,
                            &shown.visibility,
                            shown.cut.as_ref(),
                            &ray,
                            &[],
                        );
                        found.retain(|c| match c {
                            // (What the step itself makes is not there for
                            // it to refer to.)
                            Candidate::Reference {
                                instance,
                                source: Source::Datum(name) | Source::FrameAxis { frame: name, .. },
                            } if instance.is_empty() && self.editing().last() == Some(name) => {
                                false
                            }
                            Candidate::Reference { instance, .. } => input.scope.takes(instance),
                            Candidate::Handle { .. }
                            | Candidate::Joint { .. }
                            | Candidate::Port { .. }
                            | Candidate::Cable { .. } => false,
                        });
                        found
                    }
                    // Any kind the box takes.
                    Some(Widget::ReferenceList(list)) => picking::references_for(
                        &shown.before,
                        shown.pose,
                        &shown.visibility,
                        shown.cut.as_ref(),
                        &ray,
                        &self.narrowed(with_planes(&list.kinds)),
                        list.placed,
                        false,
                    ),
                    _ => Vec::new(),
                };
                // Of the world before the step, only what the world
                // that shows still has can be pointed at — and what the
                // field holds already (the edges a fillet is of), to be
                // taken out of it again. What the step did away with
                // besides is not there to see.
                let held: Vec<&str> = match field {
                    Some(Widget::ReferenceList(list)) => list
                        .values
                        .iter()
                        .filter(|s| s.instance().is_none())
                        .map(|s| s.name())
                        .collect(),
                    _ => Vec::new(),
                };
                let mut references = references;
                if !matches!(field, Some(Widget::ConnectorInput(_))) {
                    references.retain(|c| match c {
                        Candidate::Reference {
                            instance,
                            source: Source::Topology(name),
                        } if instance.is_empty() => {
                            held.contains(&name.as_str())
                                || still_there(&shown.before, &shown.world, name)
                        }
                        _ => true,
                    });
                }
                handles.extend(references);
                handles
            }
            (Some(session), None) => {
                let pixel = |at| self.pixel(at);
                picking::handles(
                    &session.visualization.handles,
                    shown.pose,
                    &ray,
                    &pixel,
                    self.viewport.gizmo,
                )
            }
            (None, _) if self.display.pointing => self.joint_candidates(&ray),
            (None, _) => picking::references(
                &shown.world,
                shown.pose,
                &shown.visibility,
                shown.cut.as_ref(),
                &ray,
                &self.select_only.into_iter().collect::<Vec<_>>(),
            ),
        };
        self.viewport.candidate = 0;
        self.viewport.candidates = candidates;
    }

    /// Confirms the current candidate: picks it for the field being
    /// picked, or selects it (clicking nothing clears the selection); with
    /// `add`, toggles it in the selection set.
    fn confirm(&mut self, add: bool) -> anyhow::Result<()> {
        let hovered = self.viewport.hovered().cloned();
        // The joint to run along its travel (a click beside them all
        // leaves it as it is).
        if self.display.pointing && self.session().is_none() {
            let mut display = self.display.clone();
            display.pointing = false;
            if let Some(Candidate::Joint { name, .. }) = &hovered {
                let which = display::drivable(&self.viewport.shown.world)
                    .iter()
                    .position(|n| n == name);
                let along = display.motion.map_or(0.5, |(_, along)| along);
                display.motion = which.map(|which| (which, along)).or(display.motion);
            }
            self.viewport.candidates.clear();
            return self.update(Message::SetDisplay(display));
        }
        // A click on nothing, for a step that is placed that way (a
        // dimension's text stands where it is clicked): the step is
        // done, and the next of its kind starts.
        if hovered.is_none()
            && let (Some(session), Some(at)) = (self.session(), self.viewport.pointer)
            && let Some(place) = &session.visualization.place
        {
            let pose = self.viewport.shown.pose;
            let ray = self
                .ray(at)
                .and_then(|ray| picking::place(&ray, pose.inverse()));
            if let Some(message) = ray.and_then(|ray| place(&ray)) {
                let kind = session.op.kind();
                self.update(message)?;
                self.update(Message::FinishEdit)?;
                let next = crate::view::Ribbon::new(self)
                    .tools
                    .into_iter()
                    .map(|tool| tool.button.click())
                    .find(|m| matches!(m, Message::AddOperation { op, .. } if op.kind() == kind));
                if let Some(next) = next {
                    self.update(next)?;
                    if let Some(edit) = &mut self.edit {
                        edit.origin = Origin::Again;
                    }
                }
            }
            return Ok(());
        }
        if let (Some(field), Some(session)) = (self.picking().cloned(), self.session()) {
            let picked = self.picked();
            // A joint pointed at, for a field that picks one.
            if let Some(Candidate::Joint { name, .. }) = &hovered {
                let Some(Widget::JointInput(input)) =
                    edit::widget_at(&session.visualization.dialog, &field)
                else {
                    return Ok(());
                };
                let message = input.set(name.clone());
                self.set_picking(None);
                self.viewport.candidates.clear();
                self.update(message)?;
                self.pick_next();
                return Ok(());
            }
            // A cable pointed at, for a field that takes them.
            if let Some(Candidate::Cable { name, .. }) = &hovered {
                let widget = edit::widget_at(&session.visualization.dialog, &field);
                let Some(Widget::ReferenceInput(input)) = widget else {
                    return Ok(());
                };
                let Some(on_cable) = &input.on_cable else {
                    return Ok(());
                };
                let message = on_cable(name.clone());
                self.set_picking(None);
                self.viewport.candidates.clear();
                self.update(message)?;
                self.pick_next();
                return Ok(());
            }
            // A port pointed at, for a field that picks one.
            if let Some(Candidate::Port { offer, .. }) = hovered {
                let Some(Widget::PortInput(input)) =
                    edit::widget_at(&session.visualization.dialog, &field)
                else {
                    return Ok(());
                };
                // (One that it does not take: said why, and it goes on
                // picking.)
                let message = match input.set(offer) {
                    Ok(message) => message,
                    Err(why) => {
                        self.tell(why);
                        return Ok(());
                    }
                };
                self.set_picking(None);
                self.viewport.candidates.clear();
                self.update(message)?;
                self.pick_next();
                return Ok(());
            }
            let Some(Candidate::Reference { instance, source }) = hovered else {
                return Ok(());
            };
            // Of a placed part: as it is seen where the part is.
            let source = Source::placed(&instance, source);
            // A plane where a sketch is asked for: a sketch on it, drawn
            // first.
            let widget = edit::widget_at(&session.visualization.dialog, &field);
            let before = &self.viewport.shown.before;
            let sketch_wanted = match widget {
                Some(Widget::ReferenceInput(input)) => {
                    input.kind == ReferenceKind::Profile && !input.accepts(before, &source)
                }
                Some(Widget::ReferenceList(list)) => {
                    list.kinds.contains(&ReferenceKind::Profile) && !list.accepts(before, &source)
                }
                _ => false,
            };
            if sketch_wanted && ReferenceKind::Plane.accepts(before, &source) {
                return self.sketch_first(&field, source);
            }
            let message = match edit::widget_at(&session.visualization.dialog, &field) {
                // (Where on it the pointer was, for a field that asks.)
                Some(Widget::ReferenceInput(input)) => {
                    input.set_at(source, picked.as_ref().and_then(|p| self.seen_at(p)))
                }
                Some(Widget::ConnectorInput(input)) => match picked {
                    Some(picked) => input.set(picked),
                    None => return Ok(()),
                },
                // A box adds (or removes) the reference and keeps picking.
                Some(Widget::ReferenceList(list)) => {
                    let at = picked.as_ref().and_then(|p| self.seen_at(p));
                    // (Shift held: into the set picked last, for a box of
                    // sets.)
                    let row = self.picking_row();
                    let message = list.pick_adding(source, at, add, row);
                    let moves_on = list.moves_on;
                    let sets = list.set_captions.len();
                    self.viewport.candidates.clear();
                    self.update(message)?;
                    // (Whatever the reference brought, the box goes on
                    // picking; one that moves on goes to the next empty
                    // field, if there is one.)
                    self.set_picking(Some(field.clone()));
                    // A set put in: it is the row selected from now on
                    // (the next goes after it); one taken out, the row
                    // before stays.
                    let now = self.session().and_then(|s| {
                        match edit::widget_at(&s.visualization.dialog, &field) {
                            Some(Widget::ReferenceList(list)) => Some(list.set_captions.len()),
                            _ => None,
                        }
                    });
                    if let (Some(now), Some(edit)) = (now, &mut self.edit) {
                        edit.picking_row = if now > sets {
                            Some(row.map_or(0, |r| r + 1))
                        } else if now < sets {
                            row.filter(|_| now > 0).map(|r| r.min(now - 1))
                        } else {
                            row
                        };
                    }
                    if moves_on {
                        let next = self
                            .session()
                            .and_then(|s| edit::first_empty_reference(&s.visualization.dialog))
                            .filter(|next| *next != field);
                        if let Some(next) = next {
                            self.set_picking(Some(next));
                            self.rebuild();
                        }
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            };
            self.set_picking(None);
            self.viewport.candidates.clear();
            self.update(message)?;
            // On to the next reference to pick, if any.
            self.pick_next();
            if self.picking().is_some() {
                self.rebuild();
            }
            return Ok(());
        }
        if self.editing().is_empty() {
            let hovered = hovered.filter(|p| matches!(p, Candidate::Reference { .. }));
            // Measuring: a click adds to what is measured, the last two
            // kept (a click on nothing starts again).
            let measuring = self.display.measure;
            let add = add || (measuring && hovered.is_some());
            if measuring
                && add
                && hovered
                    .as_ref()
                    .is_some_and(|c| !self.selection.contains(c))
            {
                while self.selection.len() >= 2 {
                    self.selection.remove(0);
                }
            }
            match (hovered, add) {
                (Some(c), true) => {
                    if let Some(i) = self.selection.iter().position(|s| *s == c) {
                        self.selection.remove(i);
                    } else {
                        self.selection.push(c);
                    }
                }
                (Some(c), false) => self.selection = vec![c],
                (None, true) => {}
                (None, false) => self.selection.clear(),
            }
        }
        Ok(())
    }

    /// Makes a sketch on the plane `plane` before the edited step, puts
    /// it into the step's field `field` that asked for a sketch, and
    /// goes on to draw it: when it is done, the step's edit goes on.
    fn sketch_first(&mut self, field: &[usize], plane: Source) -> anyhow::Result<()> {
        let (Some((step, _)), Some(part)) = (self.editing().split_last(), self.focused_part())
        else {
            return Ok(());
        };
        let step = step.clone();
        let id = self.workspace.part(&part)?.fresh_id("sketch");
        let sketch = workpiece_ops_sketch::SketchArgs::from_selection(
            &*id,
            &self.viewport.shown.before,
            &[plane],
        );
        let depth = self.history.depth();
        // (Before the edited step; at the program's end, where that is an
        // output: it is of the program whole.)
        let edited = self.workspace.part(&part)?;
        let at = match edited.is_output(&step) {
            true => edited.program.len(),
            false => edited
                .program
                .iter()
                .position(|op| op.id() == step)
                .context("the edited step is gone")?,
        };
        self.change(None, |ws| {
            ws.part_mut(&part)?.program.insert(at, sketch.into());
            Ok(())
        })?;
        // (The scrubber after the step stays after it.)
        if let Some(s) = self.scrub.filter(|&s| at < s) {
            self.scrub = Some(s + 1);
        }
        // (Into the field, as it would be picked.)
        let made = Source::Profile(id.clone());
        let message = self.session().and_then(|session| {
            match edit::widget_at(&session.visualization.dialog, field)? {
                Widget::ReferenceInput(input) => Some(input.set(made)),
                Widget::ReferenceList(list) => Some(list.toggle(made)),
                _ => None,
            }
        });
        if let Some(message) = message {
            self.update(message)?;
        }
        // On to the sketch.
        self.viewport.candidates.clear();
        let mut path = self.focus.clone();
        path.push(id);
        // (The step's edit waits, whole, till the sketch is done.)
        if let Some(mut back) = self.edit.replace(EditSession::added(path, depth)) {
            back.picking = None;
            self.waiting.push(back);
        }
        self.rebuild();
        Ok(())
    }

    /// Drags the grabbed handle by the pointer's move from `from` to `to`.
    fn drag(&mut self, from: PointerAt, to: PointerAt) -> anyhow::Result<()> {
        let Some(Candidate::Handle { name, part }) = self.viewport.dragging().cloned() else {
            return Ok(());
        };
        let Some(session) = self.session() else {
            return Ok(());
        };
        // A canvas makes of a drag what it wants.
        if matches!(
            session.visualization.handles.get(&name),
            Some(Handle::Canvas(_) | Handle::Space(_))
        ) {
            self.canvas_event(CanvasEventKind::Drag, to, false)?;
            return Ok(());
        }
        if let (Some(Handle::Gizmo(_)), Some(part)) =
            (session.visualization.handles.get(&name), part)
        {
            return match self.drag_gizmo(&name, part, to) {
                Some(message) => self.update(message),
                None => Ok(()),
            };
        }
        // Handles live in the focused part's coordinates.
        let (Some(from), Some(to)) = (self.local_ray(from), self.local_ray(to)) else {
            return Ok(());
        };
        let message = match (session.visualization.handles.get(&name), part) {
            (Some(Handle::Linear(h)), None) => h.drag(&from, &to),
            (Some(Handle::Angular(h)), None) => h.drag(&from, &to),
            (Some(Handle::Planar(h)), _) => h.drag(&from, &to),
            _ => None,
        };
        match message {
            Some(message) => self.update(message),
            None => Ok(()),
        }
    }
}

impl Model {
    /// What snaps now: the settings', but nothing while snapping is held
    /// off.
    pub(crate) fn snap_kinds(&self) -> SnapKinds {
        let mut kinds = self.settings.snaps;
        kinds.on &= !self.snaps_held;
        kinds
    }

    /// What `ray` (in the focused part's coordinates) snaps to: of the
    /// world the edited step is applied to, and `own` (the step's own);
    /// `from` is where a drag started (for a perpendicular).
    fn snap_at(
        &self,
        own: &SnapTargets,
        ray: &Ray,
        from: Option<Point3>,
        reach: Reach,
    ) -> Option<Snap> {
        let kinds = self.snap_kinds();
        if !kinds.on {
            return None;
        }
        let shown = &self.viewport.shown;
        let scene = crate::snap::scene(&shown.before, &shown.visibility);
        let pose = shown.pose;
        let pixel = |p: Point3| self.pixel(pose.transform_point(p));
        crate::snap::find(&[&scene, own], ray, &pixel, &kinds, from, reach)
    }

    /// `pose`, where a drag of `part` of a gizmo that stood at `start`
    /// took it with the pointer at `to`, snapped: by the centre knob onto
    /// what it itself all but touches, else onto the grid in the plane
    /// facing the eye; along an arrow or in a plane, level with what the
    /// pointer is at, where that is all but where it is, else onto the
    /// grid. It never leaves the pointer by more than [`Reach::DRAGGED`]
    /// for a thing. What it snapped to shows.
    fn snap_gizmo(
        &mut self,
        own: &SnapTargets,
        start: Pose,
        part: GizmoPart,
        pose: Pose,
        to: PointerAt,
    ) -> Pose {
        use workpiece_core::handles::snap::{grid_along, grid_in_plane, grid_step};
        let from = start.translation();
        let at = pose.translation();
        let shown = self.viewport.shown.pose;
        let seen = |p: Point3| self.on_screen(shown.transform_point(p), to.size);
        // (Its own place, not the pointer's: it may be held beside it.)
        let looks = match part {
            GizmoPart::Free => seen(at).map(|position| PointerAt { position, ..to }),
            _ => Some(to),
        };
        let ray = looks.and_then(|at| self.local_ray(at));
        let snap = ray.and_then(|ray| self.snap_at(own, &ray, Some(from), Reach::DRAGGED));
        let bound = |p: Point3| match part {
            GizmoPart::Translate(axis) => {
                from + start.axis(axis) * (p - from).dot(start.axis(axis))
            }
            GizmoPart::Plane(axis) => p - start.axis(axis) * (p - from).dot(start.axis(axis)),
            _ => p,
        };
        let snap = snap
            .map(|snap| Snap {
                at: bound(snap.at),
                ..snap
            })
            .filter(|snap| {
                let off = seen(snap.at).zip(seen(at));
                let off = off.map(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1]));
                off.is_some_and(|off| f64::from(off) <= Reach::DRAGGED.points)
            });
        let grid = || {
            let step = grid_step(self.pixel(shown.transform_point(at)) * DRAGGED_GRID);
            let at = match part {
                GizmoPart::Free => grid_in_plane(at, ray?.direction(), step),
                GizmoPart::Translate(axis) => {
                    let a = start.axis(axis);
                    from + a * grid_along(from, a, (at - from).dot(a), step)
                }
                GizmoPart::Plane(axis) => grid_in_plane(at, start.axis(axis), step),
                _ => return None,
            };
            let kind = SnapKind::Grid;
            self.snap_kinds().takes(kind).then_some(Snap { at, kind })
        };
        let snapped = snap.or_else(grid);
        self.viewport.snapped = snapped;
        pose.with_translation(snapped.map_or(at, |snap| snap.at))
    }

    /// Where `p`, a point of the world, is on a view of `size`.
    fn on_screen(&self, p: Point3, size: [f32; 2]) -> Option<[f32; 2]> {
        let clip = self.viewport.camera.view_proj(size[0] / size[1]) * p.as_vec3().extend(1.0);
        (clip.w > 0.0).then(|| {
            [
                (clip.x / clip.w + 1.0) / 2.0 * size[0],
                (1.0 - clip.y / clip.w) / 2.0 * size[1],
            ]
        })
    }
}

/// How far a joint's glyph reaches from its middle, in pixels: the
/// radius of its ring.
const JOINT_GLYPH: f64 = 14.0;

/// How far a port's marker reaches from its middle, in pixels.
const PORT_GLYPH: f64 = 9.0;

/// Whether what is called `name` in the world `before` a step is still
/// there in the world `after` it: a vertex at its place, an edge along
/// its curve, a face or a body at all.
fn still_there(before: &World, after: &World, name: &str) -> bool {
    use workpiece_core::world::topo::{EdgeId, VertexId};
    let (was, is) = (&before.topo, &after.topo);
    let size = |p: Point3| 1e-6 * (1.0 + p.length());
    if let Some(vertex) = was.resolve::<VertexId>(name).and_then(|v| was.vertex(v)) {
        let now = is.resolve::<VertexId>(name).and_then(|v| is.vertex(v));
        return now.is_some_and(|v| v.point.distance(vertex.point) <= size(vertex.point));
    }
    if was.resolve::<EdgeId>(name).is_some() {
        // (Its middle is still on it: an edge a step shortened is the
        // same edge, one that only shares its name is not.)
        let (Some(old), Some(new)) = (
            was.resolve::<EdgeId>(name).and_then(|e| was.edge(e)),
            is.resolve::<EdgeId>(name).and_then(|e| is.edge(e)),
        ) else {
            return false;
        };
        let (Some(old_curve), Some(new_curve)) = (was.curve(old.curve), is.curve(new.curve)) else {
            return false;
        };
        // (On the curves themselves: as lines a bent edge that is shorter
        // now does not go through the same places.)
        const PARTS: u32 = 64;
        let part = |t0: f64, t1: f64, k: f64| t0 + (t1 - t0) * k / f64::from(PARTS);
        let points: Vec<Point3> = (0..=PARTS)
            .map(|k| old_curve.point_at(part(old.t0, old.t1, f64::from(k))))
            .collect();
        // (Halfway along it, by length.)
        let long: f64 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
        let (mut so_far, mut half) = (0.0, 0);
        while half + 1 < points.len() && so_far < long / 2.0 {
            so_far += points[half].distance(points[half + 1]);
            half += 1;
        }
        let middle = points[half];
        let off = |k: f64| new_curve.point_at(part(new.t0, new.t1, k)).distance(middle);
        let nearest = (0..=PARTS)
            .map(f64::from)
            .min_by(|a, b| off(*a).total_cmp(&off(*b)))
            .unwrap_or(0.0);
        let (mut lo, mut hi) = (
            (nearest - 1.0).max(0.0),
            (nearest + 1.0).min(f64::from(PARTS)),
        );
        for _ in 0..60 {
            let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if off(a) < off(b) {
                hi = b;
            } else {
                lo = a;
            }
        }
        return off(lo.midpoint(hi)) <= size(middle).max(long * 1e-4);
    }
    was.referred(name).is_none() || is.referred(name).is_some()
}

/// The lines of what `source` is: an edge's or a face's (see
/// [`outline_of`]), a sketch's curves (a curve of it, or all of them).
fn outline_of_source(world: &World, source: &workpiece_core::Source) -> Vec<Vec<Point3>> {
    if let workpiece_core::Source::Profile(name) = source {
        return workpiece_shape::outline::curve_pieces(world, &[name.as_str()])
            .map(|pieces| {
                pieces
                    .iter()
                    .map(|(curve, t0, t1)| curve.polyline(*t0, *t1))
                    .collect()
            })
            .unwrap_or_default();
    }
    outline_of(world, source.name())
}

/// The edge called `name` in `world` as points along it, or the edges
/// around the face called so; nothing of anything else.
fn outline_of(world: &World, name: &str) -> Vec<Vec<Point3>> {
    use workpiece_core::world::topo::{CoedgeKind, EdgeId, FaceId};
    let topo = &world.topo;
    let along = |edge: EdgeId| {
        let edge = topo.edge(edge)?;
        Some(topo.curve(edge.curve)?.polyline(edge.t0, edge.t1))
    };
    if let Some(edge) = topo.resolve::<EdgeId>(name) {
        return along(edge).into_iter().collect();
    }
    let Some(face) = topo.resolve::<FaceId>(name).and_then(|f| topo.face(f)) else {
        return Vec::new();
    };
    face.loops
        .iter()
        .filter_map(|&l| topo.loop_(l))
        .flat_map(|l| &l.coedges)
        .filter_map(|&c| match topo.coedge(c)?.kind {
            CoedgeKind::Edge { edge, .. } => along(edge),
            _ => None,
        })
        .collect()
}

/// Hides the placed parts `off` of `world`, and the cables to them.
fn take_off(visibility: &mut Visibility, world: &World, off: &[String]) {
    visibility.instances.extend(off.iter().cloned());
    let to_it = |c: &workpiece_core::world::Cable| {
        c.points
            .iter()
            .any(|p| p.instance.first().is_some_and(|i| off.contains(i)))
    };
    let cables = world.cables.iter();
    let cables = cables.filter(|(name, c)| off.contains(name) || to_it(c));
    visibility
        .cables
        .extend(cables.map(|(name, _)| name.clone()));
}

/// The kinds a reference field takes, and planes with them where it
/// takes sketches: a sketch is drawn on a plane picked there.
fn with_planes(kinds: &[ReferenceKind]) -> Vec<ReferenceKind> {
    let mut all = kinds.to_vec();
    if all.contains(&ReferenceKind::Profile) && !all.contains(&ReferenceKind::Plane) {
        all.push(ReferenceKind::Plane);
    }
    all
}

/// What a kept view is called among a part's properties: this, then its
/// name.
pub const VIEW_PREFIX: &str = "View: ";

/// How what is hidden of a placed part, or a cable, is kept among the
/// names hidden (beside datums', bodies' and sketches' own names).
const HIDDEN_PATH: &str = "hidden ";

/// The key `candidate` is hidden by: a body of the world shown by its own
/// name; a placed part (the one a face, edge or vertex is of) or a cable
/// by its path. `None` for what cannot be hidden.
fn hidden_key(world: &World, candidate: &Candidate) -> Option<String> {
    use workpiece_core::world::Hidden;
    let (path, last) = match candidate {
        Candidate::Reference { instance, source } if instance.is_empty() => {
            let Source::Topology(name) = source else {
                return None;
            };
            let topo = &world.topo;
            let body = topo.owner(topo.lookup(name)?)?;
            return topo.name_of(body).map(str::to_owned);
        }
        Candidate::Reference { instance, .. } => (instance.clone(), Hidden::Instance),
        Candidate::Cable { instance, name } => (instance.clone(), Hidden::Cable(name.clone())),
        Candidate::Handle { .. } | Candidate::Joint { .. } | Candidate::Port { .. } => return None,
    };
    let last = match last {
        Hidden::Instance => "I".to_owned(),
        Hidden::Body(name) => format!("B{name}"),
        Hidden::Cable(name) => format!("C{name}"),
    };
    Some(format!("{HIDDEN_PATH}{}|{last}", path.join("/")))
}

/// The path and what is hidden at its end, of a key [`hidden_key`] made.
fn parse_hidden(key: &str) -> Option<(Vec<String>, workpiece_core::world::Hidden)> {
    use workpiece_core::world::Hidden;
    let rest = key.strip_prefix(HIDDEN_PATH)?;
    let (path, last) = rest.rsplit_once('|')?;
    let path: Vec<String> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let last = match last.split_at_checked(1)? {
        ("I", _) => Hidden::Instance,
        ("B", name) => Hidden::Body(name.to_owned()),
        ("C", name) => Hidden::Cable(name.to_owned()),
        _ => return None,
    };
    Some((path, last))
}
