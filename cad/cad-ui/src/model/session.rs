//! The edit session: the step being edited, and what only lives while
//! it is.

use workpiece_core::AnyEditState;

/// How the edited step came to be edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    /// It was there: cancelling puts it back as it was.
    Existing,
    /// The edit added it: cancelling takes it away again.
    Added,
    /// Its tool went on to it by itself after the step before it was
    /// placed (a dimension after a dimension): left untouched, it goes
    /// when anything else is turned to.
    Again,
}

/// One step being edited. Everything that is true only while the step's
/// dialog is open is here, so that it starts and ends with the edit: no
/// part of it is left behind by an edit that ended, or forgotten by one
/// that waits while another is made for it (see [`Model::waiting`]).
///
/// [`Model::waiting`]: super::Model
#[derive(Debug, Clone, PartialEq)]
pub struct EditSession {
    /// The step, as a step path from the active part: everything but its
    /// last id is the focus.
    pub path: Vec<String>,
    /// The state of the session, if the step has one: its tool in use,
    /// what is selected inside it. Neither saved nor undone.
    pub state: Option<AnyEditState>,
    /// The dialog's reference field being picked, by widget path.
    pub picking: Option<Vec<usize>>,
    /// Of a box of sets that is picked, the row selected: what is picked
    /// next goes after it (with Shift, into it). None: the box whole,
    /// what is picked next goes first.
    pub picking_row: Option<usize>,
    /// What a row of the dialog under the pointer stands for: shown in
    /// the view, over everything.
    pub pointed: Option<workpiece_core::widgets::Pointed>,
    /// The undo depth when the dialog opened: where cancelling goes
    /// back to.
    pub(crate) checkpoint: usize,
    /// Whether the step was just added and not yet changed (no reference
    /// picked, no value entered): its errors wait till it is.
    pub(crate) untouched: bool,
    /// How the step came to be edited.
    pub(crate) origin: Origin,
    /// Whether something was made for the step on the way that stays if
    /// the edit is cancelled (a sketch drawn for it).
    pub(crate) keeps: bool,
}

impl EditSession {
    /// The edit of the step at `path` that was there, opened at the undo
    /// depth `checkpoint`.
    pub(crate) fn of(path: Vec<String>, checkpoint: usize) -> Self {
        Self {
            path,
            state: None,
            picking: None,
            picking_row: None,
            pointed: None,
            checkpoint,
            untouched: false,
            origin: Origin::Existing,
            keeps: false,
        }
    }

    /// The edit of the step at `path` that was just added, the undo
    /// depth before it was being `checkpoint`.
    pub(crate) fn added(path: Vec<String>, checkpoint: usize) -> Self {
        Self {
            untouched: true,
            origin: Origin::Added,
            ..Self::of(path, checkpoint)
        }
    }

    /// Whether the edit added its step.
    pub(crate) fn is_added(&self) -> bool {
        self.origin != Origin::Existing
    }
}
