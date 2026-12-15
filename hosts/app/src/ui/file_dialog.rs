//! A file dialog for part files: a folder's folders and part files, each
//! file a card with a preview of its part; the system's places at the
//! side, the folder's path above (each folder of it a step back up).
//! Choose a file, or (to save) type a new name. (In a browser, the files
//! in the page's memory, in one list.)

use std::path::{Path, PathBuf};

use eframe::egui;

use super::previews::{Previews, Shown};
use crate::files;
use crate::icons;
use crate::theme::color;

/// How large a file's card is, and the preview on it.
const CARD: egui::Vec2 = egui::vec2(148.0, 136.0);
const THUMB: egui::Vec2 = egui::vec2(136.0, 102.0);

/// What the dialog is for.
#[derive(Debug, Clone, PartialEq)]
pub enum Purpose {
    /// Open a part.
    Open,
    /// Save the active part under a new name.
    SaveAs,
    /// Fill the edit dialog's file field at this widget path.
    Field(Vec<usize>),
    /// Name a new part, to add to the one worked on.
    NewPart,
    /// Name the file the part's bodies are written to for other
    /// programs: STEP, or what the name's ending says (`.stl`, `.obj`, ...).
    Export,
}

/// An open file dialog.
pub struct FileDialog {
    /// What it is for.
    pub purpose: Purpose,
    name: String,
    /// The folder shown (whole); none in a browser, where the files are
    /// those in the page's memory.
    dir: Option<PathBuf>,
    /// Its folders, by name.
    folders: Vec<String>,
    /// Its files, by the paths the program reads them by.
    files: Vec<String>,
    /// The system's places, offered at the side.
    places: Vec<(String, PathBuf)>,
    /// Whether it has not been drawn yet: its name field then takes the
    /// keyboard, the name selected.
    fresh: bool,
    /// Whether the files shown changed: their previews are looked at
    /// again.
    fresh_cards: bool,
}

impl FileDialog {
    /// A dialog for `purpose`, starting at `name`.
    pub fn new(purpose: Purpose, name: &str) -> Self {
        let placing = matches!(purpose, Purpose::Field(_));
        let mut made = Self {
            name: name.to_owned(),
            dir: None,
            folders: Vec::new(),
            files: Vec::new(),
            places: Vec::new(),
            fresh: true,
            fresh_cards: true,
            purpose,
        };
        if workpiece_core::files::IN_MEMORY {
            made.files = files::list(placing);
        } else {
            made.places = files::places();
            made.enter(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        }
        made
    }

    /// Shows the folder `dir`.
    fn enter(&mut self, dir: PathBuf) {
        let dir = dir.canonicalize().unwrap_or(dir);
        let placing = matches!(self.purpose, Purpose::Field(_));
        (self.folders, self.files) = files::folder(&dir, placing);
        self.dir = Some(dir);
        self.fresh_cards = true;
    }

    /// The file the name stands for: a part file — or, exporting, a
    /// STEP file unless its name ends as another kind does.
    fn chosen(&self) -> String {
        let name = if self.purpose != Purpose::Export {
            files::with_extension(&self.name)
        } else {
            let name = self.name.trim();
            let lower = name.to_lowercase();
            if [
                ".step", ".stp", ".igs", ".iges", ".dxf", ".pdf", ".nc", ".tap", ".png",
            ]
            .iter()
            .chain(&workpiece_rasterize::mesh_files::ENDINGS)
            .any(|e| lower.ends_with(e))
            {
                name.to_owned()
            } else {
                format!("{name}.step")
            }
        };
        // In the folder shown, by the path the program reads it by (a
        // file clicked is named so already).
        match &self.dir {
            Some(_) if self.files.contains(&name) => name,
            Some(dir) if !Path::new(&name).is_absolute() => files::path_for(&dir.join(&name)),
            _ => name,
        }
    }

    /// The folders, places and path bar: where the folder shown goes to
    /// next, if one of them is clicked.
    fn browse(&self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        let mut go = None;
        // The path: up, then each folder of it back to the root.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if ui
                .add_enabled(dir.parent().is_some(), egui::Button::new("⬆").small())
                .on_hover_text("Up to the folder this one is in (Backspace)")
                .clicked()
            {
                go = dir.parent().map(Path::to_path_buf);
            }
            ui.add_space(4.0);
            let mut so_far = PathBuf::new();
            let parts: Vec<_> = dir.components().collect();
            for (k, part) in parts.iter().enumerate() {
                so_far.push(part);
                let label = match part {
                    std::path::Component::RootDir => "/".to_owned(),
                    other => other
                        .as_os_str()
                        .to_string_lossy()
                        .trim_end_matches('\\')
                        .to_owned(),
                };
                if label.is_empty() {
                    continue;
                }
                let last = k + 1 == parts.len();
                let text = egui::RichText::new(label);
                let text = if last {
                    text.color(color::ACCENT).strong()
                } else {
                    text
                };
                if ui.add(egui::Button::new(text).frame(false)).clicked() && !last {
                    go = Some(so_far.clone());
                }
                if !last
                    && !matches!(
                        part,
                        std::path::Component::RootDir | std::path::Component::Prefix(_)
                    )
                {
                    ui.weak("/");
                }
            }
        });
        go
    }

    /// The system's places, at the side: where the folder shown goes to,
    /// if one is clicked.
    fn sidebar(&self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let mut go = None;
        ui.vertical(|ui| {
            ui.set_width(150.0);
            ui.label(
                egui::RichText::new("Places")
                    .size(11.5)
                    .color(color::TEXT_WEAK),
            );
            for (label, path) in &self.places {
                let here = self
                    .dir
                    .as_ref()
                    .is_some_and(|d| d == &path.canonicalize().unwrap_or(path.clone()));
                let row = ui
                    .add(egui::Button::selectable(here, label.as_str()))
                    .on_hover_text(path.display().to_string());
                if row.clicked() {
                    go = Some(path.clone());
                }
            }
        });
        go
    }

    /// Draws the dialog. `Some(Some(path))` when a file is chosen,
    /// `Some(None)` when cancelled.
    pub fn show(&mut self, ctx: &egui::Context, previews: &mut Previews) -> Option<Option<String>> {
        if std::mem::take(&mut self.fresh_cards) {
            previews.look_again(&self.files);
        }
        previews.work();
        let saving = matches!(
            self.purpose,
            Purpose::SaveAs | Purpose::NewPart | Purpose::Export
        );
        let title = match self.purpose {
            Purpose::Open => "Open part",
            Purpose::SaveAs => "Save part as",
            Purpose::Field(_) => "Choose a part or a STEP file",
            Purpose::NewPart => "Name the new part",
            Purpose::Export => {
                "Export by the name's ending: STEP (.step) or IGES (.igs); a mesh (.stl, .3mf, .obj, .ply, .off, .glb, .gltf, .amf, .wrl, .x3d, .dae, .usda); a drawing (.dxf, .pdf); a cut path (.nc), a milling path (.tap); or, of a Render step, a picture (.png)"
            }
        };
        let mut result = None;
        let mut go: Option<PathBuf> = None;
        egui::Modal::new(egui::Id::new("file-dialog")).show(ctx, |ui| {
            let side = if self.dir.is_some() { 150.0 + 12.0 } else { 0.0 };
            ui.set_width(4.0 * (CARD.x + 6.0) + 10.0 + side);
            ui.heading(title);
            if self.dir.is_none() {
                ui.weak("The files in this page's memory: those opened, and examples. Saving downloads the file.");
            }
            go = go.take().or(self.browse(ui));
            ui.separator();
            // (The row as high as three rows of cards: a separator in it takes the row's height,
            // and a modal grows to what it holds — sized by what is in it, the two would grow each
            // other a little every frame.)
            let high = 3.0 * (CARD.y + 6.0);
            ui.horizontal_top(|ui| {
                ui.set_height(high);
                if self.dir.is_some() {
                    go = go.take().or(self.sidebar(ui));
                    ui.add_sized([8.0, high], egui::Separator::default().vertical());
                }
                egui::ScrollArea::vertical()
                    .max_height(high)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if self.files.is_empty() && self.folders.is_empty() {
                            ui.weak("No folders or part files here.");
                        }
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                        ui.horizontal_wrapped(|ui| {
                            for folder in &self.folders {
                                let response = folder_card(ui, folder);
                                if response.double_clicked() || response.clicked() {
                                    go = self.dir.as_ref().map(|d| d.join(folder));
                                }
                            }
                            let chosen = self.chosen();
                            for file in &self.files {
                                let response = card(ui, previews, file, chosen == *file);
                                if response.clicked() {
                                    self.name = file.rsplit('/').next().unwrap_or(file).to_owned();
                                }
                                if response.double_clicked() {
                                    result = Some(Some(file.clone()));
                                }
                            }
                        });
                    });
            });
            // Backspace (while no field takes the keyboard) goes up.
            let typing = ui.ctx().memory(|m| m.focused().is_some());
            if !typing && ui.input(|i| i.key_pressed(egui::Key::Backspace)) {
                go = go.take().or_else(|| self.dir.as_ref()?.parent().map(Path::to_path_buf));
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Name");
                let mut output = egui::TextEdit::singleline(&mut self.name)
                    .desired_width(240.0)
                    .show(ui);
                if std::mem::take(&mut self.fresh) {
                    // Typing right away names the file; the extension
                    // stays.
                    output.response.request_focus();
                    let stem = self.name.rsplit_once('.').map_or(&*self.name, |n| n.0);
                    let all = egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(stem.chars().count()),
                    );
                    output.state.cursor.set_char_range(Some(all));
                    output.state.store(ui.ctx(), output.response.id);
                }
                let field = output.response;
                // (Enter does what the button does, when it can.)
                let chosen = self.chosen();
                let can = match self.purpose {
                    Purpose::NewPart => !workpiece_core::files::exists(&chosen),
                    Purpose::Open | Purpose::Field(_) => {
                        self.files.contains(&chosen) || workpiece_core::files::exists(&chosen)
                    }
                    Purpose::SaveAs | Purpose::Export => true,
                };
                if field.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !self.name.trim().is_empty()
                    && can
                {
                    result = Some(Some(self.chosen()));
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let chosen = self.chosen();
                let exists = if matches!(self.purpose, Purpose::Export | Purpose::NewPart) {
                    workpiece_core::files::exists(&chosen)
                } else {
                    self.files.contains(&chosen)
                };
                // (A new part is a new file: it never replaces one.)
                let new = self.purpose == Purpose::NewPart;
                let ok = !self.name.trim().is_empty() && (saving || exists) && !(new && exists);
                let label = match self.purpose {
                    Purpose::NewPart => "Create",
                    Purpose::Export => "Export",
                    _ if saving => "Save",
                    _ => "Open",
                };
                let button =
                    egui::Button::new(egui::RichText::new(label).color(egui::Color32::WHITE))
                        .fill(color::ACCENT);
                if ui.add_enabled(ok, button).clicked() {
                    result = Some(Some(chosen));
                }
                if ui.button("Cancel").clicked() {
                    result = Some(None);
                }
                if new && exists {
                    ui.colored_label(color::ERROR, "there is a file of that name already");
                } else if saving && exists {
                    ui.colored_label(color::ERROR, "replaces the file");
                }
            });
        });
        if let Some(dir) = go {
            self.enter(dir);
        }
        result
    }
}

/// A folder's card: a folder over its name; a click opens it.
fn folder_card(ui: &mut egui::Ui, name: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(CARD, egui::Sense::click());
    let response = response.on_hover_text(format!("{name}: click to open"));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let fill = if response.hovered() {
        color::HOVER
    } else {
        color::PANEL
    };
    ui.painter().rect(
        rect,
        8.0,
        fill,
        egui::Stroke::new(1.0, color::BORDER),
        egui::StrokeKind::Inside,
    );
    let thumb = egui::Rect::from_min_size(rect.min + egui::vec2(6.0, 6.0), THUMB);
    let icon = egui::Rect::from_center_size(thumb.center(), egui::vec2(44.0, 44.0));
    icons::widget(icons::FOLDER, 44.0, color::ACCENT.gamma_multiply(0.8)).paint_at(ui, icon);
    let font = egui::FontId::proportional(12.5);
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font, color::TEXT);
    job.wrap = egui::text::TextWrapping::truncate_at_width(CARD.x - 12.0);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let at = egui::pos2(
        rect.center().x - galley.size().x / 2.0,
        thumb.bottom() + 6.0,
    );
    ui.painter().galley(at, galley, color::TEXT);
    response
}

/// A file's card: the preview of its part over its name.
fn card(ui: &mut egui::Ui, previews: &mut Previews, file: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(CARD, egui::Sense::click());
    let response = response.on_hover_text(file);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let (fill, border) = if selected {
        (color::ACCENT.gamma_multiply(0.10), color::ACCENT)
    } else if response.hovered() {
        (color::HOVER, color::BORDER)
    } else {
        (color::PANEL, color::BORDER)
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        8.0,
        fill,
        egui::Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let thumb = egui::Rect::from_min_size(rect.min + egui::vec2(6.0, 6.0), THUMB);
    match previews.of(ui.ctx(), file) {
        Shown::Picture(texture) => {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            egui::Image::new(texture)
                .uv(uv)
                .corner_radius(5)
                .paint_at(ui, thumb);
        }
        shown => {
            // No picture (yet): a quiet tile with the file's icon.
            painter.rect_filled(thumb, 5.0, color::HOVER);
            let icon = egui::Rect::from_center_size(thumb.center(), egui::vec2(22.0, 22.0));
            icons::widget(icons::FOLDER, 22.0, color::TEXT_WEAK).paint_at(ui, icon);
            if matches!(shown, Shown::Coming) {
                painter.text(
                    thumb.center_bottom() - egui::vec2(0.0, 8.0),
                    egui::Align2::CENTER_BOTTOM,
                    "…",
                    egui::FontId::proportional(12.0),
                    color::TEXT_WEAK,
                );
            }
        }
    }
    // Its name, without the folders it is in and what kind of file it
    // is, cut short to fit.
    let name = file.rsplit('/').next().unwrap_or(file);
    let name = name.strip_suffix(".wpc").unwrap_or(name);
    let font = egui::FontId::proportional(12.5);
    let ink = if selected { color::ACCENT } else { color::TEXT };
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(CARD.x - 12.0);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let at = egui::pos2(
        rect.center().x - galley.size().x / 2.0,
        thumb.bottom() + 6.0,
    );
    ui.painter().galley(at, galley, ink);
    response
}
