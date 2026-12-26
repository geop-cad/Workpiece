//! The board: the sheet a step is edited on in place of the model (see
//! [`workpiece_core::handles::Board`]), looked at closer with the wheel
//! and moved with the right or middle button. What is on it is the
//! step's, true to size; what the pointer does on it is sent to the
//! step, which says what that changes. Nothing here knows what kind of
//! step it is.

use eframe::egui;
use workpiece_core::handles::{
    Board, CanvasEvent, CanvasEventKind, CanvasShape, CanvasView, Ink, Tone,
};
use workpiece_core::math::Point2;
use workpiece_ui::Message;

use crate::theme::color;

/// The colour of what is not on the sheet yet, shown as what it would
/// be.
const PREVIEW: egui::Color32 = egui::Color32::from_rgb(0, 110, 220);

/// The board's panel, and what it keeps between frames: how the sheet
/// is looked at, and the text typed into the field open on it.
#[derive(Default)]
pub struct BoardPanel {
    /// The step whose sheet was shown last: another is fitted to the
    /// panel anew.
    of: String,
    /// How large that sheet was: of another size it is fitted anew.
    sheet: [f64; 2],
    /// Pixels to a unit of the sheet; nothing until the sheet was
    /// fitted to the panel once.
    zoom: Option<f32>,
    /// Where the sheet's lower left corner is, in pixels from the
    /// panel's upper left.
    pan: egui::Vec2,
    /// The text field open on the sheet: what it is for, its text, and
    /// why that was not taken.
    entry: Option<(String, String, Option<String>)>,
    /// The kind of file the sheet was asked to be written as, by its
    /// extension: the application asks where to.
    pub export: Option<&'static str>,
    /// The sheet's fills and strokes as one mesh, made at one zoom (see
    /// [`Lines`]); and when the zoom last changed.
    lines: Option<Lines>,
    zoomed_at: f64,
    /// The sheet's pictures, sent to the screen once (as long as its ink
    /// is the same): each where it goes on the sheet.
    pictures: Option<(std::rc::Rc<Vec<Ink>>, Pictures)>,
    /// Which of a wheel and a trackpad scrolls.
    scrolled: super::Scrolled,
    /// Whether two fingers are on the sheet, or were since the last was
    /// lifted: they move it, and none of them is the step's pointer.
    fingers: bool,
}

/// A sheet's pictures as the screen has them: each from its lower left
/// to its upper right corner on the sheet.
type Pictures = Vec<(Point2, Point2, egui::TextureHandle)>;

/// What is on a sheet but its text, made into triangles once: a sheet
/// of thousands of lines is drawn each frame by moving them, not by
/// laying them out again. Made at `zoom` (pixels to a unit of the
/// sheet), its sheet's origin at (0, 0) — up is down on the screen.
struct Lines {
    /// The ink it was made of (as long as that is the same, so is it).
    of: std::rc::Rc<Vec<Ink>>,
    zoom: f32,
    mesh: egui::Mesh,
}

impl Lines {
    /// Makes the triangles of `ink` at `zoom`.
    fn of(ink: &std::rc::Rc<Vec<Ink>>, zoom: f32) -> Self {
        let mut mesh = egui::Mesh::default();
        let at = |p: &Point2| egui::pos2(p.x as f32 * zoom, -(p.y as f32) * zoom);
        let black = egui::Color32::from_rgb(12, 14, 18);
        for item in ink.iter() {
            match item {
                // (Drawn on their own, under all else.)
                Ink::Image { .. } => {}
                Ink::Fill { corners, colour } => {
                    let [r, g, b] = *colour;
                    let colour = egui::Color32::from_rgb(r, g, b);
                    let first = mesh.vertices.len() as u32;
                    for corner in corners {
                        mesh.colored_vertex(at(corner), colour);
                    }
                    mesh.add_triangle(first, first + 1, first + 2);
                }
                Ink::Stroke {
                    points,
                    width,
                    dashes,
                    preview,
                } => {
                    let colour = if *preview { PREVIEW } else { black };
                    let pen = (*width as f32 * zoom).max(0.7);
                    let path: Vec<egui::Pos2> = points.iter().map(at).collect();
                    if dashes.is_empty() {
                        for pair in path.windows(2) {
                            segment(&mut mesh, pair[0], pair[1], pen, colour);
                        }
                        continue;
                    }
                    // Dash by dash along it.
                    let (mut left, mut d) = ((dashes[0] as f32 * zoom).max(0.5), 0);
                    for pair in path.windows(2) {
                        let (a, b) = (pair[0], pair[1]);
                        let length = a.distance(b);
                        if length <= 0.0 {
                            continue;
                        }
                        let way = (b - a) / length;
                        let mut along = 0.0_f32;
                        while along < length {
                            let step = left.min(length - along);
                            if d % 2 == 0 {
                                segment(
                                    &mut mesh,
                                    a + way * along,
                                    a + way * (along + step),
                                    pen,
                                    colour,
                                );
                            }
                            along += step;
                            left -= step;
                            if left <= 1e-6 {
                                d += 1;
                                left = (dashes[d % dashes.len()] as f32 * zoom).max(0.5);
                            }
                        }
                    }
                }
                Ink::Text { .. } => {}
            }
        }
        Self {
            of: ink.clone(),
            zoom,
            mesh,
        }
    }

    /// The mesh drawn at `zoom`, the sheet's origin at `origin` on the
    /// screen.
    fn placed(&self, zoom: f32, origin: egui::Pos2) -> egui::Mesh {
        let scale = zoom / self.zoom;
        let mut mesh = self.mesh.clone();
        for v in &mut mesh.vertices {
            v.pos = origin + v.pos.to_vec2() * scale;
        }
        mesh
    }
}

/// A piece of a line from `a` to `b`, `width` pixels wide, as two
/// triangles (squared off half its width past each end, so that the
/// pieces of a path meet at its corners).
fn segment(mesh: &mut egui::Mesh, a: egui::Pos2, b: egui::Pos2, width: f32, colour: egui::Color32) {
    let length = a.distance(b);
    if length <= 1e-4 {
        return;
    }
    let way = (b - a) / length * (width / 2.0);
    let across = way.rot90();
    let (a, b) = (a - way, b + way);
    let first = mesh.vertices.len() as u32;
    for corner in [a - across, a + across, b + across, b - across] {
        mesh.colored_vertex(corner, colour);
    }
    mesh.add_triangle(first, first + 1, first + 2);
    mesh.add_triangle(first, first + 2, first + 3);
}

/// The colour of a tone of what a sketch draws, on paper.
fn tone_colour(tone: Tone) -> egui::Color32 {
    match tone {
        Tone::Free => egui::Color32::from_rgb(20, 90, 200),
        Tone::Constrained => egui::Color32::from_rgb(12, 14, 18),
        Tone::Construction => egui::Color32::from_rgb(130, 136, 146),
        Tone::Projected => egui::Color32::from_rgb(140, 70, 170),
        Tone::Hover => egui::Color32::from_rgb(240, 140, 0),
        Tone::Selected => egui::Color32::from_rgb(225, 95, 0),
        Tone::Conflict => egui::Color32::from_rgb(210, 30, 30),
        Tone::Dimension => egui::Color32::from_rgb(40, 60, 90),
        Tone::Preview => egui::Color32::from_rgb(60, 130, 230),
        Tone::Badge => egui::Color32::from_rgb(40, 130, 90),
        Tone::Glow => egui::Color32::from_rgb(255, 214, 170),
    }
}

/// Paints what a step draws over its sheet, sized in pixels.
fn overlay(
    painter: &egui::Painter,
    shapes: &[CanvasShape],
    to_screen: &dyn Fn(Point2) -> egui::Pos2,
) {
    for shape in shapes {
        match shape {
            CanvasShape::Polyline {
                points,
                tone,
                width,
                dashed,
            } => {
                let points: Vec<egui::Pos2> = points.iter().map(|p| to_screen(*p)).collect();
                let pen = egui::Stroke::new(*width, tone_colour(*tone));
                if *dashed {
                    painter.add(egui::Shape::dashed_line(&points, pen, 6.0, 4.0));
                } else {
                    painter.add(egui::Shape::line(points, pen));
                }
            }
            CanvasShape::Dot { at, tone, size } => {
                painter.circle_filled(to_screen(*at), size / 2.0, tone_colour(*tone));
            }
            CanvasShape::Arrowhead {
                tip,
                direction,
                tone,
            } => {
                let tip = to_screen(*tip);
                let way = egui::vec2(direction.x as f32, -(direction.y as f32)).normalized();
                let across = way.rot90() * (11.0 * libm::tanf(7.5_f32.to_radians()));
                let back = tip - way * 11.0;
                painter.add(egui::Shape::convex_polygon(
                    vec![tip, back + across, back - across],
                    tone_colour(*tone),
                    egui::Stroke::NONE,
                ));
            }
            CanvasShape::Text {
                at,
                along,
                text,
                upper,
                lower,
                tone,
                badge,
            } => {
                let ink = tone_colour(*tone);
                let angle = -(libm::atan2(along.y, along.x) as f32);
                let (sin, cos) = libm::sincosf(angle);
                let turned =
                    |v: egui::Vec2| egui::vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos);
                let size = if *badge { 10.0 } else { 12.5 };
                let main =
                    painter.layout_no_wrap(text.clone(), egui::FontId::proportional(size), ink);
                let small = |t: &String| {
                    painter.layout_no_wrap(t.clone(), egui::FontId::proportional(9.0), ink)
                };
                let (up, low) = (small(upper), small(lower));
                let wide = main.size().x + up.size().x.max(low.size().x);
                let centre = to_screen(*at);
                let start = centre - turned(egui::vec2(wide / 2.0, main.size().y / 2.0));
                if *badge {
                    let bg = egui::Rect::from_center_size(centre, main.size()).expand(2.0);
                    painter.rect_filled(bg, 2.0, egui::Color32::from_white_alpha(230));
                    painter.rect_stroke(
                        bg,
                        2.0,
                        egui::Stroke::new(0.7, ink),
                        egui::StrokeKind::Inside,
                    );
                }
                let after = main.size().x + 1.0;
                let high = main.size().y;
                painter.add(egui::epaint::TextShape::new(start, main, ink).with_angle(angle));
                for (galley, down) in [(up, -2.0), (low, high - 10.0)] {
                    painter.add(
                        egui::epaint::TextShape::new(
                            start + turned(egui::vec2(after, down)),
                            galley,
                            ink,
                        )
                        .with_angle(angle),
                    );
                }
            }
        }
    }
}

/// Paints the sheet: the paper, then what is on it (its pictures, its
/// fills and strokes from `lines`, made at about this zoom).
fn paint(
    painter: &egui::Painter,
    rect: egui::Rect,
    board: &Board<Message>,
    to_screen: &dyn Fn(Point2) -> egui::Pos2,
    zoom: f32,
    (lines, pictures): (&Lines, &[(Point2, Point2, egui::TextureHandle)]),
) {
    painter.rect_filled(rect, 0.0, egui::Color32::from_rgb(214, 217, 222));
    let paper = egui::Rect::from_two_pos(
        to_screen(Point2::ZERO),
        to_screen(Point2::from_array(board.size)),
    );
    painter.rect_filled(
        paper.translate(egui::vec2(3.0, 3.0)),
        0.0,
        egui::Color32::from_black_alpha(40),
    );
    painter.rect_filled(paper, 0.0, egui::Color32::WHITE);
    let black = egui::Color32::from_rgb(12, 14, 18);
    for (lo, hi, texture) in pictures {
        let at = egui::Rect::from_two_pos(to_screen(*lo), to_screen(*hi));
        let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(texture.id(), at, whole, egui::Color32::WHITE);
    }
    painter.add(lines.placed(zoom, to_screen(Point2::ZERO)));
    for ink in board.ink.iter() {
        match ink {
            Ink::Fill { .. } | Ink::Stroke { .. } | Ink::Image { .. } => {}
            Ink::Text {
                at,
                text,
                height,
                anchor,
                angle,
                room,
                preview,
            } => {
                // (The capitals of the interface's letters are about
                // 0.7 of their size high.)
                let cap = *height as f32 * zoom;
                let size = cap / 0.7;
                if size < 2.0 {
                    continue;
                }
                let colour = if *preview { PREVIEW } else { black };
                let font = egui::FontId::proportional(size);
                let mut galley = painter.layout_no_wrap(text.clone(), font, colour);
                // (No wider than the sheet lays it out, so that what
                // follows it on its line is not written over it.)
                let room = *room as f32 * zoom;
                if galley.size().x > room * 1.01 && room > 0.0 {
                    let smaller = size * room / galley.size().x;
                    let font = egui::FontId::proportional(smaller);
                    galley = painter.layout_no_wrap(text.clone(), font, colour);
                }
                // Where its upper left corner is, turned about the
                // point it is set by: on the screen up is down, and a
                // turn the other way.
                let angle = -(*angle as f32);
                let (sin, cos) = libm::sincosf(angle);
                let baseline = galley.size().y * 0.80;
                let dx = -(anchor[0] as f32) * galley.size().x;
                let dy = -(baseline - anchor[1] as f32 * cap);
                let corner = to_screen(*at) + egui::vec2(dx * cos - dy * sin, dx * sin + dy * cos);
                painter.add(egui::epaint::TextShape::new(corner, galley, colour).with_angle(angle));
            }
        }
    }
}

impl BoardPanel {
    /// Where the point `at` of the sheet is on the window, of a panel
    /// that shows it in `rect`; nothing before it was drawn.
    #[cfg(target_os = "linux")]
    pub fn on_window(&self, rect: egui::Rect, at: Point2) -> Option<egui::Pos2> {
        let zoom = self.zoom?;
        Some(rect.min + self.pan + egui::vec2(at.x as f32 * zoom, -(at.y as f32) * zoom))
    }

    /// Shows the sheet `board` of the step `of`, and sends what the
    /// pointer does on it.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        of: &str,
        board: &Board<Message>,
        out: &mut Vec<Message>,
    ) {
        let rect = ui.max_rect();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        super::marks::note(ui, rect, || super::marks::Mark::Board);
        let [w, h] = board.size.map(|s| s as f32);
        if self.of != of {
            self.of = of.to_owned();
            self.zoom = None;
            self.entry = None;
        }
        // (Another sheet size: what was seen of the last says nothing.)
        if self.sheet != board.size {
            self.sheet = board.size;
            self.zoom = None;
        }
        // Fitted to the panel the first time.
        let zoom = *self.zoom.get_or_insert_with(|| {
            let zoom = ((rect.width() - 40.0) / w)
                .min((rect.height() - 40.0) / h)
                .max(0.1);
            self.pan = egui::vec2(
                (rect.width() - w * zoom) / 2.0,
                (rect.height() + h * zoom) / 2.0,
            );
            zoom
        });
        let pan = self.pan;
        let to_sheet = move |p: egui::Pos2| {
            let d = p - rect.min - pan;
            Point2::new(f64::from(d.x / zoom), f64::from(-d.y / zoom))
        };
        // The wheel looks closer where the pointer is, and so does a
        // pinch (on a trackpad, or of two fingers on the screen); the
        // right or the middle button moves the sheet, and so do two
        // fingers, on a trackpad or on the screen.
        let gestures = self.scrolled.gestures(ui);
        let down = ui.input(|i| i.pointer.any_down());
        if gestures.many && (response.hovered() || self.fingers) {
            self.fingers = true;
        } else if !down && !gestures.touch {
            self.fingers = false;
        }
        let at = response
            .hover_pos()
            .or_else(|| ui.input(|i| i.multi_touch().map(|m| m.center_pos)))
            .filter(|p| rect.contains(*p));
        if let Some(pointer) = at {
            let factor = libm::expf(gestures.wheel * 0.004) * gestures.pinch;
            if factor != 1.0 {
                let new = (zoom * factor).clamp(0.2, 60.0);
                let at = pointer - rect.min;
                self.pan = at - (at - self.pan) * (new / zoom);
                self.zoom = Some(new);
            }
            if !gestures.touch {
                self.pan += gestures.scroll;
            }
        }
        if self.fingers {
            self.pan += gestures.fingers;
        }
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            self.pan += response.drag_delta();
        }
        let painter = ui.painter_at(rect);
        // The lines as made: again for other ink, or once the zoom has
        // rested at another (while it changes, those made are scaled).
        let now = ui.input(|i| i.time);
        if self.zoom != Some(zoom) {
            self.zoomed_at = now;
        }
        let zoom = self.zoom.unwrap_or(zoom);
        let stale = self.lines.as_ref().is_none_or(|l| {
            !std::rc::Rc::ptr_eq(&l.of, &board.ink)
                || (l.zoom != zoom && now - self.zoomed_at > 0.15)
        });
        if stale {
            self.lines = Some(Lines::of(&board.ink, zoom));
        } else if self.lines.as_ref().is_some_and(|l| l.zoom != zoom) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(160));
        }
        let to_screen = {
            let pan = self.pan;
            move |p: Point2| rect.min + pan + egui::vec2(p.x as f32 * zoom, -(p.y as f32) * zoom)
        };
        let fresh = self
            .pictures
            .as_ref()
            .is_none_or(|(of, _)| !std::rc::Rc::ptr_eq(of, &board.ink));
        if fresh {
            let mut pictures = Pictures::new();
            for (k, ink) in board.ink.iter().enumerate() {
                if let Ink::Image { lo, hi, size, rgb } = ink {
                    let image = egui::ColorImage::from_rgb(*size, rgb);
                    let texture = ui.ctx().load_texture(
                        format!("sheet picture {k}"),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    pictures.push((*lo, *hi, texture));
                }
            }
            self.pictures = Some((board.ink.clone(), pictures));
        }
        let lines = self.lines.as_ref().expect("made above");
        let pictures = self
            .pictures
            .as_ref()
            .map_or(&[][..], |(_, p)| p.as_slice());
        paint(&painter, rect, board, &to_screen, zoom, (lines, pictures));
        let view = CanvasView {
            pixel: f64::from(1.0 / zoom),
            right: Point2::X,
            up: Point2::Y,
            middle: to_sheet(rect.center()),
        };
        overlay(&painter, &(board.draw)(&view), &to_screen);
        // (Where what can be dragged is, for the browser's tests.)
        #[cfg(target_arch = "wasm32")]
        for (name, at) in &board.named {
            crate::web::seen(name, to_screen(*at));
        }

        // What the pointer does on the sheet is the step's.
        let pointer = response.hover_pos().map(to_sheet);
        let add = ui.input(|i| i.modifiers.ctrl || i.modifiers.shift);
        // (Shift or Alt held: what is drawn goes free of snapping.)
        let free = ui.input(|i| i.modifiers.shift || i.modifiers.alt);
        let mut send = |kind: CanvasEventKind, at: Point2| {
            out.push(Message::Board(CanvasEvent {
                kind,
                at,
                add,
                free,
                view,
            }));
        };
        let primary = egui::PointerButton::Primary;
        let origin = ui.input(|i| i.pointer.press_origin()).map(to_sheet);
        // (Two fingers move the sheet: none of them is the step's.)
        if let Some(p) = pointer.filter(|_| !self.fingers) {
            if response.drag_started_by(primary) {
                send(CanvasEventKind::Press, origin.unwrap_or(p));
            }
            if response.dragged_by(primary) {
                send(CanvasEventKind::Drag, p);
            } else if response.drag_stopped_by(primary) {
                send(CanvasEventKind::Release, p);
            } else if response.double_clicked() {
                send(CanvasEventKind::DoubleClick, p);
            } else if response.clicked() {
                send(CanvasEventKind::Click, p);
            } else if response.clicked_by(egui::PointerButton::Secondary) {
                send(CanvasEventKind::Next, p);
            } else if !response.dragged() {
                send(CanvasEventKind::Hover, p);
            }
        }
        // What is under the pointer, said beside it (over the dialogs,
        // as a tooltip is).
        if let (Some(tip), Some(at)) = (&board.tip, response.hover_pos()) {
            let top = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("board tip"),
            ));
            let galley =
                top.layout_no_wrap(tip.clone(), egui::FontId::proportional(12.0), color::TEXT);
            let at = at + egui::vec2(14.0, 14.0);
            let bg = egui::Rect::from_min_size(at, galley.size()).expand2(egui::vec2(6.0, 3.0));
            top.rect_filled(bg, 4.0, color::PANEL.gamma_multiply(0.92));
            top.rect_stroke(
                bg,
                4.0,
                egui::Stroke::new(1.0, color::BORDER),
                egui::StrokeKind::Inside,
            );
            top.galley(at, galley, color::TEXT);
        }
        // What cannot be drawn is said at the bottom.
        if let Some(problem) = &board.problem {
            painter.text(
                rect.left_bottom() + egui::vec2(12.0, -12.0),
                egui::Align2::LEFT_BOTTOM,
                problem,
                egui::FontId::proportional(13.0),
                color::ERROR,
            );
        }
        // The files it can be written as, at its upper right corner.
        if !board.exports.is_empty() {
            egui::Area::new(egui::Id::new("board export"))
                .order(egui::Order::Foreground)
                .pivot(egui::Align2::RIGHT_TOP)
                .fixed_pos(rect.right_top() + egui::vec2(-12.0, 10.0))
                .show(ui.ctx(), |ui| {
                    ui.menu_button(egui::RichText::new("⎙ Export").size(12.0), |ui| {
                        for export in &board.exports {
                            if ui.button(format!("{}…", export.label)).clicked() {
                                self.export = Some(export.extension);
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text("Write the sheet as a file, true to size");
                });
        }
        // The field a value is typed in, where it stands on the sheet.
        let Some(input) = &board.input else {
            self.entry = None;
            return;
        };
        let fresh = self.entry.as_ref().map(|e| &e.0) != Some(&input.key);
        if fresh {
            self.entry = Some((input.key.clone(), input.text.clone(), None));
        }
        let Some((_, text, error)) = &mut self.entry else {
            return;
        };
        let mut entered = false;
        egui::Area::new(egui::Id::new("board entry"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(to_screen(input.at))
            .constrain_to(rect)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(3))
                    .show(ui, |ui| {
                        let edit = egui::TextEdit::singleline(text)
                            .desired_width(96.0)
                            .horizontal_align(egui::Align::Center);
                        let mut output = edit.show(ui);
                        if fresh {
                            output.response.request_focus();
                            let all = egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(text.chars().count()),
                            );
                            output.state.cursor.set_char_range(Some(all));
                            output.state.store(ui.ctx(), output.response.id);
                        }
                        if output.response.changed() {
                            *error = None;
                        }
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let away = ui.input(|i| i.pointer.any_pressed());
                        entered = output.response.lost_focus() && (enter || away);
                        if entered && enter {
                            output.response.request_focus();
                        }
                        if let Some(error) = error {
                            ui.colored_label(color::ERROR, error.as_str());
                        }
                    });
            });
        if entered {
            match input.enter(text) {
                Ok(message) => out.push(message),
                Err(why) => *error = Some(why),
            }
        }
    }
}
