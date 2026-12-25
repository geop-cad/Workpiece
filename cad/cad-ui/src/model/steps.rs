//! What the model does when a step is added, replaced, renamed or
//! edited: the arms of [`Model::update`](super::Model::update) for a
//! part's steps.

use anyhow::Context;
use workpiece_core::{Source, Widget};
use workpiece_part::AnyOperation;

use super::focus::locate;
use super::{EditSession, Model};
use crate::Message;
use crate::edit;
use crate::picking::Candidate;

impl Model {
    /// Adds the step `op` to `part`. Whether the model is to be built again.
    pub(super) fn on_add_operation(
        &mut self,
        part: String,
        op: AnyOperation,
    ) -> anyhow::Result<bool> {
        let rebuild = {
            let depth = self.history.depth();
            let id = op.id().to_owned();
            // With the focused part scrubbed back, a step of the program
            // goes in at the scrubber (and the scrubber after it); else
            // at the end. An output goes among the outputs, whatever
            // the scrubber says: it is of the part whole.
            let focused = self.focused_part().as_deref() == Some(&part);
            let steps = self.workspace.part(&part)?.program.len();
            let output = op.output();
            let at = self.scrub.filter(|&s| focused && s < steps && !output);
            self.change(None, |ws| {
                let part = ws.part_mut(&part)?;
                anyhow::ensure!(
                    part.operation(op.id()).is_none(),
                    "operation {:?} exists",
                    op.id()
                );
                part.insert(op, at);
                Ok(())
            })?;
            if focused {
                if !output {
                    self.scrub = at.map(|k| k + 1);
                }
                let path = self.focus.iter().cloned().chain([id.clone()]).collect();
                self.edit = Some(EditSession::added(path, depth));
                // The selection went into the step.
                self.selection.clear();
                self.pick_next();
                self.take_last_sketch(&part, &id)?;
            }
            true
        };
        Ok(rebuild)
    }

    /// Puts `op` in place of the step of `part` with its name. Whether the model is to be built again.
    pub(super) fn on_replace_operation(
        &mut self,
        part: String,
        op: AnyOperation,
    ) -> anyhow::Result<bool> {
        let rebuild = {
            self.touched();
            let key = (part.clone(), op.id().to_owned());
            // The reference fields of the dialog before the change.
            let before = (self.editing().last() == Some(&key.1))
                .then(|| self.session())
                .flatten()
                .map(|s| edit::reference_fields(&s.visualization.dialog));
            self.change(Some(key), |ws| {
                let slot = ws
                    .part_mut(&part)?
                    .operation_mut(op.id())
                    .with_context(|| format!("no operation {:?}", op.id()))?;
                *slot = op;
                Ok(())
            })?;
            // A mode chosen that brings up a new picker: picking goes
            // to it at once, so the next click in the view fills it.
            if let Some(before) = before
                && let Some(session) = self.session()
            {
                let after = edit::reference_fields(&session.visualization.dialog);
                if let Some(field) = edit::brought_reference(&before, &after) {
                    self.set_picking(Some(field));
                    self.viewport.candidates.clear();
                } else if self
                    .picking()
                    .is_some_and(|now| !after.iter().any(|f| f.path == *now))
                {
                    // (What was picked into is gone, or is elsewhere in the
                    // dialog now.)
                    self.pick_next();
                    self.viewport.candidates.clear();
                }
            }
            // Without the preview, the shown world does not change.
            !self.preview_disabled || self.editing().is_empty()
        };
        Ok(rebuild)
    }

    /// Names the step at `path` `name`. Whether the model is to be built again.
    pub(super) fn on_rename_operation(
        &mut self,
        path: Vec<String>,
        name: String,
    ) -> anyhow::Result<bool> {
        let rebuild = {
            let (part, id) = self.step_at(&path)?;
            let name = name.trim().to_owned();
            self.finish_edit();
            self.change(None, |ws| ws.rename_step(&part, &id, &name))?;
            // Whatever went by the old name goes by the new one.
            let renamed = |p: &mut Vec<String>| {
                if p.starts_with(&path) {
                    p[path.len() - 1].clone_from(&name);
                }
            };
            renamed(&mut self.focus);
            self.step.iter_mut().for_each(renamed);
            self.expanded = std::mem::take(&mut self.expanded)
                .into_iter()
                .map(|mut p| {
                    renamed(&mut p);
                    p
                })
                .collect();
            for names in [&mut self.user_hidden, &mut self.user_shown] {
                *names = std::mem::take(names)
                    .into_iter()
                    .map(|(p, n)| {
                        let mut source = workpiece_core::Source::Datum(n);
                        if p == part {
                            source.rename(&id, &name);
                        }
                        (p, source.name().to_owned())
                    })
                    .collect();
            }
            self.selection.clear();
            true
        };
        Ok(rebuild)
    }

    /// Starts editing the step at `path`. Whether the model is to be built again.
    pub(super) fn on_edit(&mut self, path: Vec<String>) -> anyhow::Result<bool> {
        let rebuild = {
            let (id, focus) = path.split_last().context("no step to edit")?;
            let active = self.active_part.as_deref().context("no active part")?;
            let part = locate(&self.workspace, active, focus)?.part;
            let op = self
                .workspace
                .part(&part)?
                .operation(id)
                .with_context(|| format!("no step {id:?} in part {part:?}"))?;
            if let Some(stands) = workpiece_part::features::stands_for(op).cloned() {
                return self.edit_in_assembly(&part, focus.to_vec(), &stands);
            }
            self.finish_edit();
            // Within the part in focus, the scrubber stays where it
            // is: where it shows again when the edit is done.
            let scrub = (self.focus == focus).then_some(self.scrub).flatten();
            // (Picked from the list of the kinds shown alone, in a
            // part further down: back to this focus afterwards.)
            if !self.step_filter.is_empty() && self.focus != focus && self.edit_from.is_none() {
                self.edit_from = Some(self.focus.clone());
            }
            self.set_focus(focus.to_vec());
            self.scrub = scrub;
            self.edit = Some(EditSession::of(path, self.history.depth()));
            self.pick_next();
            true
        };
        Ok(rebuild)
    }

    /// Starts editing the feature that a step of `part`, the part in
    /// `focus`, `stands` for: in its assembly, where all of what it edits
    /// is. That is the one the part is seen in, if it is among those the
    /// focus is in; else it is opened for the edit.
    fn edit_in_assembly(
        &mut self,
        part: &str,
        focus: Vec<String>,
        stands: &workpiece_ops_instances::AssemblyFeatureArgs,
    ) -> anyhow::Result<bool> {
        workpiece_part::features::found(&self.workspace, part, stands)
            .map_err(anyhow::Error::msg)?;
        let active = self.active_part.clone().context("no active part")?;
        let around = (0..focus.len()).rev().map(|n| &focus[..n]);
        let within = around.into_iter().find(|within| {
            locate(&self.workspace, &active, within).is_ok_and(|l| l.part == stands.assembly)
        });
        if let Some(within) = within {
            let path = within.iter().cloned().chain([stands.feature.clone()]);
            let path = path.collect();
            let from = self.focus.clone();
            let rebuild = self.on_edit(path)?;
            self.edit_from = Some(from).filter(|from| *from != self.focus);
            return Ok(rebuild);
        }
        let back = super::EditBack {
            active,
            focus: self.focus.clone(),
            opened: (!self.tabs.contains(&stands.assembly)).then(|| stands.assembly.clone()),
        };
        self.update(Message::Open(stands.assembly.clone()))?;
        let rebuild = self.on_edit(vec![stands.feature.clone()])?;
        self.edit_back = Some(back);
        Ok(rebuild)
    }

    /// Leaves the step that is edited as it was. Whether the model is to be built again.
    pub(super) fn on_cancel_edit(&mut self) -> anyhow::Result<bool> {
        let rebuild = {
            // Where the step that goes was: the scrubber after it
            // comes back by one.
            let added_at = self
                .editing()
                .last()
                .filter(|_| self.edit.as_ref().is_some_and(EditSession::is_added))
                .zip(self.focused_part())
                .and_then(|(id, part)| {
                    let program = &self.workspace.part(&part).ok()?.program;
                    program.iter().position(|op| op.id() == id)
                });
            if let (Some(at), Some(s)) = (added_at, self.scrub)
                && at < s
            {
                self.scrub = Some(s - 1);
            }
            let session = self.edit.clone();
            let keeps = session.as_ref().is_some_and(|e| e.keeps && e.is_added());
            match (keeps, self.editing().split_last()) {
                // What was made for the step on the way stays: only
                // the step goes.
                (true, Some((id, _))) => {
                    let (id, part) = (id.clone(), self.focused_part());
                    if let Some(part) = part {
                        self.change(None, |ws| {
                            let part = ws.part_mut(&part)?;
                            part.program.retain(|op| op.id() != id);
                            part.outputs.retain(|op| op.id() != id);
                            Ok(())
                        })?;
                    }
                }
                _ => {
                    if let Some(session) = &session {
                        self.history
                            .undo_to(session.checkpoint, &mut self.workspace);
                    }
                }
            }
            // No sketch after all: back to the step that asked for
            // one, as it was.
            self.end_edit(false)?;
            true
        };
        Ok(rebuild)
    }

    /// Picks what `source` names for the step that is edited. Whether the model is to be built again.
    pub(super) fn on_pick_named(&mut self, source: Source) -> anyhow::Result<bool> {
        let rebuild = {
            let picking = self.picking().cloned().zip(self.session());
            let Some((field, session)) = picking else {
                // (No field asks: its step is selected, as before.)
                let name = match &source {
                    Source::Topology(name) | Source::Profile(name) | Source::Datum(name) => {
                        name.clone()
                    }
                    _ => return Ok(false),
                };
                return self
                    .update(Message::SelectStep(Some(vec![name])))
                    .map(|()| false);
            };
            let before = &self.viewport.shown.before;
            let takes = match edit::widget_at(&session.visualization.dialog, &field) {
                Some(Widget::ReferenceInput(input)) => input.accepts(before, &source),
                Some(Widget::ReferenceList(list)) => list.accepts(before, &source),
                _ => false,
            };
            if !takes {
                self.tell("The field that is picking takes no such thing.".to_owned());
                return Ok(false);
            }
            self.viewport.candidates = vec![Candidate::Reference {
                instance: Vec::new(),
                source,
            }];
            self.viewport.candidate = 0;
            self.confirm(false)?;
            false
        };
        Ok(rebuild)
    }
}
