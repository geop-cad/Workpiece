//! The window's areas, each drawing its part of the view and collecting
//! the messages the user's input produces.

pub mod board;
pub mod command_search;
pub mod edit_dialog;
pub mod file_dialog;
#[cfg(target_os = "linux")]
pub mod film;
pub mod marks;
pub mod materials;
pub mod models;
pub mod overview;
pub mod picture;
pub mod previews;
pub mod properties;
pub mod ribbon;
pub mod table;
pub mod timeline;
pub mod viewport;

use eframe::egui;
use workpiece_core::{Hotkey, Key};

/// What shows when the pointer rests on a button: its name with its
/// hotkey, and what it does.
pub fn tip(label: &str, hotkey: Option<Hotkey>, hint: &str) -> String {
    let mut text = match hotkey {
        Some(hotkey) => format!("{label}  ({hotkey})"),
        None => label.to_owned(),
    };
    if !hint.is_empty() {
        text += "\n";
        text += hint;
    }
    text
}

/// Whether `hotkey` was pressed just now; the press is used up.
pub fn pressed(input: &mut egui::InputState, hotkey: Hotkey) -> bool {
    let key = match hotkey.key {
        Key::Char(c) => egui::Key::from_name(&c.to_string()),
        Key::Enter => Some(egui::Key::Enter),
        Key::Escape => Some(egui::Key::Escape),
        Key::Delete => Some(egui::Key::Delete),
        Key::Space => Some(egui::Key::Space),
        Key::Home => Some(egui::Key::Home),
    };
    let mut modifiers = egui::Modifiers::NONE;
    if hotkey.ctrl {
        modifiers |= egui::Modifiers::COMMAND;
    }
    if hotkey.shift {
        modifiers |= egui::Modifiers::SHIFT;
    }
    key.is_some_and(|key| input.consume_key(modifiers, key))
}

/// A slider that looks like one on the light panels: a grey rail, the
/// part up to the handle in the accent, a handle ringed in it. (The
/// theme's buttons are white on white; egui draws a slider's rail in a
/// button's colour.)
pub fn slider(ui: &mut egui::Ui, slider: egui::Slider<'_>) -> egui::Response {
    use crate::theme::color;
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.selection.bg_fill = color::ACCENT;
        let w = &mut v.widgets;
        w.inactive.bg_fill = color::BORDER;
        w.inactive.fg_stroke = egui::Stroke::new(1.5, color::ACCENT);
        for state in [&mut w.hovered, &mut w.active] {
            state.bg_fill = color::PANEL;
            state.fg_stroke = egui::Stroke::new(2.0, color::ACCENT);
        }
        ui.spacing_mut().slider_rail_height = 4.0;
        ui.add(slider.trailing_fill(true))
    })
    .inner
}

/// What the wheel, a trackpad and fingers on the screen ask of a view
/// this frame, told apart.
///
/// * A mouse's wheel is `wheel`: closer or farther, in points of
///   scrolling.
/// * Two fingers moved on a trackpad are `scroll`: the way what is seen
///   should go, in points. Pinched, they are `pinch`.
/// * Two fingers on a touch screen are `fingers`, moved, and `pinch`,
///   spread. One finger is the pointer, with `touch` set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gestures {
    /// A mouse wheel's scrolling, in points (up is positive).
    pub wheel: f32,
    /// Two fingers moved on a trackpad: how far, in points.
    pub scroll: egui::Vec2,
    /// How much larger things should show: 1 for as they are.
    pub pinch: f32,
    /// Two (or more) fingers moved on the screen: how far their middle
    /// went, in points.
    pub fingers: egui::Vec2,
    /// Two fingers turned about each other on the screen: by how much, in
    /// radians, clockwise as seen.
    pub twist: f32,
    /// Whether fingers are on the screen: one of them is the pointer.
    pub touch: bool,
    /// Whether more than one finger is on the screen.
    pub many: bool,
}

/// Which of a wheel and a trackpad the scrolling last came from, kept
/// from frame to frame: see [`Scrolled::gestures`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Scrolled {
    /// Until when (in seconds) scrolling is a trackpad's.
    trackpad_until: f64,
}

impl Scrolled {
    /// What the frame's input asks of a view (see [`Gestures`]).
    ///
    /// A wheel and a trackpad both scroll, and are told apart by how: a
    /// wheel turns in notches (whole lines, or forty points and more at
    /// once, straight up or down), a trackpad's fingers move by a few
    /// points and sideways too, and where the system says so, begin and
    /// end. Once fingers scroll, what follows shortly is theirs as well
    /// (a fast swipe moves far at once too).
    pub fn gestures(&mut self, ui: &egui::Ui) -> Gestures {
        ui.input(|i| {
            let mut scroll = egui::Vec2::ZERO;
            let mut wheel = false;
            for event in &i.events {
                let egui::Event::MouseWheel {
                    unit,
                    delta,
                    phase,
                    modifiers,
                } = event
                else {
                    continue;
                };
                // (With Ctrl it zooms: egui makes a pinch of it.)
                if modifiers.ctrl || modifiers.command {
                    continue;
                }
                let fingers = match unit {
                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => false,
                    egui::MouseWheelUnit::Point => {
                        *phase != egui::TouchPhase::Move
                            || delta.x != 0.0
                            || delta.y.fract() != 0.0
                            || delta.y.abs() < 40.0
                            || i.time < self.trackpad_until
                    }
                };
                if fingers {
                    self.trackpad_until = i.time + 0.4;
                    scroll += *delta;
                } else {
                    wheel = true;
                }
            }
            let trackpad = !wheel && i.time < self.trackpad_until;
            let many = i.multi_touch();
            Gestures {
                // (Smoothed, as egui gives it. Shift turns a wheel
                // sideways: either way it is the wheel.)
                wheel: if trackpad {
                    0.0
                } else {
                    i.smooth_scroll_delta.y + i.smooth_scroll_delta.x
                },
                scroll,
                pinch: i.zoom_delta(),
                fingers: many.map_or(egui::Vec2::ZERO, |m| m.translation_delta),
                twist: many.map_or(0.0, |m| m.rotation_delta),
                touch: i.any_touches(),
                many: many.is_some(),
            }
        })
    }
}

/// Whether the pointer is a finger: the last press was a touch on the
/// screen, not a mouse's button. (What is too small or too near
/// another for a finger is larger then, and what a finger drags to
/// scroll is not itself dragged.)
pub fn touch_mode(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp(egui::Id::new("touch mode")))
        .unwrap_or(false)
}

/// Keeps [`touch_mode`] as the frame's input has it: call once a frame.
pub fn note_touch(ctx: &egui::Context) {
    let now = ctx.input(|i| {
        if i.any_touches() {
            Some(true)
        } else if i.pointer.any_pressed() {
            Some(false)
        } else {
            None
        }
    });
    if let Some(now) = now {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("touch mode"), now));
    }
}
