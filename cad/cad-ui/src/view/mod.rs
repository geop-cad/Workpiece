//! The [`View`]: what is shown for a [`Model`], one module per area of
//! the window.

mod edit_dialog;
mod icon;
pub(crate) mod inspect;
mod menu;
mod overview;
mod picture;
mod properties;
mod ribbon;
mod spread;
mod table;
mod timeline;
mod viewport;

pub use edit_dialog::EditDialog;
pub use icon::Icon;
pub use inspect::Reading;
pub use menu::{ContextMenu, DatumOperation, MenuItem, datum_operations};
pub use overview::{Item, Overview};
pub use picture::{Picture, camera, camera_of, lighting, scene};
pub use properties::{Materials, PartProperties};
pub use ribbon::{Command, Ribbon, TabButton, Tool, commands, search, starts_a_word};
pub use table::Table;
pub use timeline::{ProgramStep, REMOVE as REMOVE_STEP, Scrubber, Timeline, describe_source};
pub use viewport::{
    Entry, NoteShown, NoteText, Viewport, clip_polygon, describe_candidate, project,
};

use workpiece_core::{Hotkey, Placement, Widget};

use crate::{Message, Model};

/// A part opened, as its tab shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct DocumentTab {
    /// Its path.
    pub path: String,
    /// Whether it, or a part it places, differs from its file (or has
    /// none).
    pub dirty: bool,
    /// Whether it is the part worked on.
    pub active: bool,
}

/// What the application shows, derived from a [`Model`]. Its widgets
/// produce [`Message`](crate::Message)s for
/// [`Model::update`](crate::Model::update); afterwards the view is derived
/// again.
pub struct View {
    /// The tools.
    pub ribbon: Ribbon,
    /// The active part's steps.
    pub timeline: Timeline,
    /// What the focused part is made of.
    pub overview: Overview,
    /// The active part's path, and whether it — or a part it places, in
    /// turn — differs from its file (or has none): what saving it writes.
    pub document: Option<(String, bool)>,
    /// The parts opened, each a tab, in the order they show.
    pub tabs: Vec<DocumentTab>,
    /// The popup editing a step, while one is edited.
    pub edit_dialog: Option<EditDialog>,
    /// The menu at the pointer, while it is open.
    pub context_menu: Option<ContextMenu>,
    /// The active part's parameters and variants.
    pub table: Option<Table>,
    /// Whether the table shows, in a panel over the view.
    pub table_shows: bool,
    /// The materials of the library, while their panel shows.
    pub materials: Option<Materials>,
    /// What the part says of itself, while that panel shows.
    pub properties: Option<PartProperties>,
    /// The picture that shows in place of the model: the step that is
    /// edited, if it is one.
    pub picture: Option<Picture>,
    /// The 3D view.
    pub viewport: Viewport,
}

/// What a hotkey presses.
#[derive(Debug, Clone, PartialEq)]
pub enum Press {
    /// A button of the view, by its message.
    Message(Box<Message>),
    /// A tool of the edit dialog, by its widget path: its message is made
    /// when it is pressed.
    DialogTool(Vec<usize>),
    /// A tool or a check mark of the edit dialog's panel at the side (its
    /// inspector), by its widget path.
    InspectorTool(Vec<usize>),
    /// An option of a choice of the edit dialog: the choice's widget
    /// path, and the option.
    DialogChoice(Vec<usize>, usize),
    /// A tool of the edit dialog's context menu, by its place in it.
    MenuTool(usize),
}

impl View {
    /// The view of `model`.
    pub fn new(model: &Model) -> Self {
        Self {
            ribbon: Ribbon::new(model),
            timeline: Timeline::new(model),
            overview: Overview::new(model),
            document: model.active_part.clone().map(|p| {
                let dirty = !model.unsaved(&p).is_empty();
                (p, dirty)
            }),
            tabs: (model.tabs.iter())
                .filter(|path| model.workspace.parts.contains_key(*path))
                .map(|path| DocumentTab {
                    path: path.clone(),
                    dirty: !model.unsaved(path).is_empty(),
                    active: model.active_part.as_ref() == Some(path),
                })
                .collect(),
            edit_dialog: EditDialog::new(model),
            context_menu: ContextMenu::new(model),
            table: Table::new(model),
            table_shows: model.panel == Some(crate::Panel::Parameters),
            materials: Materials::new(model),
            properties: PartProperties::new(model),
            picture: Picture::new(model),
            viewport: Viewport::new(model),
        }
    }

    /// Every hotkey that does something now, with what it presses: the
    /// edited step's tools and buttons first (they win where keys are
    /// used twice), then the ribbon's tools (while they show), then the
    /// viewport's buttons.
    pub fn hotkeys(&self) -> Vec<(Hotkey, Press)> {
        let mut keys: Vec<(Hotkey, Press)> = Vec::new();
        // (Of a gizmo that shows: what it is at is moved, turned and
        // scaled by them.)
        if let Some((_, scales)) = self.viewport.gizmo {
            use workpiece_core::handles::GizmoKind;
            for (key, kind) in [
                ('G', GizmoKind::Move),
                ('R', GizmoKind::Rotate),
                ('S', GizmoKind::Scale),
            ] {
                if kind != GizmoKind::Scale || scales {
                    let begin = Message::Transform(crate::Transform::Begin(kind));
                    keys.push((Hotkey::key(key), Press::Message(Box::new(begin))));
                }
            }
        }
        let mut ribbon_shows = true;
        if let Some(dialog) = &self.edit_dialog {
            ribbon_shows = dialog.placement == Placement::Popup;
            // (What is selected first: its properties win over the
            // ribbon's tools of the same keys.)
            if let Some(inspector) = dialog.inspector() {
                let mut found = Vec::new();
                tools(inspector, &mut Vec::new(), &mut found);
                keys.extend(found.into_iter().map(|(key, press)| match press {
                    Press::DialogTool(path) => (key, Press::InspectorTool(path)),
                    other => (key, other),
                }));
            }
            let mut path = Vec::new();
            tools(dialog.fields(), &mut path, &mut keys);
            // (Then what the context menu offers now, by its keys: what
            // picks more or less, which needs no button of its own.)
            for (k, tool) in dialog.menu().iter().enumerate() {
                if tool.enabled() {
                    keys.push((tool.hotkey, Press::MenuTool(k)));
                }
            }
            for button in [&dialog.finish, &dialog.cancel, &dialog.toggle_preview] {
                keys.extend(
                    button
                        .hotkey
                        .map(|k| (k, Press::Message(Box::new(button.click())))),
                );
            }
        }
        // (A menu's tools by their own keys.)
        let offered = self.ribbon.tools.iter().flat_map(|t| &t.menu);
        for tool in self.ribbon.tools.iter().chain(offered) {
            // Undo and redo always show.
            let history = matches!(tool.icon, Icon::Undo | Icon::Redo);
            if tool.enabled && (ribbon_shows || history) {
                keys.extend(
                    tool.button
                        .hotkey
                        .map(|k| (k, Press::Message(Box::new(tool.button.click())))),
                );
            }
        }
        // The tabs, while the ribbon's own tools show.
        if ribbon_shows {
            keys.extend(self.ribbon.tabs.iter().filter_map(|tab| {
                let press = Press::Message(Box::new(tab.button.click()));
                Some((tab.button.hotkey?, press))
            }));
        }
        keys.extend(self.timeline.remove.iter().map(|path| {
            let remove = Message::RemoveOperation(path.clone());
            (timeline::REMOVE, Press::Message(Box::new(remove)))
        }));
        let viewport = [&self.viewport.home, &self.viewport.projection];
        for button in viewport.into_iter().chain(&self.viewport.normal) {
            keys.extend(
                button
                    .hotkey
                    .map(|k| (k, Press::Message(Box::new(button.click())))),
            );
        }
        // The first use of a key wins.
        let mut seen = Vec::new();
        keys.retain(|(key, _)| {
            let new = !seen.contains(key);
            seen.push(*key);
            new
        });
        keys
    }

    /// The message of what a hotkey presses.
    pub fn press(&self, press: &Press) -> Option<Message> {
        match press {
            Press::Message(message) => Some((**message).clone()),
            Press::DialogTool(path) => match self.edit_dialog.as_ref()?.fields().at(path)? {
                Widget::ToolButton(tool) => tool.click(),
                Widget::Button(button) => Some(button.click()),
                _ => None,
            },
            Press::MenuTool(k) => self.edit_dialog.as_ref()?.menu().get(*k)?.click(),
            Press::DialogChoice(path, option) => {
                match self.edit_dialog.as_ref()?.fields().at(path)? {
                    Widget::Choice(choice) => choice.set(*option),
                    _ => None,
                }
            }
            Press::InspectorTool(path) => {
                match self.edit_dialog.as_ref()?.inspector()?.at(path)? {
                    Widget::ToolButton(tool) => tool.click(),
                    Widget::Check(check) => check.toggle(),
                    _ => None,
                }
            }
        }
    }
}

/// The hotkeys of the tools and buttons in `widget` (at `path`) that can
/// be pressed now.
fn tools(widget: &Widget<Message>, path: &mut Vec<usize>, keys: &mut Vec<(Hotkey, Press)>) {
    match widget {
        Widget::ToolButton(tool) if tool.enabled() => {
            keys.push((tool.hotkey, Press::DialogTool(path.clone())));
        }
        Widget::Button(button) => {
            keys.extend(button.hotkey.map(|k| (k, Press::DialogTool(path.clone()))));
        }
        Widget::Check(check) if check.disabled.is_none() => {
            keys.extend(check.hotkey.map(|k| (k, Press::DialogTool(path.clone()))));
        }
        Widget::Choice(choice) => {
            for (option, key) in choice.hotkeys.iter().enumerate() {
                if let Some(key) = key {
                    keys.push((*key, Press::DialogChoice(path.clone(), option)));
                }
            }
        }
        _ => {}
    }
    for (i, child) in widget.children().iter().enumerate() {
        path.push(i);
        tools(child, path, keys);
        path.pop();
    }
}
