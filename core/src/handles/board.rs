//! The [`Board`]: a flat sheet an operation is edited on in place of the
//! model — its workbench. What is on the sheet is drawn true to size
//! ([`Ink`]): it grows as the sheet is looked at closer. Over it the
//! operation draws what marks and handles it wants, sized in pixels
//! ([`CanvasShape`](super::CanvasShape)), and every pointer event on the
//! sheet is the operation's, as on a [`Canvas`](super::Canvas). A
//! drawing is edited on one.

use std::rc::Rc;

use crate::math::Point2;
use crate::widgets::MapFn;

use super::canvas::{CanvasDraw, CanvasHandler, CanvasInput};

/// Something on the sheet, in the sheet's units (y up, from its lower
/// left corner).
#[derive(Debug, Clone, PartialEq)]
pub enum Ink {
    /// A filled triangle.
    Fill {
        /// Its corners.
        corners: [Point2; 3],
        /// Its colour.
        colour: [u8; 3],
    },
    /// A line through points.
    Stroke {
        /// Its points.
        points: Vec<Point2>,
        /// How wide it is.
        width: f64,
        /// The lengths of its dashes and gaps, in turn; none for a
        /// line without gaps.
        dashes: Vec<f64>,
        /// Whether it shows what is not on the sheet yet, as what it
        /// would be.
        preview: bool,
    },
    /// A picture: its pixels (three bytes each, red, green and blue, row
    /// by row from the top) over the rectangle from `lo` to `hi`, drawn
    /// under the sheet's fills and lines.
    Image {
        /// Its lower left corner.
        lo: Point2,
        /// Its upper right corner.
        hi: Point2,
        /// Its pixels across and down.
        size: [usize; 2],
        /// Its pixels.
        rgb: std::sync::Arc<Vec<u8>>,
    },
    /// A line of text.
    Text {
        /// The point it is set by.
        at: Point2,
        /// The text.
        text: String,
        /// How high its capitals are.
        height: f64,
        /// Which point of it stands at `at`: 0 to 1 from its left to
        /// its right, and from its baseline to the top of its capitals.
        anchor: [f64; 2],
        /// How it is turned, counter-clockwise, in radians.
        angle: f64,
        /// How wide it may be at most: it is written narrower where it
        /// would be wider.
        room: f64,
        /// Whether it shows what is not on the sheet yet.
        preview: bool,
    },
}

/// A file the sheet can be written as.
#[derive(Clone)]
pub struct Export {
    /// What the kind of file is called: `PDF`.
    pub label: &'static str,
    /// Its extension: `pdf`.
    pub extension: &'static str,
    /// Writes it.
    pub write: Rc<dyn Fn() -> anyhow::Result<Vec<u8>>>,
}

/// A sheet an operation is edited on (see the [module](self)).
#[derive(Clone)]
pub struct Board<M> {
    /// The sheet's width and height.
    pub size: [f64; 2],
    /// What is on it, true to size.
    pub ink: Rc<Vec<Ink>>,
    /// What is drawn over it for a view, sized in pixels: what is
    /// selected, what the pointer would pick, what a tool is about to
    /// make.
    pub draw: CanvasDraw,
    /// The message for an event of the pointer, if it changes anything.
    pub on_event: CanvasHandler<M>,
    /// The text field open on it, if one is.
    pub input: Option<CanvasInput<M>>,
    /// What is under the pointer, in words: said beside it.
    pub tip: Option<String>,
    /// What could not be drawn, and why: said at the foot of the sheet.
    pub problem: Option<String>,
    /// The files it can be written as.
    pub exports: Vec<Export>,
    /// What stands on it that can be dragged, by name, and where: what
    /// a test that drives the interface points at.
    pub named: Vec<(String, Point2)>,
}

impl<M: 'static> Board<M> {
    /// A sheet of `size` with `ink` on it, answering events with
    /// `on_event`.
    pub fn new(
        size: [f64; 2],
        ink: Rc<Vec<Ink>>,
        on_event: impl Fn(super::CanvasEvent) -> Option<M> + 'static,
    ) -> Self {
        Self {
            size,
            ink,
            draw: Rc::new(|_| Vec::new()),
            on_event: Rc::new(on_event),
            input: None,
            tip: None,
            problem: None,
            exports: Vec::new(),
            named: Vec::new(),
        }
    }

    /// The message for `event`.
    pub fn event(&self, event: super::CanvasEvent) -> Option<M> {
        (self.on_event)(event)
    }

    pub(crate) fn map_rc<N: 'static>(self, f: &MapFn<M, N>) -> Board<N> {
        let input = self.input.map(|input| input.map_rc(f));
        let (on_event, f) = (self.on_event, f.clone());
        Board {
            size: self.size,
            ink: self.ink,
            draw: self.draw,
            on_event: Rc::new(move |e| on_event(e).map(|m| f(m))),
            input,
            tip: self.tip,
            problem: self.problem,
            exports: self.exports,
            named: self.named,
        }
    }
}
