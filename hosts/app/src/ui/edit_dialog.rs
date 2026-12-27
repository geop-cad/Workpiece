//! The popup that edits a step.

use eframe::egui;
use workpiece_core::widgets::{Mood, ToolButton};
use workpiece_core::{Axis, Widget};
use workpiece_ui::Message;
use workpiece_ui::view::{EditDialog, describe_source};

use super::marks::{Bit, Mark, Pane, note};
use super::tip;
use crate::icons;
use crate::theme::color;

/// The width of the popup, in points.
const DIALOG_WIDTH: f32 = 280.0;

/// How large the picture beside an option of a list is, in points.
const LIST_PICTURE: egui::Vec2 = egui::vec2(64.0, 48.0);

/// A number to drag or type, shown with at most `decimals` decimals and
/// taken as it is typed.
fn exact(value: &mut f64, decimals: usize) -> egui::DragValue<'_> {
    egui::DragValue::new(value)
        .max_decimals(12)
        .custom_formatter(move |v, drawn| {
            // (While it is dragged, no finer than the drag.)
            let most = decimals.min((*drawn.end()).max(*drawn.start()));
            let text = format!("{v:.most$}");
            let text = match text.contains('.') {
                true => text.trim_end_matches('0').trim_end_matches('.'),
                false => &text,
            };
            match text {
                "-0" => "0".to_owned(),
                text => text.to_owned(),
            }
        })
}

/// Draws the field of a number that is `now`, as `draw` has it, and gives
/// what it says then. While it is typed into it goes on from what was typed:
/// a step often settles on another number (a joint at its limit, a turn
/// given back in the last digit nearly), and egui drops the text of a
/// number that changes under it, so that the next key would be added to
/// that one. What it settled on shows once the field is left.
fn typed_on(
    ui: &mut egui::Ui,
    held: egui::Id,
    now: f64,
    draw: impl FnOnce(&mut egui::Ui, &mut f64) -> egui::Response,
) -> (egui::Response, f64) {
    let mut value = ui.data(|d| d.get_temp(held)).unwrap_or(now);
    let response = draw(ui, &mut value);
    let typing = response.has_focus();
    ui.data_mut(|d| match typing {
        true => {
            d.insert_temp(held, value);
        }
        false => {
            d.remove::<f64>(held);
        }
    });
    (response, value)
}

/// A row of a list of `size` with a picture of what it is: `picture`, once
/// it is there (`coming`, till then), then its `name`. The pointer on it
/// shows the picture larger.
fn modelled_row(
    ui: &mut egui::Ui,
    name: &str,
    on: bool,
    picture: Option<&egui::TextureHandle>,
    coming: bool,
    size: egui::Vec2,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, name)
    });
    let fill = match (on, response.hovered()) {
        (true, _) => color::ACCENT.gamma_multiply(0.14),
        (_, true) => color::HOVER,
        _ => egui::Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, 5.0, fill);
    let at = egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 2.0), LIST_PICTURE);
    match picture {
        Some(texture) => egui::Image::new(texture).corner_radius(4).paint_at(ui, at),
        None => {
            ui.painter().rect_filled(at, 4.0, color::HOVER);
            if coming {
                ui.painter().text(
                    at.center(),
                    egui::Align2::CENTER_CENTER,
                    "…",
                    egui::FontId::proportional(12.0),
                    color::TEXT_WEAK,
                );
            }
        }
    }
    // Its name beside it, on two lines at most.
    let ink = if on { color::ACCENT } else { color::TEXT };
    let mut job = egui::text::LayoutJob::simple(
        name.to_owned(),
        egui::FontId::proportional(12.0),
        ink,
        rect.right() - at.right() - 10.0,
    );
    job.wrap.max_rows = 2;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let text = egui::pos2(at.right() + 8.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(text, galley, ink);
    match picture {
        Some(texture) => response.on_hover_ui(|ui| {
            ui.image(texture);
            ui.label(name);
        }),
        None => response.on_hover_text(name),
    }
}

/// Draws `dialog` at the top right of `area`, below the orientation cube.
/// A click on a file field asks for a file dialog for it: its widget path
/// lands in `choose_file`.
pub fn show(
    ctx: &egui::Context,
    area: egui::Rect,
    dialog: &EditDialog,
    out: &mut Vec<Message>,
    choose_file: &mut Option<Vec<usize>>,
) {
    let room = (beneath(area).height() - 120.0).max(160.0);
    window(ctx, area, |ui| body(ui, dialog, room, out, choose_file));
}

/// What a step's dialog holds, drawn into `ui`: its title, its fields
/// (scrolling where they are higher than `room`) and the buttons that
/// close it. In a window of its own ([`show`]) or wherever else the
/// dialog shows (the sheet at the bottom of a narrow window).
pub fn body(
    ui: &mut egui::Ui,
    dialog: &EditDialog,
    room: f32,
    out: &mut Vec<Message>,
    choose_file: &mut Option<Vec<usize>>,
) {
    ui.horizontal(|ui| {
        ui.add(icons::widget(icons::image(dialog.icon), 20.0, color::TEXT));
        ui.heading(&dialog.title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (icon, hint) = if dialog.preview {
                (
                    icons::EYE,
                    "On: the step shows applied as it changes. Turn off for large parts.",
                )
            } else {
                (
                    icons::EYE_OFF,
                    "Off: the step applies when the dialog closes.",
                )
            };
            let hint = tip(
                &dialog.toggle_preview.label,
                dialog.toggle_preview.hotkey,
                hint,
            );
            let tint = if dialog.preview {
                color::ACCENT
            } else {
                color::TEXT_WEAK
            };
            let button = egui::Button::image(icons::widget(icon, 16.0, tint)).frame(false);
            if ui.add(button).on_hover_text(hint).clicked() {
                out.push(dialog.toggle_preview.click());
            }
        });
    });
    ui.separator();
    let mut fields = Fields {
        picking: dialog.picking.as_deref(),
        picking_row: dialog.picking_row,
        out: &mut *out,
        choose_file: &mut *choose_file,
        pointed: None,
        cell: false,
        pane: Pane::Dialog,
    };
    // A dialog longer than the window has room for (a part placed
    // by several mates) scrolls, its buttons below staying in view.
    // (`room`: how high the fields may stand before they scroll.)
    egui::ScrollArea::vertical()
        .max_height(room)
        .auto_shrink([false, true])
        .show(ui, |ui| fields.widget(ui, dialog.fields(), &mut Vec::new()));
    // What a row under the pointer stands for shows in the view.
    let pointed = fields.pointed.take();
    if pointed != dialog.pointed {
        out.push(Message::Point(pointed));
    }
    if let Some(error) = &dialog.error {
        ui.add_space(4.0);
        ui.colored_label(color::ERROR, error);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let label = egui::RichText::new(&dialog.finish.label).color(egui::Color32::WHITE);
        let finish = egui::Button::new(label).fill(color::ACCENT);
        let hint = tip(
            &dialog.finish.label,
            dialog.finish.hotkey,
            "Keep the changes",
        );
        let finish = ui.add(finish).on_hover_text(hint);
        note(ui, finish.rect, || Mark::Finish);
        if finish.clicked() {
            out.push(dialog.finish.click());
        }
        let hint = tip(
            &dialog.cancel.label,
            dialog.cancel.hotkey,
            "Undo the changes",
        );
        if ui
            .button(&dialog.cancel.label)
            .on_hover_text(hint)
            .clicked()
        {
            out.push(dialog.cancel.click());
        }
    });
}

/// Draws the panel of what is selected in a step whose dialog is in the
/// ribbon (see [`EditDialog::inspector`]), where other steps' dialogs
/// show: at the top right of `area`.
pub fn inspector(
    ctx: &egui::Context,
    area: egui::Rect,
    dialog: &EditDialog,
    out: &mut Vec<Message>,
    choose_file: &mut Option<Vec<usize>>,
) {
    if dialog.inspector().is_none() {
        return;
    }
    // (Longer than the window, as a wire's type with its plugs is, it
    // scrolls: nothing of it is out of reach.)
    let room = (beneath(area).height() - 24.0).max(160.0);
    window(ctx, area, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("inspector")
            .max_height(room)
            .auto_shrink([false, true])
            .show(ui, |ui| inspector_body(ui, dialog, out, choose_file));
    });
}

/// What [`inspector`] shows, drawn into `ui`; whether there was anything
/// to show.
pub fn inspector_body(
    ui: &mut egui::Ui,
    dialog: &EditDialog,
    out: &mut Vec<Message>,
    choose_file: &mut Option<Vec<usize>>,
) -> bool {
    let Some(inspector) = dialog.inspector() else {
        return false;
    };
    let mut fields = Fields {
        // (Nothing in it is picked in the model.)
        picking: None,
        picking_row: None,
        out: &mut *out,
        choose_file: &mut *choose_file,
        pointed: None,
        cell: false,
        pane: Pane::Inspector,
    };
    // (Its own widget paths, apart from the ribbon's.)
    let mut path = vec![usize::MAX];
    let rows: &[Widget<Message>] = match inspector {
        Widget::VBox(b) => &b.children,
        other => std::slice::from_ref(other),
    };
    for (i, row) in rows.iter().enumerate() {
        path.push(i);
        if i == 0
            && let Widget::Label(title) = row
        {
            ui.heading(&title.text);
            ui.separator();
        } else {
            fields.widget(ui, row, &mut path);
        }
        path.pop();
    }
    true
}

/// How far down the view the orientation cube and the buttons under it
/// reach: a dialog starts below.
const BELOW_CUBE: f32 = 150.0;

/// The part of `area` a dialog may take: what is below the orientation
/// cube and its buttons, which stay free to click however long the
/// dialog is; all of it, where that would leave too little.
fn beneath(area: egui::Rect) -> egui::Rect {
    if area.height() < BELOW_CUBE + 280.0 {
        return area;
    }
    area.with_min_y(area.top() + BELOW_CUBE)
}

/// The window every dialog of a step shows in: at the top right of
/// `area`, below the orientation cube — inside `area` always, and as
/// wide as a dialog is: what is longer than its field (a reference's
/// name) is cut short in it, said whole when the pointer is on it.
pub fn window(ctx: &egui::Context, area: egui::Rect, contents: impl FnOnce(&mut egui::Ui)) {
    egui::Window::new("edit-step")
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .fixed_pos(area.right_top() + egui::vec2(-12.0, BELOW_CUBE))
        .pivot(egui::Align2::RIGHT_TOP)
        .constrain_to(beneath(area))
        .show(ctx, |ui| {
            ui.set_min_width(DIALOG_WIDTH);
            ui.set_max_width(DIALOG_WIDTH);
            contents(ui);
        });
}

/// The colours there are to click: those wires come in, and what parts
/// are printed in.
const COLOURS: [(&str, [u8; 3]); 12] = [
    ("Black", [30, 30, 32]),
    ("Brown", [120, 72, 40]),
    ("Red", [200, 30, 35]),
    ("Orange", [240, 130, 30]),
    ("Yellow", [240, 200, 40]),
    ("Green", [40, 150, 70]),
    ("Blue", [40, 110, 200]),
    ("Violet", [130, 70, 170]),
    ("Grey", [140, 144, 150]),
    ("White", [240, 240, 240]),
    ("Pink", [235, 140, 170]),
    ("Turquoise", [50, 180, 180]),
];

/// The colour `text` says: `#C81E23`, with the `#` or without.
fn hex_colour(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().trim_start_matches('#');
    let all = (digits.len() == 6).then(|| u32::from_str_radix(digits, 16).ok())??;
    let [_, r, g, b] = all.to_be_bytes();
    Some([r, g, b])
}

/// Draws fields, collecting what the user does.
struct Fields<'a> {
    picking: Option<&'a [usize]>,
    /// Of the box of sets picked, the row selected.
    picking_row: Option<usize>,
    out: &'a mut Vec<Message>,
    choose_file: &'a mut Option<Vec<usize>>,
    /// What the row of a table under the pointer stands for in the
    /// view, as it is found while the fields are drawn.
    pointed: Option<workpiece_core::widgets::Pointed>,
    /// Whether what is drawn is a cell of a table: no caption (the
    /// column's heading says it), as narrow as the column.
    cell: bool,
    /// Which dialog of the step the fields are of.
    pane: Pane,
}

impl Fields<'_> {
    /// Notes where a field's `bit` is.
    fn mark(&self, ui: &egui::Ui, rect: egui::Rect, path: &[usize], bit: Bit) {
        note(ui, rect, || Mark::Field(self.pane, path.to_vec(), bit));
    }

    /// The rows of a box of sets, top to bottom: each its handle (dragged
    /// to another row, the set goes there), its caption, and its ✕. A
    /// row clicked is selected: what is picked next goes after it (with
    /// Shift, into it); clicked again, the box whole is (what is picked
    /// goes first).
    fn set_rows(
        &mut self,
        ui: &mut egui::Ui,
        list: &workpiece_core::widgets::ReferenceList<Message>,
        path: &[usize],
        active: bool,
    ) {
        const ROW: f32 = 24.0;
        let mut rows = Vec::new();
        for (i, said) in list.set_captions.iter().enumerate() {
            let selected = active && self.picking_row == Some(i);
            let width = ui.available_width();
            let (rect, row) = ui.allocate_exact_size(egui::vec2(width, ROW), egui::Sense::click());
            let fill = if selected {
                color::ACCENT.gamma_multiply(0.18)
            } else if row.hovered() {
                color::HOVER
            } else {
                egui::Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, 4.0, fill);
            if selected {
                ui.painter().rect_stroke(
                    rect,
                    4.0,
                    egui::Stroke::new(1.0, color::ACCENT),
                    egui::StrokeKind::Inside,
                );
            }
            // The handle: two columns of three dots.
            let grip = egui::Rect::from_min_size(
                rect.min + egui::vec2(4.0, 4.0),
                egui::vec2(12.0, ROW - 8.0),
            );
            let id = egui::Id::new(("set row", path.to_vec(), i));
            let handle = ui.interact(grip, id, egui::Sense::drag());
            let ink = if handle.hovered() || handle.dragged() {
                color::TEXT
            } else {
                color::TEXT_WEAK
            };
            for (cx, cy) in [0.0_f32, 1.0]
                .iter()
                .flat_map(|x| [0.0_f32, 1.0, 2.0].map(|y| (*x, y)))
            {
                let at = grip.min + egui::vec2(3.0 + cx * 5.0, 3.0 + cy * 5.0);
                ui.painter().circle_filled(at, 1.4, ink);
            }
            let handle = handle.on_hover_cursor(egui::CursorIcon::Grab);
            if handle.drag_started() {
                egui::DragAndDrop::set_payload(ui.ctx(), SetDrag(path.to_vec(), i));
            }
            // The caption.
            let text =
                egui::RichText::new(said).color(if selected { color::ACCENT } else { color::TEXT });
            let galley = egui::WidgetText::from(text).into_galley(
                ui,
                Some(egui::TextWrapMode::Truncate),
                width - 52.0,
                egui::TextStyle::Body,
            );
            ui.painter().galley(
                egui::pos2(rect.left() + 22.0, rect.center().y - galley.size().y / 2.0),
                galley,
                color::TEXT,
            );
            // The ✕: two strokes, in a square that lights up under the
            // pointer.
            let cross = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 12.0, rect.center().y),
                egui::vec2(18.0, 18.0),
            );
            let x = ui.interact(cross, id.with("x"), egui::Sense::click());
            if x.hovered() {
                ui.painter()
                    .rect_filled(cross, 3.0, color::ERROR.gamma_multiply(0.15));
            }
            let ink = if x.hovered() {
                color::ERROR
            } else {
                color::TEXT_WEAK
            };
            let c = cross.center();
            let r = 4.0;
            let stroke = egui::Stroke::new(1.6, ink);
            ui.painter()
                .line_segment([c + egui::vec2(-r, -r), c + egui::vec2(r, r)], stroke);
            ui.painter()
                .line_segment([c + egui::vec2(-r, r), c + egui::vec2(r, -r)], stroke);
            if x.on_hover_text("Remove").clicked() {
                if let Some(m) = list.remove_set(i) {
                    self.out.push(m);
                }
            } else if row.clicked() {
                let row = (!selected).then_some(i);
                self.out.push(Message::PickRow(path.to_vec(), row));
            }
            rows.push(rect);
        }
        // Dropped on a row: there.
        let dragged = egui::DragAndDrop::payload::<SetDrag>(ui.ctx()).filter(|d| d.0 == path);
        let over = ui.ctx().pointer_hover_pos();
        if let (Some(dragged), Some(at)) = (dragged, over) {
            let to = rows.iter().position(|r| r.contains(at));
            if let Some(to) = to {
                // (Where it would go, marked.)
                let r = rows[to];
                let y = if to > dragged.1 { r.bottom() } else { r.top() };
                ui.painter()
                    .hline(r.x_range(), y, egui::Stroke::new(2.0, color::ACCENT));
            }
            if ui.input(|i| i.pointer.any_released()) {
                if let Some(to) = to.filter(|t| *t != dragged.1)
                    && let Some(m) = list.move_set(dragged.1, to)
                {
                    self.out.push(m);
                }
                egui::DragAndDrop::clear_payload(ui.ctx());
            }
        }
    }

    /// The button beside a measure that gives it a tolerance, of the
    /// kind chosen; its numbers are then typed in the field.
    fn tolerance(
        &mut self,
        ui: &mut egui::Ui,
        input: &workpiece_core::widgets::NumericInput<Message>,
    ) {
        use workpiece_notation::Tolerance;
        let Some(now) = &input.tolerance else {
            return;
        };
        let toleranced = *now != Tolerance::General;
        let text = egui::RichText::new("±").color(if toleranced {
            color::TEXT
        } else {
            color::TEXT_WEAK
        });
        let kinds = [
            ("None (general tolerance)", Tolerance::General),
            ("± Symmetric", Tolerance::Symmetric(0.1)),
            (
                "Deviations",
                Tolerance::Deviations {
                    upper: 0.1,
                    lower: -0.1,
                },
            ),
            (
                "Limits of size",
                Tolerance::Limits {
                    upper: 0.1,
                    lower: -0.1,
                },
            ),
            ("Fit (ISO 286)", Tolerance::Fit("H7".to_owned())),
            ("Theoretically exact (boxed)", Tolerance::Exact),
        ];
        let same =
            |a: &Tolerance, b: &Tolerance| std::mem::discriminant(a) == std::mem::discriminant(b);
        ui.menu_button(text, |ui| {
            for (label, kind) in &kinds {
                if ui.selectable_label(same(now, kind), *label).clicked() {
                    if !same(now, kind) {
                        self.out.extend(input.tolerate(&now.as_kind(kind)));
                    }
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text("Its tolerance, for the drawing");
    }

    /// Draws `w` (at widget path `path`) and its children.
    fn widget(&mut self, ui: &mut egui::Ui, w: &Widget<Message>, path: &mut Vec<usize>) {
        match w {
            Widget::Button(b) => {
                let button = ui.button(&b.label);
                self.mark(ui, button.rect, path, Bit::Whole);
                if button.clicked() {
                    self.out.push(b.click());
                }
            }
            Widget::NumericInput(input) => {
                ui.horizontal(|ui| {
                    caption(ui, &input.label, input.icon);
                    // (A field that takes the keyboard is typed into,
                    // what it shows selected.)
                    let focus_id = ui.id().with(("focus", path.clone()));
                    let fresh = match &input.focus {
                        Some(key) => {
                            let was = ui.data_mut(|d| d.get_temp::<String>(focus_id));
                            ui.data_mut(|d| d.insert_temp(focus_id, key.clone()));
                            was.as_ref() != Some(key)
                        }
                        None => {
                            ui.data_mut(|d| d.remove::<String>(focus_id));
                            false
                        }
                    };
                    let written = input.written.clone().or_else(|| {
                        input.focus.as_ref().map(|_| {
                            let text = format!("{:.4}", input.value);
                            text.trim_end_matches('0').trim_end_matches('.').to_owned()
                        })
                    });
                    if let Some(shown) = &written {
                        // A formula or a toleranced number is text:
                        // typed, and entered on leaving the field. A
                        // plain number makes it one again.
                        let id = ui.id().with(("formula", path.clone()));
                        let shown = shown.clone();
                        let mut text = ui
                            .data_mut(|d| d.get_temp::<String>(id))
                            .unwrap_or_else(|| shown.clone());
                        let edit = egui::TextEdit::singleline(&mut text).desired_width(96.0);
                        let mut output = edit.show(ui);
                        if fresh {
                            // Typing replaces what was there.
                            output.response.request_focus();
                            let all = egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(text.chars().count()),
                            );
                            output.state.cursor.set_char_range(Some(all));
                            output.state.store(ui.ctx(), output.response.id);
                        }
                        self.mark(ui, output.response.rect, path, Bit::Whole);
                        let response = output.response.response.clone().on_hover_text(format!(
                            "= {}. A number or =formula, and its tolerance after it: 10 ±0.1, 10 +0.2/-0.1, 10 H7",
                            input.value
                        ));
                        if response.has_focus() {
                            ui.data_mut(|d| d.insert_temp(id, text));
                        } else {
                            ui.data_mut(|d| d.remove::<String>(id));
                            // (Entered, what it shows is meant: 4 for a
                            // length measured as 4.00001 too.)
                            let meant = || {
                                ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    && text.trim().parse::<f64>().is_ok_and(|v| v != input.value)
                            };
                            if response.lost_focus() && (text != shown || meant()) {
                                self.out.extend(input.enter(&text));
                            }
                        }
                        self.tolerance(ui, input);
                        return;
                    }
                    // A number is dragged or typed; typing =name / 2 where
                    // the field takes formulas makes it one.
                    let mut value = input.value;
                    if let Some((least, most)) = input.range {
                        let slider = egui::Slider::new(&mut value, least..=most);
                        let response = super::slider(ui, slider.fixed_decimals(2));
                        if response.changed()
                            && let Some(message) = input.set(value)
                        {
                            self.out.push(Message::Continuing(Box::new(message)));
                        }
                        if response.drag_stopped() || response.lost_focus() {
                            self.out.push(Message::EndEdit);
                        }
                        return;
                    }
                    let typed = std::cell::RefCell::new(None);
                    // (A whole number — a count — shows and drags as one.)
                    let held = ui.id().with(("held", path.clone()));
                    let (mut response, value) = typed_on(ui, held, value, |ui, value| {
                        let mut field = if input.integer {
                            egui::DragValue::new(value).speed(0.05).fixed_decimals(0)
                        } else {
                            exact(value, 4).speed(0.01)
                        };
                        if input.on_text.is_some() {
                            field = field.custom_parser(|text| {
                                let number = text.trim().parse::<f64>().ok();
                                if number.is_none() {
                                    *typed.borrow_mut() = Some(text.to_owned());
                                }
                                // What is no number leaves the value as it is.
                                number.or(Some(input.value))
                            });
                        }
                        ui.add(field)
                    });
                    self.mark(ui, response.rect, path, Bit::Whole);
                    if input.on_text.is_some() {
                        response = response.on_hover_text(
                            "A number, or a formula over the part's parameters: =width / 2. With its tolerance after it: 10 ±0.1, 10 +0.2/-0.1, 10 H7",
                        );
                    }
                    if let Some(text) = typed.into_inner() {
                        self.out.extend(input.enter(&text));
                    } else if response.changed()
                        && let Some(message) = input.set(value)
                    {
                        // (A value dragged or typed: one change.)
                        self.out.push(Message::Continuing(Box::new(message)));
                    }
                    if response.drag_stopped() || response.lost_focus() {
                        self.out.push(Message::EndEdit);
                    }
                    self.tolerance(ui, input);
                });
            }
            Widget::Choice(choice) if self.cell => self.cell_choice(ui, choice, path),
            Widget::Choice(choice) => {
                // The options as buttons in one rounded track, the
                // chosen one raised; options that cannot be chosen are
                // greyed out.
                use workpiece_core::widgets::Shown;
                // (Beside others in a row, a drop-down says what it
                // chooses by itself.)
                let row = ui.layout().main_dir().is_horizontal();
                // (Buttons are for two or three short options that fit
                // one line; anything more is a list to choose from.)
                let letters: usize = choice.options.iter().map(|o| o.chars().count() + 3).sum();
                let listed = choice.shown == Shown::DropDown
                    || choice.shown != Shown::Buttons && (choice.options.len() > 3 || letters > 40);
                // (Options with pictures show as those, up to six; more
                // are a list, their pictures in it.)
                let pictured = choice.pictured()
                    && choice.shown == Shown::Auto
                    && choice.options.len() <= PICTURED;
                let listed = listed && !pictured;
                if !(row && listed) {
                    caption(ui, &choice.label, choice.icon);
                }
                if choice.shown == Shown::Searched {
                    self.searched(ui, choice, path);
                } else if pictured {
                    self.pictured(ui, choice, path);
                } else if listed {
                    let selected = choice
                        .options
                        .get(choice.selected)
                        .cloned()
                        .unwrap_or_default();
                    let width = if row {
                        (DIALOG_WIDTH - 24.0) / 2.0
                    } else {
                        DIALOG_WIDTH - 16.0
                    };
                    // (The chosen option's picture before it, where it has
                    // one.)
                    let icon = choice.icons.get(choice.selected).copied().flatten();
                    ui.horizontal(|ui| {
                        let width = match icon {
                            Some(icon) => {
                                ui.add(icons::widget(icons::named(icon), 16.0, color::TEXT));
                                width - 22.0
                            }
                            None => width,
                        };
                        let list = egui::ComboBox::from_id_salt(("dialog-choice", path.clone()))
                            .selected_text(selected)
                            .width(width)
                            .height(320.0)
                            .show_ui(ui, |ui| self.listed(ui, choice, path));
                        self.mark(ui, list.response.rect, path, Bit::Whole);
                    });
                } else {
                    egui::Frame::new()
                        .fill(color::HOVER)
                        .stroke(egui::Stroke::new(1.0, color::BORDER))
                        .corner_radius(9)
                        .inner_margin(3)
                        .show(ui, |ui| {
                            ui.set_max_width(DIALOG_WIDTH - 8.0);
                            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                            ui.horizontal_wrapped(|ui| {
                                for (i, option) in choice.options.iter().enumerate() {
                                    let chosen = i == choice.selected;
                                    let enabled = choice.enabled.get(i).copied().unwrap_or(false);
                                    let text = egui::RichText::new(option);
                                    let button = if chosen {
                                        egui::Button::new(text.color(color::TEXT).strong())
                                            .fill(color::PANEL)
                                            .stroke(egui::Stroke::new(1.0, color::ACCENT))
                                    } else {
                                        egui::Button::new(text.color(color::TEXT_WEAK))
                                            .fill(egui::Color32::TRANSPARENT)
                                    };
                                    let why =
                                        choice.reason(i).unwrap_or("Not for these references");
                                    let response = ui
                                        .add_enabled(enabled, button.corner_radius(6))
                                        .on_disabled_hover_text(why);
                                    self.mark(ui, response.rect, path, Bit::Option(i));
                                    if response.clicked() && !chosen {
                                        self.out.extend(choice.set(i));
                                    }
                                }
                            });
                        });
                }
            }
            Widget::ReferenceList(list) => {
                // The references as chips (× removes one) in a box; clicking
                // anywhere in the box turns picking on or off.
                let active = self.picking == Some(path.as_slice());
                caption(ui, &list.label, list.icon);
                let builder = egui::UiBuilder::new().sense(egui::Sense::click());
                let boxed = ui.scope_builder(builder, |ui| {
                    let border = if active { color::ACCENT } else { color::BORDER };
                    let fill = if active {
                        color::ACCENT.gamma_multiply(0.06)
                    } else {
                        color::PANEL
                    };
                    egui::Frame::new()
                        .stroke(egui::Stroke::new(1.0, border))
                        .fill(fill)
                        .corner_radius(6)
                        .inner_margin(6)
                        .show(ui, |ui| {
                            ui.set_min_width(240.0);
                            ui.set_max_width(DIALOG_WIDTH - 20.0);
                            if list.values.is_empty() {
                                let (pick, click) = ("Pick in the viewport…", "Click to pick");
                                let said = if active { pick } else { click };
                                ui.weak(match &list.empty {
                                    Some(empty) => format!("{empty}. {said}"),
                                    None => said.to_owned(),
                                });
                            }
                            // A box of sets: one row each, top to bottom,
                            // dragged by its handle to another place, taken
                            // out by its ✕.
                            if !list.set_captions.is_empty() {
                                self.set_rows(ui, list, path, active);
                                return;
                            }
                            ui.horizontal_wrapped(|ui| {
                                for (i, source) in list.values.iter().enumerate() {
                                    let said = describe_source(source);
                                    let chip = egui::Button::new(format!("{said}  ×"))
                                        .truncate()
                                        .fill(color::HOVER)
                                        .corner_radius(10);
                                    let hint = format!("{said}\nRemove");
                                    if ui.add(chip).on_hover_text(hint).clicked() {
                                        self.out.push(list.remove(i));
                                    }
                                }
                            });
                        });
                });
                let hint = if active {
                    "Picking: click points, axes or planes in the viewport (again to remove). Click here to stop."
                } else {
                    "Click to pick points, axes or planes in the viewport"
                };
                let response = boxed
                    .response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(hint);
                self.mark(ui, response.rect, path, Bit::Whole);
                if response.clicked() {
                    self.out
                        .push(Message::Pick((!active).then(|| path.clone())));
                }
            }
            Widget::PoseInput(input) => {
                // Aligned columns: x, y, z; a row for the position, one for
                // the rotation's Euler angles.
                caption(ui, &input.label, Some("f-position"));
                egui::Grid::new(("pose", path.clone()))
                    .num_columns(4)
                    .spacing([6.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("");
                        for axis in ["X", "Y", "Z"] {
                            let header =
                                egui::Label::new(egui::RichText::new(axis).color(color::TEXT_WEAK));
                            ui.add_sized([56.0, 16.0], header);
                        }
                        ui.end_row();
                        let rows: [(&str, [f64; 3], f64, &str); 2] = [
                            ("Position", input.position(), 0.01, ""),
                            ("Rotation", input.angles(), 0.5, "°"),
                        ];
                        for (row, (label, values, speed, suffix)) in rows.into_iter().enumerate() {
                            let icon = if row == 0 { "f-position" } else { "f-angle" };
                            caption(ui, label, Some(icon));
                            for (k, (axis, value)) in Axis::ALL.into_iter().zip(values).enumerate()
                            {
                                let held = egui::Id::new(("held", &*path, row, k));
                                // (Taken once it is entered: the pose gives back what is
                                // typed only nearly, and the field would show that,
                                // rounded, while it is typed.)
                                let (response, v) = typed_on(ui, held, value, |ui, v| {
                                    let field = exact(v, if row == 0 { 4 } else { 2 })
                                        .update_while_editing(false)
                                        .speed(speed)
                                        .suffix(suffix);
                                    ui.add_sized([56.0, 20.0], field)
                                });
                                self.mark(ui, response.rect, path, Bit::Number(3 * row + k));
                                if response.changed() {
                                    let message = if row == 0 {
                                        input.set_position(axis, v)
                                    } else {
                                        input.set_angle(axis, v)
                                    };
                                    self.out
                                        .extend(message.map(|m| Message::Continuing(Box::new(m))));
                                }
                                if response.drag_stopped() || response.lost_focus() {
                                    self.out.push(Message::EndEdit);
                                }
                            }
                            ui.end_row();
                        }
                    });
            }
            Widget::ReferenceInput(input) => {
                ui.horizontal(|ui| {
                    caption(ui, &input.label, input.icon);
                    let active = self.picking == Some(path.as_slice());
                    // (A plane or an axis, of a field taking both.)
                    let kinds = input
                        .kinds()
                        .iter()
                        .map(|k| k.name())
                        .collect::<Vec<_>>()
                        .join(" or ");
                    let a = if kinds.starts_with(['a', 'e', 'i', 'o', 'u']) {
                        "an"
                    } else {
                        "a"
                    };
                    let text = if active {
                        // (What it holds stays shown while another may
                        // be picked in its place.)
                        let said = match &input.value {
                            Some(source) => format!("{} (pick another…)", describe_source(source)),
                            None => format!("Pick {a} {kinds}…"),
                        };
                        egui::RichText::new(said).color(color::ACCENT)
                    } else {
                        // Empty, it says what that means, or asks.
                        let empty = || match &input.optional {
                            Some((empty, _)) => empty.clone(),
                            None => format!("Pick {a} {kinds}"),
                        };
                        match &input.value {
                            Some(source) => egui::RichText::new(describe_source(source)),
                            None => egui::RichText::new(empty()).color(color::TEXT_WEAK),
                        }
                    };
                    let whole = text.text().to_owned();
                    let button = egui::Button::new(text)
                        .selected(active)
                        .truncate()
                        .fill(color::HOVER)
                        .stroke(egui::Stroke::new(
                            1.0,
                            if active { color::ACCENT } else { color::BORDER },
                        ));
                    // (Room left for its × beside it.)
                    let room =
                        ui.available_width() - if input.clear().is_some() { 22.0 } else { 0.0 };
                    let response = ui
                        .scope(|ui| {
                            ui.set_max_width(room.max(40.0));
                            ui.add(button)
                        })
                        .inner;
                    self.mark(ui, response.rect, path, Bit::Whole);
                    if response
                        .on_hover_text(format!("{whole}\nClick, then pick in the viewport"))
                        .clicked()
                    {
                        self.out
                            .push(Message::Pick((!active).then(|| path.clone())));
                    }
                    // A field that may be empty is emptied with its ×.
                    if let Some(clear) = input.clear() {
                        let cross =
                            egui::Button::new(egui::RichText::new("×").color(color::TEXT_WEAK))
                                .frame(false);
                        let cross = ui.add(cross).on_hover_text("Clear");
                        self.mark(ui, cross.rect, path, Bit::Clear);
                        if cross.clicked() {
                            self.out.push(clear);
                        }
                    }
                });
            }
            Widget::ConnectorInput(input) => {
                let cell = self.cell;
                ui.horizontal(|ui| {
                    if !cell {
                        caption(ui, &input.label, Some("f-frame"));
                    }
                    let active = self.picking == Some(path.as_slice());
                    let text = match (&input.value, active) {
                        (_, true) if cell => egui::RichText::new("Point…").color(color::ACCENT),
                        (_, true) => egui::RichText::new("Point at a part…").color(color::ACCENT),
                        (Some(on), false) if cell => egui::RichText::new(brief(on)).size(12.0),
                        (Some(on), false) => egui::RichText::new(on),
                        (None, false) if cell => {
                            egui::RichText::new("Pick").color(color::TEXT_WEAK)
                        }
                        (None, false) => {
                            egui::RichText::new("Pick a connector").color(color::TEXT_WEAK)
                        }
                    };
                    let button = egui::Button::new(text)
                        .selected(active)
                        .fill(color::HOVER)
                        .stroke(egui::Stroke::new(
                            1.0,
                            if active { color::ACCENT } else { color::BORDER },
                        ));
                    let hint = "Click, then point at a vertex, an edge or a face of a placed \
                                part: the frame shown there is the connector";
                    let hint = match &input.value {
                        Some(on) => format!("{on}\n{hint}"),
                        None => hint.to_owned(),
                    };
                    // (Cut short, with room left for a button beside it:
                    // the one that turns it over.)
                    let room = if cell {
                        // (As wide as the cell but for the button that
                        // turns it over, so the column lines up.)
                        let room =
                            ui.available_width() - CELL_FLIP - 2.0 * ui.spacing().item_spacing.x;
                        egui::vec2(room.max(24.0), CELL_HEIGHT - 4.0)
                    } else {
                        egui::vec2((ui.available_width() - 34.0).max(60.0), 0.0)
                    };
                    let response = ui
                        .scope(|ui| {
                            ui.set_max_width(room.x);
                            if cell {
                                ui.add_sized(room, button.truncate())
                            } else {
                                ui.add(button.truncate())
                            }
                        })
                        .inner;
                    self.mark(ui, response.rect, path, Bit::Whole);
                    if response.on_hover_text(hint).clicked() {
                        self.out
                            .push(Message::Pick((!active).then(|| path.clone())));
                    }
                });
            }
            Widget::JointInput(input) => {
                ui.horizontal(|ui| {
                    caption(ui, &input.label, Some("joint"));
                    let active = self.picking == Some(path.as_slice());
                    let text = match (&input.value, active) {
                        (_, true) => egui::RichText::new("Point at a joint…").color(color::ACCENT),
                        (Some(on), false) => egui::RichText::new(on),
                        (None, false) => {
                            egui::RichText::new("Pick a joint").color(color::TEXT_WEAK)
                        }
                    };
                    let button = egui::Button::new(text)
                        .selected(active)
                        .fill(color::HOVER)
                        .stroke(egui::Stroke::new(
                            1.0,
                            if active { color::ACCENT } else { color::BORDER },
                        ));
                    let hint = "Click, then point at one of the joints drawn in the view";
                    let button = ui.add(button).on_hover_text(hint);
                    self.mark(ui, button.rect, path, Bit::Whole);
                    if button.clicked() {
                        self.out
                            .push(Message::Pick((!active).then(|| path.clone())));
                    }
                });
            }
            Widget::PortInput(input) => {
                ui.horizontal(|ui| {
                    caption(ui, &input.label, Some("port"));
                    let active = self.picking == Some(path.as_slice());
                    let text = match (&input.value, active) {
                        (_, true) => egui::RichText::new("Click a port…").color(color::ACCENT),
                        (Some(on), false) => egui::RichText::new(on),
                        (None, false) => egui::RichText::new("Pick a port").color(color::TEXT_WEAK),
                    };
                    let button = egui::Button::new(text)
                        .selected(active)
                        .truncate()
                        .fill(color::HOVER)
                        .stroke(egui::Stroke::new(
                            1.0,
                            if active { color::ACCENT } else { color::BORDER },
                        ));
                    let hint = "Click, then click one of the ports drawn in the view, or the \
                                part it is on; a grey one says at the pointer why it does not go";
                    let hint = match &input.value {
                        Some(on) => format!("{on}\n{hint}"),
                        None => hint.to_owned(),
                    };
                    let button = ui.add(button).on_hover_text(hint);
                    self.mark(ui, button.rect, path, Bit::Whole);
                    if button.clicked() {
                        self.out
                            .push(Message::Pick((!active).then(|| path.clone())));
                    }
                });
            }
            Widget::FileInput(input) => {
                ui.horizontal(|ui| {
                    caption(ui, &input.label, None);
                    let text = if input.value.is_empty() {
                        "Choose…"
                    } else {
                        input.value.as_str()
                    };
                    let image = icons::widget(icons::FOLDER, 14.0, color::TEXT);
                    let button = egui::Button::image_and_text(image, text).truncate();
                    let button = ui.add(button).on_hover_text(text);
                    self.mark(ui, button.rect, path, Bit::Whole);
                    if button.clicked() {
                        *self.choose_file = Some(path.clone());
                    }
                });
            }
            Widget::ToolButton(tool) => {
                let image = icons::widget(icons::named(tool.icon), 16.0, color::TEXT);
                let button = egui::Button::image_and_text(image, &tool.label).selected(tool.active);
                let response = ui
                    .add_enabled(tool.enabled(), button)
                    .on_hover_text(tip(&tool.label, Some(tool.hotkey), &tool.hint))
                    .on_disabled_hover_text(tool.disabled.as_deref().unwrap_or_default());
                self.mark(ui, response.rect, path, Bit::Whole);
                if response.clicked() {
                    self.out.extend(tool.click());
                }
            }
            Widget::Group(group) => {
                // A group's name heads it: the parts of a dialog (where,
                // what, how deep) read top to bottom.
                if !group.label.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(&group.label)
                            .strong()
                            .size(11.5)
                            .color(color::TEXT),
                    );
                }
                ui.vertical(|ui| self.children(ui, &group.children, path));
            }
            Widget::Label(label) if label.label.is_empty() => {
                // A note by itself: wrapped to the dialog's width.
                ui.scope(|ui| {
                    ui.set_max_width(DIALOG_WIDTH - 8.0);
                    let text = egui::RichText::new(&label.text).color(mood_color(label.mood));
                    ui.add(egui::Label::new(text).wrap());
                });
            }
            Widget::Label(label) => {
                ui.horizontal(|ui| {
                    caption(ui, &label.label, None);
                    let text = egui::RichText::new(&label.text).color(mood_color(label.mood));
                    ui.add(egui::Label::new(text).truncate())
                        .on_hover_text(&label.text);
                });
            }
            Widget::TextInput(input) => {
                ui.horizontal(|ui| {
                    caption(ui, &input.label, input.icon);
                    let mut text = input.value.clone();
                    let edit = if input.multiline {
                        egui::TextEdit::multiline(&mut text)
                            .desired_rows(2)
                            .desired_width(140.0)
                    } else {
                        egui::TextEdit::singleline(&mut text).desired_width(if self.cell {
                            (ui.available_width() - 2.0).max(24.0)
                        } else {
                            64.0
                        })
                    };
                    let response = ui.add(edit);
                    self.mark(ui, response.rect, path, Bit::Whole);
                    if response.changed() {
                        self.out
                            .push(Message::Continuing(Box::new(input.set(text))));
                    }
                    if response.lost_focus() {
                        self.out.push(Message::EndEdit);
                    }
                });
            }
            Widget::Check(check) if self.cell => {
                let mut on = check.value;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    // (Its box shows when it is off too.)
                    let stroke = egui::Stroke::new(1.0, color::TEXT_WEAK);
                    let visuals = &mut ui.visuals_mut().widgets;
                    for state in [&mut visuals.inactive, &mut visuals.hovered] {
                        state.bg_stroke = stroke;
                    }
                    let response = ui
                        .add_enabled(
                            check.disabled.is_none(),
                            egui::Checkbox::without_text(&mut on),
                        )
                        .on_hover_text(&check.hint)
                        .on_disabled_hover_text(check.disabled.clone().unwrap_or_default());
                    let text = egui::RichText::new(&check.label).color(if check.value {
                        color::TEXT
                    } else {
                        color::TEXT_WEAK
                    });
                    ui.add(egui::Label::new(text).truncate())
                        .on_hover_text(&check.label);
                    self.mark(ui, response.rect, path, Bit::Whole);
                    if response.changed() {
                        self.out.extend(check.toggle());
                    }
                });
            }
            Widget::Check(check) => {
                let mut on = check.value;
                let hint = match &check.hotkey {
                    Some(key) => tip(&check.label, Some(*key), &check.hint),
                    None => check.hint.clone(),
                };
                let response = ui
                    .scope(|ui| {
                        // (Its box shows when it is off too.)
                        let stroke = egui::Stroke::new(1.0, color::TEXT_WEAK);
                        let visuals = &mut ui.visuals_mut().widgets;
                        for state in [&mut visuals.inactive, &mut visuals.hovered] {
                            state.bg_stroke = stroke;
                        }
                        ui.add_enabled(
                            check.disabled.is_none(),
                            egui::Checkbox::new(&mut on, &check.label),
                        )
                    })
                    .inner
                    .on_hover_text(hint)
                    .on_disabled_hover_text(check.disabled.clone().unwrap_or_default());
                self.mark(ui, response.rect, path, Bit::Whole);
                if response.changed() {
                    self.out.extend(check.toggle());
                }
            }
            Widget::ColourInput(input) => {
                ui.horizontal(|ui| {
                    caption(ui, &input.label, Some("f-colour"));
                    let was = input.value.unwrap_or([207, 210, 216]);
                    if let Some(colour) = self.colour(ui, was, path).filter(|c| *c != was) {
                        self.out.push(input.set(Some(colour)));
                    }
                    if input.value.is_none() {
                        ui.weak("none");
                    } else if ui.small_button("×").on_hover_text("No colour").clicked() {
                        self.out.push(input.set(None));
                    }
                });
            }
            Widget::Table(table) => self.table(ui, table, path),
            Widget::VBox(b) => {
                ui.vertical(|ui| self.children(ui, &b.children, path));
            }
            Widget::HBox(b) => {
                // In a row, a tool is its icon alone: a small button
                // beside the field it belongs to.
                ui.horizontal(|ui| {
                    for (i, child) in b.children.iter().enumerate() {
                        path.push(i);
                        match child {
                            Widget::ToolButton(tool) => self.small_tool(ui, tool, path),
                            other => self.widget(ui, other, path),
                        }
                        path.pop();
                    }
                });
            }
        }
    }

    /// A swatch of the colour `is`, which opens the colours there are to
    /// click, a field to type one into and one to pick any in. The colour
    /// chosen, if one is.
    fn colour(&mut self, ui: &mut egui::Ui, is: [u8; 3], path: &[usize]) -> Option<[u8; 3]> {
        let of = |[r, g, b]: [u8; 3]| egui::Color32::from_rgb(r, g, b);
        let swatch = |ui: &mut egui::Ui, colour: [u8; 3], size: egui::Vec2| {
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            let edge = if response.hovered() {
                egui::Stroke::new(1.5, color::ACCENT)
            } else {
                egui::Stroke::new(1.0, color::BORDER)
            };
            ui.painter()
                .rect(rect, 3.0, of(colour), edge, egui::StrokeKind::Inside);
            response
        };
        let size = egui::vec2(ui.spacing().interact_size.x, ui.spacing().interact_size.y);
        let button = swatch(ui, is, size);
        self.mark(ui, button.rect, path, Bit::Whole);
        let mut chosen = None;
        egui::Popup::from_toggle_button_response(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for row in COLOURS.chunks(6) {
                    ui.horizontal(|ui| {
                        for (name, colour) in row {
                            let response = swatch(ui, *colour, egui::vec2(24.0, 20.0));
                            if response.on_hover_text(*name).clicked() {
                                chosen = Some(*colour);
                                ui.close();
                            }
                        }
                    });
                }
                let [r, g, b] = is;
                let id = egui::Id::new(("dialog-colour", path.to_vec()));
                let mut text: String = ui
                    .data(|d| d.get_temp(id))
                    .unwrap_or_else(|| format!("#{r:02X}{g:02X}{b:02X}"));
                let field = egui::TextEdit::singleline(&mut text).desired_width(80.0);
                let field = ui
                    .add(field)
                    .on_hover_text("Red, green and blue, as #RRGGBB");
                self.mark(ui, field.rect, path, Bit::Search);
                if field.has_focus() {
                    ui.data_mut(|d| d.insert_temp(id, text));
                } else {
                    if field.lost_focus()
                        && let Some(typed) = hex_colour(&text)
                    {
                        chosen = Some(typed);
                        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            ui.close();
                        }
                    }
                    ui.data_mut(|d| d.remove::<String>(id));
                }
                let mut any = of(is);
                let alpha = egui::color_picker::Alpha::Opaque;
                if egui::color_picker::color_picker_color32(ui, &mut any, alpha) {
                    chosen = Some([any.r(), any.g(), any.b()]);
                }
            });
        chosen
    }

    /// The options of `choice` in a drop-down list, each with its icon
    /// where it has one.
    fn listed(
        &mut self,
        ui: &mut egui::Ui,
        choice: &workpiece_core::widgets::Choice<Message>,
        path: &[usize],
    ) {
        for (i, option) in choice.options.iter().enumerate() {
            let enabled = choice.enabled.get(i).copied().unwrap_or(false);
            let chosen = i == choice.selected;
            let item = match choice.icons.get(i).copied().flatten() {
                Some(icon) => {
                    let image = icons::widget(icons::named(icon), 16.0, color::TEXT);
                    egui::Button::image_and_text(image, option)
                        .selected(chosen)
                        .frame_when_inactive(chosen)
                }
                None => egui::Button::selectable(chosen, option),
            };
            let response = ui
                .add_enabled(enabled, item)
                .on_disabled_hover_text(choice.reason(i).unwrap_or_default());
            self.mark(ui, response.rect, path, Bit::Option(i));
            if response.clicked() && !chosen {
                self.out.extend(choice.set(i));
            }
        }
    }

    /// A choice whose options have pictures, as radio buttons: the
    /// pictures side by side in one rounded track, the chosen one
    /// raised; each with its name below where the names are short
    /// enough to fit, else the name shows when the pointer rests on it.
    fn pictured(
        &mut self,
        ui: &mut egui::Ui,
        choice: &workpiece_core::widgets::Choice<Message>,
        path: &[usize],
    ) {
        let n = choice.options.len().max(1);
        let widest = |font: &egui::FontId| {
            choice
                .options
                .iter()
                .map(|o| {
                    ui.painter()
                        .layout_no_wrap(o.clone(), font.clone(), color::TEXT)
                        .size()
                        .x
                })
                .fold(0.0, f32::max)
        };
        // (Each as wide as the track allows, shared alike.)
        let track = DIALOG_WIDTH - 16.0;
        let wide = ((track - 2.0 * (n as f32 - 1.0)) / n as f32).min(72.0);
        // (The names in the smaller of two sizes where that makes them
        // fit; else they show when the pointer rests on one.)
        let font = [10.5, 9.0]
            .map(egui::FontId::proportional)
            .into_iter()
            .find(|font| widest(font) + 4.0 <= wide)
            .unwrap_or_else(|| egui::FontId::proportional(10.5));
        let named = widest(&font) + 4.0 <= wide;
        let size = if named {
            egui::vec2(wide, 42.0)
        } else {
            egui::vec2(wide.min(38.0), 30.0)
        };
        egui::Frame::new()
            .fill(color::HOVER)
            .stroke(egui::Stroke::new(1.0, color::BORDER))
            .corner_radius(8)
            .inner_margin(2)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
                ui.horizontal(|ui| {
                    for (i, option) in choice.options.iter().enumerate() {
                        let chosen = i == choice.selected;
                        let enabled = choice.enabled.get(i).copied().unwrap_or(false);
                        let sense = if enabled {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        };
                        let (rect, response) = ui.allocate_exact_size(size, sense);
                        self.mark(ui, rect, path, Bit::Option(i));
                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            if chosen {
                                painter.rect(
                                    rect,
                                    6.0,
                                    color::PANEL,
                                    egui::Stroke::new(1.0, color::ACCENT),
                                    egui::StrokeKind::Inside,
                                );
                            } else if response.hovered() && enabled {
                                painter.rect_filled(rect, 6.0, color::ACTIVE);
                            }
                            let tint = if !enabled {
                                color::TEXT_WEAK.gamma_multiply(0.45)
                            } else if chosen {
                                color::ACCENT
                            } else {
                                color::TEXT_WEAK
                            };
                            let icon = choice.icons.get(i).copied().flatten().unwrap_or("point");
                            let at = if named {
                                egui::pos2(rect.center().x, rect.top() + 14.0)
                            } else {
                                rect.center()
                            };
                            let image = icons::widget(icons::named(icon), 20.0, tint);
                            image.paint_at(
                                ui,
                                egui::Rect::from_center_size(at, egui::vec2(20.0, 20.0)),
                            );
                            if named {
                                let text = if chosen {
                                    color::TEXT
                                } else {
                                    color::TEXT_WEAK
                                };
                                ui.painter().text(
                                    egui::pos2(rect.center().x, rect.bottom() - 3.0),
                                    egui::Align2::CENTER_BOTTOM,
                                    option,
                                    font.clone(),
                                    text,
                                );
                            }
                        }
                        let why = choice.reason(i).unwrap_or("Not for these references");
                        let response = if enabled {
                            response.on_hover_text(option)
                        } else {
                            response.on_hover_text(format!("{option}\n\nNot now: {why}"))
                        };
                        if response.clicked() && !chosen && enabled {
                            self.out.extend(choice.set(i));
                        }
                    }
                });
            });
    }

    /// A choice as a list that is searched by typing: the options that
    /// hold every word typed, to scroll through and click; Enter takes
    /// the first.
    fn searched(
        &mut self,
        ui: &mut egui::Ui,
        choice: &workpiece_core::widgets::Choice<Message>,
        path: &[usize],
    ) {
        let id = egui::Id::new(("dialog-search", path.to_vec()));
        let mut search: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let field = ui.add(
            egui::TextEdit::singleline(&mut search)
                .hint_text("Search…")
                .desired_width(DIALOG_WIDTH - 16.0),
        );
        self.mark(ui, field.rect, path, Bit::Search);
        let wanted = search.to_lowercase();
        let wanted: Vec<&str> = wanted.split_whitespace().collect();
        let mut found: Vec<(usize, usize)> = (0..choice.options.len())
            .filter_map(|i| {
                let option = choice.options[i].to_lowercase();
                let within = wanted.iter().all(|word| option.contains(word));
                // (Those that have the words whole come first: a screw 40
                // long before all of ISO 4017.)
                let whole = |word: &&&str| option.split_whitespace().any(|w| w == **word);
                within.then(|| (wanted.len() - wanted.iter().filter(whole).count(), i))
            })
            .collect();
        found.sort_unstable();
        let found: Vec<usize> = found.into_iter().map(|(_, i)| i).collect();
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut chosen = (entered && !wanted.is_empty())
            .then(|| found.first().copied())
            .flatten();
        ui.data_mut(|d| d.insert_temp(id, search));
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0, color::BORDER))
            .fill(color::PANEL)
            .corner_radius(6)
            .inner_margin(4)
            .show(ui, |ui| {
                let width = DIALOG_WIDTH - 26.0;
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 1.0;
                let text = ui.text_style_height(&egui::TextStyle::Button);
                let row =
                    (text + 2.0 * ui.spacing().button_padding.y).max(ui.spacing().interact_size.y);
                // (Higher, with a picture of what each is.)
                let row = if choice.models.is_some() {
                    LIST_PICTURE.y + 4.0
                } else {
                    row
                };
                let high = if choice.models.is_some() {
                    260.0
                } else {
                    168.0
                };
                // A list just shown, or one that is another list now
                // (searched, filtered), starts where what is chosen is
                // in it — in sight, not rows away — or at its top.
                let listed = (found.len(), found.first().copied(), found.last().copied());
                let seen = egui::Id::new(("dialog-search-listed", path.to_vec()));
                let mut area = egui::ScrollArea::vertical()
                    .id_salt(("dialog-search-list", path.to_vec()))
                    .max_height(high)
                    .min_scrolled_height(high)
                    .auto_shrink([false, false]);
                if ui.data(|d| d.get_temp(seen)) != Some(listed) {
                    ui.data_mut(|d| d.insert_temp(seen, listed));
                    let at = found.iter().position(|i| *i == choice.selected);
                    let offset = at.map_or(0.0, |k| (k as f32 - 2.0).max(0.0) * (row + 1.0));
                    area = area.vertical_scroll_offset(offset);
                }
                area.show_rows(ui, row, found.len(), |ui, rows| {
                    if let Some(models) = &choice.models {
                        let some = &found[rows];
                        let models: Vec<_> = some.iter().map(|i| models(*i)).collect();
                        let pictures = super::models::Pictures::of(ui.ctx());
                        let mut pictures = pictures
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let shown = pictures.show(ui.ctx(), &models);
                        for ((i, model), picture) in some.iter().zip(&models).zip(&shown) {
                            let on = *i == choice.selected;
                            let size = egui::vec2(width - 14.0, row);
                            let coming = !pictures.none(&model.key);
                            let name = &choice.options[*i];
                            let row = modelled_row(ui, name, on, picture.as_ref(), coming, size);
                            self.mark(ui, row.rect, path, Bit::Option(*i));
                            if row.clicked() {
                                chosen = Some(*i);
                            }
                        }
                        return;
                    }
                    for i in &found[rows] {
                        let name = egui::RichText::new(&choice.options[*i]).size(12.0);
                        let item = egui::Button::selectable(*i == choice.selected, name)
                            .truncate()
                            .min_size(egui::vec2(width - 14.0, row));
                        let item = ui.add(item);
                        self.mark(ui, item.rect, path, Bit::Option(*i));
                        if item.clicked() {
                            chosen = Some(*i);
                        }
                    }
                });
                if found.is_empty() {
                    ui.weak("Nothing of that name");
                }
            });
        if let Some(i) = chosen.filter(|i| *i != choice.selected) {
            self.out.extend(choice.set(i));
        }
    }

    /// `table` (at `path`): its headings, then its rows in a box that
    /// scrolls past as many as it shows. Narrow columns (buttons, a
    /// drop-down of pictures) are as wide as those; the others share
    /// the rest. A row with more than its cells opens by the arrow at
    /// its end, the rest under it. A row under the pointer is shaded,
    /// and what it stands for shows in the view.
    fn table(
        &mut self,
        ui: &mut egui::Ui,
        table: &workpiece_core::widgets::Table<Message>,
        path: &mut Vec<usize>,
    ) {
        let columns = table.columns.len();
        let rows: Vec<&[Widget<Message>]> = table.rows.iter().map(Widget::children).collect();
        let more = rows.iter().any(|cells| cells.len() > columns);
        let gap = 4.0;
        // Each column as wide as its first row's cell needs, if that is
        // narrow; the wide ones share what is left.
        let narrow = |w: &Widget<Message>| match w {
            Widget::ToolButton(_) => Some(CELL_TOOL),
            Widget::Choice(_) => Some(CELL_CHOICE),
            _ => None,
        };
        let first = rows.first().copied().unwrap_or_default();
        let fixed: Vec<Option<f32>> = (0..columns)
            .map(|k| first.get(k).and_then(narrow))
            .collect();
        let width = ui.available_width() - 2.0;
        let opener = if more { CELL_OPENER + gap } else { 0.0 };
        let taken: f32 = fixed.iter().flatten().sum::<f32>()
            + gap * columns.saturating_sub(1) as f32
            + opener
            + SCROLL_ROOM;
        let wide = fixed.iter().filter(|f| f.is_none()).count().max(1);
        let share = ((width - taken) / wide as f32).max(40.0);
        let widths: Vec<f32> = fixed.iter().map(|f| f.unwrap_or(share)).collect();
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0, color::BORDER))
            .fill(color::PANEL)
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(4, 3))
            .show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = egui::vec2(gap, 0.0);
                // The headings, over their columns, as the cells start.
                let head = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, 16.0));
                let mut x = head.left() + CELL_PAD;
                for (heading, w) in table.columns.iter().zip(&widths) {
                    ui.painter().text(
                        egui::pos2(x, head.center().y),
                        egui::Align2::LEFT_CENTER,
                        heading,
                        egui::FontId::proportional(11.0),
                        color::TEXT_WEAK,
                    );
                    x += w + gap;
                }
                ui.advance_cursor_after_rect(head);
                ui.painter().hline(
                    head.x_range(),
                    head.bottom() + 1.0,
                    egui::Stroke::new(1.0, color::BORDER),
                );
                ui.add_space(3.0);
                if rows.is_empty() {
                    ui.weak("none");
                    return;
                }
                let height = CELL_HEIGHT * table.shown as f32;
                egui::ScrollArea::vertical()
                    .id_salt(("table", path.clone()))
                    .max_height(height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let was = self.cell;
                        self.cell = true;
                        for (r, cells) in rows.iter().enumerate() {
                            path.push(r);
                            self.table_row(ui, table, r, cells, &widths, path);
                            path.pop();
                        }
                        self.cell = was;
                    });
            });
    }

    /// The row `r` of `table`: `cells`, each in its column of `widths`
    /// (and no wider), and what it has besides under it while it is
    /// open.
    fn table_row(
        &mut self,
        ui: &mut egui::Ui,
        table: &workpiece_core::widgets::Table<Message>,
        r: usize,
        cells: &[Widget<Message>],
        widths: &[f32],
        path: &mut Vec<usize>,
    ) {
        let columns = widths.len();
        let gap = ui.spacing().item_spacing.x;
        let open_id = ui.id().with(("open", path.clone()));
        let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
        // (Shaded under the pointer: drawn behind what is laid out.)
        let shade = ui.painter().add(egui::Shape::Noop);
        let top = ui.cursor().top();
        let row = egui::Rect::from_min_size(
            ui.cursor().min,
            egui::vec2(ui.available_width(), CELL_HEIGHT),
        );
        let mut x = row.left();
        for (k, cell) in cells.iter().take(columns).enumerate() {
            let rect = egui::Rect::from_min_size(
                egui::pos2(x, row.top()),
                egui::vec2(widths[k], CELL_HEIGHT),
            );
            x += widths[k] + gap;
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
            child.set_clip_rect(rect.intersect(ui.clip_rect()));
            child.spacing_mut().item_spacing.x = 2.0;
            child.spacing_mut().button_padding = egui::vec2(3.0, 1.0);
            path.push(k);
            match cell {
                Widget::ToolButton(tool) => self.small_tool(&mut child, tool, path),
                other => self.widget(&mut child, other, path),
            }
            path.pop();
        }
        if cells.len() > columns {
            let rect = egui::Rect::from_min_size(
                egui::pos2(x, row.top()),
                egui::vec2(CELL_OPENER, CELL_HEIGHT),
            );
            let arrow = if open { "⏷" } else { "⏵" };
            let text = egui::RichText::new(arrow).color(color::TEXT_WEAK);
            let hint = if open {
                "Fewer"
            } else {
                "More: how far off it is held, and what it lets go"
            };
            let button = egui::Button::new(text).frame(false);
            self.mark(ui, rect, path, Bit::Open);
            if ui.put(rect, button).on_hover_text(hint).clicked() {
                ui.data_mut(|d| d.insert_temp(open_id, !open));
            }
        }
        ui.advance_cursor_after_rect(row);
        if open && cells.len() > columns {
            let was = self.cell;
            self.cell = false;
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 10,
                    right: 0,
                    top: 2,
                    bottom: 4,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for (k, cell) in cells.iter().enumerate().skip(columns) {
                        path.push(k);
                        self.widget(ui, cell, path);
                        path.pop();
                    }
                });
            self.cell = was;
        }
        let rect = egui::Rect::from_x_y_ranges(row.x_range(), top..=ui.cursor().top());
        if ui.rect_contains_pointer(rect) {
            ui.painter()
                .set(shade, egui::Shape::rect_filled(rect, 4.0, color::HOVER));
            if let Some(pointed) = table.pointed.get(r).cloned().flatten() {
                self.pointed = Some(pointed);
            }
        }
    }

    /// A choice in a cell of a table: a drop-down showing the chosen
    /// option's picture (its name when it has none), the options with
    /// their names in its list.
    fn cell_choice(
        &mut self,
        ui: &mut egui::Ui,
        choice: &workpiece_core::widgets::Choice<Message>,
        path: &[usize],
    ) {
        let selected = choice
            .options
            .get(choice.selected)
            .cloned()
            .unwrap_or_default();
        let icon = choice.icons.get(choice.selected).copied().flatten();
        let arrow = egui::RichText::new("⏷").size(9.0).color(color::TEXT_WEAK);
        let button = match icon {
            Some(icon) => {
                let image = icons::widget(icons::named(icon), 16.0, color::TEXT);
                egui::Button::image_and_text(image, arrow)
            }
            None => egui::Button::new(egui::RichText::new(selected.clone())).truncate(),
        }
        .fill(color::HOVER)
        .stroke(egui::Stroke::new(1.0, color::BORDER))
        .min_size(egui::vec2(CELL_CHOICE, CELL_HEIGHT - 2.0));
        let shown = egui::containers::menu::MenuButton::from_button(button)
            .ui(ui, |ui| self.listed(ui, choice, path));
        self.mark(ui, shown.0.rect, path, Bit::Whole);
        shown
            .0
            .on_hover_text(format!("{}: {selected}", choice.label));
    }

    /// A tool as a small icon button; its name, hotkey and what it does
    /// show when the pointer rests on it.
    fn small_tool(&mut self, ui: &mut egui::Ui, tool: &ToolButton<Message>, path: &[usize]) {
        let tint = if tool.active {
            color::ACCENT
        } else {
            color::TEXT
        };
        let image = icons::widget(icons::named(tool.icon), 14.0, tint);
        let button = egui::Button::image(image).selected(tool.active);
        // (In a table, a picture alone but while it is on: rows of
        // buttons in boxes are heavy.)
        let button = if self.cell {
            button
                .frame_when_inactive(tool.active)
                .min_size(egui::vec2(CELL_FLIP, CELL_TOOL - 4.0))
        } else {
            button
                .fill(color::HOVER)
                .stroke(egui::Stroke::new(1.0, color::BORDER))
        };
        let response = ui
            .add_enabled(tool.enabled(), button)
            .on_hover_text(tip(&tool.label, Some(tool.hotkey), &tool.hint))
            .on_disabled_hover_text(tool.disabled.as_deref().unwrap_or_default());
        self.mark(ui, response.rect, path, Bit::Whole);
        if response.clicked() {
            self.out.extend(tool.click());
        }
    }

    fn children(&mut self, ui: &mut egui::Ui, children: &[Widget<Message>], path: &mut Vec<usize>) {
        for (i, child) in children.iter().enumerate() {
            path.push(i);
            self.widget(ui, child, path);
            path.pop();
        }
    }
}

/// The height of a row of a table, in points.
const CELL_HEIGHT: f32 = 22.0;
/// The width of a column of buttons in a table, of a drop-down of
/// pictures, and of the arrow that opens a row, in points.
const CELL_TOOL: f32 = 22.0;
const CELL_CHOICE: f32 = 42.0;
const CELL_OPENER: f32 = 12.0;
/// The width of a button in a cell beside a field (the one that turns a
/// reference over), in points.
const CELL_FLIP: f32 = 16.0;
/// Room kept for a table's scroll bar, in points.
const SCROLL_ROOM: f32 = 8.0;
/// How far in from its column a cell's text starts, in points.
const CELL_PAD: f32 = 4.0;

/// How many options with pictures show side by side; more are a list.
const PICTURED: usize = 6;

/// What a connector is on, said short for a cell of a table: of a placed
/// part, the part and the last of its name ("housing: end" for
/// "housing: block/end (middle)"); of the part itself, the last two
/// ("block/end"). (Said whole when the pointer rests on it.)
fn brief(said: &str) -> String {
    let said = said.split(" (").next().unwrap_or(said);
    let last = |name: &str, n: usize| {
        let pieces: Vec<&str> = name.rsplit('/').take(n).collect();
        pieces.into_iter().rev().collect::<Vec<_>>().join("/")
    };
    match said.split_once(": ") {
        Some((part, name)) => format!("{part}: {}", last(name, 1)),
        None => last(said, 2),
    }
}

/// A field's caption: its icon, if it has one, and its name, in the
/// weak text colour.
fn caption(ui: &mut egui::Ui, text: &str, icon: Option<&'static str>) {
    if icon.is_none() && text.is_empty() {
        return;
    }
    // (Side by side, in a column as in a row.)
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if let Some(icon) = icon {
            ui.add(icons::widget(icons::named(icon), 14.0, color::TEXT_WEAK));
        }
        if !text.is_empty() {
            ui.label(egui::RichText::new(text).color(color::TEXT_WEAK));
        }
    });
}

fn mood_color(mood: Mood) -> egui::Color32 {
    match mood {
        Mood::Plain => color::TEXT,
        Mood::Good => egui::Color32::from_rgb(46, 125, 80),
        Mood::Warning => egui::Color32::from_rgb(190, 120, 20),
        Mood::Error => color::ERROR,
    }
}

/// Size of a ribbon tool's icon button, in points.
const RIBBON_TOOL: f32 = 30.0;
/// The least width of a full-sized ribbon button, and its icon's size,
/// in points: as the main ribbon's tools.
const LARGE_WIDTH: f32 = 64.0;
const LARGE_ICON: f32 = 22.0;
/// The width a status in a ribbon wraps at, in points.
const RIBBON_NOTE: f32 = 120.0;
/// How many tools, and how many fields, stack in a ribbon group's column.
const TOOL_ROWS: usize = 2;
const FIELD_ROWS: usize = 3;
/// The height of a ribbon group: its rows of tools and its name.
const RIBBON_HEIGHT: f32 = TOOL_ROWS as f32 * (RIBBON_TOOL + 3.0) + 18.0;

/// Draws `dialog` as a ribbon, in place of the tools: its groups side by
/// side, each with its tools as icons and its fields stacked, and the
/// buttons that close it at the end. A click on a file field asks for a
/// file dialog, as in [`show`].
pub fn show_ribbon(
    ui: &mut egui::Ui,
    dialog: &EditDialog,
    out: &mut Vec<Message>,
    choose_file: &mut Option<Vec<usize>>,
) {
    ui.horizontal_top(|ui| {
        ui.set_min_height(RIBBON_HEIGHT);
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
        // Closing the ribbon comes first, so it never scrolls away.
        ui.vertical(|ui| {
            // As high as the tools' two rows, side by side.
            let size = egui::vec2(64.0, TOOL_ROWS as f32 * (RIBBON_TOOL + 3.0) - 3.0);
            ui.horizontal(|ui| {
                let label = egui::RichText::new(&dialog.finish.label)
                    .color(egui::Color32::WHITE)
                    .strong();
                let finish = egui::Button::new(label).fill(color::ACCENT);
                let hint = tip(
                    &dialog.finish.label,
                    dialog.finish.hotkey,
                    "Keep the changes",
                );
                let finish = ui.add_sized(size, finish).on_hover_text(hint);
                note(ui, finish.rect, || Mark::Finish);
                if finish.clicked() {
                    out.push(dialog.finish.click());
                }
                let cancel = egui::Button::new(&dialog.cancel.label);
                let hint = tip(
                    &dialog.cancel.label,
                    dialog.cancel.hotkey,
                    "Undo the changes",
                );
                if ui.add_sized(size, cancel).on_hover_text(hint).clicked() {
                    out.push(dialog.cancel.click());
                }
            });
            ui.label(
                egui::RichText::new(&dialog.title)
                    .size(10.5)
                    .color(color::TEXT_WEAK),
            );
        });
        ui.separator();
        show_groups(ui, dialog, out, choose_file);
    });
}

/// The groups of `dialog` as a ribbon shows them, side by side, without
/// the buttons that close it: where the tools of a step stand among
/// others (those of a sketch, in the drawing workbench).
pub fn show_groups(
    ui: &mut egui::Ui,
    dialog: &EditDialog,
    out: &mut Vec<Message>,
    choose_file: &mut Option<Vec<usize>>,
) {
    egui::ScrollArea::horizontal()
        .id_salt("edit-ribbon")
        .show(ui, |ui| {
            let mut fields = Fields {
                picking: dialog.picking.as_deref(),
                picking_row: dialog.picking_row,
                out: &mut *out,
                choose_file: &mut *choose_file,
                pointed: None,
                cell: false,
                pane: Pane::Dialog,
            };
            ui.horizontal_top(|ui| {
                ui.set_min_height(RIBBON_HEIGHT);
                for (i, group) in dialog.fields().children().iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    fields.ribbon_group(ui, group, &mut vec![i]);
                }
            });
        });
}

impl Fields<'_> {
    /// One group of a ribbon: its tools as icon buttons in columns, its
    /// fields stacked beside them, and its name below.
    fn ribbon_group(&mut self, ui: &mut egui::Ui, group: &Widget<Message>, path: &mut Vec<usize>) {
        let (label, children) = match group {
            Widget::Group(g) => (g.label.as_str(), &g.children[..]),
            other => ("", std::slice::from_ref(other)),
        };
        // Full-sized buttons where they stand; the small tools in columns
        // of two before the fields, stacked in columns of three.
        let large = |w: &Widget<Message>| match w {
            Widget::ToolButton(tool) => tool.large,
            Widget::ReferenceList(_) => true,
            _ => false,
        };
        let indexed: Vec<(usize, &Widget<Message>)> = children.iter().enumerate().collect();
        let (big, rest): (Vec<_>, Vec<_>) = indexed.into_iter().partition(|(_, w)| large(w));
        let (tools, others): (Vec<_>, Vec<_>) = rest
            .into_iter()
            .partition(|(_, w)| matches!(w, Widget::ToolButton(_)));
        ui.vertical(|ui| {
            ui.horizontal_top(|ui| {
                ui.set_min_height(TOOL_ROWS as f32 * (RIBBON_TOOL + 3.0));
                for column in tools.chunks(TOOL_ROWS) {
                    ui.vertical(|ui| {
                        for (i, tool) in column {
                            if let Widget::ToolButton(tool) = tool {
                                path.push(*i);
                                self.ribbon_tool(ui, tool, path);
                                path.pop();
                            }
                        }
                    });
                }
                for column in others.chunks(FIELD_ROWS) {
                    ui.vertical(|ui| {
                        ui.spacing_mut().button_padding = egui::vec2(6.0, 1.0);
                        ui.spacing_mut().interact_size.y = 18.0;
                        for (i, field) in column {
                            path.push(*i);
                            self.ribbon_field(ui, field, path);
                            path.pop();
                        }
                    });
                }
                for (i, widget) in big {
                    path.push(i);
                    self.ribbon_large(ui, widget, path);
                    path.pop();
                }
            });
            ui.label(
                egui::RichText::new(label)
                    .size(10.5)
                    .color(color::TEXT_WEAK),
            );
        });
    }

    /// A ribbon tool: its icon; its name, hotkey and what it does show
    /// when the pointer rests on it (or why it cannot be used now).
    fn ribbon_tool(&mut self, ui: &mut egui::Ui, tool: &ToolButton<Message>, path: &[usize]) {
        let enabled = tool.enabled();
        let sense = if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(egui::vec2(RIBBON_TOOL, RIBBON_TOOL), sense);
        self.mark(ui, rect, path, Bit::Whole);
        if ui.is_rect_visible(rect) {
            let fill = if tool.active {
                color::ACCENT.gamma_multiply(0.18)
            } else if response.is_pointer_button_down_on() {
                color::ACTIVE
            } else if response.hovered() && enabled {
                color::HOVER
            } else {
                egui::Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, 6.0, fill);
            let tint = if !enabled {
                color::TEXT_WEAK.gamma_multiply(0.45)
            } else if tool.active {
                color::ACCENT
            } else {
                color::TEXT
            };
            let icon = egui::Rect::from_center_size(rect.center(), egui::vec2(20.0, 20.0));
            icons::widget(icons::named(tool.icon), 20.0, tint).paint_at(ui, icon);
        }
        let name = tip(&tool.label, Some(tool.hotkey), &tool.hint);
        let response = match &tool.disabled {
            Some(reason) => response.on_hover_text(format!("{name}\n\nNot now: {reason}")),
            None => response.on_hover_text(name),
        };
        if response.clicked() {
            self.out.extend(tool.click());
        }
    }

    /// A full-sized ribbon button: its icon above its name, as high as
    /// two rows of small tools. A tool, or a box of references (picking
    /// on or off).
    fn ribbon_large(&mut self, ui: &mut egui::Ui, widget: &Widget<Message>, path: &[usize]) {
        let (icon, label, hint, enabled, active) = match widget {
            Widget::ToolButton(tool) => {
                let name = tip(&tool.label, Some(tool.hotkey), &tool.hint);
                let hint = match &tool.disabled {
                    Some(reason) => format!("{name}\n\nNot now: {reason}"),
                    None => name,
                };
                (
                    tool.icon,
                    tool.label.clone(),
                    hint,
                    tool.enabled(),
                    tool.active,
                )
            }
            Widget::ReferenceList(list) => {
                let active = self.picking == Some(path);
                let label = if active {
                    format!("{}: pick…", list.label)
                } else if list.values.is_empty() {
                    list.label.clone()
                } else {
                    format!("{} ({})", list.label, list.values.len())
                };
                let kinds: Vec<&str> = list.kinds.iter().map(|k| k.name()).collect();
                let hint = format!(
                    "Click, then pick in the model (again to remove): {}. Click here again to stop.",
                    kinds.join(", ")
                );
                ("project", label, hint, true, active)
            }
            _ => return,
        };
        let sense = if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let font = egui::FontId::proportional(11.5);
        let name = ui
            .painter()
            .layout_no_wrap(label.clone(), font.clone(), color::TEXT);
        let size = egui::vec2(
            LARGE_WIDTH.max(name.size().x + 10.0),
            TOOL_ROWS as f32 * (RIBBON_TOOL + 3.0) - 3.0,
        );
        let (rect, response) = ui.allocate_exact_size(size, sense);
        self.mark(ui, rect, path, Bit::Whole);
        if ui.is_rect_visible(rect) {
            let fill = if active {
                color::ACCENT.gamma_multiply(0.18)
            } else if response.is_pointer_button_down_on() {
                color::ACTIVE
            } else if response.hovered() && enabled {
                color::HOVER
            } else {
                egui::Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, 6.0, fill);
            let tint = if !enabled {
                color::TEXT_WEAK.gamma_multiply(0.45)
            } else if active {
                color::ACCENT
            } else {
                color::TEXT
            };
            let at = egui::pos2(rect.center().x, rect.top() + 8.0 + LARGE_ICON / 2.0);
            let icon_rect = egui::Rect::from_center_size(at, egui::vec2(LARGE_ICON, LARGE_ICON));
            icons::widget(icons::named(icon), LARGE_ICON, tint).paint_at(ui, icon_rect);
            ui.painter().text(
                egui::pos2(rect.center().x, rect.bottom() - 6.0),
                egui::Align2::CENTER_BOTTOM,
                &label,
                font,
                tint,
            );
        }
        if response.on_hover_text(hint).clicked() {
            match widget {
                Widget::ToolButton(tool) => {
                    self.out.extend(tool.click());
                }
                Widget::ReferenceList(_) => {
                    let active = self.picking == Some(path);
                    self.out
                        .push(Message::Pick((!active).then(|| path.to_vec())));
                }
                _ => {}
            }
        }
    }

    /// A field of a ribbon group, in one compact row.
    fn ribbon_field(&mut self, ui: &mut egui::Ui, field: &Widget<Message>, path: &mut Vec<usize>) {
        match field {
            // A few options with pictures: those, side by side, the
            // chosen one lit (radio buttons of icons).
            Widget::Choice(choice)
                if choice.pictured()
                    && choice.shown == workpiece_core::widgets::Shown::Auto
                    && choice.options.len() <= PICTURED =>
            {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (i, option) in choice.options.iter().enumerate() {
                        let chosen = i == choice.selected;
                        let enabled = choice.enabled.get(i).copied().unwrap_or(false);
                        let sense = if enabled {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        };
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(RIBBON_TOOL, RIBBON_TOOL), sense);
                        self.mark(ui, rect, path, Bit::Option(i));
                        let fill = if chosen {
                            color::ACCENT.gamma_multiply(0.18)
                        } else if response.hovered() && enabled {
                            color::HOVER
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        ui.painter().rect_filled(rect, 6.0, fill);
                        if chosen {
                            ui.painter().rect_stroke(
                                rect,
                                6.0,
                                egui::Stroke::new(1.0, color::ACCENT),
                                egui::StrokeKind::Inside,
                            );
                        }
                        let tint = if !enabled {
                            color::TEXT_WEAK.gamma_multiply(0.45)
                        } else if chosen {
                            color::ACCENT
                        } else {
                            color::TEXT
                        };
                        if let Some(Some(icon)) = choice.icons.get(i) {
                            let at =
                                egui::Rect::from_center_size(rect.center(), egui::vec2(20.0, 20.0));
                            icons::widget(icons::named(icon), 20.0, tint).paint_at(ui, at);
                        }
                        let key = choice.hotkeys.get(i).copied().flatten();
                        let hint = format!("{}: {option}", choice.label);
                        let response = response.on_hover_text(tip(option, key, &hint));
                        if response.clicked() && !chosen {
                            self.out.extend(choice.set(i));
                        }
                    }
                });
            }
            Widget::Choice(choice) => {
                ui.horizontal(|ui| {
                    caption(ui, &choice.label, choice.icon);
                    let selected = choice
                        .options
                        .get(choice.selected)
                        .cloned()
                        .unwrap_or_default();
                    let list = egui::ComboBox::from_id_salt(("ribbon-choice", path.clone()))
                        .selected_text(selected)
                        .width(96.0)
                        .show_ui(ui, |ui| self.listed(ui, choice, path));
                    self.mark(ui, list.response.rect, path, Bit::Whole);
                });
            }
            Widget::Label(label) if label.label.is_empty() => {
                // A status: wrapped narrow, so a long one does not push
                // the tools after it away.
                ui.scope(|ui| {
                    ui.set_max_width(RIBBON_NOTE);
                    let text = egui::RichText::new(&label.text).color(mood_color(label.mood));
                    ui.add(egui::Label::new(text).wrap());
                });
            }
            other => self.widget(ui, other, path),
        }
    }
}

/// What a row of a box of sets carries while it is dragged: the box (by
/// its widget path) and the set's place in it.
#[derive(Debug, Clone, PartialEq)]
struct SetDrag(Vec<usize>, usize);

/// The edited step's fields shown in the scene (`area`, as `camera` sees
/// it): each in a small frame beside where it stands.
pub fn pinned(
    ctx: &egui::Context,
    area: egui::Rect,
    camera: &workpiece_ui::model::Camera,
    dialog: &EditDialog,
    out: &mut Vec<Message>,
) {
    let view_proj = camera.view_proj(area.width() / area.height().max(1.0));
    for (k, (at, widget)) in dialog.pinned().enumerate() {
        // (Not what is behind the camera.)
        let clip = view_proj * at.extend(1.0);
        if clip.w <= 0.0 {
            continue;
        }
        let (x, y) = (clip.x / clip.w, clip.y / clip.w);
        let place = area.min
            + egui::vec2(
                (x + 1.0) / 2.0 * area.width(),
                (1.0 - y) / 2.0 * area.height(),
            );
        if !area.contains(place) {
            continue;
        }
        let shown = egui::Area::new(egui::Id::new(("pinned", k)))
            .fixed_pos(place + egui::vec2(8.0, -12.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(3))
                    .show(ui, |ui| {
                        ui.set_max_width(160.0);
                        let mut choose = None;
                        let mut fields = Fields {
                            picking: None,
                            picking_row: None,
                            out: &mut *out,
                            choose_file: &mut choose,
                            pointed: None,
                            cell: false,
                            pane: Pane::Pinned,
                        };
                        // (A path of its own, apart from the dialog's.)
                        fields.widget(ui, widget, &mut vec![usize::MAX - k]);
                    });
            });
        super::marks::note_over(shown.response.rect, k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a number is that is kept from -135 to -45, once `keys` are typed
    /// over it one a frame, and what each made of it.
    fn typed_over(keys: &str) -> (f64, Vec<f64>) {
        let ctx = egui::Context::default();
        let (mut now, mut said) = (-45.0_f64, Vec::new());
        let mut at = egui::Pos2::ZERO;
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut drawn = ctx.run_ui(input, |ui| {
                let (response, v) = typed_on(ui, egui::Id::new("held"), now, |ui, v| {
                    ui.add(exact(v, 4).speed(0.01))
                });
                at = response.rect.center();
                if response.changed() {
                    said.push(v);
                    now = v.clamp(-135.0, -45.0);
                }
            });
            drawn.textures_delta.clear();
            at
        };
        let at = frame(Vec::new());
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        // (Clicked, it takes the keyboard with all of it selected.)
        frame(Vec::new());
        for key in keys.chars() {
            frame(vec![egui::Event::Text(key.to_string())]);
            frame(Vec::new());
        }
        frame(vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        frame(Vec::new());
        (now, said)
    }

    #[test]
    fn what_is_typed_stays_where_the_number_stops_at_a_limit() {
        // (-9 is past the limit: it stands at -45 till the 0 comes.)
        assert_eq!(typed_over("-90.5").0, -90.5);
        assert_eq!(typed_over("-100").1.last(), Some(&-100.0));
        // Left past the limit, it is at that.
        assert_eq!(typed_over("-9").0, -45.0);
    }
}
