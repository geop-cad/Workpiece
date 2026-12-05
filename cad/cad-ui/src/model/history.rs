use std::mem;

use workpiece_part::Workspace;

/// Undo and redo, as snapshots of the workspace. Parts are programs, not
/// built geometry, so a snapshot is small.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct History {
    /// The workspace before each change, oldest first.
    undo: Vec<Workspace>,
    /// The workspace after each undone change, most recently undone last.
    redo: Vec<Workspace>,
    /// What the last change edited, if it was one of a continuous
    /// gesture (a drag, a value typed): a change that continues it joins
    /// its undo step. Every other change is a step of its own.
    last_edit: Option<EditKey>,
}

/// An operation in a part, by part path and operation id.
pub(crate) type EditKey = (String, String);

impl History {
    /// Records a change from `before`: an undo step of its own, unless
    /// it `continues` the change before it and is of the same `key` — a
    /// drag is many changes but one undo step. Clears the redo stack.
    pub(crate) fn record(&mut self, before: Workspace, key: Option<EditKey>, continues: bool) {
        let key = key.filter(|_| continues);
        if key.is_none() || key != self.last_edit {
            self.undo.push(before);
        }
        self.redo.clear();
        self.last_edit = key;
    }

    /// Ends the continuous gesture, so the next change starts a new undo
    /// step.
    pub(crate) fn seal(&mut self) {
        self.last_edit = None;
    }

    /// Steps `workspace` back; false if there is nothing to undo.
    pub(crate) fn undo(&mut self, workspace: &mut Workspace) -> bool {
        self.seal();
        let Some(before) = self.undo.pop() else {
            return false;
        };
        self.redo.push(mem::replace(workspace, before));
        true
    }

    /// Steps `workspace` forward again; false if there is nothing to redo.
    pub(crate) fn redo(&mut self, workspace: &mut Workspace) -> bool {
        self.seal();
        let Some(after) = self.redo.pop() else {
            return false;
        };
        self.undo.push(mem::replace(workspace, after));
        true
    }

    /// How many changes there are to undo.
    pub(crate) fn depth(&self) -> usize {
        self.undo.len()
    }

    /// Undoes changes until `depth` are left, and forgets what they were:
    /// they cannot be redone.
    pub(crate) fn undo_to(&mut self, depth: usize, workspace: &mut Workspace) {
        while self.undo.len() > depth && self.undo(workspace) {}
        self.redo.clear();
    }

    pub(crate) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}
