//! The sheet templates, worked on where a drawing is: what new
//! drawings start from. The template is drawn as it will look: its
//! views are dragged to where they stand, and its title block is a
//! table whose borders are dragged and whose cells are split and
//! merged; what a cell says is chosen in the panel at the side.
//!
//! The templates are not the drawing's but the workspace's: what all
//! drawings share ([`workpiece_core::Edit::shared`]).

use std::collections::BTreeMap;
use std::rc::Rc;

use workpiece_core::handles::{
    Board, CanvasEvent, CanvasEventKind, CanvasShape, CanvasView, Ink, Tone,
};
use workpiece_core::math::Point2;
use workpiece_core::widgets::{
    Button, Choice, Group, HBox, Label, Mood, NumericInput, TextInput, ToolButton, VBox, Widget,
};
use workpiece_core::{Edit, EditContext, EditVisualization, Hotkey, Key};

use super::events::fresh;
use super::{Bench, Change, DrawingState};
use crate::sheet::{Beside, Format, Projection, SheetView, Side, ViewKind};
use crate::template::{BUILT_IN, Cell, Content};
use crate::{Template, Templates};

/// What of a template is selected in its picture.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Picked {
    /// Nothing: the template itself.
    #[default]
    Nothing,
    /// A view, by its place among the template's.
    View(usize),
    /// A cell of the title block, by its place in it.
    Cell(usize),
}

/// What is dragged on a template's picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Dragged {
    /// The view `n`, from where the pointer was, the view having stood
    /// at `at`.
    View {
        n: usize,
        from: Point2,
        at: [f64; 2],
    },
    /// The border of the title block's cells across `axis` that is at
    /// `at` now.
    Border { axis: usize, at: f64 },
}

/// The state of the templates' workbench: which template shows, and
/// what of it is selected and dragged.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TemplatesState {
    /// Which template shows.
    pub selected: usize,
    /// What of it is selected.
    pub picked: Picked,
    pub(crate) drag: Option<Dragged>,
    /// The border under the pointer: its axis and where it is.
    pub(crate) hovered: Option<(usize, f64)>,
}

/// The margin between a sheet's edge and its frame, in millimetres.
const MARGIN: f64 = 10.0;
/// The size a view is drawn at in the picture (what it will take up
/// depends on the part), in millimetres.
const VIEW: [f64; 2] = [64.0, 46.0];
/// How far a projected view is drawn from what it is projected from.
const APART: f64 = 78.0;
/// The least a cell is wide or high.
const LEAST: f64 = 3.0;

/// What a view of a template is of, as it is called.
fn kind_label(view: &SheetView) -> String {
    match &view.kind {
        ViewKind::Base { side } => side.label().to_owned(),
        ViewKind::Named { view } => format!("Camera view {view}"),
        ViewKind::Projected { of, beside } => format!("{beside:?} of {of}"),
        _ => "—".to_owned(),
    }
}

/// The width and height of a title block: as far as its cells reach.
fn block_size(block: &[Cell]) -> [f64; 2] {
    block.iter().fold([0.0, 0.0], |m, c| {
        [m[0].max(c.at[0] + c.size[0]), m[1].max(c.at[1] + c.size[1])]
    })
}

/// The lower left corner of the title block of `template` on its sheet.
fn block_at(template: &Template) -> Point2 {
    let [w, _] = template.size();
    let [bw, _] = block_size(&template.block);
    Point2::new(w - MARGIN - bw, MARGIN)
}

/// Where view `n` of `template` is drawn: a projected one beside what
/// it is projected from.
fn view_at(template: &Template, n: usize, depth: usize) -> [f64; 2] {
    let view = &template.views[n];
    let ViewKind::Projected { of, beside } = &view.kind else {
        return view.at;
    };
    let from = template.views.iter().position(|v| v.id == *of);
    let Some(from) = from.filter(|_| depth < 8) else {
        return view.at;
    };
    let [x, y] = view_at(template, from, depth + 1);
    match beside {
        Beside::Right => [x + APART, y],
        Beside::Left => [x - APART, y],
        Beside::Above => [x, y + APART * 0.8],
        Beside::Below => [x, y - APART * 0.8],
    }
}

/// Every edge of the cells of `block` at `old` (across x, or across y)
/// moved to `new`, as far as that leaves every cell its least size.
/// Where the border is afterwards.
fn move_border(block: &mut [Cell], axis: usize, old: f64, new: f64) -> f64 {
    let same = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    for c in block.iter() {
        let (start, end) = (c.at[axis], c.at[axis] + c.size[axis]);
        if same(end, old) {
            lo = lo.max(start + LEAST);
        }
        if same(start, old) {
            hi = hi.min(end - LEAST);
        }
    }
    if lo > hi {
        return old;
    }
    let new = new.clamp(lo, hi);
    for c in block.iter_mut() {
        let (start, end) = (c.at[axis], c.at[axis] + c.size[axis]);
        if same(end, old) {
            c.size[axis] = new - start;
        } else if same(start, old) {
            c.at[axis] = new;
            c.size[axis] = end - new;
        }
    }
    new
}

/// The cell beside cell `n` of `block` towards `way` (0 right, 1 left,
/// 2 up, 3 down) that makes one rectangle with it.
fn neighbour(block: &[Cell], n: usize, way: usize) -> Option<usize> {
    let same = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let c = &block[n];
    let (along, across) = if way < 2 { (0, 1) } else { (1, 0) };
    block.iter().position(|o| {
        let lined = same(o.at[across], c.at[across]) && same(o.size[across], c.size[across]);
        let touches = if way.is_multiple_of(2) {
            same(o.at[along], c.at[along] + c.size[along])
        } else {
            same(o.at[along] + o.size[along], c.at[along])
        };
        lined && touches
    })
}

/// A name no view of `template` has yet.
fn fresh_view(template: &Template) -> String {
    (1..)
        .map(|n| format!("view{n}"))
        .find(|id| template.views.iter().all(|v| v.id != *id))
        .unwrap_or_default()
}

/// The box a view at `at` is drawn as.
fn view_box(at: [f64; 2]) -> [Point2; 2] {
    let (centre, half) = (Point2::from_array(at), Point2::from_array(VIEW) / 2.0);
    [centre - half, centre + half]
}

fn within(p: Point2, [lo, hi]: [Point2; 2]) -> bool {
    p.x >= lo.x && p.x <= hi.x && p.y >= lo.y && p.y <= hi.y
}

fn rect(lo: Point2, hi: Point2) -> Vec<Point2> {
    vec![lo, Point2::new(hi.x, lo.y), hi, Point2::new(lo.x, hi.y), lo]
}

fn stroke(points: Vec<Point2>, width: f64) -> Ink {
    Ink::Stroke {
        points,
        width,
        dashes: Vec::new(),
        preview: false,
    }
}

/// A line of text of the picture, no wider than `room`; `of_part` for
/// what stands for something the part says.
fn text(
    at: Point2,
    text: impl Into<String>,
    height: f64,
    anchor: [f64; 2],
    room: f64,
    of_part: bool,
) -> Ink {
    Ink::Text {
        at,
        text: text.into(),
        height,
        anchor,
        angle: 0.0,
        room,
        preview: of_part,
    }
}

/// The template as ink: its frame, its views as boxes that say what
/// they show, and its title block cell by cell.
fn ink(template: &Template) -> Vec<Ink> {
    let [w, h] = template.size();
    let mut out = vec![stroke(
        rect(Point2::splat(MARGIN), Point2::new(w - MARGIN, h - MARGIN)),
        0.7,
    )];
    for n in 0..template.views.len() {
        let at = view_at(template, n, 0);
        let [lo, hi] = view_box(at);
        if let ViewKind::Projected { of, .. } = &template.views[n].kind
            && let Some(from) = template.views.iter().position(|v| v.id == *of)
        {
            let from = Point2::from_array(view_at(template, from, 0));
            out.push(Ink::Stroke {
                points: vec![from, Point2::from_array(at)],
                width: 0.25,
                dashes: vec![4.0, 2.0],
                preview: false,
            });
        }
        out.push(stroke(rect(lo, hi), 0.35));
        let middle = (lo + hi) / 2.0;
        let view = &template.views[n];
        out.push(text(
            middle + Point2::new(0.0, 1.0),
            kind_label(view),
            3.5,
            [0.5, 0.0],
            VIEW[0] - 4.0,
            false,
        ));
        out.push(text(
            middle - Point2::new(0.0, 4.5),
            &view.id,
            2.5,
            [0.5, 0.0],
            VIEW[0] - 4.0,
            true,
        ));
    }
    let b = block_at(template);
    for cell in &template.block {
        let lo = b + Point2::from_array(cell.at);
        let hi = lo + Point2::from_array(cell.size);
        out.push(stroke(rect(lo, hi), 0.35));
        out.push(text(
            Point2::new(lo.x + 0.8, hi.y - 0.6),
            &cell.label,
            1.4,
            [0.0, 1.0],
            (cell.size[0] - 1.6).max(1.0),
            false,
        ));
        let (says, of_part) = match &cell.content {
            Content::Text(text) => (text.clone(), false),
            Content::Property(name) => (format!("‹{name}›"), true),
        };
        let letters = cell.height.min((cell.size[1] - 2.6).max(1.0));
        out.push(text(
            Point2::new(lo.x + 1.0, lo.y + 0.8),
            says,
            letters,
            [0.0, 0.0],
            (cell.size[0] - 2.0).max(1.0),
            of_part,
        ));
    }
    out
}

/// What of the template is at `p`: a border of the title block's cells
/// within `reach` first (its axis and where it is), then a view, then
/// a cell.
fn at(template: &Template, p: Point2, reach: f64) -> (Option<(usize, f64)>, Picked) {
    let b = block_at(template);
    let q = (p - b).to_array();
    for cell in &template.block {
        for (axis, far) in [(0, true), (0, false), (1, true), (1, false)] {
            let coord = cell.at[axis] + if far { cell.size[axis] } else { 0.0 };
            // (The block's own lower left corner stays.)
            if coord < 1e-6 {
                continue;
            }
            let other = 1 - axis;
            let along = q[other] >= cell.at[other] && q[other] <= cell.at[other] + cell.size[other];
            if along && (q[axis] - coord).abs() <= reach {
                return (Some((axis, coord)), Picked::Nothing);
            }
        }
    }
    for n in (0..template.views.len()).rev() {
        if within(p, view_box(view_at(template, n, 0))) {
            return (None, Picked::View(n));
        }
    }
    for (n, cell) in template.block.iter().enumerate() {
        let lo = b + Point2::from_array(cell.at);
        if within(p, [lo, lo + Point2::from_array(cell.size)]) {
            return (None, Picked::Cell(n));
        }
    }
    (None, Picked::Nothing)
}

/// Everything the templates' workbench is made from.
struct Shelf {
    bench: Rc<Bench>,
    state: TemplatesState,
    /// The properties a cell of a title block can say: those every
    /// drawing has, and the parts' own.
    properties: Vec<String>,
    /// The camera views the part has: what a view of a template can be
    /// of, besides the sides.
    cameras: Vec<String>,
}

impl Shelf {
    fn templates(&self) -> &[Template] {
        &self.bench.templates.templates
    }

    fn template(&self) -> Option<&Template> {
        self.templates().get(self.state.selected)
    }

    /// The edit to the state `next` of the templates' workbench.
    fn state(&self, next: TemplatesState) -> Change {
        Edit::state(DrawingState {
            templates: Some(next),
            ..self.bench.state.clone()
        })
    }

    /// The edit that makes the templates `templates`, and the state of
    /// their workbench `next`.
    fn set(&self, templates: Vec<Template>, next: TemplatesState) -> Change {
        let shared = serde_json::to_value(Templates { templates }).ok();
        Change {
            shared,
            ..self.state(next)
        }
    }

    /// The edit that does `apply` to the template that shows (and to
    /// the state of the workbench).
    fn change(&self, apply: impl FnOnce(&mut Template, &mut TemplatesState)) -> Change {
        let mut templates = self.templates().to_vec();
        let mut next = self.state.clone();
        if let Some(template) = templates.get_mut(self.state.selected) {
            apply(template, &mut next);
        }
        if templates == self.templates() {
            return self.state(next);
        }
        self.set(templates, next)
    }
}

/// What entering `v` in a field makes of the template that shows.
fn put<V: 'static>(
    shelf: &Rc<Shelf>,
    apply: impl Fn(&mut Template, &mut TemplatesState, V) + 'static,
) -> impl Fn(V) -> Change + 'static {
    let shelf = shelf.clone();
    move |v| shelf.change(|template, state| apply(template, state, v))
}

fn button(
    shelf: &Rc<Shelf>,
    label: &str,
    apply: impl Fn(&mut Template, &mut TemplatesState) + 'static,
) -> Widget<Change> {
    let set = put(shelf, move |template, state, (): ()| apply(template, state));
    Button::new(label, move || set(())).into()
}

fn said(label: &str, text: impl Into<String>) -> Widget<Change> {
    Label::new(label, text, Mood::Plain).into()
}

fn choice(
    shelf: &Rc<Shelf>,
    label: &str,
    options: Vec<String>,
    selected: usize,
    apply: impl Fn(&mut Template, usize) + 'static,
) -> Widget<Change> {
    let set = put(shelf, move |template, _, k: usize| apply(template, k));
    Choice::new(label, options, selected, set)
        .drop_down()
        .into()
}

/// What the pointer's `event` on the template's picture changes.
fn handle(shelf: &Shelf, event: CanvasEvent) -> Option<Change> {
    let template = shelf.template()?;
    let p = event.at;
    let reach = 4.0 * event.view.pixel;
    let mut next = shelf.state.clone();
    match event.kind {
        CanvasEventKind::Hover => {
            next.drag = None;
            next.hovered = at(template, p, reach).0;
        }
        CanvasEventKind::Click | CanvasEventKind::Press => {
            let (border, picked) = at(template, p, reach);
            match border {
                Some((axis, at)) if event.kind == CanvasEventKind::Press => {
                    next.drag = Some(Dragged::Border { axis, at });
                }
                Some(_) => {}
                None => {
                    next.picked = picked;
                    // (A projected view keeps in line with the view it
                    // is projected from: that one is dragged.)
                    next.drag = match picked {
                        Picked::View(n)
                            if event.kind == CanvasEventKind::Press
                                && !matches!(
                                    template.views[n].kind,
                                    ViewKind::Projected { .. }
                                ) =>
                        {
                            Some(Dragged::View {
                                n,
                                from: p,
                                at: template.views[n].at,
                            })
                        }
                        _ => None,
                    };
                }
            }
        }
        CanvasEventKind::Drag | CanvasEventKind::Release => {
            let done = event.kind == CanvasEventKind::Release;
            let drag = next.drag?;
            let [w, h] = template.size();
            let b = block_at(template);
            return Some(shelf.change(|template, state| {
                match drag {
                    Dragged::View { n, from, at } => {
                        if let Some(view) = template.views.get_mut(n) {
                            let to = Point2::from_array(at) + (p - from);
                            view.at = [
                                to.x.clamp(MARGIN, w - MARGIN),
                                to.y.clamp(MARGIN, h - MARGIN),
                            ];
                        }
                    }
                    Dragged::Border { axis, at } => {
                        // (To half millimetres.)
                        let to = (((p - b).to_array()[axis]) * 2.0).round() / 2.0;
                        let now = move_border(&mut template.block, axis, at, to);
                        state.drag = Some(Dragged::Border { axis, at: now });
                        state.hovered = Some((axis, now));
                    }
                }
                if done {
                    state.drag = None;
                }
            }));
        }
        CanvasEventKind::DoubleClick | CanvasEventKind::Next => {}
    }
    (next != shelf.state).then(|| shelf.state(next))
}

/// What is drawn over the template's picture: what is selected, and
/// the border under the pointer.
fn overlay(shelf: &Shelf, _: &CanvasView) -> Vec<CanvasShape> {
    let Some(template) = shelf.template() else {
        return Vec::new();
    };
    let b = block_at(template);
    let boxed = |[lo, hi]: [Point2; 2]| CanvasShape::Polyline {
        points: rect(lo, hi),
        tone: Tone::Selected,
        width: 2.0,
        dashed: false,
    };
    let mut out = Vec::new();
    match shelf.state.picked {
        Picked::View(n) if n < template.views.len() => {
            out.push(boxed(view_box(view_at(template, n, 0))));
        }
        Picked::Cell(n) => {
            if let Some(cell) = template.block.get(n) {
                let lo = b + Point2::from_array(cell.at);
                out.push(boxed([lo, lo + Point2::from_array(cell.size)]));
            }
        }
        _ => {}
    }
    if let Some((axis, at)) = shelf.state.hovered {
        // (Every cell edge on the border goes with it.)
        for cell in &template.block {
            for far in [false, true] {
                let coord = cell.at[axis] + if far { cell.size[axis] } else { 0.0 };
                if (coord - at).abs() > 1e-6 {
                    continue;
                }
                let lo = Point2::from_array(cell.at);
                let (a, c) = if axis == 0 {
                    (
                        Point2::new(coord, lo.y),
                        Point2::new(coord, lo.y + cell.size[1]),
                    )
                } else {
                    (
                        Point2::new(lo.x, coord),
                        Point2::new(lo.x + cell.size[0], coord),
                    )
                };
                out.push(CanvasShape::Polyline {
                    points: vec![b + a, b + c],
                    tone: Tone::Hover,
                    width: 2.5,
                    dashed: false,
                });
            }
        }
    }
    out
}

/// The tools of the templates' workbench: which template shows, and
/// templates added, copied and removed.
fn ribbon(shelf: &Rc<Shelf>) -> Widget<Change> {
    let on = shelf.clone();
    let back = ToolButton::new(
        "sheet-back",
        "Sheet",
        Hotkey::named(Key::Escape),
        move || {
            Edit::state(DrawingState {
                templates: None,
                ..on.bench.state.clone()
            })
        },
    )
    .with_hint("Back to the drawing's sheet")
    .large();
    let names: Vec<String> = shelf.templates().iter().map(|t| t.name.clone()).collect();
    let on = shelf.clone();
    let which = Choice::new("Template", names, shelf.state.selected, move |k| {
        on.state(TemplatesState {
            selected: k,
            ..TemplatesState::default()
        })
    })
    .drop_down();
    let on = shelf.clone();
    let add = ToolButton::new("templates", "New", Hotkey::key('N'), move || {
        let mut templates = on.templates().to_vec();
        let name = Templates {
            templates: templates.clone(),
        }
        .fresh_name();
        templates.push(Template::three_views(&name, Format::A3, false));
        let selected = templates.len() - 1;
        on.set(
            templates,
            TemplatesState {
                selected,
                ..TemplatesState::default()
            },
        )
    })
    .with_hint("A new template");
    let on = shelf.clone();
    let copy = ToolButton::new("drawing", "Copy", Hotkey::key('C'), move || {
        let mut templates = on.templates().to_vec();
        let Some(mut copy) = on.template().cloned() else {
            return on.state(on.state.clone());
        };
        copy.name = (2..)
            .map(|n| format!("{} {n}", copy.name))
            .find(|name| templates.iter().all(|t| t.name != *name))
            .unwrap_or_default();
        templates.push(copy);
        let selected = templates.len() - 1;
        on.set(
            templates,
            TemplatesState {
                selected,
                ..TemplatesState::default()
            },
        )
    })
    .with_hint("Another like the one that shows");
    let on = shelf.clone();
    let mut remove = ToolButton::new("delete", "Remove", Hotkey::named(Key::Delete), move || {
        let mut templates = on.templates().to_vec();
        if on.state.selected < templates.len() {
            templates.remove(on.state.selected);
        }
        let selected = on.state.selected.min(templates.len().saturating_sub(1));
        on.set(
            templates,
            TemplatesState {
                selected,
                ..TemplatesState::default()
            },
        )
    })
    .with_hint("Take the template that shows away");
    if shelf.templates().len() <= 1 {
        remove = remove.disabled(Some("The last template stays".to_owned()));
    }
    HBox::new(vec![
        Group::new("", vec![back.into()]).into(),
        Group::new(
            "Templates",
            vec![which.into(), add.into(), copy.into(), remove.into()],
        )
        .into(),
    ])
    .into()
}

/// A view of the template, as views are when they are added.
fn view_of(id: String, kind: ViewKind, at: [f64; 2]) -> SheetView {
    fresh(id, kind, at, None)
}

/// The panel at the side: the template itself, or what of it is
/// selected, to change.
fn panel(shelf: &Rc<Shelf>) -> Widget<Change> {
    let Some(template) = shelf.template() else {
        return VBox::new(vec![Label::new("", "Templates", Mood::Good).into()]).into();
    };
    let [w, h] = template.size();
    let mut out: Vec<Widget<Change>> = Vec::new();
    match shelf.state.picked {
        Picked::View(n) if n < template.views.len() => {
            let view = &template.views[n];
            out.push(Label::new("View", view.id.clone(), Mood::Good).into());
            let cameras = shelf.cameras.clone();
            let options: Vec<String> = Side::ALL
                .iter()
                .map(|s| s.label().to_owned())
                .chain(cameras.iter().map(|name| format!("Camera view {name}")))
                .collect();
            let now = match &view.kind {
                ViewKind::Base { side } => Side::ALL.iter().position(|s| s == side),
                ViewKind::Named { view } => cameras
                    .iter()
                    .position(|c| c == view)
                    .map(|k| k + Side::ALL.len()),
                _ => None,
            };
            match &view.kind {
                ViewKind::Projected { of, .. } => {
                    out.push(said(
                        "",
                        format!("Projected from {of}: it keeps in line with it."),
                    ));
                }
                _ => {
                    out.push(choice(
                        shelf,
                        "Shows",
                        options,
                        now.unwrap_or(0),
                        move |template, k| {
                            if let Some(view) = template.views.get_mut(n) {
                                view.kind = match Side::ALL.get(k) {
                                    Some(side) => ViewKind::Base { side: *side },
                                    None => match cameras.get(k - Side::ALL.len()) {
                                        Some(name) => ViewKind::Named { view: name.clone() },
                                        None => return,
                                    },
                                };
                            }
                        },
                    ));
                    for (axis, label, most) in [(0, "At: across", w), (1, "At: up", h)] {
                        let set = put(shelf, move |template, _, v: f64| {
                            if let Some(view) = template.views.get_mut(n) {
                                view.at[axis] = v.clamp(0.0, most);
                            }
                        });
                        out.push(NumericInput::new(label, view.at[axis].round(), set).into());
                    }
                }
            }
            // A view projected from it, on each side that has none yet.
            let own = view.id.clone();
            for beside in [Beside::Left, Beside::Right, Beside::Above, Beside::Below] {
                let there = template.views.iter().any(|v| {
                    matches!(&v.kind, ViewKind::Projected { of, beside: b } if *of == own && *b == beside)
                });
                if there {
                    continue;
                }
                let of = own.clone();
                let label = format!("Add a view projected {beside:?} of it");
                out.push(button(shelf, &label, move |template, _| {
                    let Some(at) = template.views.get(n).map(|v| v.at) else {
                        return;
                    };
                    let kind = ViewKind::Projected {
                        of: of.clone(),
                        beside,
                    };
                    template.views.push(view_of(fresh_view(template), kind, at));
                }));
            }
            out.push(button(shelf, "Remove this view", move |template, state| {
                if n >= template.views.len() {
                    return;
                }
                let id = template.views.remove(n).id;
                // (What was projected from it goes with it.)
                template
                    .views
                    .retain(|v| !matches!(&v.kind, ViewKind::Projected { of, .. } if *of == id));
                state.picked = Picked::Nothing;
            }));
        }
        Picked::Cell(n) if n < template.block.len() => {
            let cell = &template.block[n];
            out.push(Label::new("Cell", cell.label.clone(), Mood::Good).into());
            let set = put(shelf, move |template, _, label: String| {
                if let Some(cell) = template.block.get_mut(n) {
                    cell.label = label;
                }
            });
            out.push(TextInput::new("Label", &cell.label, set).into());
            // What it says: text of its own, or what the part says of
            // itself.
            let properties = shelf.properties.clone();
            let options: Vec<String> = std::iter::once("Text".to_owned())
                .chain(properties.iter().map(|p| format!("‹{p}› of the part")))
                .collect();
            let now = match &cell.content {
                Content::Text(_) => 0,
                Content::Property(name) => properties
                    .iter()
                    .position(|p| p == name)
                    .map_or(0, |k| k + 1),
            };
            out.push(choice(shelf, "Says", options, now, move |template, k| {
                if let Some(cell) = template.block.get_mut(n) {
                    cell.content = match k.checked_sub(1).and_then(|k| properties.get(k)) {
                        Some(name) => Content::Property(name.clone()),
                        None => Content::Text(String::new()),
                    };
                }
            }));
            if let Content::Text(says) = &cell.content {
                let set = put(shelf, move |template, _, typed: String| {
                    if let Some(Content::Text(text)) =
                        template.block.get_mut(n).map(|c| &mut c.content)
                    {
                        *text = typed;
                    }
                });
                out.push(TextInput::new("Text", says, set).into());
            }
            let set = put(shelf, move |template, _, high: f64| {
                if let Some(cell) = template.block.get_mut(n)
                    && high > 0.0
                {
                    cell.height = high;
                }
            });
            out.push(NumericInput::new("Letters (mm high)", cell.height, set).into());
            for (axis, label) in [(0, "Width"), (1, "Height")] {
                let set = put(shelf, move |template, _, v: f64| {
                    if let Some(cell) = template.block.get_mut(n)
                        && v >= LEAST
                    {
                        cell.size[axis] = v;
                    }
                });
                out.push(NumericInput::new(label, cell.size[axis], set).into());
            }
            for (axis, label) in [(0, "Split it left | right"), (1, "Split it top / bottom")] {
                if cell.size[axis] < 2.0 * LEAST {
                    continue;
                }
                out.push(button(shelf, label, move |template, _| {
                    let Some(cell) = template.block.get(n).cloned() else {
                        return;
                    };
                    let whole = cell.size[axis];
                    let half = whole.round() / 2.0;
                    let mut other = cell;
                    other.label = "Cell".to_owned();
                    other.content = Content::Text(String::new());
                    if axis == 0 {
                        // The cell keeps the left; the new one is right
                        // of it.
                        template.block[n].size[0] = half;
                        other.at[0] += half;
                        other.size[0] = whole - half;
                    } else {
                        // The cell keeps the top; the new one is below
                        // it.
                        other.size[1] = whole - half;
                        template.block[n].at[1] += whole - half;
                        template.block[n].size[1] = half;
                    }
                    template.block.push(other);
                }));
            }
            for (way, label) in ["right of it", "left of it", "above", "below"]
                .into_iter()
                .enumerate()
            {
                if neighbour(&template.block, n, way).is_none() {
                    continue;
                }
                let label = format!("Merge it with the cell {label}");
                out.push(button(shelf, &label, move |template, state| {
                    if n >= template.block.len() {
                        return;
                    }
                    let Some(with) = neighbour(&template.block, n, way) else {
                        return;
                    };
                    let other = template.block[with].clone();
                    let cell = &mut template.block[n];
                    let axis = if way < 2 { 0 } else { 1 };
                    cell.at[axis] = cell.at[axis].min(other.at[axis]);
                    cell.size[axis] += other.size[axis];
                    template.block.remove(with);
                    state.picked = Picked::Cell(if with < n { n - 1 } else { n });
                }));
            }
            out.push(button(shelf, "Remove this cell", move |template, state| {
                if n < template.block.len() {
                    template.block.remove(n);
                }
                state.picked = Picked::Nothing;
            }));
        }
        _ => {
            out.push(Label::new("Template", template.name.clone(), Mood::Good).into());
            let taken: Vec<String> = shelf.templates().iter().map(|t| t.name.clone()).collect();
            let set = put(shelf, move |template, _, name: String| {
                let name = name.trim();
                if !name.is_empty() && taken.iter().all(|t| t != name) {
                    template.name = name.to_owned();
                }
            });
            out.push(TextInput::new("Name", &template.name, set).into());
            out.push(choice(
                shelf,
                "Size",
                Format::ALL.iter().map(|f| f.label().to_owned()).collect(),
                Format::ALL
                    .iter()
                    .position(|f| *f == template.format)
                    .unwrap_or(0),
                |template, k| template.format = Format::ALL[k],
            ));
            out.push(choice(
                shelf,
                "Lies",
                vec!["Landscape".to_owned(), "Portrait".to_owned()],
                usize::from(template.upright),
                |template, k| template.upright = k == 1,
            ));
            out.push(choice(
                shelf,
                "Projection",
                vec!["First angle".to_owned(), "Third angle".to_owned()],
                usize::from(template.projection == Projection::ThirdAngle),
                |template, k| {
                    template.projection = match k {
                        0 => Projection::FirstAngle,
                        _ => Projection::ThirdAngle,
                    };
                },
            ));
            // How its dimensions stand: what dragging them snaps to.
            let set = put(shelf, |template, _, gap: f64| {
                template.spacing.gap = gap.clamp(0.0, 20.0);
            });
            out.push(NumericInput::new("Gap (mm)", template.spacing.gap, set).into());
            let set = put(shelf, |template, _, pitch: f64| {
                template.spacing.pitch = pitch.clamp(1.0, 50.0);
            });
            out.push(NumericInput::new("Pitch (mm)", template.spacing.pitch, set).into());
            out.push(button(shelf, "Add a view", move |template, state| {
                let kind = ViewKind::Base { side: Side::Front };
                let id = fresh_view(template);
                template.views.push(view_of(id, kind, [w * 0.5, h * 0.55]));
                state.picked = Picked::View(template.views.len() - 1);
            }));
            out.push(button(
                shelf,
                "Add a row to the title block",
                |template, state| {
                    let [bw, bh] = block_size(&template.block);
                    template.block.push(Cell {
                        at: [0.0, bh],
                        size: [bw.max(60.0), 9.0],
                        label: "Cell".to_owned(),
                        content: Content::Text(String::new()),
                        height: 3.5,
                    });
                    state.picked = Picked::Cell(template.block.len() - 1);
                },
            ));
            out.push(button(
                shelf,
                "The title block of ISO 7200 again",
                |template, state| {
                    template.block = crate::template::iso_block();
                    state.picked = Picked::Nothing;
                },
            ));
            out.push(said(
                "",
                "Drag a view to where it stands; click a cell of the title block to change it, drag a border between cells to move it",
            ));
        }
    }
    VBox::new(out).into()
}

/// The workbench of the sheet templates, in the state `state`: the
/// template that shows on the board, the templates in the ribbon, and
/// what is selected of it in the panel at the side.
pub(crate) fn visualize(
    bench: &Rc<Bench>,
    context: &EditContext<'_>,
    state: &TemplatesState,
) -> EditVisualization<Change> {
    let facts = &bench.subject.facts;
    let mut properties: Vec<String> = BUILT_IN.iter().map(|name| (*name).to_owned()).collect();
    for name in facts.properties.keys() {
        if !properties.contains(name) {
            properties.push(name.clone());
        }
    }
    let mut state = state.clone();
    state.selected = state
        .selected
        .min(bench.templates.templates.len().saturating_sub(1));
    let shelf = Rc::new(Shelf {
        bench: bench.clone(),
        state,
        properties,
        cameras: context.world.views.keys().cloned().collect(),
    });
    let (size, ink) = match shelf.template() {
        Some(template) => (template.size(), ink(template)),
        None => ([420.0, 297.0], Vec::new()),
    };
    let on = shelf.clone();
    let mut board = Board::new(size, Rc::new(ink), move |event| handle(&on, event));
    let on = shelf.clone();
    board.draw = Rc::new(move |view| overlay(&on, view));
    EditVisualization::new(ribbon(&shelf), BTreeMap::new())
        .with_inspector(Some(panel(&shelf)))
        .on_board(board)
}
