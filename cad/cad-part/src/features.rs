//! Assembly features: steps of an assembly that edit parts placed in it.
//!
//! A step whose [`edits`](workpiece_core::Arguments::edits) name something
//! of a placed part (a hole drilled through two plates once they are put
//! together) changes that part itself, not a copy of it. **The step is in
//! the assembly; its place among the part's own steps is in the part**: an
//! [`AssemblyFeature`] step there, which says which step of which assembly
//! it stands for, and nothing else. The two are put in, renamed and taken
//! out together ([`Workspace::follow`]).
//!
//! **Parts and assembly are built in stages.** The part is built as far as
//! its step for the feature, the assembly as far as the feature, with its
//! parts as they are by then; what the feature makes of the part is made
//! of the two, and the part goes on by itself from there. How far each
//! part is built at each step of an assembly is said by its [`Plan`]:
//!
//! - It is placed as it is before the assembly's first feature of it:
//!   where parts are never depends on what the assembly makes of them.
//! - At a feature it is as it is just before that feature's step in it.
//! - Between features of other parts it is as the last feature of it left
//!   it, with the steps of its own that follow.
//! - After the assembly's last feature it is whole.
//!
//! **Which is made first is found before anything is built**: each prefix
//! of a part's steps needs prefixes of other parts, and [`check`] follows
//! those. If they go round in a circle (two parts with the steps of two
//! assemblies the other way round, as a merge of two files may leave
//! them) nothing can be built, and the error names what waits for what.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use workpiece_core::Source;
use workpiece_ops_instances::{AddPart, Anchor, AssemblyFeature, AssemblyFeatureArgs, Hold, Mate};
use workpiece_ops_standard::StandardPart;

use crate::{AnyOperation, Part, Workspace, WorkspaceError};

/// What `op` stands for, if it is the step of a part for an assembly
/// feature.
pub fn stands_for(op: &AnyOperation) -> Option<&AssemblyFeatureArgs> {
    op.downcast_ref::<AssemblyFeature>().map(|f| &f.args)
}

/// A part an assembly feature edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edited {
    /// Its path.
    pub path: String,
    /// What it is placed as, of the placements the feature names: the
    /// part is edited where each of them is.
    pub instances: Vec<String>,
}

/// The parts the step `op` of `assembly` edits, in the order it names
/// them: none for a step that is no assembly feature. Fails, saying why,
/// where what it names cannot be edited.
pub fn edited(assembly: &Part, op: &AnyOperation) -> Result<Vec<Edited>, String> {
    let mut all: Vec<Edited> = Vec::new();
    for source in op.edits() {
        let Source::Placed { instance, source } = source else {
            continue;
        };
        if let Source::Placed {
            instance: inner, ..
        } = &*source
        {
            return Err(format!(
                "{inner} is placed in {instance}, not in this assembly: open {instance} and edit \
                 it there, or place the part here itself"
            ));
        }
        let at = assembly.program.iter().position(|o| o.id() == op.id());
        let before = &assembly.program[..at.unwrap_or(assembly.program.len())];
        let Some(placing) = before.iter().find(|o| o.id() == instance) else {
            // (A copy of a pattern is called after the pattern.)
            let maker = instance.split('/').next().unwrap_or(&instance);
            return Err(match before.iter().any(|o| o.id() == maker) {
                true => format!(
                    "{instance} is a copy {maker} made: edit the part it is a copy of, which \
                     changes them all"
                ),
                false => format!("no part is placed as {instance} before it"),
            });
        };
        let Some((path, _)) = placing.placed() else {
            return Err(match placing.kind() {
                "MirrorPart" => format!(
                    "{instance} is a mirror image: edit the part it is the image of, and the \
                     image follows"
                ),
                _ => format!(
                    "{instance} is no part of this project (it is made by a step here), so there \
                     is no part to edit"
                ),
            });
        };
        if crate::is_step(path) {
            return Err(format!(
                "{instance} is the file {path}, which is not edited: import it into a part of \
                 its own, and place that"
            ));
        }
        match all.iter_mut().find(|e| e.path == path) {
            Some(edited) if !edited.instances.contains(&instance) => {
                edited.instances.push(instance);
            }
            Some(_) => {}
            None => all.push(Edited {
                path: path.to_owned(),
                instances: vec![instance],
            }),
        }
    }
    Ok(all)
}

/// The steps of `part` that stand for the step `feature` of the assembly
/// at `assembly`, by position: one, if the files belong together.
fn steps_for(part: &Part, assembly: &str, feature: &str) -> Vec<usize> {
    let stands = |op: &AnyOperation| {
        stands_for(op).is_some_and(|f| f.assembly == assembly && f.feature == feature)
    };
    let all = part.program.iter().enumerate();
    all.filter(|(_, op)| stands(op)).map(|(i, _)| i).collect()
}

/// What the step of the part at `path` for the step `feature` of the
/// assembly at `assembly` is called: as that, if it has none.
pub(crate) fn step_of(workspace: &Workspace, path: &str, assembly: &str, feature: &str) -> String {
    let part = workspace.parts.get(path);
    let step = part.and_then(|part| {
        let at = steps_for(part, assembly, feature).first().copied()?;
        Some(part.program[at].id().to_owned())
    });
    step.unwrap_or_else(|| feature.to_owned())
}

/// Which step of which assembly the part at `path` has the step for that
/// `stands` for it: the assembly, the step's position in it, and what the part is
/// placed as where it is edited. Fails, saying what does not fit, where
/// the files do not belong together.
pub fn found<'w>(
    workspace: &'w Workspace,
    path: &str,
    stands: &AssemblyFeatureArgs,
) -> Result<(&'w Part, usize, Vec<String>), String> {
    let AssemblyFeatureArgs { assembly, feature } = stands;
    let without = "or delete this step, to do without what it makes";
    let called = workspace.called(assembly);
    let Some(part) = workspace.parts.get(assembly) else {
        return Err(format!(
            "the assembly {called}, whose step {feature} edits the part here, is missing or \
             could not be read: put its file back, {without}"
        ));
    };
    let Some(at) = part.program.iter().position(|op| op.id() == feature) else {
        return Err(format!(
            "the assembly {called} has no step {feature}, which is to edit the part here (one \
             of the two files was changed without the other): put the step back, {without}"
        ));
    };
    let edited = edited(part, &part.program[at])
        .map_err(|why| format!("{feature} of the assembly {called}: {why}"))?;
    let Some(edited) = edited.into_iter().find(|e| e.path == path) else {
        return Err(format!(
            "{feature} of the assembly {called} does not edit this part (one of the two files \
             was changed without the other): have it edit the part, {without}"
        ));
    };
    Ok((part, at, edited.instances))
}

/// How far each part an assembly places is built at each of its steps
/// (see the [module](self)).
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// The steps that are assembly features, by position: what they edit,
    /// or why they cannot.
    pub(crate) features: BTreeMap<usize, Result<Vec<Edited>, String>>,
    /// Of each part placed that has steps for this assembly: those steps.
    staged: BTreeMap<String, Staged>,
}

/// The steps of a part that stand for features of assemblies.
#[derive(Debug)]
struct Staged {
    /// For features of the assembly the plan is of: the step's position,
    /// and the feature's (none, for one that is not there).
    own: Vec<(usize, Option<usize>)>,
    /// All such steps' positions, of whichever assembly.
    all: Vec<usize>,
    /// What is wrong with those for the assembly the plan is of: a step
    /// for a feature it does not have.
    wrong: Option<String>,
}

/// How many of a part's steps are built: `None` for all of them.
pub(crate) type Upto = Option<usize>;

impl Plan {
    /// The plan of the part at `path`.
    pub(crate) fn of(workspace: &Workspace, path: &str, part: &Part) -> Self {
        let mut plan = Self::default();
        for placed in &part.program {
            let Some((placed, _)) = placed.placed() else {
                continue;
            };
            if plan.staged.contains_key(placed) {
                continue;
            }
            let Some(there) = workspace.parts.get(placed) else {
                continue;
            };
            let mut staged = Staged {
                own: Vec::new(),
                all: Vec::new(),
                wrong: None,
            };
            for (i, op) in there.program.iter().enumerate() {
                let Some(stands) = stands_for(op) else {
                    continue;
                };
                staged.all.push(i);
                if stands.assembly == path {
                    let feature = |op: &AnyOperation| op.id() == stands.feature;
                    let at = part.program.iter().position(feature);
                    staged.own.push((i, at));
                    if at.is_none() {
                        staged.wrong = Some(format!(
                            "{} has a step {} for the feature {} of this assembly, which \
                             has no such step (one of the two files was changed without the \
                             other): put it back, or delete the part's step",
                            workspace.called(placed),
                            op.id(),
                            stands.feature
                        ));
                    }
                }
            }
            if !staged.own.is_empty() {
                plan.staged.insert(placed.to_owned(), staged);
            }
        }
        for (i, op) in part.program.iter().enumerate() {
            if !op.edits_placed() {
                continue;
            }
            let edits = edited(part, op).and_then(|edits| {
                for edit in &edits {
                    let there = workspace.parts.get(&edit.path);
                    let steps = there.map(|there| steps_for(there, path, op.id()));
                    match steps.as_deref() {
                        // (Not to be read: said where it is placed.)
                        None | Some([_]) => {}
                        Some([]) => {
                            return Err(format!(
                                "{} has no step for it, so it is not made in that part (one of \
                                 the two files was changed without the other): edit this step \
                                 and confirm it to put the part's step in again",
                                workspace.called(&edit.path)
                            ));
                        }
                        Some(steps) => {
                            return Err(format!(
                                "{} has {} steps for it: delete all but one of them there",
                                workspace.called(&edit.path),
                                steps.len()
                            ));
                        }
                    }
                }
                Ok(edits)
            });
            plan.features.insert(i, edits);
        }
        plan
    }

    /// Whether every part is as it is whole at every step.
    pub(crate) fn is_plain(&self) -> bool {
        self.staged.is_empty() && self.features.is_empty()
    }

    /// What is wrong with the steps the part at `path` has for features of
    /// this assembly, if anything: why it cannot be placed here.
    pub(crate) fn wrong(&self, path: &str) -> Option<&str> {
        self.staged.get(path)?.wrong.as_deref()
    }

    /// Two features of this assembly that a part it places has the other
    /// way round, the first of them among its first `upto` steps: that one
    /// cannot be made, as it needs the part with what the other makes.
    /// The part, the feature that is first here, the other, and the steps
    /// it has for them.
    fn turned_round(&self, upto: usize) -> Option<(&str, [usize; 4])> {
        self.staged.iter().find_map(|(path, staged)| {
            let made = |s: &(usize, Option<usize>)| Some((s.0, s.1?));
            let own: Vec<(usize, usize)> = staged.own.iter().filter_map(made).collect();
            let mut two = own.windows(2);
            let two = two.find(|w| w[0].1 > w[1].1 && w[1].1 < upto)?;
            let ((later, second), (earlier, first)) = (two[0], two[1]);
            Some((path.as_str(), [first, second, earlier, later]))
        })
    }

    /// How far the part at `path` is built where it is placed: to before
    /// the first step it has for a feature of this assembly.
    pub(crate) fn placed(&self, path: &str) -> Upto {
        self.staged.get(path)?.own.iter().map(|s| s.0).min()
    }

    /// How far the part at `path` is built as the step at `k` meets it
    /// (all the steps before that done; `k` past the last, once all are).
    pub(crate) fn upto(&self, path: &str, k: usize) -> Upto {
        let staged = self.staged.get(path)?;
        let done = staged.own.iter().filter(|s| s.1.is_some_and(|f| f < k));
        let Some(last) = done.map(|s| s.0).max() else {
            return self.placed(path);
        };
        let (next, _) = self.features.range(k..).next()?;
        if let Some(step) = staged.own.iter().find(|s| s.1 == Some(*next)) {
            return Some(step.0);
        }
        staged.all.iter().copied().find(|i| *i > last)
    }

    /// The parts that go on at the step at `k`, once it is done: how far
    /// each is then built.
    pub(crate) fn going_on(&self, k: usize) -> Vec<(&str, Upto)> {
        let all = self.staged.keys();
        all.map(|path| (path.as_str(), self.upto(path, k + 1)))
            .filter(|(path, upto)| *upto != self.upto(path, k))
            .collect()
    }
}

/// A part being looked at: how far its steps are known to have an order
/// they can be built in.
struct Frame<'w> {
    path: String,
    part: Cow<'w, Part>,
    plan: Plan,
    /// How many of its steps are asked for.
    upto: usize,
    /// The step looked at, and what of it still is.
    at: usize,
    needs: Vec<Need>,
}

/// What a step needs built: the first so many steps of a part.
struct Need {
    path: String,
    upto: Upto,
}

/// What the step at `at` of the assembly at `path` needs of the parts it
/// edits, if it is a feature: each as it is before its step for it.
fn edited_by(workspace: &Workspace, path: &str, at: usize) -> Vec<Need> {
    let Some(assembly) = workspace.parts.get(path) else {
        return Vec::new();
    };
    let op = &assembly.program[at];
    let edits = edited(assembly, op).unwrap_or_default();
    let of = |edit: Edited| {
        let there = workspace.parts.get(&edit.path)?;
        let step = steps_for(there, path, op.id()).first().copied()?;
        Some(Need {
            path: edit.path,
            upto: Some(step),
        })
    };
    edits.into_iter().filter_map(of).collect()
}

impl Frame<'_> {
    /// What the step at `at` needs besides those before it.
    fn needs(&self, workspace: &Workspace) -> Vec<Need> {
        let op = &self.part.program[self.at];
        let mut needs = Vec::new();
        if let Some(stands) = stands_for(op)
            && let Ok((_, at, _)) = found(workspace, &self.path, stands)
        {
            needs.push(Need {
                path: stands.assembly.clone(),
                upto: Some(at),
            });
            // (Made in all the parts it edits together, or in none.)
            needs.extend(edited_by(workspace, &stands.assembly, at));
        }
        needs.extend(edited_by(workspace, &self.path, self.at));
        if let Some((placed, _)) = op.placed() {
            needs.push(Need {
                path: placed.to_owned(),
                upto: self.plan.placed(placed),
            });
        }
        // (A part placed late goes on at once to where the others are.)
        let there = |path: &str| {
            let before = &self.part.program[..=self.at];
            before
                .iter()
                .any(|op| op.placed().is_some_and(|p| p.0 == path))
        };
        for path in self.plan.staged.keys().filter(|p| there(p)) {
            needs.push(Need {
                path: path.clone(),
                upto: self.plan.upto(path, self.at + 1),
            });
        }
        // (Asked for from the end.)
        needs.reverse();
        needs
    }
}

/// Whether the first `upto` steps of the part at `path` can be built in
/// some order, with all they need of other parts: fails if the assembly
/// features wait for each other in a circle, saying which for what, and
/// if a part contains itself.
pub fn check(workspace: &Workspace, path: &str, upto: Option<usize>) -> Result<(), WorkspaceError> {
    first_stuck(workspace, path, upto).map_err(|(e, _)| e)
}

/// The same as [`check`], with the position of the part's own step that
/// cannot be made.
pub(crate) fn first_stuck(
    workspace: &Workspace,
    path: &str,
    upto: Option<usize>,
) -> Result<(), (WorkspaceError, usize)> {
    // How many of each part's steps are known to be fine.
    let mut fine: HashMap<String, usize> = HashMap::new();
    let mut stack: Vec<Frame<'_>> = Vec::new();
    let mut need = Some(Need {
        path: path.to_owned(),
        upto,
    });
    loop {
        if let Some(Need { path, upto }) = need.take() {
            // (A part that is not there: said where it is needed.)
            if let Ok(part) = workspace.resolve(&path) {
                let upto = upto.unwrap_or(part.program.len()).min(part.program.len());
                let known = fine.get(&path).copied().unwrap_or(0);
                if let Some(first) = stack.iter().position(|f| f.path == path)
                    && upto > stack[first].at
                {
                    return Err((circle(workspace, &stack[first..]), stack[0].at));
                }
                if upto > known {
                    let plan = Plan::of(workspace, &path, &part);
                    if let Some((of, [first, second, earlier, later])) = plan.turned_round(upto) {
                        let id = |i: usize| part.program[i].id();
                        let steps = workspace.parts.get(of).map(|p| &p.program);
                        let step = |i: usize| steps.map_or("", |s| s[i].id());
                        let (path, of) = (workspace.called(&path), workspace.called(of));
                        let e = WorkspaceError::Deadlock(vec![format!(
                            "{} of {path} needs {of} as it is after {} of {path} (its step {}, \
                             which is before its step {}), but {} comes after {} in {path}",
                            id(first),
                            id(second),
                            step(later),
                            step(earlier),
                            id(second),
                            id(first),
                        )]);
                        return Err((e, stack.first().map_or(first, |root| root.at)));
                    }
                    let mut frame = Frame {
                        path,
                        part,
                        plan,
                        upto,
                        at: known,
                        needs: Vec::new(),
                    };
                    frame.needs = frame.needs(workspace);
                    stack.push(frame);
                }
            }
        }
        let Some(frame) = stack.last_mut() else {
            return Ok(());
        };
        if let Some(next) = frame.needs.pop() {
            need = Some(next);
            continue;
        }
        frame.at += 1;
        fine.insert(frame.path.clone(), frame.at);
        if frame.at < frame.upto {
            frame.needs = frame.needs(workspace);
        } else {
            stack.pop();
        }
    }
}

/// The error for a circle: each of `frames` needs the next, at the step it
/// is at, and the last the first.
fn circle(workspace: &Workspace, frames: &[Frame<'_>]) -> WorkspaceError {
    let stands = |frame: &Frame<'_>| stands_for(&frame.part.program[frame.at]).cloned();
    let Some(first) = frames.iter().position(|f| stands(f).is_some()) else {
        // Nothing but parts that place each other.
        let around = frames.iter().chain(&frames[..1]);
        let paths = around.map(|f| workspace.called(&f.path).to_owned());
        let paths = paths.collect();
        return WorkspaceError::Cycle(paths);
    };
    // From one feature to the next: what it needs, and what that waits for.
    let mut around = frames[first..].iter().chain(&frames[..=first]);
    let mut said: Vec<String> = Vec::new();
    let mut from: Option<AssemblyFeatureArgs> = None;
    let mut through: Vec<&str> = Vec::new();
    for frame in &mut around {
        let Some(next) = stands(frame) else {
            through.push(&frame.path);
            continue;
        };
        if let Some(from) = from {
            // (The assembly itself, and what it places on the way.)
            let on_the_way = through.iter().filter(|p| **p != from.assembly);
            let on_the_way: Vec<&str> = on_the_way.map(|p| workspace.called(p)).collect();
            let on_the_way = match on_the_way.is_empty() {
                true => String::new(),
                false => format!(" (which it places in {})", on_the_way.join(", in ")),
            };
            said.push(format!(
                "{} of {} needs {}{on_the_way} as it is after {} of {} (its step {})",
                from.feature,
                workspace.called(&from.assembly),
                workspace.called(&frame.path),
                next.feature,
                workspace.called(&next.assembly),
                frame.part.program[frame.at].id(),
            ));
        }
        through.clear();
        from = Some(next);
    }
    WorkspaceError::Deadlock(said)
}

impl Workspace {
    /// Has the parts follow the changes made since the workspace was
    /// `before` (see [`follow`](Self::follow)).
    pub fn follow_all(&mut self, before: &Self) {
        let changed = |(path, part): (&String, &Part)| {
            (before.parts.get(path) != Some(part)).then(|| path.clone())
        };
        let changed: Vec<String> = self.parts.iter().filter_map(changed).collect();
        for path in changed {
            self.follow(&path, before.parts.get(&path));
        }
    }

    /// Fails if features of assemblies wait for each other in a circle
    /// that did not when the workspace was `before` (see [`check`]).
    pub fn refuse_circle(&self, before: &Self) -> anyhow::Result<()> {
        for (path, part) in self.parts.iter() {
            if part.program.iter().any(|op| stands_for(op).is_some())
                && let Err(e @ WorkspaceError::Deadlock(_)) = check(self, path, None)
                && !matches!(check(before, path, None), Err(WorkspaceError::Deadlock(_)))
            {
                return Err(anyhow::Error::new(e).context("this cannot be done"));
            }
        }
        Ok(())
    }

    /// Has the parts follow a change of the part at `path`, which was
    /// `before`: every step of it that came to edit a part has its step
    /// put into that part (after the part's own, but before those of the
    /// assembly's later features), and one that edits a part no longer (or
    /// is gone) has it taken out; put in another order, theirs are too.
    /// Steps that did not change are left as they are, with whatever does
    /// not fit of them, and so are those of a step that cannot say what it
    /// edits.
    pub fn follow(&mut self, path: &str, before: Option<&Part>) {
        let Some(now) = self.parts.get(path).cloned() else {
            return;
        };
        // (Nothing, for a step that is not there.)
        let edits = |part: &Part, id: &str| match part.program.iter().find(|op| op.id() == id) {
            Some(op) => edited(part, op),
            None => Ok(Vec::new()),
        };
        let was = |id: &str| before.and_then(|b| edits(b, id).ok()).unwrap_or_default();
        for op in before.into_iter().flat_map(|b| &b.program) {
            let Ok(now_edits) = edits(&now, op.id()) else {
                continue;
            };
            for edit in was(op.id()) {
                if !now_edits.iter().any(|e| e.path == edit.path) {
                    self.take_out(path, op.id(), &edit.path);
                }
            }
        }
        for op in &now.program {
            let had = was(op.id());
            for edit in edits(&now, op.id()).unwrap_or_default() {
                if !had.iter().any(|e| e.path == edit.path) {
                    self.put_in(path, &now, op.id(), &edit.path);
                }
            }
        }
        if let Some(before) = before {
            self.reorder(path, before, &now);
        }
    }

    /// Has the steps parts have for features of the assembly at `path` in
    /// the order of those features `now`, where they had that `before`:
    /// each of them where another was.
    fn reorder(&mut self, path: &str, before: &Part, now: &Part) {
        let place = |part: &Part, op: &AnyOperation| {
            let feature = stands_for(op).filter(|f| f.assembly == path)?;
            let at = |op: &AnyOperation| op.id() == feature.feature;
            part.program.iter().position(at)
        };
        for part in self.parts.values_mut() {
            let own = |i: &usize| place(now, &part.program[*i]).is_some();
            let slots: Vec<usize> = (0..part.program.len()).filter(own).collect();
            let in_order = |of: &Part| {
                let places = slots.iter().filter_map(|&i| place(of, &part.program[i]));
                places.is_sorted()
            };
            if in_order(now) || !in_order(before) {
                continue;
            }
            let mut steps: Vec<AnyOperation> =
                slots.iter().map(|&i| part.program[i].clone()).collect();
            steps.sort_by_key(|op| place(now, op));
            for (at, step) in slots.into_iter().zip(steps) {
                part.program[at] = step;
            }
        }
    }

    /// Puts a step for each part the step `feature` of the assembly at
    /// `path` edits into those that have none.
    pub fn put_in_missing(&mut self, path: &str, feature: &str) {
        let Some(assembly) = self.parts.get(path).cloned() else {
            return;
        };
        let op = assembly.program.iter().find(|op| op.id() == feature);
        for edit in op
            .and_then(|op| edited(&assembly, op).ok())
            .unwrap_or_default()
        {
            self.put_in(path, &assembly, feature, &edit.path);
        }
    }

    /// Puts the step for `feature` of `assembly` (at `path`) into the part
    /// at `into`, if it has none.
    fn put_in(&mut self, path: &str, assembly: &Part, feature: &str, into: &str) {
        let Some(part) = self.parts.get_mut(into) else {
            return;
        };
        if !steps_for(part, path, feature).is_empty() {
            return;
        }
        let place = |id: &str| assembly.program.iter().position(|op| op.id() == id);
        let own = place(feature);
        let later = part.program.iter().position(|op| {
            stands_for(op).is_some_and(|f| f.assembly == path && place(&f.feature) > own)
        });
        // (Called as the assembly's step is, where that is free.)
        let id = match part.operation(feature) {
            None => feature.to_owned(),
            Some(_) => part.fresh_id(&format!("{feature}_")),
        };
        let step = AssemblyFeature {
            id,
            args: AssemblyFeatureArgs {
                assembly: path.to_owned(),
                feature: feature.to_owned(),
            },
        };
        part.insert(step.into(), later);
    }

    /// Takes the step for `feature` of the assembly at `path` out of the
    /// part at `from`.
    fn take_out(&mut self, path: &str, feature: &str, from: &str) {
        let Some(part) = self.parts.get_mut(from) else {
            return;
        };
        for at in steps_for(part, path, feature).into_iter().rev() {
            let step = part.program.remove(at);
            part.cache.replace(step.id(), []);
        }
    }

    /// Renames the step `id` of the part at `path` to `name` (see
    /// [`Part::rename_operation`]); the steps other parts have for it
    /// follow.
    pub fn rename_step(&mut self, path: &str, id: &str, name: &str) -> anyhow::Result<()> {
        self.part_mut(path)?.rename_operation(id, name)?;
        let name = name.trim();
        for part in self.parts.values_mut() {
            // (Looked at before it is changed: a part is copied when it is.)
            for at in steps_for(part, path, id) {
                if let Some(step) = part.program[at].downcast_mut::<AssemblyFeature>() {
                    step.args.feature = name.to_owned();
                }
            }
        }
        Ok(())
    }

    /// Removes the step `id` of the part at `path` (see
    /// [`Part::remove_operation`]); a feature's steps in the parts it
    /// edits go with it. The step a part has for a feature is removed with
    /// the feature, or, by itself, only where nothing makes it any more.
    pub fn remove_step(&mut self, path: &str, id: &str) -> anyhow::Result<()> {
        let before = self.part(path)?.clone();
        if let Some(stands) = before.operation(id).and_then(stands_for)
            && found(self, path, stands).is_ok()
            && steps_for(&before, &stands.assembly, &stands.feature).len() == 1
        {
            anyhow::bail!(
                "{id} is made by {} of the assembly {}: remove it there, or have it leave this \
                 part alone",
                stands.feature,
                stands.assembly
            );
        }
        self.part_mut(path)?.remove_operation(id)?;
        self.follow(path, Some(&before));
        Ok(())
    }
}

/// Why the step `op` of `assembly`, which says where parts are, does not
/// find what it refers to of a placed part, if that is made by a step the
/// part has after the assembly's first feature of it.
pub(crate) fn made_later(
    workspace: &Workspace,
    assembly: &Part,
    plan: &Plan,
    op: &AnyOperation,
) -> Option<String> {
    let placed = |a: &Anchor| Some((a.instance.first()?.clone(), a.source.clone()));
    let of_hold = |hold: &Hold| {
        let onto = hold.mates.iter().filter_map(|m| m.onto.as_ref());
        onto.chain(&hold.along).filter_map(placed).collect()
    };
    let names: Vec<(String, Source)> = if let Some(add) = op.downcast_ref::<AddPart>() {
        of_hold(&add.args.hold)
    } else if let Some(add) = op.downcast_ref::<StandardPart>() {
        of_hold(&add.args.hold)
    } else {
        let mate = op.downcast_ref::<Mate>()?;
        let both = mate.args.a.iter().chain(&mate.args.b);
        both.filter_map(placed).collect()
    };
    names.iter().find_map(|(instance, source)| {
        let placing = assembly.program.iter().find(|o| o.id() == instance)?;
        let (path, _) = placing.placed()?;
        let from = plan.placed(path)?;
        let part = workspace.parts.get(path)?;
        let later = part.program[from..]
            .iter()
            .find(|step| source.made_by(step.id()))?;
        Some(format!(
            "{} is made by the step {} of {}, which is not before {}, the first step of an \
             assembly feature made here: where parts are depends only on what they are before \
             that. Refer to something the part has by then",
            source.described(),
            later.id(),
            workspace.called(path),
            part.program[from].id(),
        ))
    })
}
