//! The tools of the workbench, in the ribbon: the views that are added,
//! the tools a click works, and what shows.

use std::rc::Rc;

use workpiece_core::math::Point2;
use workpiece_core::widgets::{Choice, Group, HBox, ToolButton, Widget};
use workpiece_core::{Edit, EditContext, Hotkey, Key};

use super::events::{clear_of, deleted, fresh};
use super::{Bench, Change, DrawingState, Selected, Tool};
use crate::sheet::{Beside, Side, ViewKind};

/// A list that opens under `caption`, of things to do: choosing the
/// `k`th does `act(k)` (which may be nothing to do, as for one that is
/// greyed).
fn menu(
    bench: &Rc<Bench>,
    caption: &str,
    items: Vec<String>,
    enabled: Option<String>,
    act: impl Fn(&Bench, usize) -> Option<Change> + 'static,
) -> Widget<Change> {
    let options: Vec<String> = std::iter::once(format!("{caption}…"))
        .chain(items)
        .collect();
    let on = bench.clone();
    let mut choice = Choice::new(caption, options, 0, move |k| {
        // (Its caption stands first: choosing it does nothing.)
        k.checked_sub(1)
            .and_then(|k| act(&on, k))
            .unwrap_or_else(|| Edit::state(on.state.clone()))
    })
    .drop_down();
    if let Some(why) = enabled {
        for k in 1..choice.options.len() {
            choice.enabled[k] = false;
            choice.reasons[k].clone_from(&why);
        }
    }
    choice.into()
}

/// The sheet of `bench` with the view `kind` added at `at`, the view
/// selected.
fn with_view(bench: &Bench, prefix: &str, kind: ViewKind, at: [f64; 2]) -> Option<Change> {
    let mut new = bench.sheet.clone();
    let id = new.fresh_view(prefix);
    new.views.push(fresh(id.clone(), kind, at, None));
    let next = DrawingState {
        selected: Some(Selected::View(id)),
        ..bench.state.clone()
    };
    bench.change(next, Some(new))
}

/// A tool that is in hand while `on`, and taken or put down by `to`.
fn tool(
    bench: &Rc<Bench>,
    icon: &'static str,
    label: &str,
    key: Hotkey,
    on: bool,
    to: impl Fn(&DrawingState) -> DrawingState + 'static,
) -> ToolButton<Change> {
    let bench = bench.clone();
    ToolButton::new(icon, label, key, move || Edit::state(to(&bench.state))).active(on)
}

/// The ribbon of the workbench.
pub(crate) fn ribbon(bench: &Rc<Bench>, context: &EditContext<'_>) -> Widget<Change> {
    let (laid, state) = (&bench.laid, &bench.state);
    let world = context.world;
    // A view of the model by itself, from a side.
    let sides = menu(
        bench,
        "View",
        Side::ALL.iter().map(|s| s.label().to_owned()).collect(),
        None,
        |bench, k| {
            let [w, h] = bench.sheet.size();
            let kind = ViewKind::Base { side: Side::ALL[k] };
            with_view(bench, "view", kind, [w * 0.5, h * 0.6])
        },
    );
    let mut views = vec![sides];
    // What the part itself says of how it is looked at and cut: its
    // camera views and its sections.
    let cameras: Vec<String> = world.views.keys().cloned().collect();
    let sections: Vec<String> = world.sections.keys().cloned().collect();
    if !cameras.is_empty() || !sections.is_empty() {
        let items = cameras
            .iter()
            .map(|name| format!("Camera view {name}"))
            .chain(sections.iter().map(|name| format!("Section {name}")))
            .collect();
        views.push(menu(bench, "Of the part", items, None, move |bench, k| {
            let [w, h] = bench.sheet.size();
            match cameras.get(k) {
                Some(name) => {
                    let kind = ViewKind::Named { view: name.clone() };
                    with_view(bench, "view", kind, [w * 0.5, h * 0.6])
                }
                None => {
                    // (Its cutting line shows in the selected view, if
                    // one is.)
                    let of = match &bench.state.selected {
                        Some(Selected::View(id)) => Some(id.clone()),
                        _ => None,
                    };
                    let kind = ViewKind::Section {
                        of,
                        section: sections.get(k - cameras.len())?.clone(),
                        letter: bench.sheet.fresh_letter(),
                        turn: 0.0,
                    };
                    with_view(bench, "section", kind, [w * 0.6, h * 0.5])
                }
            }
        }));
    }
    // A view projected from the selected one.
    let of = match &state.selected {
        Some(Selected::View(id)) => laid.views.iter().find(|v| v.id == *id && !v.detail),
        _ => None,
    };
    let none = of.is_none().then(|| "Select a view first".to_owned());
    let ways = ["To the right", "To the left", "Above", "Below"];
    let items = ways
        .iter()
        .map(|w| (*w).to_owned())
        .chain(["Auxiliary (at an angle)".to_owned()])
        .collect();
    views.push(menu(bench, "Projected", items, none, |bench, k| {
        let of = match &bench.state.selected {
            Some(Selected::View(id)) => bench.laid.views.iter().find(|v| v.id == *id && !v.detail),
            _ => None,
        }?;
        let reach = of.half.x.max(of.half.y) * 2.0 + 30.0;
        let (kind, step) = match k {
            0 => (Beside::Right, Point2::new(reach, 0.0)),
            1 => (Beside::Left, Point2::new(-reach, 0.0)),
            2 => (Beside::Above, Point2::new(0.0, reach)),
            3 => (Beside::Below, Point2::new(0.0, -reach)),
            // Seen along the sheet, askew: what lies at an angle in the
            // view is seen true.
            _ => {
                let step = Point2::new(1.0, 1.0).normalize() * reach;
                let kind = ViewKind::Auxiliary {
                    of: of.id.clone(),
                    angle: 225.0,
                };
                let at = clear_of(&bench.laid, of.anchor + step, of.half, step);
                return with_view(bench, "view", kind, at.to_array());
            }
        };
        let kind = ViewKind::Projected {
            of: of.id.clone(),
            beside: kind,
        };
        let at = clear_of(&bench.laid, of.anchor + step, of.half, step);
        with_view(bench, "view", kind, at.to_array())
    }));

    let select = tool(
        bench,
        "select",
        "Select",
        Hotkey::named(Key::Escape),
        state.tool == Tool::Select,
        |state| DrawingState {
            tool: Tool::Select,
            pointer: None,
            ..state.clone()
        },
    )
    .with_hint("Select what is on the sheet, and drag it where it should stand");
    let pick = |icon, label: &str, key, this: Tool, hint: &str| {
        let on = std::mem::discriminant(&state.tool) == std::mem::discriminant(&this);
        tool(bench, icon, label, key, on, move |state| DrawingState {
            tool: if on { Tool::Select } else { this.clone() },
            pointer: None,
            ..state.clone()
        })
        .with_hint(hint)
    };
    let detail = pick(
        "sheet-detail",
        "Detail",
        Hotkey::key('D'),
        Tool::Detail,
        "Click in a view what to show larger",
    );
    let dimension = pick(
        "dimension",
        "Dimension",
        Hotkey::key('M'),
        Tool::Dimension(None),
        "A dimension of the sheet's own, as in a sketch: click what it is of — two points, a line, or a circle — then click beside it where it stands (beside two points: up and down; above or below: across; Shift: straight between them)",
    );
    let draw = tool(bench, "sketch", "Draw", Hotkey::key('S'), false, |state| DrawingState {
        by_hand: true,
        tool: Tool::Select,
        pointer: None,
        ..state.clone()
    })
    .with_hint("Draw on the sheet by hand with the tools of a sketch: lines, circles, arcs, splines, lettering, with their constraints and dimensions; they snap to the views");
    let gone = {
        let on = bench.clone();
        let mut button =
            ToolButton::new("delete", "Delete", Hotkey::named(Key::Delete), move || {
                deleted(&on).unwrap_or_else(|| Edit::state(on.state.clone()))
            })
            .with_hint("Take what is selected off the sheet");
        if !matches!(
            state.selected,
            Some(Selected::View(_) | Selected::Note { .. })
        ) {
            button = button.disabled(Some("Select a view or something on the sheet".to_owned()));
        }
        button
    };

    // (Centre lines and datum traces are offered whether or not a
    // dimension is missing.)
    let missing = laid.missing.len();
    let label = if state.show_missing {
        format!("Hide {missing} missing")
    } else if missing == 0 {
        "Show lines".to_owned()
    } else {
        format!("Show {missing} missing")
    };
    let show = tool(
        bench,
        "sheet-missing",
        &label,
        Hotkey::key('H'),
        state.show_missing,
        |state| DrawingState {
            show_missing: !state.show_missing,
            ..state.clone()
        },
    )
    .with_hint("What is said of the model — its dimensions, datums and tolerances — and is not on the sheet yet, and the centre lines, datum planes, axes and points each view could show, in blue as what they would be: in the selected view, or (with none selected) in every view that sees them. Click one to put it on the sheet (the right button goes on to the next under the pointer)");

    // Everything it says, laid out by itself.
    let laid_out = |all: bool| {
        let on = bench.clone();
        move || {
            let missing: &[String] = if all { &on.laid.missing } else { &[] };
            let new = crate::lay::arranged(
                &on.sheet,
                &on.subject.subject(),
                &crate::lay::kept(),
                missing,
            );
            let next = DrawingState {
                show_missing: on.state.show_missing && !all,
                ..on.state.clone()
            };
            on.change(next, Some(new))
                .unwrap_or_else(|| Edit::state(on.state.clone()))
        }
    };
    let nothing = |why: &str, is: bool| is.then(|| why.to_owned());
    let put_all = ToolButton::new(
        "sheet-dimension-all",
        "Dimension all",
        Hotkey::shift('B'),
        laid_out(true),
    )
    .with_hint("Put everything that is said of the model and is missing on the sheet, each where a view sees it true, and lay it all out")
    .disabled(nothing("Nothing is missing on the sheet", missing == 0));
    let arrange = ToolButton::new("sheet-arrange", "Arrange", Hotkey::key('J'), laid_out(false))
        .with_hint("Lay the dimensions out anew: off the outline, the smaller nearer to it, clear of each other and of the views")
        .disabled(nothing(
            "There is no dimension on the sheet",
            bench.sheet.notes.is_empty() && bench.sheet.own.is_empty(),
        ));

    // The sheet templates new drawings start from, worked on here.
    let templates = {
        let which = bench
            .templates
            .templates
            .iter()
            .position(|t| t.name == bench.sheet.template)
            .unwrap_or(0);
        tool(
            bench,
            "templates",
            "Templates",
            Hotkey::shift('T'),
            false,
            move |state| DrawingState {
                templates: Some(super::templates::TemplatesState {
                    selected: which,
                    ..Default::default()
                }),
                ..state.clone()
            },
        )
        .with_hint("The sheet templates new drawings start from: the sheet's size, its views, and how its title block looks")
    };

    HBox::new(vec![
        Group::new("Views", views).into(),
        Group::new(
            "Sheet",
            vec![
                select.large().into(),
                detail.into(),
                dimension.into(),
                draw.into(),
                gone.into(),
            ],
        )
        .into(),
        Group::new(
            "Dimensions",
            vec![show.large().into(), put_all.into(), arrange.into()],
        )
        .into(),
        Group::new("Templates", vec![templates.large().into()]).into(),
    ])
    .into()
}
