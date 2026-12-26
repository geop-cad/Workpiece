use workpiece_core::Source;
use workpiece_ops_drawing::in_order;
use workpiece_part::{AnyOperation, Part, Workspace};

use workpiece_core::{Hotkey, Key};

use super::Icon;
use crate::Model;

/// Removes the step selected in the timeline.
pub const REMOVE: Hotkey = Hotkey::named(Key::Delete);

/// One step of a program in the timeline's tree.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgramStep {
    /// Its step path from the active part.
    pub path: Vec<String>,
    /// Its position in its list: the program, or the outputs.
    pub index: usize,
    /// Whether it is one of its part's outputs (see
    /// [`Part::outputs`](workpiece_part::Part::outputs)): they follow
    /// the program, set apart from it.
    pub output: bool,
    /// What it is.
    pub icon: Icon,
    /// Its id.
    pub title: String,
    /// What it does, in a few words.
    pub description: String,
    /// The steps of the part it places, for a tree node: filled while
    /// expanded. `None` for a step that places nothing.
    pub children: Option<Vec<ProgramStep>>,
    /// The part it places, if that is a part of the workspace (not a
    /// STEP file): its path, and whether it — or what it places, in
    /// turn — differs from its file (or has none).
    pub placed: Option<(String, bool)>,
    /// Whether its children show.
    pub expanded: bool,
    /// Whether it is the step being edited.
    pub editing: bool,
    /// Whether it is the step selected.
    pub selected: bool,
    /// Whether what is selected in the view comes from it: it made it,
    /// or — collapsed — it places the part that has it. (Expanded, the
    /// step inside that made it is marked instead.)
    pub lit: bool,
    /// What went wrong without failing it: of the step itself, or of
    /// the part it places (a solid of a STEP file left out).
    pub warnings: Vec<String>,
    /// Whether it is in the focused part's program (where the scrubber
    /// runs).
    pub in_focus: bool,
    /// Whether it places the focused part.
    pub focused: bool,
    /// Whether it is in the focused part's program after the scrubber or
    /// the edited step, so not shown.
    pub rolled_back: bool,
}

/// The scrubber: how many steps of the focused part are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scrubber {
    /// Steps shown.
    pub at: usize,
    /// Steps there are.
    pub of: usize,
}

/// The active part's program as a tree: steps that place a part open into
/// that part's steps.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Timeline {
    /// The active part's path.
    pub part: Option<String>,
    /// The focus, as step path, with the id of each placed part's step.
    pub focus: Vec<String>,
    /// The steps, in order.
    pub steps: Vec<ProgramStep>,
    /// The scrubber in the focused part's program.
    pub scrubber: Option<Scrubber>,
    /// The selected step, while it can be removed with [`REMOVE`]: no
    /// step is edited.
    pub remove: Option<Vec<String>>,
    /// The kinds of step in the focused part and the parts it places
    /// (each part once), with how many there are of each: what the steps
    /// can be filtered by.
    pub kinds: Vec<(String, Icon, usize)>,
    /// The kinds shown alone (see [`crate::Message::FilterSteps`]); with
    /// any, `steps` is the list of those steps, each part's once, no
    /// tree.
    pub filter: std::collections::BTreeSet<String>,
}

/// A few words on `source`.
pub fn describe_source(source: &Source) -> String {
    source.described()
}

/// What `op` does, in a few words: what it says itself.
fn describe(op: &AnyOperation) -> String {
    op.summary()
}

/// Builds the steps of one program.
struct Tree<'a> {
    workspace: &'a Workspace,
    model: &'a Model,
    /// The steps shown of the focused part.
    cut: usize,
    /// What the parts the focused part's steps put in go through on
    /// their way in, by step, once it is found (see [`crate::collide`]).
    collisions: Option<std::sync::Arc<Vec<(String, String)>>>,
}

/// Whether `name` is what the step `id` names: the step's own id, or
/// one of what it made (`id/…`) — a placed part's instance, a copy of a
/// pattern, a face.
fn named_by(id: &str, name: &str) -> bool {
    name.strip_prefix(id)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl Tree<'_> {
    /// Whether what is selected in the view comes from `op`, the step
    /// after `prefix` (see [`ProgramStep::lit`]).
    fn lit(&self, op: &AnyOperation, prefix: &[String], expanded: bool) -> bool {
        self.model.selection.iter().any(|candidate| {
            let crate::Candidate::Reference { instance, source } = candidate else {
                return false;
            };
            // From the active part: the focus, then the instances down
            // to the world that has it (each named after the step that
            // places it).
            let chain: Vec<&str> = self
                .model
                .focus
                .iter()
                .map(String::as_str)
                .chain(instance.iter().map(String::as_str))
                .collect();
            let depth = prefix.len();
            if depth > chain.len()
                || !prefix
                    .iter()
                    .zip(&chain)
                    .all(|(step, name)| named_by(step, name))
            {
                return false;
            }
            match chain.get(depth) {
                // It places the part that has it: marked while collapsed.
                Some(name) => !expanded && named_by(op.id(), name),
                // It is in this program: the step that made it.
                None => named_by(op.id(), source.name()),
            }
        })
    }

    /// The world of the part at the step path `prefix` as it shows: the
    /// focused part's, or one placed in it (none for a part outside the
    /// focus).
    fn world_at(&self, prefix: &[String]) -> Option<&workpiece_core::world::World> {
        let below = prefix.strip_prefix(self.model.focus.as_slice())?;
        let mut world: &workpiece_core::world::World = &self.model.viewport.shown.world;
        for step in below {
            world = &world.instances.get(step)?.world;
        }
        Some(world)
    }

    /// What went wrong with `op`, the step after `prefix`: without failing
    /// it, or why the build stopped at it.
    fn warnings(&self, op: &AnyOperation, prefix: &[String]) -> Vec<String> {
        let Some(world) = self.world_at(prefix) else {
            return Vec::new();
        };
        let mut said = world.warnings.get(op.id()).cloned().unwrap_or_default();
        if let Some(placed) = world.instances.get(op.id()) {
            said.extend(placed.world.warnings.values().flatten().cloned());
        }
        if prefix == self.model.focus.as_slice()
            && self.model.error().is_some()
            && let Some((step, why)) = &self.model.viewport.shown.failed
            && step == op.id()
        {
            said.push(format!("not made: {why}"));
        }
        // What its parts go through on their way in, of the focused
        // part's steps, once that is found.
        if prefix == self.model.focus.as_slice()
            && let Some(found) = &self.collisions
        {
            said.extend(
                found
                    .iter()
                    .filter(|(step, _)| step == op.id())
                    .map(|(_, what)| what.clone()),
            );
        }
        said
    }

    /// The steps of `part`: its program's, then its outputs.
    fn steps(&self, part: &Part, prefix: &[String]) -> Vec<ProgramStep> {
        let in_focus = prefix == self.model.focus.as_slice();
        let programmed = part.program.len();
        part.steps()
            .enumerate()
            .map(|(at, op)| {
                let output = at >= programmed;
                let index = if output { at - programmed } else { at };
                let path: Vec<String> =
                    prefix.iter().cloned().chain([op.id().to_owned()]).collect();
                let expanded = self.model.expanded.contains(&path);
                // A placed part is a tree node, filled while expanded.
                let children = op
                    .placed()
                    .map(|(placed, _)| match self.workspace.part(placed) {
                        Ok(placed) if expanded => self.steps(placed, &path),
                        _ => Vec::new(),
                    });
                let placed = op
                    .placed()
                    .filter(|(placed, _)| self.workspace.parts.contains_key(*placed))
                    .map(|(placed, _)| {
                        let unsaved = !self.model.unsaved(placed).is_empty();
                        (placed.to_owned(), unsaved)
                    });
                let mut warnings = self.warnings(op, prefix);
                if output
                    && in_focus
                    && let Some(why) = self.model.viewport.shown.outputs.get(op.id())
                {
                    warnings.push(format!("not made: {why}"));
                }
                ProgramStep {
                    index,
                    output,
                    placed,
                    icon: Icon::of(op),
                    title: op.id().to_owned(),
                    description: describe(op),
                    children,
                    expanded,
                    editing: self.model.editing() == path,
                    selected: self.model.step.as_ref() == Some(&path),
                    lit: self.lit(op, prefix, expanded),
                    warnings,
                    in_focus,
                    focused: !self.model.focus.is_empty() && self.model.focus == path,
                    // (An output is of the program whole: not shown while
                    // less of it is.)
                    rolled_back: in_focus
                        && if output {
                            self.cut < programmed
                        } else {
                            index >= self.cut
                        },
                    path,
                }
            })
            .collect()
    }
}

impl Tree<'_> {
    /// The steps of `part` (at the step path `prefix`, from the file
    /// `file`) and of the parts it places, in turn, each part not in
    /// `seen` yet: counted by kind into `kinds`; and those of a kind in
    /// `wanted` into `found` (a step of a placed part described with the
    /// file it is in).
    #[allow(clippy::too_many_arguments)]
    fn gather(
        &self,
        part: &Part,
        prefix: &[String],
        file: &str,
        wanted: &std::collections::BTreeSet<String>,
        seen: &mut std::collections::BTreeSet<String>,
        kinds: &mut Vec<(String, Icon, usize)>,
        found: &mut Vec<ProgramStep>,
    ) {
        let below = prefix.len() > self.model.focus.len();
        let mut mine: Option<Vec<ProgramStep>> = None;
        for (k, op) in part.steps().enumerate() {
            let kind = op.kind();
            match kinds.iter_mut().find(|(name, _, _)| name == kind) {
                Some(entry) => entry.2 += 1,
                None => kinds.push((kind.to_owned(), Icon::of(op), 1)),
            }
            if wanted.contains(kind) {
                let steps = mine.get_or_insert_with(|| self.steps(part, prefix));
                let mut step = steps[k].clone();
                if below {
                    step.description = format!("{} · in {file}", step.description);
                }
                step.children = None;
                step.expanded = false;
                found.push(step);
            }
            if let Some((placed, _)) = op.placed()
                && seen.insert(placed.to_owned())
                && let Ok(placed_part) = self.workspace.part(placed)
            {
                let path: Vec<String> =
                    prefix.iter().cloned().chain([op.id().to_owned()]).collect();
                let name = placed.rsplit('/').next().unwrap_or(placed).to_owned();
                self.gather(placed_part, &path, &name, wanted, seen, kinds, found);
            }
        }
    }
}

impl Timeline {
    /// The active part's tree in `model`.
    pub fn new(model: &Model) -> Self {
        let Some(part) = model.active_part() else {
            return Self::default();
        };
        let focused = model
            .focused_part()
            .and_then(|p| model.workspace.part(&p).ok());
        let of = focused.map_or(0, |p| p.program.len());
        let at = model.shown_steps();
        let tree = Tree {
            workspace: &model.workspace,
            model,
            cut: at,
            // (Looked for in the assembly as it is, not while it is
            // dragged or a step is edited: each of those is another.)
            collisions: model
                .focused_part()
                .filter(|_| model.session().is_none() && model.at_rest())
                .and_then(|path| {
                    crate::collide::found(
                        &model.viewport.shown.world,
                        &in_order(
                            &model.workspace.facts(&path),
                            &assembling_order(model, &path),
                        ),
                    )
                }),
        };
        // (The kinds there are, and the steps of those asked for: from
        // the focused part down, each part placed once, in the order of
        // the programs.)
        let filter = model.step_filter.clone();
        let mut kinds: Vec<(String, Icon, usize)> = Vec::new();
        let mut found = Vec::new();
        if let Some(focused) = focused {
            let mut seen = std::collections::BTreeSet::new();
            let file = model.focused_part().unwrap_or_default();
            tree.gather(
                focused,
                &model.focus,
                &file,
                &filter,
                &mut seen,
                &mut kinds,
                &mut found,
            );
        }
        kinds.sort_by(|a, b| a.0.cmp(&b.0));
        let steps = if filter.is_empty() {
            tree.steps(part, &[])
        } else {
            found
        };
        Self {
            part: model.active_part.clone(),
            focus: model.focus.clone(),
            steps,
            scrubber: focused
                .filter(|_| filter.is_empty())
                .map(|_| Scrubber { at, of }),
            remove: model.step.clone().filter(|_| model.editing().is_empty()),
            kinds,
            filter,
        }
    }
}

/// The order the instructions of the part at `path` put it together in, if
/// it has instructions that say one: what goes in the way of what is
/// looked for in that order.
fn assembling_order(model: &Model, path: &str) -> Vec<String> {
    let part = model.workspace.part(path).ok();
    part.and_then(|part| {
        part.outputs.iter().find_map(|op| {
            let instructions = op.downcast_ref::<workpiece_ops_drawing::Instructions>()?;
            Some(instructions.args.order.clone())
        })
    })
    .unwrap_or_default()
}
