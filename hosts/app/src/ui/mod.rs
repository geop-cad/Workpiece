//! The window's areas, each drawing its part of the view and collecting
//! the messages the user's input produces.

pub mod board;
pub mod edit_dialog;
pub mod file_dialog;
pub mod materials;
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
