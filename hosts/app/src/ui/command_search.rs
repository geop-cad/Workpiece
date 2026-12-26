//! The command search, at the top right of the window: every command of
//! the ribbon, of every tab, and of the File menu, found by what it is
//! called (or what it does) and done from there. Ctrl+K goes to it; the
//! arrow keys choose among what it found, Enter does it, Escape leaves.

use eframe::egui;
use workpiece_ui::{Message, Model};

use crate::theme::color;

/// Goes to the search, from anywhere.
pub const KEYS: &str = "Ctrl+K";

/// How wide the search box is.
pub const WIDTH: f32 = 220.0;

/// How many commands a search shows at most.
const SHOWN: usize = 12;

/// What the film of how a part is made is called, and what it is.
pub const FILM: &str = "Tutorial film…";
pub const FILM_HINT: &str = "A film of how this part is made by hand, click by click: worked out \
                             from the part, and opening with what comes of it";

/// What the search does that is the window's own, not the model's: the
/// File menu's commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileCommand {
    New,
    Open,
    Save,
    SaveAs,
    Export,
    Film,
    Close,
}

impl FileCommand {
    /// The File menu's commands: what each is called, what it does, its
    /// keys, and whether it needs a part open.
    const ALL: [(Self, &'static str, &'static str, &'static str, bool); 7] = [
        (
            Self::New,
            "New part",
            "Make a new, empty part",
            "Ctrl+N",
            false,
        ),
        (
            Self::Open,
            "Open…",
            "Open a part from a file",
            "Ctrl+O",
            false,
        ),
        (
            Self::Save,
            "Save",
            "Write the part to its file",
            "Ctrl+S",
            true,
        ),
        (
            Self::SaveAs,
            "Save as…",
            "Write the part to another file",
            "Ctrl+Shift+S",
            true,
        ),
        (
            Self::Export,
            "Export…",
            "Write the part as STEP, STL or another file for other programs",
            "",
            true,
        ),
        (Self::Film, FILM, FILM_HINT, "", true),
        (Self::Close, "Close", "Close the part", "Ctrl+W", true),
    ];
}

/// What the search is at: what is typed, and which of what it found is
/// chosen.
#[derive(Clone, Default)]
struct State {
    query: String,
    chosen: usize,
}

/// One command found.
struct Found<'a> {
    label: &'a str,
    /// Where it is: its tab and group, or the File menu.
    place: String,
    hint: &'a str,
    keys: Option<&'a str>,
    enabled: bool,
    does: Does<'a>,
}

enum Does<'a> {
    Model(&'a [Message]),
    File(FileCommand),
}

/// Draws the search box, and while it is being typed in, what it found
/// below it. The model's commands a choice does go to `out`; a File
/// command is handed back.
pub fn show(
    ui: &mut egui::Ui,
    model: &Model,
    open: bool,
    out: &mut Vec<Message>,
) -> Option<FileCommand> {
    let memory = ui.id().with("command search");
    let mut state: State = ui.data(|d| d.get_temp(memory)).unwrap_or_default();
    let edit = egui::TextEdit::singleline(&mut state.query)
        .hint_text(format!("Search commands  {KEYS}"))
        .desired_width(WIDTH);
    let response = ui.add(edit);
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) {
        response.request_focus();
    }
    if response.changed() {
        state.chosen = 0;
    }
    let mut chosen = None;
    // (Shown while it is typed in; and in the frame it lost the keyboard,
    // so that a click on what it found counts.)
    if response.has_focus() || response.lost_focus() {
        let commands = workpiece_ui::view::commands(model);
        let mut found: Vec<Found> = Vec::new();
        let files: Vec<_> = FileCommand::ALL.iter().collect();
        for (file, label, hint, keys, needs_part) in files {
            let rank = file_rank(label, hint, &state.query);
            if rank.is_some() {
                found.push(Found {
                    label,
                    place: "File".to_owned(),
                    hint,
                    keys: (!keys.is_empty()).then_some(*keys),
                    enabled: open || !needs_part,
                    does: Does::File(*file),
                });
            }
        }
        for command in workpiece_ui::view::search(&commands, &state.query) {
            let place = match (command.tab, command.group) {
                (Some(tab), "") => tab.label().to_owned(),
                (Some(tab), group) => format!("{} · {group}", tab.label()),
                (None, _) => String::new(),
            };
            found.push(Found {
                label: &command.label,
                place,
                hint: command.hint,
                keys: command.keys.as_deref(),
                enabled: command.enabled,
                does: Does::Model(&command.messages),
            });
        }
        // (The File menu's only where they are what is asked for: else
        // the model's first.)
        if !state.query.trim().is_empty() {
            found.sort_by_key(|f| matches!(f.does, Does::File(_)) && !named(f.label, &state.query));
        }
        found.truncate(SHOWN);
        let count = found.len();
        if count > 0 {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
                state.chosen = (state.chosen + 1) % count;
            }
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
                state.chosen = (state.chosen + count - 1) % count;
            }
        }
        state.chosen = state.chosen.min(count.saturating_sub(1));
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if enter && found.get(state.chosen).is_some_and(|f| f.enabled) {
            chosen = Some(state.chosen);
        }
        if !escape && chosen.is_none() {
            let at = response.rect.left_bottom() + egui::vec2(0.0, 4.0);
            let width = 380.0_f32.max(response.rect.width());
            // (Kept inside the window: it hangs from the box's right.)
            let right = ui.ctx().content_rect().right() - 8.0;
            let at = egui::pos2(at.x.min(right - width), at.y);
            egui::Area::new(memory.with("found"))
                .order(egui::Order::Foreground)
                .fixed_pos(at)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(width);
                        if found.is_empty() {
                            ui.weak("No command is called that");
                        }
                        for (n, f) in found.iter().enumerate() {
                            if row(ui, f, n == state.chosen).clicked() && f.enabled {
                                chosen = Some(n);
                            }
                        }
                    });
                });
        }
        if let Some(n) = chosen {
            let file = match found[n].does {
                Does::Model(messages) => {
                    out.extend(messages.iter().cloned());
                    None
                }
                Does::File(file) => Some(file),
            };
            state = State::default();
            response.surrender_focus();
            ui.data_mut(|d| d.insert_temp(memory, state));
            return file;
        }
        if escape {
            state = State::default();
            response.surrender_focus();
        }
    }
    ui.data_mut(|d| d.insert_temp(memory, state));
    None
}

/// One command found, as a row: its label, where it is, and its keys;
/// what it does, where the pointer rests on it.
fn row(ui: &mut egui::Ui, found: &Found, chosen: bool) -> egui::Response {
    let height = 24.0;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    if chosen || response.hovered() {
        ui.painter().rect_filled(rect, 4.0, color::HOVER);
    }
    let text = if found.enabled {
        color::TEXT
    } else {
        color::TEXT_WEAK
    };
    let left = rect.left_center() + egui::vec2(8.0, 0.0);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::TextStyle::Small.resolve(ui.style());
    let label = ui
        .painter()
        .text(left, egui::Align2::LEFT_CENTER, found.label, font, text);
    if !found.place.is_empty() {
        ui.painter().text(
            label.right_center() + egui::vec2(8.0, 0.0),
            egui::Align2::LEFT_CENTER,
            &found.place,
            small.clone(),
            color::TEXT_WEAK,
        );
    }
    if let Some(keys) = found.keys {
        ui.painter().text(
            rect.right_center() - egui::vec2(8.0, 0.0),
            egui::Align2::RIGHT_CENTER,
            keys,
            small,
            color::TEXT_WEAK,
        );
    }
    let response = response.on_hover_text(found.hint);
    if found.enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response.on_hover_text("Not now: nothing it would work on")
    }
}

/// Whether `query` is what `label` says (a word of it starts so).
fn named(label: &str, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    label
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| !query.is_empty() && word.starts_with(&query))
}

/// Whether `query` finds a File command: by its label, or a word of what
/// it does.
fn file_rank(label: &str, hint: &str, query: &str) -> Option<()> {
    let q = query.trim().to_lowercase();
    (q.is_empty()
        || label.to_lowercase().contains(&q)
        || workpiece_ui::view::starts_a_word(hint, &q))
    .then_some(())
}
