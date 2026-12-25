//! What the model does when a workspace or a part is opened, saved,
//! closed or made: the arms of [`Model::update`](super::Model::update)
//! for its files.

use anyhow::Context;
use workpiece_part::{Part, features};

use super::history::History;
use super::{Model, Viewport};
use crate::Message;

impl Model {
    /// Opens the workspace or part at `path`. Whether the model is to be built again.
    pub(super) fn on_open(&mut self, path: String) -> anyhow::Result<bool> {
        let rebuild = {
            self.workspace.part(&path)?;
            // A part not open yet gets a tab of its own, beside the
            // one worked on; one open already is turned to.
            let mut tabs = std::mem::take(&mut self.tabs);
            if !tabs.contains(&path) {
                let beside = (self.active_part.as_ref())
                    .and_then(|active| tabs.iter().position(|t| t == active))
                    .map_or(tabs.len(), |at| at + 1);
                tabs.insert(beside, path.clone());
            }
            *self = Self {
                workspace: std::mem::take(&mut self.workspace),
                active_part: Some(path),
                tabs,
                history: std::mem::take(&mut self.history),
                user_hidden: std::mem::take(&mut self.user_hidden),
                user_shown: std::mem::take(&mut self.user_shown),
                saved: std::mem::take(&mut self.saved),
                preview_disabled: self.preview_disabled,
                settings: self.settings.clone(),
                tab: self.tab,
                // (What builds the parts, and where, stays: a part
                // opened later builds beside the interface as the
                // first did.)
                engine: self.engine.clone(),
                // (And what was drawn of every part: going back to an
                // assembly after a part of it was opened draws it from
                // there, not anew.)
                scenes: self.scenes.clone(),
                background: self.background,
                datum_size: self.datum_size,
                viewport: Viewport {
                    camera: self.viewport.camera,
                    size: self.viewport.size,
                    ..Viewport::default()
                },
                ..Self::default()
            };
            // A part read from its file is one opened recently.
            if let Some(path) = self.active_part.clone()
                && self.saved.contains_key(&path)
            {
                self.settings.remember(&path);
            }
            true
        };
        Ok(rebuild)
    }

    /// Saves what is open as `path`. Whether the model is to be built again.
    pub(super) fn on_save_as(&mut self, path: String) -> anyhow::Result<bool> {
        let rebuild = {
            let old = self.active_part.clone().context("no active part")?;
            anyhow::ensure!(
                path == old || !self.workspace.parts.contains_key(&path),
                "{path:?} is open already"
            );
            // What it places that has no file yet goes along: beside
            // the part where it is now, as it was beside it before.
            let mut moves = Vec::new();
            for placed in self.needed(&old) {
                if placed == old || self.saved.contains_key(&placed) {
                    continue;
                }
                let named = workpiece_part::file_set::relative_to(&old, &placed);
                let to = workpiece_part::file_set::beside(&path, &named);
                anyhow::ensure!(
                    to == placed || !self.workspace.parts.contains_key(&to),
                    "{placed} has no file yet and would go along to {to}, \
                     but there is a part {to:?} already"
                );
                moves.push((placed, to));
            }
            for (from, to) in &moves {
                if from == to {
                    continue;
                }
                if let Some(part) = self.workspace.parts.remove(from) {
                    self.workspace.parts.insert(to.clone(), part);
                }
                for part in self.workspace.parts.values_mut() {
                    *part = std::mem::take(part).placing_moved(from, to);
                }
                self.rename_tab(from, to);
            }
            let placed = self
                .workspace
                .parts
                .values()
                .any(|p| p.placed_parts().contains(&old));
            // An assembly whose features edit its parts: their steps are
            // for the file it is from now on. (Nothing edits them from two
            // files.)
            let edits = |p: &Part| {
                let mut stands = p.program.iter().filter_map(features::stands_for);
                stands.any(|s| s.assembly == old)
            };
            if path != old && self.workspace.parts.values().any(edits) {
                anyhow::ensure!(
                    !placed,
                    "{old} edits parts it places, and is itself placed in another part: a copy \
                     of it cannot edit them as well"
                );
                for part in self.workspace.parts.values_mut().filter(|p| edits(p)) {
                    *part = std::mem::take(part).placing_moved(&old, &path);
                }
                if self.saved.contains_key(&old) {
                    self.tell(format!(
                        "The parts this assembly edits belong to {path} now: {old} no longer \
                         edits them, once they are saved."
                    ));
                }
            }
            let part = self.workspace.part(&old)?.clone();
            if !placed {
                self.workspace.parts.remove(&old);
            }
            self.workspace.parts.insert(path.clone(), part);
            // (Its tab is the new file's now; the old file, if a part
            // still places it, has none until it is opened again.)
            self.rename_tab(&old, &path);
            self.active_part = Some(path);
            self.history = History::default();
            true
        };
        Ok(rebuild)
    }

    /// Closes what is focused. Whether the model is to be built again.
    pub(super) fn on_close(&mut self) -> anyhow::Result<bool> {
        let rebuild = {
            // (What is not saved of them is gone: the host asks
            // first.)
            for path in self.closing() {
                self.workspace.parts.remove(&path);
                self.saved.remove(&path);
            }
            let Some(closed) = self.active_part.take() else {
                return Ok(false);
            };
            // Its tab goes, and those of the parts that went with it.
            let at = self.tabs.iter().position(|t| *t == closed);
            let parts = &self.workspace.parts;
            self.tabs.retain(|t| *t != closed && parts.contains_key(t));
            self.history = History::default();
            self.finish_edit();
            self.focus.clear();
            self.scrub = None;
            self.selection.clear();
            // The tab that took its place is worked on next, or the
            // one before it if it was the last.
            let next = at.map_or(0, |at| at.min(self.tabs.len().saturating_sub(1)));
            if let Some(next) = self.tabs.get(next).cloned() {
                return self.update(Message::Open(next)).map(|()| false);
            }
            true
        };
        Ok(rebuild)
    }

    /// Makes a new part at `path` and places it in the part that is focused. Whether the model is to be built again.
    /// New part: an Add part step that makes a part, the step's dialog
    /// open — its name typed there (`part1`, or the next free), how it is
    /// held, how it goes in. The part is made once it is done (see
    /// [`Model::make_new_part`]).
    pub(super) fn start_new_part(&mut self) -> anyhow::Result<bool> {
        let within = self.focused_part().context("no part to add it to")?;
        let part = self.workspace.part(&within)?;
        let mut name = "part1".to_owned();
        for k in 1.. {
            name = format!("part{k}");
            let path = new_part_path(&within, &name);
            if part.operation(&name).is_none()
                && !self.workspace.parts.contains_key(&path)
                && !workpiece_core::files::exists(&path)
            {
                break;
            }
        }
        let op = workpiece_ops_instances::AddPart {
            id: name.clone(),
            args: workpiece_ops_instances::AddPartArgs {
                new: Some(name),
                hold: workpiece_ops_instances::placing::Hold::fixed(),
                ..Default::default()
            },
        };
        self.update(Message::AddOperation {
            part: within,
            op: op.into(),
        })?;
        Ok(false)
    }

    /// The part the step `id` of the part `within` names to make (a New
    /// part's), and the path it is made at: none where it makes none.
    /// Refused where the name is no name, or a part is there already.
    pub(super) fn new_part_of(&self, within: &str, id: &str) -> anyhow::Result<Option<String>> {
        let name = self
            .workspace
            .part(within)?
            .operation(id)
            .and_then(|op| op.downcast_ref::<workpiece_ops_instances::AddPart>())
            .and_then(|add| add.args.new.clone());
        let Some(name) = name else {
            return Ok(None);
        };
        anyhow::ensure!(
            !name.is_empty() && !name.contains(['/', '\\', ':']),
            "{name:?} is no name for a part: type a name without slashes"
        );
        let path = new_part_path(within, &name);
        anyhow::ensure!(
            !self.workspace.parts.contains_key(&path) && !workpiece_core::files::exists(&path),
            "there is a part {path} already: name the new part otherwise, or place that \
             file (Add part)"
        );
        Ok(Some(path))
    }

    /// Makes the part at `path` that the step `id` of the part `within`
    /// names, places it there, and goes on to it where it is in the
    /// assembly. Its file is written with the part that places it.
    pub(super) fn make_new_part(
        &mut self,
        within: &str,
        id: &str,
        path: String,
    ) -> anyhow::Result<()> {
        self.change(None, |ws| {
            ws.parts.insert(path.clone(), Part::default());
            let op = ws
                .part_mut(within)?
                .operation_mut(id)
                .and_then(|op| op.downcast_mut::<workpiece_ops_instances::AddPart>())
                .context("the step that makes the part")?;
            op.args.part = path.clone();
            op.args.new = None;
            Ok(())
        })?;
        self.history.seal();
        let mut focus = self.focus.clone();
        focus.push(id.to_owned());
        self.set_focus(focus);
        self.tab = crate::message::Tab::Modeling;
        Ok(())
    }

    pub(super) fn on_new_part_here(&mut self, path: String) -> anyhow::Result<bool> {
        let rebuild = {
            let within = self.focused_part().context("no part to add it to")?;
            anyhow::ensure!(
                !self.workspace.parts.contains_key(&path),
                "there is a part {path:?} already"
            );
            self.finish_edit();
            let name = std::path::Path::new(&path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty() && !s.contains('/'))
                .unwrap_or_else(|| "part".to_owned());
            let mut id = name.clone();
            self.change(None, |ws| {
                ws.parts.insert(path.clone(), Part::default());
                let part = ws.part_mut(&within)?;
                if part.operation(&id).is_some() {
                    id = part.fresh_id(&name);
                }
                part.program.push(
                    workpiece_ops_instances::AddPart {
                        id: id.clone(),
                        args: workpiece_ops_instances::AddPartArgs {
                            part: path.clone(),
                            variant: None,
                            hold: Default::default(),
                            bodies: Vec::new(),
                            ..Default::default()
                        },
                    }
                    .into(),
                );
                Ok(())
            })?;
            // On to the new part, where it is in the assembly.
            let mut focus = self.focus.clone();
            focus.push(id);
            self.set_focus(focus);
            self.tab = crate::message::Tab::Modeling;
            true
        };
        Ok(rebuild)
    }
}

/// Where a new part named `name` is made: beside the part `within`.
fn new_part_path(within: &str, name: &str) -> String {
    let folder = workpiece_part::file_set::folder_of(within);
    match folder.as_str() {
        "" => format!("{name}.wpc"),
        "/" => format!("/{name}.wpc"),
        folder => format!("{folder}/{name}.wpc"),
    }
}
