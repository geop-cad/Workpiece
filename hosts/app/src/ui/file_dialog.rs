//! A file dialog for part files: a folder's folders and part files, each
//! file a card with a preview of its part; the system's places at the
//! side, the folder's path above (each folder of it a step back up).
//! Choose a file, or (to save) type a new name. A right click on a file,
//! a folder, a place or the folder's background offers what a file
//! manager does there: open, a new folder, rename, duplicate, delete,
//! show it in the system's file manager — and make a folder the working
//! folder. (In a browser, the files in the page's memory, in one list.)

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
    /// Name the file the part's bodies are written to for other
    /// programs: STEP, or what the name's ending says (`.stl`, `.obj`, ...).
    Export,
    /// Name the file the film of how the part is made is written to.
    #[cfg(target_os = "linux")]
    Film,
    /// Choose the folder to work in: the folder shown is chosen.
    WorkingFolder,
}

/// What a right click's menu asks for, done once the dialog is drawn.
enum Act {
    /// Show this folder.
    Go(PathBuf),
    /// Choose this file (the path the program reads it by).
    Choose(String),
    /// Make this folder the working folder.
    Working(PathBuf),
    /// Start renaming this file or folder.
    Rename(PathBuf),
    /// Copy this file beside it.
    Duplicate(PathBuf),
    /// Ask whether to delete this file or folder.
    Delete(PathBuf),
    /// Make a new folder in the one shown, and name it.
    NewFolder,
    /// Show this in the system's file manager.
    Reveal(PathBuf),
    /// Make this folder a project's root, and work in it.
    MakeProject(PathBuf),
    /// Read the folder shown again.
    Refresh,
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
    /// The parts open, by the paths the program reads them by: their
    /// files (and the folders they are in) are not renamed or deleted
    /// from under them.
    pub open: Vec<String>,
    /// The file or folder being renamed, and the name typed so far; and
    /// whether the field has not been drawn yet (it then takes the
    /// keyboard).
    renaming: Option<(PathBuf, String, bool)>,
    /// The file or folder to delete, once the user says yes.
    deleting: Option<PathBuf>,
    /// What went wrong last, said under the files.
    problem: Option<String>,
    /// The folder the user asked to work in, for the application to take
    /// (it closes and opens the parts again from there first).
    pub working: Option<PathBuf>,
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
            open: Vec::new(),
            renaming: None,
            deleting: None,
            problem: None,
            working: None,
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

    /// Reads again what it shows and the places beside it: after the
    /// working folder changed, its paths are read from there.
    pub fn refresh(&mut self) {
        if let Some(dir) = self.dir.clone() {
            self.places = files::places();
            self.enter(dir);
        }
    }

    /// Whether the file or folder at `path` holds a part that is open.
    fn holds_open(&self, path: &Path) -> bool {
        let at = files::path_for(path);
        let within = format!("{at}/");
        self.open.iter().any(|p| *p == at || p.starts_with(&within))
    }

    /// What a right click on the file or folder at `path` offers.
    fn item_menu(&self, ui: &mut egui::Ui, path: &Path, file: Option<&str>, acts: &mut Vec<Act>) {
        let mut act = |ui: &mut egui::Ui, act: Act| {
            acts.push(act);
            ui.close();
        };
        match file {
            Some(file) => {
                if self.purpose != Purpose::WorkingFolder && ui.button("Open").clicked() {
                    act(ui, Act::Choose(file.to_owned()));
                }
            }
            None => {
                if ui.button("Open").clicked() {
                    act(ui, Act::Go(path.to_path_buf()));
                }
                if ui
                    .button("Set as working folder")
                    .on_hover_text(
                        "Work in this folder from now on: parts are read and saved, and the materials and templates kept, relative to it",
                    )
                    .clicked()
                {
                    act(ui, Act::Working(path.to_path_buf()));
                }
                project_item(ui, path, &mut act);
            }
        }
        ui.separator();
        let busy = self.holds_open(path);
        let why = "A part open in Workpiece is in it: close it first";
        if ui
            .add_enabled(!busy, egui::Button::new("Rename…"))
            .on_disabled_hover_text(why)
            .clicked()
        {
            act(ui, Act::Rename(path.to_path_buf()));
        }
        if file.is_some() && ui.button("Duplicate").clicked() {
            act(ui, Act::Duplicate(path.to_path_buf()));
        }
        if ui
            .add_enabled(!busy, egui::Button::new("Delete…"))
            .on_disabled_hover_text(why)
            .clicked()
        {
            act(ui, Act::Delete(path.to_path_buf()));
        }
        ui.separator();
        // (A folder full of files has nowhere beside them to click.)
        if ui
            .button("New folder")
            .on_hover_text("Make a folder beside this, in the folder shown")
            .clicked()
        {
            act(ui, Act::NewFolder);
        }
        if ui.button("Copy path").clicked() {
            ui.ctx().copy_text(path.display().to_string());
            ui.close();
        }
        if ui.button("Show in file manager").clicked() {
            act(ui, Act::Reveal(path.to_path_buf()));
        }
    }

    /// What a right click on the folder shown, beside its files, offers.
    fn folder_menu(&self, ui: &mut egui::Ui, dir: &Path, acts: &mut Vec<Act>) {
        let mut act = |ui: &mut egui::Ui, act: Act| {
            acts.push(act);
            ui.close();
        };
        if ui.button("New folder").clicked() {
            act(ui, Act::NewFolder);
        }
        if ui
            .button("Set as working folder")
            .on_hover_text("Work in the folder shown from now on")
            .clicked()
        {
            act(ui, Act::Working(dir.to_path_buf()));
        }
        project_item(ui, dir, &mut act);
        if ui.button("Refresh").clicked() {
            act(ui, Act::Refresh);
        }
        ui.separator();
        if ui.button("Copy path").clicked() {
            ui.ctx().copy_text(dir.display().to_string());
            ui.close();
        }
        if ui.button("Show in file manager").clicked() {
            act(ui, Act::Reveal(dir.to_path_buf()));
        }
    }

    /// Does what a menu asked for: where the folder shown goes next, if
    /// it goes; a file, if one was chosen.
    fn act(&mut self, act: Act) -> Option<String> {
        let dir = self.dir.clone()?;
        let done = match act {
            Act::Go(to) => {
                self.enter(to);
                Ok(())
            }
            Act::Choose(file) => return Some(file),
            Act::Working(to) => {
                self.working = Some(to);
                Ok(())
            }
            Act::Rename(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.renaming = Some((path.clone(), name.into_owned(), true));
                Ok(())
            }
            Act::Duplicate(path) => files::duplicate(&path).map(drop),
            Act::Delete(path) => {
                self.deleting = Some(path);
                Ok(())
            }
            Act::NewFolder => files::new_folder(&dir).map(|made| {
                // Named right away.
                let name = made.file_name().unwrap_or_default().to_string_lossy();
                self.renaming = Some((made.clone(), name.into_owned(), true));
            }),
            Act::Reveal(path) => files::reveal(&path),
            Act::MakeProject(path) => files::make_project(&path).map(|()| {
                self.working = Some(path);
            }),
            Act::Refresh => Ok(()),
        };
        self.problem = done.err().map(|e| format!("{e:#}"));
        if self.dir.as_ref() == Some(&dir) {
            self.enter(dir);
        }
        None
    }

    /// The row that renames a file or folder, while one is renamed.
    fn rename_row(&mut self, ui: &mut egui::Ui) {
        let Some((path, name, fresh)) = &mut self.renaming else {
            return;
        };
        let mut done = None;
        ui.horizontal(|ui| {
            let old = path.file_name().unwrap_or_default().to_string_lossy();
            ui.label(format!("Rename {old} to"));
            let mut output = egui::TextEdit::singleline(name)
                .desired_width(220.0)
                .show(ui);
            if std::mem::take(fresh) {
                output.response.request_focus();
                let stem = match path.is_file() {
                    true => name.rsplit_once('.').map_or(&**name, |n| n.0),
                    false => name,
                };
                let all = egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(stem.chars().count()),
                );
                output.state.cursor.set_char_range(Some(all));
                output.state.store(ui.ctx(), output.response.id);
            }
            let enter =
                output.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Rename").clicked() || enter {
                done = Some(true);
            }
            if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                done = Some(false);
            }
        });
        match done {
            Some(true) => {
                let (path, name, _) = self.renaming.take().unwrap_or_default();
                match files::rename(&path, &name) {
                    Ok(_) => self.problem = None,
                    Err(e) => self.problem = Some(format!("{e:#}")),
                }
                self.refresh_here();
            }
            Some(false) => self.renaming = None,
            None => {}
        }
    }

    /// The row that asks whether to delete, while that is asked.
    fn delete_row(&mut self, ui: &mut egui::Ui) {
        let Some(path) = &self.deleting else {
            return;
        };
        let mut done = None;
        ui.horizontal(|ui| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let what = match path.is_dir() {
                true => format!("Delete the folder {name} and everything in it?"),
                false => format!("Delete {name}?"),
            };
            ui.colored_label(color::ERROR, what);
            let button =
                egui::Button::new(egui::RichText::new("Delete").color(egui::Color32::WHITE))
                    .fill(color::ERROR);
            if ui.add(button).clicked() {
                done = Some(true);
            }
            if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                done = Some(false);
            }
        });
        match done {
            Some(true) => {
                let path = self.deleting.take().unwrap_or_default();
                match files::delete(&path) {
                    Ok(()) => self.problem = None,
                    Err(e) => self.problem = Some(format!("{e:#}")),
                }
                self.refresh_here();
            }
            Some(false) => self.deleting = None,
            None => {}
        }
    }

    /// Reads the folder shown again.
    fn refresh_here(&mut self) {
        if let Some(dir) = self.dir.clone() {
            self.enter(dir);
        }
    }

    /// Shows the folder `dir`.
    fn enter(&mut self, dir: PathBuf) {
        let dir = dir.canonicalize().unwrap_or(dir);
        // (What can be placed, or opened, besides part files.)
        let takes: fn(&str) -> bool = match self.purpose {
            Purpose::Field(_) => workpiece_part::is_step,
            Purpose::Open => crate::foreign::is_foreign,
            _ => |_| false,
        };
        (self.folders, self.files) = files::folder(&dir, &takes);
        self.dir = Some(dir);
        self.fresh_cards = true;
    }

    /// Whether a film is to be named.
    fn is_film(&self) -> bool {
        #[cfg(target_os = "linux")]
        return self.purpose == Purpose::Film;
        #[cfg(not(target_os = "linux"))]
        false
    }

    /// The file the name stands for: a part file — or, exporting, a
    /// STEP file unless its name ends as another kind does.
    fn chosen(&self) -> String {
        let film = self.is_film();
        let name = if self.purpose == Purpose::Open && crate::foreign::is_foreign(&self.name) {
            self.name.trim().to_owned()
        } else if film {
            let name = self.name.trim();
            match name.to_lowercase().ends_with(".mp4") {
                true => name.to_owned(),
                false => format!("{name}.mp4"),
            }
        } else if self.purpose != Purpose::Export {
            files::with_extension(&self.name)
        } else {
            let name = self.name.trim();
            let lower = name.to_lowercase();
            if [
                ".step", ".stp", ".igs", ".iges", ".dxf", ".pdf", ".nc", ".tap", ".png", ".mp4",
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
    fn browse(&self, ui: &mut egui::Ui, acts: &mut Vec<Act>) -> Option<PathBuf> {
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
            ui.add_space(8.0);
            if ui
                .add(egui::Button::new("New folder").small())
                .on_hover_text("Make a folder in the one shown (also on the right mouse button)")
                .clicked()
            {
                acts.push(Act::NewFolder);
            }
        });
        go
    }

    /// The system's places, at the side: where the folder shown goes to,
    /// if one is clicked.
    fn sidebar(&self, ui: &mut egui::Ui, acts: &mut Vec<Act>) -> Option<PathBuf> {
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
                row.context_menu(|ui| {
                    if ui.button("Open").clicked() {
                        acts.push(Act::Go(path.clone()));
                        ui.close();
                    }
                    if ui.button("Set as working folder").clicked() {
                        acts.push(Act::Working(path.clone()));
                        ui.close();
                    }
                    if ui.button("Show in file manager").clicked() {
                        acts.push(Act::Reveal(path.clone()));
                        ui.close();
                    }
                });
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
        let film = self.is_film();
        let saving = film || matches!(self.purpose, Purpose::SaveAs | Purpose::Export);
        let title = match self.purpose {
            Purpose::Open => "Open part",
            Purpose::SaveAs => "Save part as",
            Purpose::Field(_) => "Choose a part or a STEP file",
            Purpose::WorkingFolder => "Choose the folder to work in",
            #[cfg(target_os = "linux")]
            Purpose::Film => "Write the tutorial film as (.mp4)",
            Purpose::Export => {
                "Export by the name's ending: STEP (.step) or IGES (.igs); a mesh (.stl, .3mf, .obj, .ply, .off, .glb, .gltf, .amf, .wrl, .x3d, .dae, .usda); a drawing (.dxf, .pdf); a cut path (.nc), a milling path (.tap); of a Render step, a picture (.png); or, of assembly instructions, their pages (.pdf) or film (.mp4)"
            }
        };
        let mut result = None;
        let mut go: Option<PathBuf> = None;
        let mut acts: Vec<Act> = Vec::new();
        egui::Modal::new(egui::Id::new("file-dialog")).show(ctx, |ui| {
            let side = if self.dir.is_some() { 150.0 + 12.0 } else { 0.0 };
            ui.set_width(4.0 * (CARD.x + 6.0) + 10.0 + side);
            ui.heading(title);
            if self.dir.is_none() {
                ui.weak("The files in this page's memory: those opened, and examples. Saving downloads the file.");
            }
            go = go.take().or(self.browse(ui, &mut acts));
            ui.separator();
            // (The row as high as three rows of cards: a separator in it takes the row's height,
            // and a modal grows to what it holds — sized by what is in it, the two would grow each
            // other a little every frame.)
            let high = 3.0 * (CARD.y + 6.0);
            ui.horizontal_top(|ui| {
                ui.set_height(high);
                // (Under the places and the cards: a right click anywhere
                // beside them is on the folder shown.)
                let background = ui.interact(
                    egui::Rect::from_min_size(
                        ui.max_rect().min,
                        egui::vec2(ui.available_width(), high),
                    ),
                    ui.id().with("folder background"),
                    egui::Sense::click(),
                );
                if self.dir.is_some() {
                    go = go.take().or(self.sidebar(ui, &mut acts));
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
                                if let Some(dir) = &self.dir {
                                    let path = dir.join(folder);
                                    response.context_menu(|ui| {
                                        self.item_menu(ui, &path, None, &mut acts);
                                    });
                                }
                            }
                            let chosen = self.chosen();
                            for file in &self.files {
                                let response = card(ui, previews, file, chosen == *file);
                                super::marks::note(ui, response.rect, || {
                                    super::marks::Mark::FileCard(file.clone())
                                });
                                if response.clicked() {
                                    self.name = file.rsplit('/').next().unwrap_or(file).to_owned();
                                }
                                if response.double_clicked()
                                    && self.purpose != Purpose::WorkingFolder
                                {
                                    result = Some(Some(file.clone()));
                                }
                                if let Some(dir) = &self.dir {
                                    let name = file.rsplit('/').next().unwrap_or(file);
                                    let path = dir.join(name);
                                    response.context_menu(|ui| {
                                        self.item_menu(ui, &path, Some(file), &mut acts);
                                    });
                                }
                            }
                        });
                    });
                if let Some(dir) = &self.dir {
                    background.context_menu(|ui| self.folder_menu(ui, dir, &mut acts));
                }
            });
            // Backspace (while no field takes the keyboard) goes up.
            let typing = ui.ctx().memory(|m| m.focused().is_some());
            if !typing && ui.input(|i| i.key_pressed(egui::Key::Backspace)) {
                go = go.take().or_else(|| self.dir.as_ref()?.parent().map(Path::to_path_buf));
            }
            ui.separator();
            self.rename_row(ui);
            self.delete_row(ui);
            if let Some(problem) = &self.problem {
                ui.colored_label(color::ERROR, problem);
            }
            if self.purpose == Purpose::WorkingFolder {
                // The folder shown is what is chosen.
                ui.horizontal(|ui| {
                    let button = egui::Button::new(
                        egui::RichText::new("Set as working folder").color(egui::Color32::WHITE),
                    )
                    .fill(color::ACCENT);
                    if ui.add_enabled(self.dir.is_some(), button).clicked() {
                        self.working = self.dir.clone();
                        result = Some(None);
                    }
                    if ui.button("Cancel").clicked() {
                        result = Some(None);
                    }
                    if let Ok(here) = std::env::current_dir() {
                        ui.weak(format!("Now: {}", here.display()));
                    }
                });
                return;
            }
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
                super::marks::note(ui, field.rect, || super::marks::Mark::FileName);
                // (Enter does what the button does, when it can.)
                let chosen = self.chosen();
                let can = match self.purpose {
                    Purpose::Open | Purpose::Field(_) => {
                        self.files.contains(&chosen) || workpiece_core::files::exists(&chosen)
                    }
                    Purpose::SaveAs | Purpose::Export => true,
                    Purpose::WorkingFolder => false,
                    #[cfg(target_os = "linux")]
                    Purpose::Film => true,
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
                let exists = if film || self.purpose == Purpose::Export {
                    workpiece_core::files::exists(&chosen)
                } else {
                    self.files.contains(&chosen)
                };
                let ok = !self.name.trim().is_empty() && (saving || exists);
                let label = match self.purpose {
                    Purpose::Export => "Export",
                    _ if saving => "Save",
                    _ => "Open",
                };
                let button =
                    egui::Button::new(egui::RichText::new(label).color(egui::Color32::WHITE))
                        .fill(color::ACCENT);
                let button = ui.add_enabled(ok, button);
                super::marks::note(ui, button.rect, || super::marks::Mark::FileTake);
                if button.clicked() {
                    result = Some(Some(chosen));
                }
                if ui.button("Cancel").clicked() {
                    result = Some(None);
                }
                if saving && exists {
                    ui.colored_label(color::ERROR, "replaces the file");
                }
            });
        });
        if let Some(dir) = go {
            self.enter(dir);
        }
        for act in acts {
            if let Some(file) = self.act(act) {
                result = Some(Some(file));
            }
        }
        result
    }
}

/// The menu's item that makes the folder at `dir` a project's root, if
/// it is not one; else what says it is.
fn project_item(ui: &mut egui::Ui, dir: &Path, act: &mut impl FnMut(&mut egui::Ui, Act)) {
    if dir.join(files::PROJECT_FILE).is_file() {
        ui.add_enabled(false, egui::Button::new("A project folder"))
            .on_disabled_hover_text(format!("It has a {}", files::PROJECT_FILE));
        return;
    }
    if ui
        .button("Make project folder")
        .on_hover_text(format!(
            "Write a {} here and work in it: the parts in it and in its folders are worked on from here, wherever Workpiece is started, with the materials and templates kept here",
            files::PROJECT_FILE
        ))
        .clicked()
    {
        act(ui, Act::MakeProject(dir.to_path_buf()));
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a frame of the dialog with `events`; what texts it painted.
    fn frame(
        ctx: &egui::Context,
        dialog: &mut FileDialog,
        previews: &mut Previews,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 900.0),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            dialog.show(ui.ctx(), previews);
        });
        out.textures_delta.clear();
        fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Text(t) => {
                    out.push((
                        t.galley.text().to_owned(),
                        t.visual_bounding_rect().center(),
                    ));
                }
                egui::Shape::Vec(all) => all.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for clipped in &out.shapes {
            texts(&clipped.shape, &mut found);
        }
        found
    }

    fn click(at: egui::Pos2, button: egui::PointerButton) -> [Vec<egui::Event>; 2] {
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Default::default(),
        };
        [
            vec![egui::Event::PointerMoved(at), press(true)],
            vec![press(false)],
        ]
    }

    #[test]
    fn a_right_click_beside_the_files_or_on_one_makes_a_folder() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("wpc-file-dialog-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("parts"))?;
        let mut dialog = FileDialog::new(Purpose::SaveAs, "new.wpc");
        dialog.enter(dir.clone());
        let ctx = egui::Context::default();
        let mut previews = Previews::default();
        let mut now = Vec::new();
        for _ in 0..4 {
            now = frame(&ctx, &mut dialog, &mut previews, Vec::new());
        }
        let find = |texts: &[(String, egui::Pos2)], what: &str| {
            let found = texts.iter().rfind(|(t, _)| t == what);
            found.map(|(_, at)| *at)
        };
        let card = find(&now, "parts").expect("the folder's card");
        let places = card - egui::vec2(160.0, -200.0);
        for (k, at) in [card + egui::vec2(300.0, 40.0), places, card]
            .into_iter()
            .enumerate()
        {
            for events in click(at, egui::PointerButton::Secondary) {
                frame(&ctx, &mut dialog, &mut previews, events);
            }
            frame(&ctx, &mut dialog, &mut previews, Vec::new());
            now = frame(&ctx, &mut dialog, &mut previews, Vec::new());
            // (Its menu is over everything: painted last.)
            let texts: Vec<&str> = now.iter().map(|(t, _)| &**t).collect();
            assert!(texts.contains(&"Copy path"), "no menu at {at}: {texts:?}");
            let item = find(&now, "New folder").expect("the menu's item");
            for events in click(item, egui::PointerButton::Primary) {
                frame(&ctx, &mut dialog, &mut previews, events);
            }
            let folders = std::fs::read_dir(&dir)?.count();
            assert_eq!(folders, 2 + k, "one more folder");
            assert!(dialog.renaming.is_some(), "it is named right away");
            dialog.renaming = None;
            frame(&ctx, &mut dialog, &mut previews, Vec::new());
        }
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
