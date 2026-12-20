use workpiece_core::widgets::Button;
use workpiece_core::{Hotkey, Key, Placement, Widget};

use super::Icon;
use crate::{Message, Model};

/// The popup that edits a step: its fields, and buttons to close it.
pub struct EditDialog {
    /// What the step is.
    pub icon: Icon,
    /// The step's id.
    pub title: String,
    /// The step's dialog and handles, as the model keeps them while it
    /// stays as it is: see [`Self::fields`] and [`Self::inspector`].
    session: std::rc::Rc<crate::edit::Session>,
    /// Where the fields are shown: in a popup, or in the ribbon in place
    /// of the tools.
    pub placement: Placement,
    /// The reference field being picked, by widget path.
    pub picking: Option<Vec<usize>>,
    /// Of the box of sets picked, the row selected (none: the box whole).
    pub picking_row: Option<usize>,
    /// What the view shows of a row of the dialog under the pointer.
    pub pointed: Option<workpiece_core::widgets::Pointed>,
    /// Why the step cannot be applied, if it cannot.
    pub error: Option<String>,
    /// Closes the dialog, keeping the changes.
    pub finish: Button<Message>,
    /// Closes the dialog, undoing the changes.
    pub cancel: Button<Message>,
    /// Whether the edited step shows applied as it changes.
    pub preview: bool,
    /// Turns the preview on or off.
    pub toggle_preview: Button<Message>,
    /// Where the step's fields shown in the scene stand, in the scene.
    pinned_at: Vec<glam::Vec3>,
}

impl EditDialog {
    /// The step's fields; their messages edit it.
    pub fn fields(&self) -> &Widget<Message> {
        &self.session.visualization.dialog
    }

    /// The step's fields shown in the scene, each where it stands there.
    pub fn pinned(&self) -> impl Iterator<Item = (glam::Vec3, &Widget<Message>)> {
        self.pinned_at
            .iter()
            .copied()
            .zip(self.session.visualization.pinned.iter().map(|p| &p.widget))
    }

    /// What the step's context menu offers now.
    pub fn menu(&self) -> &[workpiece_core::widgets::ToolButton<Message>] {
        &self.session.visualization.menu
    }

    /// For fields in the ribbon: those of what is selected in the step,
    /// for the panel at the side (see
    /// [`workpiece_core::EditVisualization::inspector`]).
    pub fn inspector(&self) -> Option<&Widget<Message>> {
        self.session.visualization.inspector.as_ref()
    }

    /// The sheet the step is edited on in place of the model, if it is
    /// edited on one (see [`workpiece_core::handles::Board`]): what the
    /// pointer does on it is sent as [`Message::Board`].
    pub fn board(&self) -> Option<&workpiece_core::handles::Board<Message>> {
        self.session.visualization.board.as_ref()
    }

    /// The files the step can be written as: its sheet's, where it is
    /// edited on one, else its own.
    pub fn exports(&self) -> &[workpiece_core::handles::Export] {
        match self.board() {
            Some(board) => &board.exports,
            None => &self.session.visualization.exports,
        }
    }

    /// The dialog for the step `model` edits, if any.
    pub fn new(model: &Model) -> Option<Self> {
        let session = model.session()?;
        Some(Self {
            icon: Icon::of(&session.op),
            title: session.op.id().to_owned(),
            placement: session.visualization.placement,
            picking: model.picking().cloned(),
            picking_row: model.picking_row(),
            pointed: model.edit.as_ref().and_then(|e| e.pointed.clone()),
            error: model.error(),
            finish: Button::new("Done", || Message::FinishEdit)
                .with_hotkey(Hotkey::named(Key::Enter)),
            // In a ribbon Escape puts the tool down; cancelling all the
            // work there takes more.
            cancel: Button::new("Cancel", || Message::CancelEdit).with_hotkey(
                match session.visualization.placement {
                    Placement::Popup => Hotkey::named(Key::Escape),
                    Placement::Ribbon | Placement::Workbench => Hotkey::shift_named(Key::Escape),
                },
            ),
            pinned_at: {
                let pose = model.viewport.shown.pose;
                session
                    .visualization
                    .pinned
                    .iter()
                    .map(|p| pose.transform_point(p.at).as_vec3())
                    .collect()
            },
            session,
            preview: !model.preview_disabled,
            toggle_preview: {
                let on = model.preview_disabled;
                Button::new("Preview", move || Message::SetPreview(on))
                    .with_hotkey(Hotkey::shift('V'))
            },
        })
    }
}
