//! The drawing workbench: a sheet of the part on a
//! [`Board`](workpiece_core::handles::Board) — its views dragged where
//! they should stand, what is said of the model put on it and moved —
//! with the tools that add views and dimensions, the tools of a sketch
//! to draw on it by hand, and a panel for what is selected: the sheet
//! itself, a view, a note or its title block.
//!
//! All of it is the drawing's own: what it shows is made here from the
//! sheet, the model and the state of the edit ([`DrawingState`]), and
//! what the pointer does on the sheet comes back as an edit of the
//! sheet or of that state. Nothing outside this crate knows a sheet.
//!
//! What the pointer picks is picked as in the 3D view: every candidate
//! under it in one list (handles first, then what stands in a view,
//! what is missing, cutting lines, views), the current one highlighted
//! and named with "i/n"; the right button goes on to the next, the left
//! confirms it or drags it.

mod events;
pub use events::with_note;
mod inspect;
mod paint;
pub mod pick;
pub mod templates;
mod tools;

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use workpiece_core::handles::{Board, CanvasShape, Export, Handle};
use workpiece_core::math::Point2;
use workpiece_core::operation::Facts;
use workpiece_core::{Edit, EditContext, EditVisualization, Operation, World};
use workpiece_ops_sketch::SketchState;

use crate::lay::{Laid, Placing, Subject};
use crate::{Sheet, Templates};

use pick::Hovering;

/// An edit of a drawing: its sheet, the state of its workbench, or
/// both.
pub(crate) type Change = Edit<Sheet, DrawingState>;

/// What of a view was clicked for a dimension of the sheet's own: the
/// view, the points in its own coordinates, and whether they are the
/// middle and a point of something round.
#[derive(Debug, Clone, PartialEq)]
pub struct Picked {
    pub(crate) view: String,
    pub(crate) points: Vec<Point2>,
    pub(crate) round: bool,
}

impl Picked {
    /// Whether it is all a dimension is of: where it stands is next.
    pub(crate) fn ready(&self) -> bool {
        self.round || self.points.len() >= 2
    }
}

/// What a click on the sheet does.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Tool {
    /// Selects, and drags what is pressed.
    #[default]
    Select,
    /// A detail of the view clicked, about where it is clicked.
    Detail,
    /// A dimension of the sheet's own, as in a sketch: what it is of
    /// is clicked — two points, a line, or something round — then,
    /// beside it, where it stands.
    Dimension(Option<Picked>),
    /// The view the cutting line of the section view of this name shows
    /// in: the view clicked, or none, clicked beside them.
    CutIn(String),
}

/// What is selected on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub enum Selected {
    /// A view, by its name.
    View(String),
    /// Something that stands on the sheet: which of its kind.
    Note {
        /// Its place among the sheet's of its kind.
        index: usize,
        /// Its kind.
        kind: Placing,
    },
    /// The title block.
    Block,
}

/// What is dragged.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Grip {
    /// A view or a note, as a whole.
    Whole(Selected),
    /// The middle of what the detail `view` shows.
    Middle { view: String },
    /// How far around its middle the detail `view` shows.
    Rim { view: String },
    /// Where the extension line `k` of the sheet's note `index` starts.
    Start { index: usize, k: usize },
    /// Where the sheet's note `index` of the kind `kind` points: the
    /// end of the leader `k` of words, a balloon's leader's end, a
    /// dimension's arrow or a callout's leader's end.
    Tip {
        index: usize,
        kind: Placing,
        k: usize,
    },
    /// The end `k` of the sheet's line `index`.
    End { index: usize, k: usize },
    /// The caption of `view`: where it stood from the view's middle.
    Caption { view: String, from: [f64; 2] },
}

/// What is being dragged: from where the pointer was on the sheet, and
/// the sheet as it was.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Drag {
    pub(crate) what: Grip,
    pub(crate) from: Point2,
    pub(crate) sheet: Sheet,
}

/// The state of a drawing's workbench: the tool in hand, what is
/// selected and dragged, what is under the pointer. Neither saved nor
/// undone.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrawingState {
    /// The state of the sketch that draws on the sheet by hand.
    pub hand: SketchState,
    /// Whether the sheet is drawn on by hand: the tools are a sketch's,
    /// and the pointer is the sketch's.
    pub by_hand: bool,
    /// The tool in hand.
    pub tool: Tool,
    /// What is selected.
    pub selected: Option<Selected>,
    /// Whether what is said of the model and is not on the sheet shows
    /// as what it would be.
    pub show_missing: bool,
    pub(crate) drag: Option<Drag>,
    /// What is under the pointer, and which of it is current.
    pub(crate) hovering: Hovering,
    /// The points of the views the pointer snapped to last, latest
    /// first, while a detail's middle is dragged: what the next point
    /// snaps level with, as in the sketcher.
    pub(crate) remembered: Vec<Point2>,
    /// Where the pointer is on the sheet, while a tool shows something
    /// that follows it.
    pub(crate) pointer: Option<Point2>,
    /// How where a dragged point snapped shows.
    pub(crate) cues: Vec<CanvasShape>,
    /// The workbench of the sheet templates, while it shows in place of
    /// the sheet (see [`templates`]).
    pub templates: Option<templates::TemplatesState>,
}

/// What a sheet is drawn from, held whole: the model, and what the part
/// says of itself.
pub struct Subjected {
    /// The model.
    pub world: Arc<World>,
    /// What the part says of itself.
    pub facts: Facts,
    /// Which of the part's sheets this is, and how many it has.
    pub sheet: [usize; 2],
}

impl Subjected {
    /// What the drawing `id` of the part that says `facts` of itself is
    /// drawn from, the model being `world`.
    pub fn of(world: &Arc<World>, facts: Facts, id: &str) -> Self {
        // (Which of the part's sheets: its drawing steps, in order —
        // this one, else the first.)
        let drawings: Vec<&str> = facts
            .steps
            .iter()
            .filter(|(kind, _)| *kind == Sheet::KIND)
            .map(|(_, id)| id.as_str())
            .collect();
        let at = drawings.iter().position(|d| *d == id).unwrap_or(0);
        let sheet = [at + 1, drawings.len().max(1)];
        Self {
            world: world.clone(),
            facts,
            sheet,
        }
    }

    /// It as the layout takes it.
    pub fn subject(&self) -> Subject<'_> {
        Subject {
            world: &self.world,
            unit: self.facts.unit,
            material: self.facts.material.clone(),
            name: &self.facts.name,
            properties: &self.facts.properties,
            parts: &self.facts.placed,
            densities: &self.facts.densities,
            sheet: self.sheet,
        }
    }
}

/// The sheet templates of the workspace `facts` are of: what drawings
/// share (see [`Facts::shared`]); the built-in ones where it has none.
pub fn templates(facts: &Facts) -> Templates {
    templates_of(&facts.shared)
}

/// The sheet templates among what the kinds of steps share.
pub fn templates_of(shared: &BTreeMap<String, serde_json::Value>) -> Templates {
    shared
        .get(Sheet::KIND)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

/// The sheet as it is laid out while it is edited in the state `state`:
/// what is missing on it shows, as what it would be, where the state
/// says so.
pub fn laid(sheet: &Sheet, subject: &Subjected, state: &DrawingState) -> Laid {
    // What is missing shows in the selected view, or in all.
    let previews = state.show_missing.then_some(match &state.selected {
        Some(Selected::View(id)) => Some(id.as_str()),
        _ => None,
    });
    crate::lay::lay_out(sheet, &subject.subject(), &crate::lay::kept(), previews)
}

/// What a sheet was laid out from last, and the layout and its ink.
struct KeptLayout {
    sheet: Sheet,
    /// (Held, so that another world is never taken for it.)
    world: Arc<World>,
    facts: Facts,
    at: [usize; 2],
    missing: bool,
    selected: Option<Selected>,
    laid: Laid,
    ink: Rc<Vec<workpiece_core::handles::Ink>>,
}

thread_local! {
    /// The layout made last on this thread: the pointer moving over the
    /// sheet changes what is under it, not the sheet, and the sheet is
    /// not laid out and inked again for that.
    static KEPT_LAYOUT: std::cell::RefCell<Option<KeptLayout>> = const { std::cell::RefCell::new(None) };
}

/// The sheet laid out as [`laid`] does, and its ink: as they were made
/// last, where they are made from the same (the sheet, the model, what
/// the part says of itself, and what of the state the layout reads).
fn laid_and_ink(
    sheet: &Sheet,
    subject: &Subjected,
    state: &DrawingState,
) -> (Laid, Rc<Vec<workpiece_core::handles::Ink>>) {
    let found = KEPT_LAYOUT.with_borrow(|kept| {
        let kept = kept.as_ref()?;
        (Arc::ptr_eq(&kept.world, &subject.world)
            && kept.missing == state.show_missing
            && kept.selected == state.selected
            && kept.at == subject.sheet
            && kept.sheet == *sheet
            && kept.facts == subject.facts)
            .then(|| (kept.laid.clone(), kept.ink.clone()))
    });
    if let Some(found) = found {
        return found;
    }
    let (laid, ink) = match laid_beside(sheet, subject, state) {
        Some(done) => done,
        // (Still being laid out: the sheet shows as it was, or empty.)
        None => {
            let stale = KEPT_LAYOUT.with_borrow(|kept| {
                kept.as_ref()
                    .filter(|k| k.at == subject.sheet)
                    .map(|k| (k.laid.clone(), k.ink.clone()))
            });
            return stale.unwrap_or_else(|| {
                // (A blank sheet of its size, that says so.)
                let size = sheet.size();
                let laid = Laid {
                    size,
                    wide: 0.5,
                    problems: vec!["Being laid out…".to_owned()],
                    ..Laid::default()
                };
                let ink = Rc::new(paint::ink(&laid));
                (laid, ink)
            });
        }
    };
    let ink = Rc::new(ink);
    KEPT_LAYOUT.set(Some(KeptLayout {
        sheet: sheet.clone(),
        world: subject.world.clone(),
        facts: subject.facts.clone(),
        at: subject.sheet,
        missing: state.show_missing,
        selected: state.selected.clone(),
        laid: laid.clone(),
        ink: ink.clone(),
    }));
    (laid, ink)
}

/// What a sheet is laid out from, beside the interface.
#[derive(Clone)]
struct Asked {
    sheet: Sheet,
    world: Arc<World>,
    facts: Facts,
    at: [usize; 2],
    missing: bool,
    selected: Option<Selected>,
}

impl PartialEq for Asked {
    fn eq(&self, other: &Self) -> bool {
        // (The same world: the one held.)
        Arc::ptr_eq(&self.world, &other.world)
            && self.at == other.at
            && self.missing == other.missing
            && self.selected == other.selected
            && self.facts == other.facts
            && self.sheet == other.sheet
    }
}

/// The sheet laid out beside the interface: what it is laid out from,
/// and the layout and its ink once they are made.
type Beside = Option<(Asked, Option<(Laid, Vec<workpiece_core::handles::Ink>)>)>;
static BESIDE: std::sync::Mutex<Beside> = std::sync::Mutex::new(None);
/// How many layouts were made beside the interface: what a session
/// made from one still being made is made again from when this changes.
static LAID_BESIDE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many sheets have been laid out beside the interface so far (see
/// [`laying_out`]): a workbench shown while one was being laid out is
/// shown again when this changes.
pub fn laid_so_far() -> u64 {
    LAID_BESIDE.load(std::sync::atomic::Ordering::Acquire)
}

/// Whether sheets are laid out where they are asked for, not beside the
/// interface (see [`lay_at_once`]).
static AT_ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From here on a sheet is laid out where it is asked for, and waited
/// for however long it takes: for tests, which look at the sheet right
/// after an event and would find none where the machine is busy (many
/// tests at once, each with a sheet, and one place beside the interface
/// for them all).
pub fn lay_at_once() {
    AT_ONCE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether sheets are laid out where they are asked for (see
/// [`lay_at_once`]).
pub(crate) fn at_once() -> bool {
    AT_ONCE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether a sheet (or a document of instructions) is being laid out
/// beside the interface.
pub fn laying_out() -> bool {
    crate::instructions::laying_out()
        || BESIDE
            .lock()
            .is_ok_and(|b| b.as_ref().is_some_and(|(_, done)| done.is_none()))
}

/// Says that a sheet or a document was laid out beside the interface
/// (see [`laid_so_far`]).
pub(crate) fn laid_beside_done() {
    LAID_BESIDE.fetch_add(1, std::sync::atomic::Ordering::Release);
}

/// `sheet` laid out and inked on a thread of its own: a large assembly's
/// sheet takes minutes, and the interface waits for no more than a few
/// frames of it. `None` while it is being laid out (asked for, if it was
/// not yet): [`laid_so_far`] changes when it is done.
fn laid_beside(
    sheet: &Sheet,
    subject: &Subjected,
    state: &DrawingState,
) -> Option<(Laid, Vec<workpiece_core::handles::Ink>)> {
    let asked = Asked {
        sheet: sheet.clone(),
        world: subject.world.clone(),
        facts: subject.facts.clone(),
        at: subject.sheet,
        missing: state.show_missing,
        selected: state.selected.clone(),
    };
    let lay = |sheet: &Sheet, subject: &Subjected, state: &DrawingState| {
        let laid = laid(sheet, subject, state);
        let ink = paint::ink(&laid);
        (laid, ink)
    };
    if cfg!(target_arch = "wasm32") || AT_ONCE.load(std::sync::atomic::Ordering::Relaxed) {
        return Some(lay(sheet, subject, state));
    }
    {
        let mut beside = BESIDE.lock().unwrap_or_else(|e| e.into_inner());
        match &mut *beside {
            Some((of, done)) if *of == asked => {
                if done.is_some() {
                    // (Taken: kept by the thread that shows it.)
                    return beside.take().and_then(|(_, done)| done);
                }
            }
            _ => {
                *beside = Some((asked.clone(), None));
                let (on, of, at) = (
                    sheet.clone(),
                    Subjected {
                        world: subject.world.clone(),
                        facts: subject.facts.clone(),
                        sheet: subject.sheet,
                    },
                    state.clone(),
                );
                let spawned = std::thread::Builder::new()
                    .name("sheet".into())
                    .spawn(move || {
                        let made = lay(&on, &of, &at);
                        let mut beside = BESIDE.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some((of, done)) = &mut *beside
                            && *of == asked
                        {
                            *done = Some(made);
                            LAID_BESIDE.fetch_add(1, std::sync::atomic::Ordering::Release);
                        }
                    });
                if spawned.is_err() {
                    *beside = None;
                    drop(beside);
                    return Some(lay(sheet, subject, state));
                }
            }
        }
    }
    // A sheet quick to lay out shows at once: waited for a little.
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        let mut beside = BESIDE.lock().unwrap_or_else(|e| e.into_inner());
        if beside.as_ref().is_some_and(|(_, done)| done.is_some()) {
            return beside.take().and_then(|(_, done)| done);
        }
    }
    None
}

/// Everything the workbench is made from, shared by what it shows and
/// what answers its events.
pub(crate) struct Bench {
    pub(crate) sheet: Sheet,
    pub(crate) laid: Laid,
    pub(crate) state: DrawingState,
    pub(crate) subject: Subjected,
    pub(crate) templates: Templates,
    /// The step's id.
    pub(crate) id: String,
}

impl Bench {
    /// The edit that makes the sheet `new`.
    pub(crate) fn set(&self, new: Sheet) -> Change {
        Edit::args(new)
    }

    /// The edit to the state `next`, and to the sheet `new` if it is
    /// another; nothing where neither changes.
    pub(crate) fn change(&self, next: DrawingState, new: Option<Sheet>) -> Option<Change> {
        let new = new.filter(|new| *new != self.sheet);
        let next = (next != self.state).then_some(next);
        match (new, next) {
            (Some(new), Some(next)) => Some(Edit::both(new, next)),
            (Some(new), None) => Some(Edit::args(new)),
            (None, Some(next)) => Some(Edit::state(next)),
            (None, None) => None,
        }
    }
}

/// What `laid` is drawn with on a board (see [`paint::ink`]).
pub(crate) fn ink_of(laid: &Laid) -> Vec<workpiece_core::handles::Ink> {
    paint::ink(laid)
}

/// The files `laid` can be written as, true to size.
fn exports(laid: &Rc<Laid>) -> Vec<Export> {
    let (pdf, dxf, svg) = (laid.clone(), laid.clone(), laid.clone());
    vec![
        Export {
            label: "PDF",
            extension: "pdf",
            write: Rc::new(move || Ok(pdf.pdf())),
        },
        Export {
            label: "DXF",
            extension: "dxf",
            write: Rc::new(move || Ok(dxf.dxf().into_bytes())),
        },
        Export {
            label: "SVG",
            extension: "svg",
            write: Rc::new(move || Ok(svg.svg().into_bytes())),
        },
    ]
}

/// What a drawing shows while it is edited: its sheet on a board, its
/// tools in the ribbon, and what is selected in the panel at the side.
pub(crate) fn visualize(
    sheet: &Sheet,
    context: &EditContext<'_>,
    state: &DrawingState,
) -> EditVisualization<Change> {
    let facts = context.parts.facts();
    let templates = templates(&facts);
    let subject = Subjected::of(context.world, facts, context.step);
    let (laid, ink) = laid_and_ink(sheet, &subject, state);
    let bench = Rc::new(Bench {
        sheet: sheet.clone(),
        laid,
        state: state.clone(),
        subject,
        templates,
        id: context.step.to_owned(),
    });
    if let Some(templates) = &state.templates {
        return templates::visualize(&bench, context, templates);
    }
    let laid = Rc::new(bench.laid.clone());
    let mut board = if state.by_hand {
        return by_hand(&bench, context, ink, &laid);
    } else {
        let on = bench.clone();
        Board::new(bench.laid.size, ink, move |event| {
            events::handle(&on, event)
        })
    };
    let on = bench.clone();
    board.draw = Rc::new(move |view| paint::overlay(&on, view));
    board.tip = events::tip(&bench);
    board.problem = bench.laid.problems.first().cloned();
    board.exports = exports(&laid);
    // (Where each note's text is.)
    board.named = bench
        .laid
        .notes
        .iter()
        .filter(|n| n.preview.is_none() && n.kind == Placing::Note)
        .filter_map(|n| {
            let placed = bench.sheet.notes.get(n.index)?;
            Some((placed.note.clone(), (n.rect[0] + n.rect[1]) / 2.0))
        })
        .collect();
    EditVisualization::new(tools::ribbon(&bench, context), BTreeMap::new())
        .with_inspector(Some(inspect::panel(&bench, context)))
        .on_board(board)
}

/// The workbench while the sheet is drawn on by hand: the pointer is a
/// sketch's, which lies on the sheet; what it points at snaps to the
/// views. Its tools are the sketch's.
fn by_hand(
    bench: &Rc<Bench>,
    context: &EditContext<'_>,
    ink: Rc<Vec<workpiece_core::handles::Ink>>,
    laid: &Rc<Laid>,
) -> EditVisualization<Change> {
    use workpiece_core::widgets::{Group, HBox, ToolButton, Widget};
    use workpiece_core::{Hotkey, Key};
    // (Nothing of the part's cache is the sheet's.)
    let none = workpiece_core::Cache::default();
    let inner = EditContext {
        world: context.world,
        made: context.world,
        cache: &none,
        parameters: context.parameters,
        parts: context.parts,
        step: "",
    };
    let on = bench.clone();
    let lift = move |edit: Edit<workpiece_ops_sketch::SketchArgs, SketchState>| Edit {
        args: edit.args.map(|drawn| Sheet {
            drawn: Some(drawn),
            ..on.sheet.clone()
        }),
        state: edit.state.map(|hand| DrawingState {
            hand,
            ..on.state.clone()
        }),
        kept: None,
        properties: Vec::new(),
        shared: None,
    };
    let sketch = bench.sheet.hand();
    let drawn = sketch
        .args
        .edit_on(
            &inner,
            &bench.state.hand,
            Some(workpiece_core::world::DatumPlane::xy()),
        )
        .map(lift);
    let canvas = drawn.handles.into_values().find_map(|handle| match handle {
        Handle::Canvas(canvas) => Some(canvas),
        _ => None,
    });
    let on = bench.clone();
    let events = canvas.as_ref().map(|canvas| canvas.on_event.clone());
    let mut board = Board::new(bench.laid.size, ink, move |mut event| {
        // (What it points at snaps to the views.)
        let reach = 7.0 * event.view.pixel;
        event.at = events::snap(&on.laid, event.at, reach, None, None, &[]).at;
        events.as_ref().and_then(|handle| handle(event))
    });
    if let Some(canvas) = canvas {
        board.draw = canvas.draw;
        board.input = canvas.input;
    }
    board.problem = bench.laid.problems.first().cloned();
    board.exports = exports(laid);
    let on = bench.clone();
    let back = ToolButton::new(
        "sheet-back",
        "Sheet",
        Hotkey::shift_named(Key::Home),
        move || {
            Edit::state(DrawingState {
                by_hand: false,
                ..on.state.clone()
            })
        },
    )
    .with_hint("Back to the sheet's own tools: views, sections, dimensions")
    .large();
    let back: Widget<Change> = Group::new("", vec![back.into()]).into();
    let dialog: Widget<Change> = HBox::new(vec![back, drawn.dialog]).into();
    let mut shown = EditVisualization::new(dialog, BTreeMap::new())
        .with_inspector(drawn.inspector)
        .with_menu(drawn.menu)
        .on_board(board);
    shown.implied = drawn.implied;
    shown
}
