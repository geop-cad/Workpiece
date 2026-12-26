//! The timeline: the active part's steps as a tree, the focus, and the
//! scrubber.
//!
//! A click selects a step, a double click edits it, and a second, slow
//! click on the selected step renames it (Enter or a click elsewhere
//! takes the name, Escape drops it). A step is dragged to another place
//! in its program, and removed with the × at the end of its row (or
//! Delete, for the selected step).
//!
//! The filter above the list shows only the steps of some kinds (say,
//! every drawing), of the focused part and of the parts it places, as one
//! list: each part's once, its file named beside the step.

use eframe::egui;
use workpiece_ui::Message;
use workpiece_ui::view::{Icon, ProgramStep, REMOVE_STEP, Timeline};

use super::tip;
use crate::icons;
use crate::theme::color;

/// How near the top or the bottom of the list a dragged step makes it scroll, in points.
const SCROLL_EDGE: f32 = 28.0;
const ROW_HEIGHT: f32 = 26.0;
const INDENT: f32 = 16.0;

/// What the timeline remembers between frames.
#[derive(Clone, Default)]
struct State {
    /// The step being renamed, what is typed, and whether the field just
    /// opened (it takes the keyboard, its text selected).
    renaming: Option<(Vec<String>, String, bool)>,
    /// A selected step that was clicked again, and when: renamed if no
    /// second click makes a double click of it.
    clicked: Option<(Vec<String>, f64)>,
    /// The step under the pointer, as the model was told last; and as
    /// this frame finds it.
    hovered: Option<Vec<String>>,
    hovered_now: Option<Vec<String>>,
    /// The step marked as what the view's selection comes from, that the
    /// list was scrolled to last.
    scrolled_to: Option<Vec<String>>,
}

/// Draws the timeline.
pub fn show(ui: &mut egui::Ui, timeline: &Timeline, out: &mut Vec<Message>) {
    // (The part's name and the focus within it show in the window's top
    // bar.)
    if timeline.part.is_none() {
        ui.weak("No part open");
        return;
    }
    let memory = ui.id().with("timeline state");
    let mut state: State = ui.data(|d| d.get_temp(memory)).unwrap_or_default();
    if let Some((path, at)) = &state.clicked {
        let now = ui.input(|i| i.time);
        let wait = ui.ctx().options(|o| o.input_options.max_double_click_delay);
        if now - at > wait {
            let name = path.last().cloned().unwrap_or_default();
            state.renaming = Some((path.clone(), name, true));
            state.clicked = None;
        } else {
            ui.ctx().request_repaint();
        }
    }
    filter_bar(ui, timeline, out);
    let flat = !timeline.filter.is_empty();
    let mut focus_rows: Vec<egui::Rect> = Vec::new();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            state.hovered_now = None;
            if flat && timeline.steps.is_empty() {
                ui.weak("No step of these kinds here");
            }
            rows(
                ui,
                &timeline.steps,
                0,
                !flat,
                out,
                &mut focus_rows,
                &mut state,
            );
            if let Some(scrubber) = timeline.scrubber {
                scrub_bar(ui, scrubber.at, scrubber.of, &focus_rows, out);
            }
        });
    // The step under the pointer shows what it made in the view.
    if state.hovered_now != state.hovered {
        state.hovered = state.hovered_now.clone();
        out.push(Message::HoverStep(state.hovered.clone()));
        // (What the view highlights changes with it: draw it now, not at
        // the next event.)
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(memory, state));
}

/// Draws `steps` and their expanded children; the rectangle they cover.
/// Each step of the focused part adds the rectangle of its row *and* its
/// expanded children to `focus_rows`, so the scrubber goes below them.
fn rows(
    ui: &mut egui::Ui,
    steps: &[ProgramStep],
    depth: usize,
    movable: bool,
    out: &mut Vec<Message>,
    focus_rows: &mut Vec<egui::Rect>,
    state: &mut State,
) -> egui::Rect {
    let mut all = egui::Rect::NOTHING;
    // Each step's rectangle, with its children; and the step dragged.
    let mut rects: Vec<egui::Rect> = Vec::new();
    let mut moved: Option<(usize, bool)> = None;
    // (Where the outputs start: after the program, set apart by a line.)
    let programmed = steps.iter().take_while(|s| !s.output).count();
    for (index, step) in steps.iter().enumerate() {
        if index == programmed && movable {
            outputs_separator(ui, depth);
        }
        let (mut rect, response) = row(ui, step, depth, out, state);
        if step.expanded
            && let Some(children) = &step.children
        {
            rect = rect.union(rows(
                ui,
                children,
                depth + 1,
                movable,
                out,
                focus_rows,
                state,
            ));
        }
        // (The scrubber runs along the program: an output is after it
        // all.)
        if step.in_focus && !step.output {
            focus_rows.push(rect);
        }
        let primary = egui::PointerButton::Primary;
        if movable && (response.dragged_by(primary) || response.drag_stopped_by(primary)) {
            moved = Some((index, response.drag_stopped()));
        }
        rects.push(rect);
        all = all.union(rect);
    }
    // A dragged step goes between the steps of its list nearest the
    // pointer — of the program for a step of the program, of the
    // outputs for an output: a line shows where.
    let pointer = ui.input(|i| i.pointer.interact_pos());
    if let (Some((from, dropped)), Some(pointer)) = (moved, pointer) {
        state.clicked = None;
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        // Near the top or the bottom of the list, it scrolls that way while the step is held
        // there (faster the nearer the edge), so a step goes anywhere in a long program.
        if !dropped {
            let shown = ui.clip_rect();
            let into_top = shown.top() + SCROLL_EDGE - pointer.y;
            let into_bottom = pointer.y - (shown.bottom() - SCROLL_EDGE);
            let speed = |into: f32| 2.0 + 14.0 * (into / SCROLL_EDGE).clamp(0.0, 1.5);
            if into_top > 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, speed(into_top)));
                ui.ctx().request_repaint();
            } else if into_bottom > 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, -speed(into_bottom)));
                ui.ctx().request_repaint();
            }
        }
        let boundary = |k: usize| match rects.get(k) {
            Some(_) if k == programmed && k > 0 => rects[k - 1].bottom(),
            Some(r) => r.top(),
            None => all.bottom(),
        };
        let (first, last) = if from < programmed {
            (0, programmed)
        } else {
            (programmed, rects.len())
        };
        let nearest = (first..=last)
            .min_by(|&a, &b| {
                (boundary(a) - pointer.y)
                    .abs()
                    .total_cmp(&(boundary(b) - pointer.y).abs())
            })
            .unwrap_or(from);
        let to = if nearest > from { nearest - 1 } else { nearest };
        if to != from {
            let y = boundary(nearest);
            let left = rects[from].left() + 4.0 + depth as f32 * INDENT;
            let stroke = egui::Stroke::new(2.0, color::TEXT);
            ui.painter().line_segment(
                [egui::pos2(left, y), egui::pos2(all.right() - 4.0, y)],
                stroke,
            );
            ui.painter().circle_stroke(egui::pos2(left, y), 3.0, stroke);
            if dropped {
                let path = steps[from].path.clone();
                // (Its position in its own list.)
                let to = to - first;
                out.push(Message::MoveOperation { path, to });
            }
        }
    }
    all
}

/// The line between a part's program and its outputs, with what they
/// are: the steps below are made of the part whole and change nothing of
/// it.
fn outputs_separator(ui: &mut egui::Ui, depth: usize) {
    ui.add_space(4.0);
    let indent = 4.0 + depth as f32 * INDENT;
    let response = ui
        .horizontal(|ui| {
            ui.add_space(indent);
            ui.label(
                egui::RichText::new("Outputs")
                    .small()
                    .color(color::TEXT_WEAK),
            )
        })
        .inner;
    let rect = response.rect;
    let y = rect.center().y;
    let stroke = egui::Stroke::new(1.0, color::TEXT_WEAK);
    ui.painter().line_segment(
        [
            egui::pos2(rect.right() + 6.0, y),
            egui::pos2(ui.max_rect().right() - 4.0, y),
        ],
        stroke,
    );
    response.on_hover_text(
        "Made of the part as its whole program leaves it, and changing nothing of it: drawings, \
         renderings, assembly instructions. Always after the program, each by itself.",
    );
    ui.add_space(2.0);
}

/// The filter: a menu of the kinds of step in the focused part and the
/// parts it places, each with how many there are, checked to be shown
/// alone; and, while it filters, what it shows and a way back.
fn filter_bar(ui: &mut egui::Ui, timeline: &Timeline, out: &mut Vec<Message>) {
    if timeline.kinds.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        let label = if timeline.filter.is_empty() {
            "Filter".to_owned()
        } else {
            format!("Filter ({})", timeline.filter.len())
        };
        ui.menu_button(label, |ui| {
            ui.weak("Show only these, of this part and the parts it places:");
            for (kind, icon, count) in &timeline.kinds {
                let mut on = timeline.filter.contains(kind);
                let row = ui.horizontal(|ui| {
                    ui.add(
                        egui::Image::new(icons::image(*icon))
                            .fit_to_exact_size(egui::vec2(14.0, 14.0)),
                    );
                    ui.checkbox(&mut on, format!("{kind}  ({count})"))
                });
                if row.inner.changed() {
                    let mut kinds = timeline.filter.clone();
                    if on {
                        kinds.insert(kind.clone());
                    } else {
                        kinds.remove(kind);
                    }
                    out.push(Message::FilterSteps(kinds));
                }
            }
            if !timeline.filter.is_empty() {
                ui.separator();
                if ui.button("Show all steps").clicked() {
                    out.push(Message::FilterSteps(Default::default()));
                    ui.close();
                }
            }
        });
        if !timeline.filter.is_empty() {
            let kinds: Vec<&str> = timeline.filter.iter().map(String::as_str).collect();
            ui.weak(format!("{} × {}", timeline.steps.len(), kinds.join(", ")))
                .on_hover_text("Of the focused part and the parts it places, each part once");
            if ui
                .small_button("×")
                .on_hover_text("Show all steps again")
                .clicked()
            {
                out.push(Message::FilterSteps(Default::default()));
            }
        }
    });
}

/// One step's row: its rectangle, and what the pointer does with it.
fn row(
    ui: &mut egui::Ui,
    step: &ProgramStep,
    depth: usize,
    out: &mut Vec<Message>,
    state: &mut State,
) -> (egui::Rect, egui::Response) {
    let width = ui.available_width();
    // (A finger dragged over the rows scrolls the list: it does not take
    // a step along.)
    let sense = if super::touch_mode(ui.ctx()) {
        egui::Sense::click()
    } else {
        egui::Sense::click_and_drag()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, ROW_HEIGHT), sense);
    super::marks::note(ui, rect, || super::marks::Mark::Step(step.path.clone()));
    // Over the row or one of its buttons.
    let over = ui.rect_contains_pointer(rect);
    let painter = ui.painter_at(rect);
    if response.dragged_by(egui::PointerButton::Primary) {
        painter.rect_filled(rect, 5.0, color::ACCENT.gamma_multiply(0.3));
    } else if step.editing {
        painter.rect_filled(rect, 5.0, color::ACCENT.gamma_multiply(0.14));
    } else if step.selected {
        painter.rect_filled(rect, 5.0, color::ACCENT.gamma_multiply(0.22));
    } else if step.focused {
        painter.rect_stroke(
            rect.shrink(0.5),
            5.0,
            egui::Stroke::new(1.0, color::ACCENT),
            egui::StrokeKind::Inside,
        );
    } else if over {
        painter.rect_filled(rect, 5.0, color::HOVER);
    } else if step.lit {
        painter.rect_filled(rect, 5.0, color::ACCENT.gamma_multiply(0.08));
    }
    // A step that went wrong without failing: yellow, its warnings said
    // over its row.
    let warned = !step.warnings.is_empty();
    if warned {
        painter.rect_filled(rect, 5.0, color::WARNING.gamma_multiply(0.16));
        let bar = egui::Rect::from_min_size(
            rect.right_top() + egui::vec2(-3.0, 4.0),
            egui::vec2(3.0, rect.height() - 8.0),
        );
        painter.rect_filled(bar, 1.5, color::WARNING);
    }
    // What the view's selection comes from: a bar at its left, and the
    // list scrolled to it when that changes.
    if step.lit {
        let bar = egui::Rect::from_min_size(
            rect.left_top() + egui::vec2(0.0, 4.0),
            egui::vec2(3.0, rect.height() - 8.0),
        );
        painter.rect_filled(bar, 1.5, color::ACCENT);
        if state.scrolled_to.as_ref() != Some(&step.path) {
            state.scrolled_to = Some(step.path.clone());
            response.scroll_to_me(None);
        }
    }
    if over {
        state.hovered_now = Some(step.path.clone());
    }
    let dim = |c: egui::Color32| {
        if step.rolled_back {
            c.gamma_multiply(0.4)
        } else {
            c
        }
    };
    let mut x = rect.left() + 4.0 + depth as f32 * INDENT;
    let center_y = rect.center().y;

    // The disclosure arrow of a placed part.
    if step.children.is_some() {
        let arrow =
            egui::Rect::from_center_size(egui::pos2(x + 7.0, center_y), egui::vec2(14.0, 14.0));
        let image = icons::widget(icons::CHEVRON, 12.0, dim(color::TEXT_WEAK)).rotate(
            if step.expanded {
                std::f32::consts::FRAC_PI_2
            } else {
                0.0
            },
            egui::vec2(0.5, 0.5),
        );
        image.paint_at(ui, arrow.shrink(1.0));
        let toggle = ui.interact(arrow, response.id.with("toggle"), egui::Sense::click());
        if toggle.clicked() {
            out.push(Message::Toggle(step.path.clone()));
        }
    }
    x += 16.0;
    let icon_rect =
        egui::Rect::from_center_size(egui::pos2(x + 8.0, center_y), egui::vec2(16.0, 16.0));
    let ink = if warned { color::WARNING } else { color::TEXT };
    icons::widget(icons::image(step.icon), 16.0, dim(ink)).paint_at(ui, icon_rect);
    x += 22.0;
    let renaming = matches!(&state.renaming, Some((path, ..)) if *path == step.path);
    if renaming {
        rename(
            ui,
            step,
            rect.with_min_x(x - 4.0)
                .shrink2(egui::vec2(48.0, 2.0))
                .with_min_x(x - 4.0),
            out,
            state,
        );
    } else {
        let title = painter.text(
            egui::pos2(x, center_y),
            egui::Align2::LEFT_CENTER,
            &step.title,
            egui::FontId::proportional(13.5),
            dim(ink),
        );
        if warned {
            let over_title = ui.interact(title, response.id.with("warned"), egui::Sense::hover());
            over_title.on_hover_text(step.warnings.join("\n"));
        }
        // A placed part not saved as it is: a dot, as the title has.
        let mut after = title.right();
        if let Some((_, true)) = &step.placed {
            let dot = painter.text(
                egui::pos2(after + 5.0, center_y),
                egui::Align2::LEFT_CENTER,
                "•",
                egui::FontId::proportional(15.0),
                color::ACCENT,
            );
            after = dot.right();
            let hint = ui.interact(dot, response.id.with("unsaved"), egui::Sense::hover());
            hint.on_hover_text(
                "Not saved as it is: File → Save writes it, with the part worked on",
            );
        }
        // What went wrong without failing it: a mark, said on hover.
        if !step.warnings.is_empty() {
            let mark = painter.text(
                egui::pos2(after + 5.0, center_y),
                egui::Align2::LEFT_CENTER,
                "⚠",
                egui::FontId::proportional(13.0),
                color::WARNING,
            );
            after = mark.right();
            let hint = ui.interact(mark, response.id.with("warnings"), egui::Sense::hover());
            hint.on_hover_text(step.warnings.join("\n"));
        }
        painter.text(
            egui::pos2(after + 8.0, center_y),
            egui::Align2::LEFT_CENTER,
            &step.description,
            egui::FontId::proportional(12.0),
            dim(color::TEXT_WEAK),
        );
    }

    // The buttons at the end of the row are always there (so the pointer
    // can reach them); they show while the pointer is over the row,
    // themselves included.
    let mut right = rect.right() - 14.0;
    let button = egui::Rect::from_center_size(egui::pos2(right, center_y), egui::vec2(20.0, 20.0));
    let remove = ui.interact(button, response.id.with("remove"), egui::Sense::click());
    if over && !renaming {
        let tint = if remove.hovered() {
            color::ERROR
        } else {
            color::TEXT_WEAK
        };
        ui.painter().text(
            button.center(),
            egui::Align2::CENTER_CENTER,
            "×",
            egui::FontId::proportional(16.0),
            tint,
        );
    }
    let hint = "Delete removes the selected step";
    if remove
        .on_hover_text(tip("Delete step", Some(REMOVE_STEP), hint))
        .clicked()
    {
        out.push(Message::RemoveOperation(step.path.clone()));
    }
    right -= 22.0;

    // A placed part can be focused.
    if step.children.is_some() {
        let button =
            egui::Rect::from_center_size(egui::pos2(right, center_y), egui::vec2(20.0, 20.0));
        let focus = ui.interact(button, response.id.with("focus"), egui::Sense::click());
        if over || step.focused {
            let tint = if focus.hovered() || step.focused {
                color::ACCENT
            } else {
                color::TEXT_WEAK
            };
            icons::widget(icons::image(Icon::Focus), 16.0, tint).paint_at(ui, button.shrink(2.0));
        }
        // (Clicked again, the focus goes back to the whole.)
        let (hint, to) = if step.focused {
            ("Release the focus", Vec::new())
        } else {
            ("Focus this part", step.path.clone())
        };
        if focus.on_hover_text(hint).clicked() {
            out.push(Message::Focus(to));
        }
        right -= 22.0;
    }
    // And opened on its own, in a tab of its own: worked on, saved,
    // saved as like any part, while the part placing it keeps its tab.
    if let Some((file, _)) = &step.placed {
        let button =
            egui::Rect::from_center_size(egui::pos2(right, center_y), egui::vec2(20.0, 20.0));
        let open = ui.interact(button, response.id.with("open"), egui::Sense::click());
        if over {
            let tint = match open.hovered() {
                true => color::ACCENT,
                false => color::TEXT_WEAK,
            };
            icons::widget(icons::FOLDER, 16.0, tint).paint_at(ui, button.shrink(2.0));
        }
        if open
            .on_hover_text(format!("Open {file} in a new tab"))
            .clicked()
        {
            out.push(Message::Open(file.clone()));
        }
    }
    if response.double_clicked() {
        state.clicked = None;
        state.renaming = None;
        out.push(Message::Edit(step.path.clone()));
    } else if response.clicked() {
        if step.selected {
            // Again, slowly: its name is typed over.
            let now = ui.input(|i| i.time);
            state.clicked = Some((step.path.clone(), now));
        } else {
            state.clicked = None;
            out.push(Message::SelectStep(Some(step.path.clone())));
        }
    }
    (rect, response)
}

/// The field a step's new name is typed in, in place of its name.
fn rename(
    ui: &mut egui::Ui,
    step: &ProgramStep,
    rect: egui::Rect,
    out: &mut Vec<Message>,
    state: &mut State,
) {
    let Some((_, text, fresh)) = &mut state.renaming else {
        return;
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let mut output = egui::TextEdit::singleline(text)
        .desired_width(rect.width())
        .show(&mut child);
    if std::mem::take(fresh) {
        output.response.request_focus();
        let all = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(text.chars().count()),
        );
        output.state.cursor.set_char_range(Some(all));
        output.state.store(ui.ctx(), output.response.id);
    }
    if output.response.lost_focus() {
        // Enter, or a click elsewhere, takes the name; Escape drops it.
        let taken = ui.input(|i| i.key_pressed(egui::Key::Enter) || i.pointer.any_pressed());
        let name = text.trim().to_owned();
        if taken && !name.is_empty() && name != step.title {
            out.push(Message::RenameOperation {
                path: step.path.clone(),
                name,
            });
        }
        state.renaming = None;
    }
}

/// The bar after the last shown step of the focused part, dragged to go
/// back in time.
fn scrub_bar(ui: &mut egui::Ui, at: usize, of: usize, rows: &[egui::Rect], out: &mut Vec<Message>) {
    // Boundary `k` lies above row `k` (below the last row for `k = of`).
    let boundary = |k: usize| -> Option<f32> {
        match rows.get(k) {
            Some(r) => Some(r.top()),
            None => rows.last().map(|r| r.bottom()),
        }
    };
    let Some(y) = boundary(at) else {
        return;
    };
    let Some(first) = rows.first() else {
        return;
    };
    // (Wide enough for a finger, where one points.)
    let reach = if super::touch_mode(ui.ctx()) {
        14.0
    } else {
        4.0
    };
    let line = egui::Rect::from_min_max(
        egui::pos2(first.left(), y - reach),
        egui::pos2(first.right(), y + reach),
    );
    let response = ui
        .interact(line, ui.id().with("scrubber"), egui::Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeVertical)
        .on_hover_text("Drag to go back in time");
    let painter = ui.painter();
    let active = response.hovered() || response.dragged();
    let stroke = egui::Stroke::new(if active { 3.0 } else { 2.0 }, color::ACCENT);
    painter.line_segment(
        [
            egui::pos2(line.left() + 4.0, y),
            egui::pos2(line.right() - 4.0, y),
        ],
        stroke,
    );
    painter.circle_filled(egui::pos2(line.left() + 4.0, y), 4.0, color::ACCENT);
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        // Dragged to the upper or lower edge of what shows of the list
        // (or past it): the list scrolls that way, faster the further
        // past, for as long as it is held there.
        let shown = ui.clip_rect();
        let (edge, speed) = (28.0, 900.0);
        let past = if pointer.y < shown.top() + edge {
            (shown.top() + edge - pointer.y) / edge
        } else if pointer.y > shown.bottom() - edge {
            -(pointer.y - (shown.bottom() - edge)) / edge
        } else {
            0.0
        };
        if past != 0.0 {
            let dt = ui.input(|i| i.stable_dt).min(0.05);
            ui.scroll_with_delta(egui::vec2(0.0, past.clamp(-3.0, 3.0) * speed * dt));
            ui.ctx().request_repaint();
        }
        let nearest = (0..=of.min(rows.len()))
            .filter_map(|k| Some((k, (boundary(k)? - pointer.y).abs())))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k);
        if let Some(k) = nearest
            && k != at
        {
            out.push(Message::Scrub((k < of).then_some(k)));
        }
    }
}
