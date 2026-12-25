//! The panel of the workbench: what is selected on the sheet, to
//! change. With nothing selected the sheet itself; a view; something
//! that stands on the sheet; or the title block.

use std::rc::Rc;

use workpiece_core::widgets::{
    Button, Check, Choice, Label, Mood, NumericInput, TextInput, VBox, Widget,
};
use workpiece_core::{Edit, EditContext};

use super::{Bench, Change, DrawingState, Selected, Tool};
use crate::Sheet;
use crate::lay::{Placing, scale_text};
use crate::sheet::{
    Centres, Format, GENERAL_TOLERANCES, Half, HalfSide, LineOf, Projection, SCALES, Side, Style,
    Target, ViewKind,
};
use crate::template::{BUILT_IN, Content};

/// What entering `v` in a field makes of the sheet: the sheet with
/// `apply` done to it.
fn put<V: 'static>(
    bench: &Rc<Bench>,
    apply: impl Fn(&mut Sheet, V) + 'static,
) -> impl Fn(V) -> Change + 'static {
    let bench = bench.clone();
    move |v| {
        let mut new = bench.sheet.clone();
        apply(&mut new, v);
        bench.set(new)
    }
}

/// A line that says something.
fn said(label: &str, text: impl Into<String>) -> Widget<Change> {
    Label::new(label, text, Mood::Plain).into()
}

/// A drop-down list of `options`, the `selected` one chosen; choosing
/// the `k`th does `apply` to the sheet.
fn choice(
    bench: &Rc<Bench>,
    label: &str,
    options: Vec<String>,
    selected: usize,
    apply: impl Fn(&mut Sheet, usize) + 'static,
) -> Widget<Change> {
    Choice::new(label, options, selected, put(bench, apply))
        .drop_down()
        .into()
}

/// A selected view: what it shows, how it is drawn, at what scale.
fn of_view(bench: &Rc<Bench>, context: &EditContext<'_>, id: &str, out: &mut Vec<Widget<Change>>) {
    let (sheet, laid) = (&bench.sheet, &bench.laid);
    let Some(view) = sheet.view(id) else {
        return;
    };
    let id = id.to_owned();
    // (The view `id` of the sheet, to change.)
    fn at<'a>(sheet: &'a mut Sheet, id: &str) -> Option<&'a mut crate::sheet::SheetView> {
        sheet.views.iter_mut().find(|v| v.id == id)
    }
    // What it looks at the model from: a side, or a camera view of the
    // part.
    if matches!(view.kind, ViewKind::Base { .. } | ViewKind::Named { .. }) {
        let cameras: Vec<String> = context.world.views.keys().cloned().collect();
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
        let of = id.clone();
        out.push(choice(
            bench,
            "Shows",
            options,
            now.unwrap_or(0),
            move |sheet, k| {
                if let Some(view) = at(sheet, &of) {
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
    }
    let of = id.clone();
    out.push(choice(
        bench,
        "Lines",
        Style::ALL.iter().map(|s| s.label().to_owned()).collect(),
        Style::ALL
            .iter()
            .position(|s| *s == view.style)
            .unwrap_or(0),
        move |sheet, k| {
            if let Some(view) = at(sheet, &of) {
                view.style = Style::ALL[k];
            }
        },
    ));
    let own = matches!(
        view.kind,
        ViewKind::Base { .. }
            | ViewKind::Named { .. }
            | ViewKind::Detail { .. }
            | ViewKind::Section { .. }
    );
    if own {
        // (A section of a view is drawn at that view's scale where it
        // has none of its own.)
        let none = match &view.kind {
            ViewKind::Section { of: Some(_), .. } => "As the view it is of",
            _ => "The sheet's scale",
        };
        let options: Vec<String> = std::iter::once(none.to_owned())
            .chain(SCALES.iter().map(|s| scale_text(*s)))
            .chain(["Custom…".to_owned()])
            .collect();
        let custom = view.scale.filter(|s| !SCALES.contains(s));
        let now = match view.scale {
            None => 0,
            Some(scale) => SCALES
                .iter()
                .position(|s| *s == scale)
                .map_or(SCALES.len() + 1, |k| k + 1),
        };
        let of = id.clone();
        out.push(choice(bench, "Scale", options, now, move |sheet, k| {
            if let Some(view) = at(sheet, &of) {
                view.scale = match k {
                    0 => None,
                    k if k <= SCALES.len() => Some(SCALES[k - 1]),
                    // (One of its own: as two whole numbers.)
                    _ => Some(view.scale.filter(|s| !SCALES.contains(s)).unwrap_or([3, 1])),
                };
            }
        }));
        if let Some(scale) = custom {
            for (k, label) in ["Scale: drawn", "Scale: to real"].into_iter().enumerate() {
                let of = id.clone();
                let set = put(bench, move |sheet: &mut Sheet, n: i64| {
                    if let Some(scale) = at(sheet, &of).and_then(|v| v.scale.as_mut()) {
                        scale[k] = n.clamp(1, 1000) as u32;
                    }
                });
                out.push(NumericInput::integer(label, i64::from(scale[k]), set).into());
            }
        }
    }
    let letter_field = |out: &mut Vec<Widget<Change>>, letter: &str| {
        let of = id.clone();
        let set = put(bench, move |sheet: &mut Sheet, text: String| {
            if let Some(ViewKind::Detail { letter, .. } | ViewKind::Section { letter, .. }) =
                at(sheet, &of).map(|v| &mut v.kind)
            {
                *letter = text;
            }
        });
        out.push(TextInput::new("Letter", letter, set).into());
    };
    match &view.kind {
        ViewKind::Detail { radius, letter, .. } => {
            let of = id.clone();
            let set = put(bench, move |sheet: &mut Sheet, r: f64| {
                if let Some(ViewKind::Detail { radius, .. }) = at(sheet, &of).map(|v| &mut v.kind) {
                    *radius = r.clamp(1e-6, 1e9);
                }
            });
            out.push(NumericInput::new("Reach", *radius, set).into());
            letter_field(out, letter);
        }
        ViewKind::Section {
            section,
            letter,
            of: shown_in,
            ..
        } => {
            // The view its cutting line shows in: one that sees the cut
            // edge on.
            let able: Vec<String> = laid
                .views
                .iter()
                .find(|v| v.id == id)
                .map(|v| v.cut_shows_in.clone())
                .unwrap_or_default();
            let label_of = |v: &String| {
                laid.views
                    .iter()
                    .find(|l| l.id == *v)
                    .map_or(v.clone(), |l| format!("{} ({v})", l.label))
            };
            // (Picked on the sheet.)
            let picking = matches!(&bench.state.tool, Tool::CutIn(of) if *of == id);
            out.push(said(
                "Cutting line in",
                shown_in.as_ref().map_or("no view".to_owned(), label_of),
            ));
            if able.is_empty() {
                out.push(said("", "No view on the sheet sees the cut edge on"));
            } else {
                let (now, of) = (bench.clone(), id.clone());
                let text = if picking {
                    "Click a view, or beside them for none…"
                } else {
                    "Pick the view on the sheet"
                };
                let pick = move || {
                    Edit::state(DrawingState {
                        tool: if picking {
                            Tool::Select
                        } else {
                            Tool::CutIn(of.clone())
                        },
                        pointer: None,
                        ..now.state.clone()
                    })
                };
                out.push(Button::new(text, pick).into());
            }
            let sections: Vec<String> = context.world.sections.keys().cloned().collect();
            let now = sections.iter().position(|s| s == section).unwrap_or(0);
            let of = id.clone();
            let names = sections.clone();
            out.push(choice(bench, "Section", sections, now, move |sheet, k| {
                if let (Some(ViewKind::Section { section, .. }), Some(name)) =
                    (at(sheet, &of).map(|v| &mut v.kind), names.get(k))
                {
                    section.clone_from(name);
                }
            }));
            letter_field(out, letter);
            // A half section: one half of it cut, the other seen uncut
            // (or left out), divided by a centre line (ISO 128-3).
            let halves: Vec<Option<Half>> = std::iter::once(None)
                .chain([false, true].into_iter().flat_map(|only| {
                    HalfSide::ALL
                        .into_iter()
                        .map(move |cut| Some(Half { cut, only }))
                }))
                .collect();
            let options = halves
                .iter()
                .map(|half| match half {
                    None => "Whole".to_owned(),
                    Some(h) if h.only => format!("{} only", h.cut.label()),
                    Some(h) => format!("{} cut", h.cut.label()),
                })
                .collect();
            let now = halves.iter().position(|h| *h == view.half).unwrap_or(0);
            let of = id.clone();
            out.push(choice(bench, "Half", options, now, move |sheet, k| {
                if let Some(view) = at(sheet, &of) {
                    view.half = halves[k];
                }
            }));
        }
        ViewKind::Auxiliary { angle, .. } => {
            let of = id.clone();
            let set = put(bench, move |sheet: &mut Sheet, degrees: f64| {
                if let Some(ViewKind::Auxiliary { angle, .. }) = at(sheet, &of).map(|v| &mut v.kind)
                {
                    *angle = degrees;
                }
            });
            out.push(NumericInput::new("Looks along (°)", *angle, set).into());
        }
        _ => {}
    }
    let hint = match &view.kind {
        ViewKind::Detail { .. } => "Drag its middle or its circle in the view it is of",
        ViewKind::Section { .. } => {
            "Where it cuts, and which side it shows, are the part's: edit its Section step (or its sketch) to change them"
        }
        _ => "Drag it on the sheet; Delete takes it off",
    };
    out.push(said("", hint));
}

/// What is selected of what stands on the sheet, with its own fields:
/// words their text, height and leader; a line what it is of and how
/// far its ends run on; a balloon its item.
fn of_note(bench: &Rc<Bench>, index: usize, kind: &Placing, out: &mut Vec<Widget<Change>>) {
    let (sheet, laid) = (&bench.sheet, &bench.laid);
    match kind {
        Placing::Words => {
            let Some(words) = sheet.words.get(index) else {
                return;
            };
            let set = put(bench, move |sheet: &mut Sheet, text: String| {
                if let Some(words) = sheet.words.get_mut(index) {
                    words.text = text;
                }
            });
            out.push(TextInput::new("Text", &words.text, set).multiline().into());
            // (The heights of ISO 3098.)
            let heights = [2.5, 3.5, 5.0, 7.0, 10.0];
            out.push(choice(
                bench,
                "Height",
                heights.iter().map(|h| format!("{h} mm")).collect(),
                heights.iter().position(|h| *h == words.height).unwrap_or(1),
                move |sheet, k| {
                    if let Some(words) = sheet.words.get_mut(index) {
                        words.height = heights[k];
                    }
                },
            ));
            if let Some(dimension) = &words.dimension {
                out.push(said("Belongs to", dimension));
            }
            for (k, to) in words.to.iter().enumerate() {
                let to = match to {
                    Target::Model(p) => format!("({:.4}, {:.4}, {:.4})", p[0], p[1], p[2]),
                    Target::View(p) => format!("({:.4}, {:.4}) of the view", p[0], p[1]),
                };
                let gone = put(bench, move |sheet: &mut Sheet, (): ()| {
                    if let Some(words) = sheet.words.get_mut(index)
                        && k < words.to.len()
                    {
                        words.to.remove(k);
                    }
                });
                let label = format!("Take off the leader to {to}");
                out.push(Button::new(label, move || gone(())).into());
            }
            match &words.view {
                Some(view) => {
                    // A leader from the words to the view's middle: its
                    // end is dragged to what the words say something of
                    // (ISO 128-22: an arrowhead on an outline, a dot
                    // within a face).
                    let add = put(bench, move |sheet: &mut Sheet, (): ()| {
                        if let Some(words) = sheet.words.get_mut(index) {
                            words.to.push(Target::View([0.0, 0.0]));
                        }
                    });
                    out.push(Button::new("Add a leader", move || add(())).into());
                    out.push(said("Stands by", view));
                }
                None => {
                    out.push(said(
                        "Leaders",
                        "none: words on the sheet itself have no leader",
                    ));
                    out.push(said("Stands by", "the sheet"));
                }
            }
        }
        Placing::Line(of) => {
            let Some(line) = sheet.lines.get(index) else {
                return;
            };
            out.push(said("Of", of.label()));
            out.push(said(
                "Line type",
                match of {
                    LineOf::Datum(_) => {
                        "Long-dashed dotted narrow (ISO 128-2, 04.1): a datum's trace"
                    }
                    _ => "Long-dashed dotted narrow (ISO 128-2, 04.1): a centre line",
                },
            ));
            out.push(said(
                "In",
                line.view.as_deref().unwrap_or("every view that shows it"),
            ));
            for (k, name) in ["Runs on at its start", "Runs on at its end"]
                .into_iter()
                .enumerate()
            {
                let set = put(bench, move |sheet: &mut Sheet, by: f64| {
                    if let Some(line) = sheet.lines.get_mut(index) {
                        line.ends[k] = by;
                    }
                });
                out.push(NumericInput::new(name, line.ends[k], set).into());
            }
            let set = put(bench, move |sheet: &mut Sheet, shown: bool| {
                if let Some(line) = sheet.lines.get_mut(index) {
                    line.hidden = !shown;
                }
            });
            out.push(Check::new("Shown", !line.hidden, set).into());
            let set = put(bench, move |sheet: &mut Sheet, marks: bool| {
                if let Some(line) = sheet.lines.get_mut(index) {
                    line.symmetry = marks;
                }
            });
            out.push(
                Check::new("Symmetry marks", line.symmetry, set)
                    .with_hint(
                        "ISO 128-2: two short parallel lines across each end of a line of symmetry",
                    )
                    .into(),
            );
            let set = put(bench, move |sheet: &mut Sheet, words: String| {
                if let Some(line) = sheet.lines.get_mut(index) {
                    line.label = (!words.is_empty()).then_some(words);
                }
            });
            let words = line.label.clone().unwrap_or_default();
            out.push(TextInput::new("Words at its end", words, set).into());
        }
        Placing::Balloon(part) => {
            out.push(said("Part", part));
            match sheet.balloons.iter().position(|b| b.part == *part) {
                Some(k) => {
                    let back = put(bench, move |sheet: &mut Sheet, (): ()| {
                        if k < sheet.balloons.len() {
                            sheet.balloons.remove(k);
                        }
                    });
                    out.push(Button::new("Put it by itself", move || back(())).into());
                }
                None => out.push(said("Placed", "by itself")),
            }
        }
        Placing::Note | Placing::Own => {
            let note = laid
                .notes
                .iter()
                .find(|n| n.kind == *kind && n.index == index);
            if let Some(note) = note {
                out.push(said("In", &note.view));
            }
            // Where it points: kept where it was dragged (or where it
            // was when its text was), or as its text has it.
            let tipped = note.is_some_and(|n| !n.tips.is_empty());
            if *kind == Placing::Note
                && tipped
                && let Some(placed) = sheet.notes.get(index)
            {
                match placed.to {
                    Some(_) => {
                        let back = put(bench, move |sheet: &mut Sheet, (): ()| {
                            if let Some(note) = sheet.notes.get_mut(index) {
                                note.to = None;
                            }
                        });
                        out.push(Button::new("Point where its text is", move || back(())).into());
                    }
                    None => out.push(said("Points", "where its text is")),
                }
            }
        }
    }
    out.push(said(
        "",
        "Drag it to where it should stand; Delete takes it off the sheet",
    ));
}

/// The sheet itself: its size, its scale, what it is made like.
fn of_sheet(bench: &Rc<Bench>, context: &EditContext<'_>, out: &mut Vec<Widget<Change>>) {
    let sheet = &bench.sheet;
    out.push(choice(
        bench,
        "Size",
        Format::ALL.iter().map(|f| f.label().to_owned()).collect(),
        Format::ALL
            .iter()
            .position(|f| *f == sheet.format)
            .unwrap_or(0),
        |sheet, k| sheet.format = Format::ALL[k],
    ));
    out.push(choice(
        bench,
        "Lies",
        vec!["Landscape".to_owned(), "Portrait".to_owned()],
        usize::from(sheet.upright),
        |sheet, k| sheet.upright = k == 1,
    ));
    out.push(choice(
        bench,
        "Scale",
        SCALES.iter().map(|s| scale_text(*s)).collect(),
        SCALES.iter().position(|s| *s == sheet.scale).unwrap_or(0),
        |sheet, k| sheet.scale = SCALES[k],
    ));
    // (First angle is what ISO drawings use: the view from the left
    // stands to the right.)
    out.push(choice(
        bench,
        "Projection",
        vec!["First angle".to_owned(), "Third angle".to_owned()],
        usize::from(sheet.projection == Projection::ThirdAngle),
        |sheet, k| {
            sheet.projection = match k {
                0 => Projection::FirstAngle,
                _ => Projection::ThirdAngle,
            };
        },
    ));
    // What the title block says holds of every size it gives no
    // tolerance of: ISO 2768 for machined parts, ISO 8062-3 for
    // castings, or words of your own; empty for none.
    let general = sheet.general_tolerance.clone().unwrap_or_default();
    let set = put(bench, |sheet: &mut Sheet, text: String| {
        // (As typed: a space at its end is kept while more is typed.)
        sheet.general_tolerance = (!text.is_empty()).then_some(text);
    });
    out.push(TextInput::new("General tolerance", &general, set).into());
    let usual: Vec<String> = std::iter::once("One of the usual…".to_owned())
        .chain(GENERAL_TOLERANCES.iter().map(|s| (*s).to_owned()))
        .chain(["None".to_owned()])
        .collect();
    let now = GENERAL_TOLERANCES
        .iter()
        .position(|s| *s == general)
        .map_or(0, |k| k + 1);
    out.push(choice(bench, "", usual, now, |sheet, k| {
        match k.checked_sub(1).map(|k| GENERAL_TOLERANCES.get(k)) {
            Some(Some(said)) => sheet.general_tolerance = Some((*said).to_owned()),
            Some(None) => sheet.general_tolerance = None,
            None => {}
        }
    }));
    // How a tolerance class is written: Ø20 H7, or with its ISO 286
    // deviations after it in brackets, Ø20 H7 (+0,021/0).
    out.push(choice(
        bench,
        "Fits",
        vec!["Class only".to_owned(), "Class (deviations)".to_owned()],
        usize::from(sheet.numbers.fit_deviations),
        |sheet, k| sheet.numbers.fit_deviations = k == 1,
    ));
    // Which centre lines the sheet draws by itself; the others, and the
    // traces of datums, are put on from "Show missing".
    out.push(choice(
        bench,
        "Centre lines",
        Centres::ALL.iter().map(|c| c.label().to_owned()).collect(),
        Centres::ALL
            .iter()
            .position(|c| *c == sheet.centres)
            .unwrap_or(0),
        |sheet, k| sheet.centres = Centres::ALL[k],
    ));
    let set = put(bench, |sheet: &mut Sheet, on: bool| sheet.parts_list = on);
    out.push(
        Check::new("Parts list", sheet.parts_list, set)
            .with_hint("A parts list (ISO 7573) over the title block: of the parts placed in the model, each kind an item with its number, how many, its name and its material")
            .into(),
    );
    let set = put(bench, |sheet: &mut Sheet, on: bool| {
        sheet.auto_balloons = on
    });
    out.push(
        Check::new("Balloons", sheet.auto_balloons, set)
            .with_hint("A balloon (ISO 6433) for each item, put by itself in the first view that shows it; drag one to put it by hand")
            .into(),
    );
    // (The series of ISO 128-2, wide and narrow 2:1.)
    let widths = [0.25, 0.35, 0.5, 0.7, 1.0, 1.4];
    let wide = sheet.drafting.wide(sheet.format);
    out.push(choice(
        bench,
        "Line widths",
        widths
            .iter()
            .map(|w| format!("{w} / {}", w / 2.0))
            .collect(),
        widths.iter().position(|w| *w == wide).unwrap_or(2),
        move |sheet, k| sheet.drafting.wide = Some(widths[k]),
    ));
    let templates = bench.templates.templates.clone();
    if !templates.is_empty() {
        let options: Vec<String> = std::iter::once("—".to_owned())
            .chain(templates.iter().map(|t| t.name.clone()))
            .collect();
        let now = templates
            .iter()
            .position(|t| t.name == sheet.template)
            .map_or(0, |k| k + 1);
        let world = context.world.clone();
        let (unit, id) = (bench.subject.facts.unit, bench.id.clone());
        out.push(choice(bench, "Template", options, now, move |sheet, k| {
            let Some(template) = k.checked_sub(1).and_then(|k| templates.get(k)) else {
                return;
            };
            if sheet.views.is_empty() {
                // A sheet with nothing on it yet is laid out as the
                // template has it: its views too.
                *sheet = Sheet::of(&world, unit, &id, template);
                return;
            }
            // (Its sheet and its title block; the views stay.)
            sheet.template.clone_from(&template.name);
            sheet.format = template.format;
            sheet.upright = template.upright;
            sheet.projection = template.projection;
            sheet.block.clone_from(&template.block);
        }));
    }
    let hint = if sheet.views.is_empty() {
        "Choose a template to lay the sheet out by it, or add views from the ribbon"
    } else {
        "Click a view or the title block to change it"
    };
    out.push(said("", hint));
}

/// The title block: what each of its cells says.
fn of_block(bench: &Rc<Bench>, out: &mut Vec<Widget<Change>>) {
    let (sheet, laid) = (&bench.sheet, &bench.laid);
    if sheet.block.is_empty() {
        out.push(said(
            "",
            "The sheet has no title block: a sheet template gives it one",
        ));
    }
    for (index, cell) in sheet.block.iter().enumerate() {
        let value = laid.cells.get(index).map_or("", |c| c.value.as_str());
        match &cell.content {
            Content::Text(text) => {
                let set = put(bench, move |sheet: &mut Sheet, typed: String| {
                    if let Some(Content::Text(text)) =
                        sheet.block.get_mut(index).map(|c| &mut c.content)
                    {
                        *text = typed;
                    }
                });
                out.push(TextInput::new(&cell.label, text, set).into());
            }
            Content::Property(name) => {
                // (The sheet's or the part's own follow by themselves:
                // not said here.)
                let given =
                    BUILT_IN.contains(&name.as_str()) && !matches!(name.as_str(), "Name" | "Title");
                // What the part says of itself is the part's: every
                // sheet and table of the part says it.
                let says = {
                    let name = name.clone();
                    move |value: String| Change::says(name.clone(), value)
                };
                if given {
                    out.push(said(&cell.label, value));
                } else if let Some(of) = bench.subject.facts.choices.get(name) {
                    let (of, now) = (of.clone(), of.iter().position(|c| c == value).unwrap_or(0));
                    let options = of.clone();
                    out.push(
                        Choice::new(&cell.label, options, now, move |k| says(of[k].clone()))
                            .drop_down()
                            .into(),
                    );
                } else {
                    out.push(TextInput::new(&cell.label, value, says).into());
                }
            }
        }
    }
}

/// The panel: what is selected, with its fields.
pub(crate) fn panel(bench: &Rc<Bench>, context: &EditContext<'_>) -> Widget<Change> {
    let (sheet, laid, state) = (&bench.sheet, &bench.laid, &bench.state);
    // (What is gone from the sheet is not selected.)
    let selected = state.selected.clone().filter(|selected| match selected {
        Selected::View(id) => sheet.view(id).is_some(),
        _ => true,
    });
    let title = match &selected {
        Some(Selected::View(id)) => laid
            .views
            .iter()
            .find(|v| v.id == *id)
            .map_or(id.clone(), |v| v.label.clone()),
        Some(Selected::Block) => "Title block".to_owned(),
        Some(Selected::Note { index, kind }) => match kind {
            Placing::Note => sheet
                .notes
                .get(*index)
                .map_or("Dimension".to_owned(), |n| n.note.clone()),
            Placing::Own => "Sheet dimension".to_owned(),
            Placing::Words => match sheet.words.get(*index) {
                Some(w) if w.dimension.is_some() => "Words of a dimension".to_owned(),
                Some(w) if !w.to.is_empty() => "Words on a leader".to_owned(),
                _ => "Words".to_owned(),
            },
            Placing::Line(of) => match of {
                LineOf::Datum(_) => "Datum line".to_owned(),
                LineOf::Axis(_) => "Centre line".to_owned(),
                LineOf::Pitch(_) => "Pitch circle".to_owned(),
                LineOf::Path(_) => "Path".to_owned(),
            },
            Placing::Balloon(_) => "Balloon".to_owned(),
        },
        None => "Sheet".to_owned(),
    };
    let kind = match &selected {
        Some(Selected::View(_)) => "View",
        Some(Selected::Note {
            kind: Placing::Note,
            ..
        }) => "Dimension",
        Some(Selected::Note {
            kind: Placing::Words,
            ..
        }) => "Words",
        Some(Selected::Note {
            kind: Placing::Line(_),
            ..
        }) => "Line",
        Some(Selected::Block | Selected::Note { .. }) => "",
        None => "Format",
    };
    let mut out = vec![Label::new(kind, title, Mood::Good).into()];
    match &selected {
        Some(Selected::View(id)) => of_view(bench, context, id, &mut out),
        Some(Selected::Block) => of_block(bench, &mut out),
        Some(Selected::Note { index, kind }) => of_note(bench, *index, kind, &mut out),
        None => of_sheet(bench, context, &mut out),
    }
    VBox::new(out).into()
}
