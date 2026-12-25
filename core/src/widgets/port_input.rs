//! A field that picks a port of a placed part by pointing at it.

use std::rc::Rc;

use super::{MapFn, WidgetHandler, map_handler};
use crate::Pose;

/// A port that a [`PortInput`] shows in the view.
#[derive(Debug, Clone, PartialEq)]
pub struct PortOffer {
    /// The placed parts it is on, from the part being edited down.
    pub instance: Vec<String>,
    /// Its name, in the world of the last of them.
    pub port: String,
    /// What is said of it at the pointer: what it is, or what is taken
    /// with it.
    pub said: String,
    /// Where it is in the part being edited, z the way a cable leaves it.
    pub at: Pose,
    /// Why it cannot be picked; `None` where it can.
    pub refused: Option<String>,
}

/// A field that shows a port and picks another in the viewport: while it
/// picks, every port there is is drawn where it is, each to be pointed at
/// and clicked, those it does not take greyed; a click on a placed part
/// takes the nearest port of it.
pub struct PortInput<M> {
    /// The caption.
    pub label: String,
    /// The port, in words; `None` while there is none.
    pub value: Option<String>,
    /// The ports that show.
    pub offers: Rc<Vec<PortOffer>>,
    /// Whether it may stay empty: then nothing asks for it.
    pub optional: bool,
    /// Makes the message for a pick: which of the offers it is.
    pub on_change: WidgetHandler<usize, M>,
}

impl<M: 'static> PortInput<M> {
    /// A field labelled `label`, showing `value`, that takes one of
    /// `offers`.
    pub fn new(
        label: impl Into<String>,
        value: Option<String>,
        offers: Rc<Vec<PortOffer>>,
        on_change: impl Fn(usize) -> M + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            value,
            offers,
            optional: false,
            on_change: Box::new(on_change),
        }
    }

    /// The same field, which may stay empty.
    #[must_use]
    pub fn optional(mut self) -> Self {
        self.optional = true;
        self
    }

    /// The message for picking the offer `k`; why not, where it is not
    /// one to pick.
    pub fn set(&self, k: usize) -> Result<M, String> {
        match self.offers.get(k) {
            None => Err("that port is gone".to_owned()),
            Some(PortOffer {
                refused: Some(why), ..
            }) => Err(why.clone()),
            Some(_) => Ok((self.on_change)(k)),
        }
    }

    pub(crate) fn map_rc<N: 'static>(self, f: &MapFn<M, N>) -> PortInput<N> {
        PortInput {
            label: self.label,
            value: self.value,
            offers: self.offers,
            optional: self.optional,
            on_change: map_handler(self.on_change, f),
        }
    }
}
