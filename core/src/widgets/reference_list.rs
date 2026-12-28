use super::{MapFn, WidgetHandler, map_handler};
use crate::reference::{ReferenceKind, Source};
use crate::world::World;

/// What a pick into a box of sets says: what was picked, whether Shift
/// was held, and which set is selected.
pub type SetPick = (Source, bool, Option<usize>);

/// A box of references of several kinds, picked one after another:
/// picking one adds it, picking one already there removes it.
pub struct ReferenceList<M> {
    /// The caption.
    pub label: String,
    /// The small icon beside the caption, by name: that of the first
    /// kind it takes ([`super::kind_icon`]) unless set.
    pub icon: Option<&'static str>,
    /// What it takes: a reference of any of these kinds.
    pub kinds: Vec<ReferenceKind>,
    /// The references, in the order picked.
    pub values: Vec<Source>,
    /// Whether it has to hold something: empty, it is what is picked
    /// next.
    pub required: bool,
    /// Whether a pick in it goes on to the next box that is still empty
    /// (as a single reference does), instead of picking more here: for a
    /// box that mostly takes one thing before the next is wanted. Picked
    /// again, it takes more.
    pub moves_on: bool,
    /// The message for the edited references.
    pub on_change: WidgetHandler<Vec<Source>, M>,
    /// For a box that also wants to know where on what is picked the
    /// pointer was (a curve through points on a face): the message for
    /// a pick there, in place of adding or removing it.
    pub on_pick_at: Option<WidgetHandler<(Source, crate::math::Point3), M>>,
    /// For a box whose references come in sets (a sweep's sections):
    /// the message for a pick, told whether Shift was held and which set
    /// is selected — a set of its own after the one selected (first, with
    /// none), or one more of the one selected. In place of adding or
    /// removing it.
    pub on_pick_add: Option<WidgetHandler<SetPick, M>>,
    /// For a box of sets: a caption for each set, in order (`3 edges`),
    /// shown one under the other in place of the references; none for a
    /// box of single references.
    pub set_captions: Vec<String>,
    /// For a box of sets: how many of `values` each set is, in order
    /// (the values are the sets' one after the other); none for sets of
    /// one each.
    pub set_sizes: Vec<usize>,
    /// The message for set `i` taken out (by its ✕).
    pub on_remove_set: Option<WidgetHandler<usize, M>>,
    /// The message for the set at the first place dragged to the second.
    pub on_move_set: Option<WidgetHandler<(usize, usize), M>>,
    /// Whether it takes what is of placed parts too, for a step that may
    /// edit those (see [`ReferenceKind::accepts_placed`]).
    pub placed: bool,
    /// What it shows while it is empty, if that means something ("All
    /// bodies").
    pub empty: Option<String>,
}

impl<M: 'static> ReferenceList<M> {
    /// A box taking references of `kinds`, holding `values`.
    pub fn new(
        label: impl Into<String>,
        kinds: Vec<ReferenceKind>,
        values: Vec<Source>,
        on_change: impl Fn(Vec<Source>) -> M + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            icon: kinds.first().map(|k| super::kind_icon(*k)),
            kinds,
            values,
            required: false,
            moves_on: false,
            on_change: Box::new(on_change),
            on_pick_at: None,
            on_pick_add: None,
            set_captions: Vec::new(),
            set_sizes: Vec::new(),
            on_remove_set: None,
            on_move_set: None,
            placed: false,
            empty: None,
        }
    }

    /// A box taking references to `V`, holding `values`.
    pub fn of<V: crate::reference::Refers + 'static>(
        label: impl Into<String>,
        values: &[crate::Reference<V>],
        on_change: impl Fn(Vec<crate::Reference<V>>) -> M + 'static,
    ) -> Self {
        let sources = crate::Reference::sources(values);
        Self::new(label, V::KINDS.to_vec(), sources, move |all| {
            on_change(crate::Reference::each(all))
        })
    }

    /// The same box, showing the icon `icon` (by name; none for `None`)
    /// beside its caption.
    #[must_use]
    pub fn with_icon(mut self, icon: impl Into<Option<&'static str>>) -> Self {
        self.icon = icon.into();
        self
    }

    /// The same box, taking the curves of sketches one by one too
    /// (`sketch1/e7`).
    #[must_use]
    pub fn with_sketch_curves(self) -> Self {
        self.also(ReferenceKind::SketchCurve)
    }

    /// Takes faces too: each for the edges round it.
    pub fn with_faces(self) -> Self {
        self.also(ReferenceKind::Face)
    }

    fn also(mut self, kind: ReferenceKind) -> Self {
        if !self.kinds.contains(&kind) {
            self.kinds.push(kind);
        }
        self
    }

    /// The same box, going on to the next empty one after a pick (see
    /// [`ReferenceList::moves_on`]).
    #[must_use]
    pub fn moving_on(mut self) -> Self {
        self.moves_on = true;
        self
    }

    /// The same box, taking what is of placed parts too if `placed` (see
    /// [`placed`](Self::placed)).
    #[must_use]
    pub fn of_placed(mut self, placed: bool) -> Self {
        self.placed = placed;
        self
    }

    /// The same box, showing `empty` (if anything) while it is empty.
    #[must_use]
    pub fn when_empty(mut self, empty: Option<&str>) -> Self {
        self.empty = empty.map(str::to_owned);
        self
    }

    /// The box, as one that has to hold something.
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// The same box, told where on what is picked the pointer was:
    /// picking `s` at `p` produces `on_pick_at(s, p)`.
    #[must_use]
    pub fn picked_at(
        mut self,
        on_pick_at: impl Fn(Source, crate::math::Point3) -> M + 'static,
    ) -> Self {
        self.on_pick_at = Some(Box::new(move |(source, at)| on_pick_at(source, at)));
        self
    }

    /// The same box, its references in sets (see
    /// [`ReferenceList::on_pick_add`]): a pick produces
    /// `on_pick_add(source, shift, row)`, `row` the set selected (what is
    /// picked goes after it, with Shift into it; none: first).
    #[must_use]
    pub fn in_sets(
        mut self,
        on_pick_add: impl Fn(Source, bool, Option<usize>) -> M + 'static,
    ) -> Self {
        self.on_pick_add = Some(Box::new(move |(source, add, row)| {
            on_pick_add(source, add, row)
        }));
        self
    }

    /// The same box, shown as its sets, one under the other: each by its
    /// caption, taken out by `remove(i)`, dragged from one place to
    /// another by `moved(from, to)`.
    #[must_use]
    pub fn shown_as_sets(
        mut self,
        captions: Vec<String>,
        remove: impl Fn(usize) -> M + 'static,
        moved: impl Fn(usize, usize) -> M + 'static,
    ) -> Self {
        self.set_captions = captions;
        self.on_remove_set = Some(Box::new(remove));
        self.on_move_set = Some(Box::new(move |(from, to)| moved(from, to)));
        self
    }

    /// How many of the values each set is (see [`set_sizes`](Self::set_sizes)).
    pub fn sized(mut self, sizes: Vec<usize>) -> Self {
        self.set_sizes = sizes;
        self
    }

    /// The references of set `i`: all of them for a box that is not of
    /// sets.
    pub fn set_values(&self, i: usize) -> &[Source] {
        if self.set_captions.is_empty() {
            return &self.values;
        }
        let sizes: Vec<usize> = if self.set_sizes.is_empty() {
            vec![1; self.values.len()]
        } else {
            self.set_sizes.clone()
        };
        let from: usize = sizes.iter().take(i).sum();
        let to = (from + sizes.get(i).copied().unwrap_or(0)).min(self.values.len());
        self.values.get(from.min(to)..to).unwrap_or(&[])
    }

    /// Takes set `i` out (see [`shown_as_sets`](Self::shown_as_sets)).
    pub fn remove_set(&self, i: usize) -> Option<M> {
        self.on_remove_set.as_ref().map(|on| on(i))
    }

    /// Moves the set at `from` to `to`.
    pub fn move_set(&self, from: usize, to: usize) -> Option<M> {
        self.on_move_set.as_ref().map(|on| on((from, to)))
    }

    /// Picks `source` with Shift held or not: into a set (see
    /// [`ReferenceList::in_sets`]), else as [`pick_at`](Self::pick_at).
    pub fn pick_adding(
        &self,
        source: Source,
        at: Option<crate::math::Point3>,
        add: bool,
        row: Option<usize>,
    ) -> M {
        match &self.on_pick_add {
            Some(on_pick_add) => on_pick_add((source, add, row)),
            None => self.pick_at(source, at),
        }
    }

    /// Picks `source`, the pointer at `at` on it (where that is known):
    /// as [`toggle`](Self::toggle), for a box that does not ask where.
    pub fn pick_at(&self, source: Source, at: Option<crate::math::Point3>) -> M {
        match (&self.on_pick_at, at) {
            (Some(on_pick_at), Some(at)) => on_pick_at((source, at)),
            _ => self.toggle(source),
        }
    }

    /// Whether `source` is of a kind the box takes, in `world`.
    pub fn accepts(&self, world: &World, source: &Source) -> bool {
        self.kinds
            .iter()
            .any(|k| k.accepts(world, source) || self.placed && k.accepts_placed(world, source))
    }

    /// Adds `source`, or removes it if it is there.
    pub fn toggle(&self, source: Source) -> M {
        let mut values = self.values.clone();
        match values.iter().position(|v| *v == source) {
            Some(i) => {
                values.remove(i);
            }
            None => values.push(source),
        }
        (self.on_change)(values)
    }

    /// Removes the reference at `i`.
    pub fn remove(&self, i: usize) -> M {
        let mut values = self.values.clone();
        if i < values.len() {
            values.remove(i);
        }
        (self.on_change)(values)
    }

    pub(crate) fn map_rc<N: 'static>(self, f: &MapFn<M, N>) -> ReferenceList<N> {
        ReferenceList {
            label: self.label,
            icon: self.icon,
            kinds: self.kinds,
            values: self.values,
            required: self.required,
            moves_on: self.moves_on,
            on_change: map_handler(self.on_change, f),
            on_pick_at: self.on_pick_at.map(|h| map_handler(h, f)),
            on_pick_add: self.on_pick_add.map(|h| map_handler(h, f)),
            set_captions: self.set_captions,
            set_sizes: self.set_sizes,
            on_remove_set: self.on_remove_set.map(|h| map_handler(h, f)),
            on_move_set: self.on_move_set.map(|h| map_handler(h, f)),
            placed: self.placed,
            empty: self.empty,
        }
    }
}
