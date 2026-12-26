//! Where on the window the controls stand, for what works the interface as
//! a user does (see [`crate::tutor`]): while someone listens, every control
//! notes its place as it is drawn. While nobody does, nothing is kept.

use std::cell::RefCell;
use std::collections::BTreeMap;

use eframe::egui;

/// Which dialog of the edited step a field is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Pane {
    /// Its fields: in the popup, or in the ribbon.
    Dialog,
    /// The panel at the side, of what is selected in it.
    Inspector,
    /// The fields that stand in the scene.
    Pinned,
}

/// What of a field is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Bit {
    /// The field: its button, its box, its text.
    Whole,
    /// One option of a choice.
    Option(usize),
    /// One of several numbers.
    Number(usize),
    /// The × that empties it.
    Clear,
    /// The field its list is searched by.
    Search,
    /// The arrow that opens a row of a table.
    Open,
}

/// A control.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mark {
    /// A tab of the ribbon, by its name.
    Tab(String),
    /// A tool of the ribbon, by its name.
    Tool(String),
    /// The tab of an open part, by its path.
    Document(String),
    /// The view of the model.
    View,
    /// What lies over the view: the buttons along its top (0) and under
    /// the cube (1), and after them the fields pinned to the model.
    Over(u8),
    /// The button that has the view as it is first.
    Home,
    /// The button that faces the sketch square on.
    Square,
    /// A face of the orientation cube, by its normal.
    Cube([i8; 3]),
    /// The sheet a step is edited on: the area it shows in.
    Board,
    /// The button that keeps the edit.
    Finish,
    /// A field of the edited step, by its widget path.
    Field(Pane, Vec<usize>, Bit),
    /// The row of a step in the timeline, by its step path.
    Step(Vec<String>),
    /// The name in the file dialog, and its button.
    FileName,
    /// The button of the file dialog that takes the file.
    FileTake,
    /// The name asked for a new part.
    FileCard(String),
}

/// Where a control is, and how much of the window it can show in (a list
/// that scrolls cuts it off).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// All of it.
    pub rect: egui::Rect,
    /// What it is cut off by.
    pub clip: egui::Rect,
}

#[cfg(target_os = "linux")]
impl Place {
    /// What of it shows.
    pub fn shows(&self) -> egui::Rect {
        self.rect.intersect(self.clip)
    }
}

thread_local! {
    static MARKS: RefCell<Option<BTreeMap<Mark, Place>>> = const { RefCell::new(None) };
}

/// From now on the controls note where they are; what they noted in the
/// frame before is given back.
#[cfg(not(target_arch = "wasm32"))]
pub fn listen() -> BTreeMap<Mark, Place> {
    MARKS.with_borrow_mut(|m| m.replace(BTreeMap::new()).unwrap_or_default())
}

/// `mark` stands at `rect` of `ui`.
pub fn note(ui: &egui::Ui, rect: egui::Rect, mark: impl FnOnce() -> Mark) {
    MARKS.with_borrow_mut(|m| {
        if let Some(marks) = m {
            let clip = ui.clip_rect();
            marks.insert(mark(), Place { rect, clip });
        }
    });
}

/// Notes that the field pinned to the model as the `k`th lies at `rect`.
pub fn note_over(rect: egui::Rect, k: usize) {
    let mark = Mark::Over(u8::try_from(k).unwrap_or(u8::MAX).saturating_add(2));
    MARKS.with_borrow_mut(|m| {
        if let Some(marks) = m {
            marks.insert(mark, Place { rect, clip: rect });
        }
    });
}
