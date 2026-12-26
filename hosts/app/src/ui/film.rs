//! The window that has a film made of how the open part is made by hand
//! (see [`crate::tutor`]): what it is to show and how long it is to be, how
//! far it is, and what came of it.

use std::path::{Path, PathBuf};

use eframe::egui;

use crate::theme::color;
use crate::tutor::making::{Making, has_ffmpeg};

/// What the user asks for in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// Save the part, and what it needs.
    Save,
    /// Choose the file the film is written to.
    File,
}

/// How a film ended: where it is and what was not done by hand in it, or
/// why there is none.
type Outcome = Result<(PathBuf, Vec<String>), String>;

/// The window.
#[derive(Debug)]
pub struct FilmPanel {
    pub open: bool,
    /// How long the film is to be, in minutes; else as long as it takes.
    length: Option<f64>,
    /// Whether it shows how the parts that are placed are made, too.
    parts: bool,
    /// Whether there is the program that writes it, once looked for.
    ffmpeg: Option<bool>,
    making: Option<Making>,
    outcome: Option<Outcome>,
}

impl Default for FilmPanel {
    fn default() -> Self {
        Self {
            open: false,
            length: Some(4.0),
            parts: false,
            ffmpeg: None,
            making: None,
            outcome: None,
        }
    }
}

impl FilmPanel {
    /// Begins the film of the part file `part`, to be written to `to`.
    pub fn begin(&mut self, part: &Path, to: &str) {
        self.outcome = None;
        let length = self.length.map(|minutes| minutes * 60.0);
        match Making::begin(part, Path::new(to), length, !self.parts) {
            Ok(making) => self.making = Some(making),
            Err(why) => self.outcome = Some(Err(format!("{why:#}"))),
        }
        self.open = true;
    }

    /// Draws the window, if it is open, for the part called `name`, which
    /// is `saved` as it is and places other parts or not (`places`).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        saved: bool,
        places: bool,
    ) -> Option<Ask> {
        // (A film goes on with the window closed; it opens again with what
        // came of it.)
        if let Some(making) = &mut self.making {
            if let Some(over) = making.over() {
                let to = making.to.clone();
                self.outcome = Some(over.map(|m| (to, m)).map_err(|e| format!("{e:#}")));
                self.making = None;
                self.open = true;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if !self.open {
            return None;
        }
        let mut ask = None;
        let mut open = true;
        egui::Window::new("Tutorial film")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(400.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.set_width(400.0);
                if self.making.is_some() {
                    self.progress(ui);
                } else {
                    ask = self.asked(ui, name, saved, places);
                }
            });
        self.open = open;
        ask
    }

    /// How far the film is, and the button that gives it up.
    fn progress(&mut self, ui: &mut egui::Ui) {
        let Some(making) = &self.making else {
            return;
        };
        let along = making.along();
        ui.label(format!("Writing {}", making.to.display()));
        let part = along.done as f32 / along.all.max(1) as f32;
        let text = match along.all {
            0 => "Starting…".to_owned(),
            all => format!("Step {} of {all}", along.done + 1),
        };
        ui.add(egui::ProgressBar::new(part).text(text));
        ui.weak(along.step);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                self.making = None;
            }
            ui.weak("You can go on working, or close this window.");
        });
    }

    /// What there is to say of the next film; and of the last.
    fn asked(&mut self, ui: &mut egui::Ui, name: &str, saved: bool, places: bool) -> Option<Ask> {
        let mut ask = None;
        match &self.outcome {
            Some(Ok((to, missed))) => {
                ui.strong(format!("The film is written: {}", to.display()));
                if missed.is_empty() {
                    ui.label("Every step of it is done by hand.");
                } else {
                    ui.label(format!(
                        "Not all of it could be done by hand. {} taken from the file:",
                        match missed.len() {
                            1 => "One value was".to_owned(),
                            n => format!("{n} values were"),
                        }
                    ));
                    egui::ScrollArea::vertical()
                        .max_height(120.0)
                        .show(ui, |ui| {
                            for what in missed {
                                ui.weak(what);
                            }
                        });
                }
                ui.separator();
            }
            Some(Err(why)) => {
                ui.colored_label(color::ERROR, why);
                ui.separator();
            }
            None => {}
        }
        ui.label(format!(
            "How {name} is made, click by click, in this application. What a person would do is \
             worked out from the part; nothing is recorded. The film opens with the finished part."
        ));
        ui.add_space(6.0);
        let mut said = self.length.is_some();
        ui.horizontal(|ui| {
            ui.radio_value(&mut said, true, "About");
            let mut minutes = self.length.unwrap_or(4.0);
            let field = egui::DragValue::new(&mut minutes)
                .range(0.5..=120.0)
                .speed(0.1)
                .suffix(" min");
            if ui.add_enabled(said, field).changed() {
                self.length = Some(minutes);
            }
            ui.label("long, as fast as that takes");
        });
        ui.radio_value(&mut said, false, "At a person's pace, as long as it takes");
        if said != self.length.is_some() {
            self.length = said.then_some(4.0);
        }
        if places {
            ui.checkbox(&mut self.parts, "First how the parts it places are made");
        }
        ui.add_space(6.0);
        if !*self.ffmpeg.get_or_insert_with(has_ffmpeg) {
            ui.colored_label(
                color::ERROR,
                "The film is written by ffmpeg, which is not installed on this computer.",
            );
            if ui.button("Look again").clicked() {
                self.ffmpeg = None;
            }
        } else if !saved {
            ui.horizontal(|ui| {
                if ui.button("Save the part").clicked() {
                    ask = Some(Ask::Save);
                }
                ui.weak("It is made from the part's file.");
            });
        } else if ui.button("Make the film…").clicked() {
            ask = Some(Ask::File);
        }
        ask
    }
}
