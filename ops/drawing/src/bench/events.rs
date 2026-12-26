//! What the pointer does on the sheet: hovering finds what it would
//! pick, a click confirms it or works the tool in hand, a drag moves
//! what was pressed.

use workpiece_core::handles::{CanvasEvent, CanvasEventKind, CanvasView};
use workpiece_core::math::Point2;
use workpiece_ops_sketch::tools::{Snappable, Snapped};

use super::pick::{PickMode, SheetPick, Sheeted, candidates, describe};
use super::{Bench, Change, Drag, DrawingState, Grip, Picked, Selected, Tool};
use crate::Sheet;
use crate::lay::{Laid, LaidView, Placing};
use crate::sheet::{
    Balloon, OwnDimension, PlacedNote, SCALES, SheetLine, SheetView, Style, Target, ViewKind,
};

/// How many pixels near the sketcher snaps (its reach, as it has it).
const SNAP_PX: f64 = 8.0;

/// How many pixels near the pointer picks.
const REACH_PX: f64 = 9.0;

/// The point `p` of the sheet in the own coordinates of `view`.
pub(crate) fn own_of(view: &LaidView, p: Point2) -> Point2 {
    (p - view.anchor) / view.scale + view.origin
}

/// The point `p` of the own coordinates of `view` on the sheet.
pub(crate) fn sheet_of(view: &LaidView, p: Point2) -> Point2 {
    view.anchor + (p - view.origin) * view.scale
}

/// The view of `laid` called `id`.
pub(crate) fn laid_view<'a>(laid: &'a Laid, id: &str) -> Option<&'a LaidView> {
    laid.views.iter().find(|v| v.id == id)
}

/// How far `p` is from the line from `a` to `b`.
fn off_line(p: Point2, a: Point2, b: Point2) -> f64 {
    let d = b - a;
    let t = if d.length_squared() > 0.0 {
        ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a + d * t).distance(p)
}

/// The sheet as the sketcher's snapping sees it: `reach` is how near it
/// snaps, in millimetres of the sheet.
fn snap_view(reach: f64) -> CanvasView {
    CanvasView {
        pixel: reach / SNAP_PX,
        right: Point2::X,
        up: Point2::Y,
        middle: Point2::ZERO,
    }
}

/// `p` snapped as the sketcher snaps (its own code): to the ends of
/// the lines of the views (of the view `only`, if it is said) and the
/// middles of what is round in them, where two lines cross, the middle
/// of a line, onto a line or a circle, or level with `last` across or
/// up; `reach` is how near, in millimetres. Where it lands, and whether
/// that is on something of the model.
pub(crate) fn snap(
    laid: &Laid,
    p: Point2,
    reach: f64,
    only: Option<&str>,
    last: Option<Point2>,
    remembered: &[Point2],
) -> Snapped {
    let views = || {
        laid.views
            .iter()
            .filter(|v| !v.detail && only.is_none_or(|id| id == v.id))
    };
    // (Only what is near: the sketcher looks at every line it has.)
    let near = |a: Point2, b: Point2| off_line(p, a, b) <= reach * 3.0;
    let lines: Vec<(Point2, Point2)> = views()
        .flat_map(|v| v.lines.iter().copied())
        .filter(|(a, b)| near(*a, *b))
        .collect();
    let rounds: Vec<(Point2, f64)> = views()
        .flat_map(|v| v.rounds.iter().copied())
        .filter(|(c, r)| (c.distance(p) - r).abs() <= reach * 3.0 || c.distance(p) <= reach * 3.0)
        .collect();
    let points: Vec<Point2> = views()
        .flat_map(|v| v.snaps.iter().copied())
        .filter(|s| s.distance(p) <= reach * 3.0)
        .collect();
    Snappable::new(&lines, &rounds, &points).snap(p, &snap_view(reach), last, remembered)
}

/// The text of the note `index` (one of the sheet's own, with `own`)
/// moved to `at` (from its view's middle), snapped as the sheet's
/// spacing has it: along its dimension line to the line's middle and
/// ends, and its line's height to the stacking pitch off the outline
/// and off the other lengths of its view.
fn snap_text(
    laid: &Laid,
    index: usize,
    kind: &Placing,
    at: &mut [f64; 2],
    sheet: &Sheet,
    reach: f64,
) {
    let Some(note) = laid
        .notes
        .iter()
        .find(|n| n.preview.is_none() && n.kind == *kind && n.index == index)
    else {
        return;
    };
    let (Some(linear), Some(view)) = (note.linear, laid_view(laid, &note.view)) else {
        return;
    };
    let others: Vec<_> = laid
        .notes
        .iter()
        .filter(|n| n.preview.is_none() && n.view == note.view)
        .filter(|n| !(n.kind == *kind && n.index == index))
        .filter_map(|n| n.linear)
        .collect();
    let free = view.anchor + Point2::from_array(*at);
    let snapped = linear.text_at(free, sheet.spacing.pitch, &others, reach);
    *at = (snapped - view.anchor).to_array();
}

/// The middle and the reach of what the detail `view` shows, on the
/// sheet, to be dragged. (Where a section cuts is the part's: its
/// cutting line is not dragged on the sheet.)
pub(crate) fn anchors(laid: &Laid, view: &SheetView) -> Vec<(Grip, Point2)> {
    match &view.kind {
        ViewKind::Detail {
            of, centre, radius, ..
        } => {
            let Some(parent) = laid_view(laid, of) else {
                return Vec::new();
            };
            let middle = sheet_of(parent, Point2::from_array(*centre));
            let rim = middle - Point2::new(1.0, 1.0).normalize() * (radius * parent.scale);
            let id = || view.id.clone();
            vec![
                (Grip::Middle { view: id() }, middle),
                (Grip::Rim { view: id() }, rim),
            ]
        }
        _ => Vec::new(),
    }
}

/// What confirming `pick` selects.
fn selected_by(pick: &SheetPick, sheet: &Sheet) -> Option<Selected> {
    let note = |index: usize, kind: Placing| Some(Selected::Note { index, kind });
    match pick {
        SheetPick::Text { index, kind } | SheetPick::Note { index, kind } => {
            note(*index, kind.clone())
        }
        SheetPick::Start { index, .. } => note(*index, Placing::Note),
        SheetPick::Tip { index, kind, .. } => note(*index, kind.clone()),
        SheetPick::End { index, .. } => {
            note(*index, Placing::Line(sheet.lines.get(*index)?.of.clone()))
        }
        SheetPick::CutLine { view }
        | SheetPick::Middle { view }
        | SheetPick::Rim { view }
        | SheetPick::Circle { view }
        | SheetPick::Caption { view }
        | SheetPick::View { view } => Some(Selected::View(view.clone())),
        SheetPick::Cell { .. } => Some(Selected::Block),
        SheetPick::Missing { .. }
        | SheetPick::Point { .. }
        | SheetPick::Round { .. }
        | SheetPick::Edge { .. } => None,
    }
}

/// What a drag that starts on `pick` drags.
fn grip_of(pick: &SheetPick, sheet: &Sheet, laid: &Laid) -> Option<Grip> {
    Some(match pick {
        SheetPick::Text { index, kind } | SheetPick::Note { index, kind } => {
            Grip::Whole(Selected::Note {
                index: *index,
                kind: kind.clone(),
            })
        }
        SheetPick::Start { index, k } => Grip::Start {
            index: *index,
            k: *k,
        },
        SheetPick::Tip { index, kind, k } => Grip::Tip {
            index: *index,
            kind: kind.clone(),
            k: *k,
        },
        SheetPick::End { index, k } => Grip::End {
            index: *index,
            k: *k,
        },
        SheetPick::Middle { view } | SheetPick::Circle { view } => {
            Grip::Middle { view: view.clone() }
        }
        SheetPick::Rim { view } => Grip::Rim { view: view.clone() },
        SheetPick::Caption { view } => {
            let laid_view = laid_view(laid, view)?;
            let [lo, hi] = laid_view.caption?;
            let from = sheet
                .view(view)
                .and_then(|v| v.caption_at)
                .unwrap_or(((lo + hi) / 2.0 - laid_view.anchor).to_array());
            Grip::Caption {
                view: view.clone(),
                from,
            }
        }
        SheetPick::View { view } => Grip::Whole(Selected::View(view.clone())),
        _ => return None,
    })
}

/// A view of `kind` at `at`, as views are when they are added.
pub(crate) fn fresh(
    id: String,
    kind: ViewKind,
    at: [f64; 2],
    scale: Option<[u32; 2]>,
) -> SheetView {
    SheetView {
        id,
        kind,
        at,
        scale,
        style: Style::HiddenRemoved,
        bodies: Vec::new(),
        cut_only: false,
        half: None,
        section: None,
        caption_at: None,
    }
}

/// Where a new view about as large as `half` stands, starting at
/// `at` and going on by `step` until it is clear of the views there
/// are.
pub(crate) fn clear_of(laid: &Laid, mut at: Point2, half: Point2, step: Point2) -> Point2 {
    let step = step.normalize_or_zero() * 25.0;
    for _ in 0..40 {
        let taken = laid.views.iter().any(|v| {
            (at.x - v.centre.x).abs() < half.x + v.half.x + 12.0
                && (at.y - v.centre.y).abs() < half.y + v.half.y + 12.0
        });
        if !taken || step == Point2::ZERO {
            break;
        }
        at += step;
    }
    at
}

/// The scale twice `scale` or more that drawings use: what a detail is
/// drawn at.
fn enlarged(scale: [u32; 2]) -> [u32; 2] {
    let now = f64::from(scale[0]) / f64::from(scale[1]);
    SCALES
        .iter()
        .find(|s| f64::from(s[0]) / f64::from(s[1]) >= now * 2.0 - 1e-9)
        .copied()
        .unwrap_or([100, 1])
}

/// What is under the pointer at `at`, for the tool in hand: the
/// candidates of `state` are those, the one gone on to kept while the
/// pointer rests.
fn hover(bench: &Bench, state: &mut DrawingState, at: Point2, pixel: f64) {
    let (sheet, laid) = (&bench.sheet, &bench.laid);
    let mode = match &state.tool {
        Tool::Select => Some(PickMode::Select {
            missing: state.show_missing,
        }),
        Tool::Detail => Some(PickMode::Views),
        Tool::CutIn(section) => Some(PickMode::Seeing(section)),
        Tool::Dimension(picked) => {
            let ready = picked.as_ref().is_some_and(Picked::ready);
            (!ready).then(|| PickMode::Measure {
                only: picked.as_ref().map(|p| p.view.as_str()),
            })
        }
    };
    let list = match mode {
        Some(mode) => candidates(&Sheeted { sheet, laid }, mode, at, REACH_PX * pixel),
        None => Vec::new(),
    };
    state.hovering.update(Some(at), list, 3.0 * pixel);
    // (Where a dimension about to be placed would stand follows the
    // pointer.)
    state.pointer = match &state.tool {
        Tool::Dimension(Some(picked)) if picked.ready() => Some(at),
        _ => None,
    };
}

/// What is under the pointer, in words, with how manyth of how many it
/// is: said beside the pointer.
pub(crate) fn tip(bench: &Bench) -> Option<String> {
    let state = &bench.state;
    if state.drag.is_some() {
        return None;
    }
    let pick = state.hovering.current()?;
    let of = Sheeted {
        sheet: &bench.sheet,
        laid: &bench.laid,
    };
    let text = describe(&of, pick);
    let n = state.hovering.list.len();
    Some(match n > 1 {
        true => format!("{text}   {}/{n}", state.hovering.current + 1),
        false => text,
    })
}

/// The sheet with the note `note` of the model on it: in `view` (or,
/// with none, the first view that sees it true), its text at `at` from
/// the view's middle (or, with none, where it fits by itself). Fails
/// where it is on the sheet already or no such view sees it true.
pub fn with_note(
    sheet: &Sheet,
    subject: &super::Subjected,
    note: &str,
    view: Option<&str>,
    at: Option<[f64; 2]>,
) -> anyhow::Result<Sheet> {
    use anyhow::Context;
    let mut sheet = sheet.clone();
    anyhow::ensure!(
        !sheet.notes.iter().any(|n| n.note == note),
        "{note} is on the sheet already"
    );
    let (view, by_itself) =
        crate::lay::place(&sheet, &subject.subject(), &crate::lay::kept(), note, view)
            .with_context(|| format!("no view of the sheet sees {note} true"))?;
    sheet.notes.push(PlacedNote {
        note: note.to_owned(),
        view,
        at: at.unwrap_or(by_itself),
        decimals: None,
        starts: [None; 2],
        count: None,
        to: None,
    });
    Ok(sheet)
}

/// The sheet with the line of `of` on it in `view`; nothing where it
/// is there already.
fn with_line(bench: &Bench, view: &str, of: &crate::sheet::LineOf) -> Option<Sheet> {
    let mut sheet = bench.sheet.clone();
    let there = sheet
        .lines
        .iter()
        .any(|l| l.of == *of && l.view.as_ref().is_none_or(|v| v == view));
    if there {
        return None;
    }
    sheet.lines.push(SheetLine {
        view: Some(view.to_owned()),
        of: of.clone(),
        ends: [0.0; 2],
        hidden: false,
        gaps: Vec::new(),
        symmetry: false,
        label: None,
        label_at: None,
    });
    Some(sheet)
}

/// A click with the select tool: what is under the pointer is selected;
/// something that is missing is put on the sheet where it shows.
fn click_select(bench: &Bench, state: &mut DrawingState) -> Option<Sheet> {
    let laid = &bench.laid;
    match state.hovering.current().cloned() {
        Some(SheetPick::Missing { index }) => {
            let note = laid.notes.get(index)?;
            let (name, at) = note.preview.as_ref()?;
            match &note.kind {
                Placing::Line(of) => with_line(bench, &note.view, of),
                _ => with_note(
                    &bench.sheet,
                    &bench.subject,
                    name,
                    Some(&note.view),
                    Some(*at),
                )
                .ok(),
            }
        }
        Some(pick) => {
            state.selected = selected_by(&pick, &bench.sheet);
            None
        }
        None => {
            state.selected = None;
            None
        }
    }
}

/// A click that says where the cutting line of a section view shows: in
/// the view clicked, or, beside those that can show it, in none.
fn click_cut_in(bench: &Bench, state: &mut DrawingState) -> Option<Sheet> {
    let Tool::CutIn(section) = std::mem::take(&mut state.tool) else {
        return None;
    };
    let within = match state.hovering.current() {
        Some(SheetPick::View { view }) => Some(view.clone()),
        _ => None,
    };
    let mut new = bench.sheet.clone();
    let view = new.views.iter_mut().find(|v| v.id == section)?;
    if let ViewKind::Section { of, .. } = &mut view.kind {
        *of = within;
    }
    Some(new)
}

/// A click with the detail tool: a detail of the view clicked, about
/// where it is clicked.
fn click_detail(bench: &Bench, state: &mut DrawingState, p: Point2, reach: f64) -> Option<Sheet> {
    let laid = &bench.laid;
    let Some(SheetPick::View { view }) = state.hovering.current() else {
        return None;
    };
    let view = laid_view(laid, view).filter(|v| !v.detail)?;
    let at = snap(laid, p, reach, Some(&view.id), None, &[]).at;
    let mut new = bench.sheet.clone();
    let scale = enlarged(
        new.view(&view.id)
            .and_then(|v| v.scale)
            .unwrap_or(new.scale),
    );
    let kind = ViewKind::Detail {
        of: view.id.clone(),
        centre: own_of(view, at).to_array(),
        radius: (view.half.x.min(view.half.y) * 0.3).max(4.0) / view.scale,
        letter: new.fresh_letter(),
        letter_at: None,
    };
    let stands = clear_of(
        laid,
        view.centre + Point2::new(view.half.x * 2.0 + 40.0, -view.half.y - 30.0),
        Point2::splat(20.0),
        Point2::new(1.0, -0.4),
    );
    let id = new.fresh_view("detail");
    new.views
        .push(fresh(id.clone(), kind, stands.to_array(), Some(scale)));
    state.selected = Some(Selected::View(id));
    state.tool = Tool::Select;
    Some(new)
}

/// A click with the dimension tool, as a sketch's: on what it is of
/// adds to what is picked, beside what is picked places the dimension.
/// `straight` (Shift) measures straight between two points.
fn click_dimension(
    bench: &Bench,
    state: &mut DrawingState,
    p: Point2,
    straight: bool,
) -> Option<Sheet> {
    let laid = &bench.laid;
    let Tool::Dimension(picked) = state.tool.clone() else {
        return None;
    };
    let ready = picked.as_ref().is_some_and(Picked::ready);
    // What is under the pointer: a point first, then something round by
    // its outline, then a line (the current candidate).
    match (state.hovering.current().cloned(), picked) {
        (Some(SheetPick::Point { view, at }), picked) if !ready => {
            let view = laid_view(laid, &view)?;
            let mut picked = picked.unwrap_or_else(|| Picked {
                view: view.id.clone(),
                points: Vec::new(),
                round: false,
            });
            picked.points.push(own_of(view, at));
            state.tool = Tool::Dimension(Some(picked));
            None
        }
        (
            Some(SheetPick::Round {
                view,
                centre,
                radius,
            }),
            None,
        ) => {
            let view = laid_view(laid, &view)?;
            state.tool = Tool::Dimension(Some(Picked {
                view: view.id.clone(),
                points: vec![
                    own_of(view, centre),
                    own_of(view, centre + Point2::X * radius),
                ],
                round: true,
            }));
            None
        }
        (Some(SheetPick::Edge { view, ends }), None) => {
            let view = laid_view(laid, &view)?;
            state.tool = Tool::Dimension(Some(Picked {
                view: view.id.clone(),
                points: vec![own_of(view, ends[0]), own_of(view, ends[1])],
                round: false,
            }));
            None
        }
        // Beside what is picked: the dimension stands there. Where it
        // stands says what it measures: beside two points up and down,
        // above or below them across.
        (_, Some(picked)) if ready => {
            let view = laid_view(laid, &picked.view)?;
            let (a, b) = (
                sheet_of(view, picked.points[0]),
                sheet_of(view, picked.points[1]),
            );
            let (lo, hi) = (a.min(b), a.max(b));
            let beside = p.x < lo.x || p.x > hi.x;
            let above = p.y < lo.y || p.y > hi.y;
            let upright = if straight {
                None
            } else if beside && !above {
                Some(true)
            } else if above && !beside {
                Some(false)
            } else if (hi.y - lo.y).min(hi.x - lo.x) > 1e-6 {
                // (Off a corner of a line that lies askew: along it.)
                None
            } else {
                Some((hi.y - lo.y) > (hi.x - lo.x))
            };
            let mut new = bench.sheet.clone();
            new.own.push(OwnDimension {
                view: picked.view.clone(),
                from: picked.points[0].to_array(),
                to: picked.points[1].to_array(),
                upright,
                round: picked.round,
                at: (p - view.anchor).to_array(),
            });
            // (The tool stays in hand for the next.)
            state.tool = Tool::Dimension(None);
            state.pointer = None;
            Some(new)
        }
        _ => None,
    }
}

/// The sheet as the drag `drag` leaves it with the pointer at `p`.
///
/// A view comes to stand in line with another, or at whole millimetres,
/// unless `free`.
fn dragged(
    bench: &Bench,
    state: &mut DrawingState,
    drag: &Drag,
    (p, free): (Point2, bool),
    reach: f64,
) -> Sheet {
    let laid = &bench.laid;
    let by = (p - drag.from).to_array();
    let mut new = drag.sheet.clone();
    let moved = |at: &mut [f64; 2]| {
        at[0] += by[0];
        at[1] += by[1];
    };
    // (Where a detail's middle is dragged to snaps as where it was first
    // put did.)
    let parent_of = |id: &str| match &drag.sheet.view(id)?.kind {
        ViewKind::Detail { of, .. } => laid_view(laid, of),
        _ => None,
    };
    // (Where the note `index` of the kind `kind` points as it is drawn,
    // from its view's middle: what dragging its text keeps it pointing
    // at.)
    let pointing = |index: usize, kind: &Placing| {
        let n = laid
            .notes
            .iter()
            .find(|n| n.preview.is_none() && n.index == index && n.kind == *kind)?;
        let tip = n.tips.first()?;
        Some((*tip - laid_view(laid, &n.view)?.anchor).to_array())
    };
    match &drag.what {
        Grip::Whole(Selected::View(id)) => {
            let others: Vec<[f64; 2]> = new
                .views
                .iter()
                .filter(|v| v.id != *id)
                .map(|v| v.at)
                .collect();
            if let Some(view) = new.views.iter_mut().find(|v| v.id == *id) {
                moved(&mut view.at);
                if !free {
                    view.at = in_line(view.at, &others, reach);
                }
            }
        }
        Grip::Whole(Selected::Note { index, kind }) => match kind {
            Placing::Note => {
                if let Some(note) = new.notes.get_mut(*index) {
                    moved(&mut note.at);
                    snap_text(laid, *index, kind, &mut note.at, &drag.sheet, reach);
                    // (Its text moves; what it points at stays.)
                    if note.to.is_none() {
                        note.to = pointing(*index, kind);
                    }
                }
            }
            Placing::Own => {
                if let Some(own) = new.own.get_mut(*index) {
                    moved(&mut own.at);
                    snap_text(laid, *index, kind, &mut own.at, &drag.sheet, reach);
                }
            }
            Placing::Words => {
                if let Some(words) = new.words.get_mut(*index) {
                    moved(&mut words.at);
                }
            }
            // (A line stands where what it is of is.)
            Placing::Line(_) => {}
            // A balloon: where it is put; one put by itself is put by
            // hand from now on, where it is dropped.
            Placing::Balloon(part) => {
                if let Some(balloon) = new.balloons.get_mut(*index) {
                    moved(&mut balloon.at);
                    if balloon.to.is_none() {
                        balloon.to = pointing(*index, kind);
                    }
                } else if let Some(laid_note) = laid
                    .notes
                    .iter()
                    .find(|n| n.preview.is_none() && n.kind == Placing::Balloon(part.clone()))
                    && let Some(view) = laid_view(laid, &laid_note.view)
                {
                    new.balloons.push(Balloon {
                        part: part.clone(),
                        view: view.id.clone(),
                        at: (p - view.anchor).to_array(),
                        to: laid_note
                            .tips
                            .first()
                            .map(|t| (*t - view.anchor).to_array()),
                    });
                }
            }
        },
        Grip::Tip { index, kind, k } => match kind {
            // The leader's end, snapped to the edges of the words' view:
            // a point of that view.
            Placing::Words => {
                if let Some(words) = new.words.get_mut(*index)
                    && let Some(view) = words.view.as_deref().and_then(|v| laid_view(laid, v))
                {
                    let at = snap(laid, p, reach, Some(&view.id), None, &[]).at;
                    if let Some(to) = words.to.get_mut(*k) {
                        *to = Target::View(own_of(view, at).to_array());
                    }
                }
            }
            // A dimension's arrow, a callout's or a datum's leader:
            // where it points, from its view's middle (the arrow stays
            // on what it is of, nearest there).
            Placing::Note => {
                if let Some(note) = new.notes.get_mut(*index)
                    && let Some(view) = laid_view(laid, &note.view)
                {
                    note.to = Some((p - view.anchor).to_array());
                }
            }
            // A balloon's leader's end, snapped to the edges of its
            // view; one put by itself is put by hand from now on.
            Placing::Balloon(part) => {
                let laid_note = laid
                    .notes
                    .iter()
                    .find(|n| n.preview.is_none() && n.kind == *kind && n.index == *index);
                if let Some(laid_note) = laid_note
                    && let Some(view) = laid_view(laid, &laid_note.view)
                {
                    let at = snap(laid, p, reach, Some(&view.id), None, &[]).at;
                    let to = Some((at - view.anchor).to_array());
                    match new.balloons.get_mut(*index) {
                        Some(balloon) => balloon.to = to,
                        None => {
                            let middle = (laid_note.rect[0] + laid_note.rect[1]) / 2.0;
                            new.balloons.push(Balloon {
                                part: part.clone(),
                                view: view.id.clone(),
                                at: (middle - view.anchor).to_array(),
                                to,
                            });
                        }
                    }
                }
            }
            Placing::Own | Placing::Line(_) => {}
        },
        Grip::End { index, k } => {
            // How much farther the end runs on: along the line.
            let piece = laid
                .notes
                .iter()
                .find(|n| {
                    n.preview.is_none() && matches!(n.kind, Placing::Line(_)) && n.index == *index
                })
                .and_then(|n| n.path.first().copied());
            if let (Some((a, b)), Some(line)) = (piece, new.lines.get_mut(*index)) {
                let out = match k {
                    0 => (a - b).normalize_or_zero(),
                    _ => (b - a).normalize_or_zero(),
                };
                let was = drag.sheet.lines.get(*index).map_or(0.0, |l| l.ends[*k]);
                line.ends[*k] = was + (p - drag.from).dot(out);
            }
        }
        Grip::Start { index, k } => {
            let laid_note = laid
                .notes
                .iter()
                .find(|n| n.preview.is_none() && n.kind == Placing::Note && n.index == *index);
            if let (Some(laid_note), Some(note)) = (laid_note, new.notes.get_mut(*index))
                && let Some(linear) = laid_note.linear
            {
                let lines: Vec<(Point2, Point2)> = laid_view(laid, &laid_note.view)
                    .map(|v| v.lines.clone())
                    .unwrap_or_default();
                let gap = drag.sheet.spacing.gap;
                note.starts[*k] = Some(linear.start_at(*k, p, gap, &lines, reach));
            }
        }
        // (The title block stands where its template has it.)
        Grip::Whole(Selected::Block) => {}
        Grip::Caption { view, from } => {
            if let Some(v) = new.views.iter_mut().find(|v| v.id == *view) {
                v.caption_at = Some([from[0] + by[0], from[1] + by[1]]);
            }
        }
        // (A detail's middle: dragged, it snaps as the sketcher's points
        // do, level with points hovered on the way, and shows it so.)
        Grip::Middle { view } => {
            if let Some(parent) = parent_of(view)
                && let Some(ViewKind::Detail { centre, .. }) = new
                    .views
                    .iter_mut()
                    .find(|v| v.id == *view)
                    .map(|v| &mut v.kind)
            {
                let snapped = snap(laid, p, reach, Some(&parent.id), None, &state.remembered);
                snapped.remember(&mut state.remembered);
                state.cues = snapped.cues(&snap_view(reach));
                *centre = own_of(parent, snapped.at).to_array();
            }
        }
        Grip::Rim { view } => {
            if let Some(parent) = parent_of(view)
                && let Some(ViewKind::Detail { centre, radius, .. }) = new
                    .views
                    .iter_mut()
                    .find(|v| v.id == *view)
                    .map(|v| &mut v.kind)
            {
                let middle = sheet_of(parent, Point2::from_array(*centre));
                *radius = (middle.distance(p) / parent.scale).max(1e-6);
            }
        }
    }
    new
}

/// Where a view dragged to `at` comes to stand: across and up in line with
/// the nearest of the `others` within `reach` (three millimetres at most),
/// else at whole millimetres.
fn in_line(at: [f64; 2], others: &[[f64; 2]], reach: f64) -> [f64; 2] {
    [0, 1].map(|i| {
        let off = |v: &f64| (v - at[i]).abs();
        others
            .iter()
            .map(|o| o[i])
            .filter(|v| off(v) <= reach.min(3.0))
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .unwrap_or_else(|| at[i].round())
    })
}

/// The sheet without what is selected, and the state with nothing
/// selected: what Delete does.
pub(crate) fn deleted(bench: &Bench) -> Option<Change> {
    let mut next = bench.state.clone();
    let mut new = bench.sheet.clone();
    match next.selected.take()? {
        Selected::View(id) => new = new.without_view(&id),
        Selected::Note { index, kind } => {
            let len = match kind {
                Placing::Note => new.notes.len(),
                Placing::Own => new.own.len(),
                Placing::Words => new.words.len(),
                Placing::Line(_) => new.lines.len(),
                Placing::Balloon(_) => new.balloons.len(),
            };
            if index < len {
                match kind {
                    Placing::Note => drop(new.notes.remove(index)),
                    Placing::Own => drop(new.own.remove(index)),
                    Placing::Words => drop(new.words.remove(index)),
                    Placing::Line(_) => drop(new.lines.remove(index)),
                    Placing::Balloon(_) => drop(new.balloons.remove(index)),
                }
            }
        }
        Selected::Block => return None,
    }
    next.hovering.clear();
    bench.change(next, Some(new))
}

/// What the pointer's `event` on the sheet changes: the sheet, the
/// state of the workbench, or both.
pub(crate) fn handle(bench: &Bench, event: CanvasEvent) -> Option<Change> {
    let p = event.at;
    let pixel = event.view.pixel;
    let reach = REACH_PX * pixel;
    let mut next = bench.state.clone();
    let mut new = None;
    match event.kind {
        CanvasEventKind::Hover => {
            // (Points are remembered only while a detail's middle is
            // dragged.)
            next.remembered.clear();
            next.cues.clear();
            next.drag = None;
            hover(bench, &mut next, p, pixel);
        }
        CanvasEventKind::Next => next.hovering.cycle(),
        CanvasEventKind::Click => {
            hover(bench, &mut next, p, pixel);
            new = match next.tool {
                Tool::Select => click_select(bench, &mut next),
                Tool::Detail => click_detail(bench, &mut next, p, reach),
                Tool::Dimension(_) => click_dimension(bench, &mut next, p, event.add),
                Tool::CutIn(_) => click_cut_in(bench, &mut next),
            };
        }
        CanvasEventKind::DoubleClick => {}
        // What was under the pointer where the button went down: it is
        // selected, and it (or the part of it grabbed) dragged — from
        // there.
        CanvasEventKind::Press => {
            if next.tool == Tool::Select {
                hover(bench, &mut next, p, pixel);
                if let Some(pick) = next.hovering.current().cloned() {
                    if let Some(selected) = selected_by(&pick, &bench.sheet) {
                        next.selected = Some(selected);
                    }
                    next.drag = grip_of(&pick, &bench.sheet, &bench.laid).map(|what| Drag {
                        what,
                        from: p,
                        sheet: bench.sheet.clone(),
                    });
                }
            }
        }
        CanvasEventKind::Drag | CanvasEventKind::Release => {
            if let Some(drag) = next.drag.clone() {
                new = Some(dragged(bench, &mut next, &drag, (p, event.free), reach));
            }
            if event.kind == CanvasEventKind::Release {
                next.drag = None;
                next.cues.clear();
                next.remembered.clear();
            }
        }
    }
    bench.change(next, new)
}

#[cfg(test)]
mod tests {
    use super::in_line;

    #[test]
    fn a_dragged_view_stands_in_line_with_another_or_at_whole_millimetres() {
        let others = [[135.0, 285.5], [305.0, 300.0]];
        assert_eq!(in_line([134.2, 110.3], &others, 2.0), [135.0, 110.0]);
        assert_eq!(in_line([210.4, 284.9], &others, 2.0), [210.0, 285.5]);
        // (Seen from close by, less far; and never from farther than three.)
        assert_eq!(in_line([134.2, 110.3], &others, 0.1), [134.0, 110.0]);
        assert_eq!(in_line([131.4, 110.3], &others, 50.0), [131.0, 110.0]);
    }
}
