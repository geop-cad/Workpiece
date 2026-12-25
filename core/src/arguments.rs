//! An operation's arguments: what they refer to, and the fields that
//! edit them.
//!
//! [`Arguments`] is derived (`#[derive(Arguments)]`): the fields of the
//! arguments that are [references](Reference) are what the operation
//! refers to, and each field of a kind there is a widget for is a
//! field of the default dialog (see [`Field`]). An operation whose
//! dialog needs a layout of its own writes it itself.

use crate::measure::Measure;
use crate::operation::EditContext;
use crate::reference::{Reference, ReferenceKind, Refers, Source, Targets};
use crate::widgets::{Choice, NumericInput, ReferenceInput, ReferenceList, Widget};

/// What an operation is told to do.
pub trait Arguments: Clone + 'static {
    /// What they refer to.
    fn references(&self) -> Vec<Source>;

    /// The same, to change where they point (to follow a rename).
    fn references_mut(&mut self) -> Vec<&mut Source>;

    /// The fields that edit them, in order: each produces the arguments
    /// with what was entered.
    fn fields(&self, context: &EditContext<'_>) -> Vec<Widget<Self>>;

    /// Of what they refer to, what a step with them changes: the bodies it
    /// cuts, the edges it rounds (the fields marked `#[arg(edits)]`).
    ///
    /// A step of an assembly that changes something of placed parts (a
    /// [`Source::Placed`]) is an *assembly feature*: it edits those parts,
    /// each of which has a step in its own program that says where the
    /// edit comes among its own.
    fn edits(&self) -> Vec<Source> {
        Vec::new()
    }

    /// Of what they refer to, the pieces of bodies that may be of placed
    /// parts and are only looked at: the body cut out of another, the face
    /// an extrusion ends at (the fields marked `#[arg(placed)]`). Those
    /// that are, are there as bodies of the world while the step is made.
    fn borrows(&self) -> Vec<Source> {
        Vec::new()
    }

    /// Leaves only those of [`edits`](Self::edits) that `keep` takes.
    fn keep_edits(&mut self, keep: &dyn Fn(&Source) -> bool) {
        let _ = keep;
    }

    /// Whether they are whole enough to make something of: fails, saying
    /// which, where something that has to be picked is not (a list
    /// marked `#[arg(required)]` that is empty). Checked before the
    /// operation makes anything, so no operation checks it itself.
    fn check(&self) -> Checked {
        Ok(())
    }
}

/// Whether arguments are whole (see [`Arguments::check`]).
pub type Checked = anyhow::Result<()>;

/// What [`Arguments::check`] fails with where nothing is picked for the
/// field called `label`.
pub fn missing(label: &str) -> anyhow::Error {
    anyhow::anyhow!("nothing is picked for {label:?}")
}

/// What [`Arguments::check`] fails with where nothing is picked for a
/// field that says what to pick (`saying`).
pub fn unpicked(saying: &str) -> anyhow::Error {
    anyhow::anyhow!("{saying}")
}

/// A list of arguments, each with references of its own (a loft's
/// sections): what they all refer to. Its fields are made by what
/// holds it.
impl<T: Arguments> Arguments for Vec<T> {
    fn references(&self) -> Vec<Source> {
        self.iter().flat_map(Arguments::references).collect()
    }

    fn references_mut(&mut self) -> Vec<&mut Source> {
        self.iter_mut()
            .flat_map(Arguments::references_mut)
            .collect()
    }

    fn fields(&self, _: &EditContext<'_>) -> Vec<Widget<Self>> {
        Vec::new()
    }

    fn edits(&self) -> Vec<Source> {
        self.iter().flat_map(Arguments::edits).collect()
    }

    fn borrows(&self) -> Vec<Source> {
        self.iter().flat_map(Arguments::borrows).collect()
    }

    fn keep_edits(&mut self, keep: &dyn Fn(&Source) -> bool) {
        self.iter_mut().for_each(|each| each.keep_edits(keep));
    }

    fn check(&self) -> Checked {
        self.iter().try_for_each(Arguments::check)
    }
}

/// How a field shows in the dialog.
#[derive(Debug, Clone, Copy)]
pub struct FieldOptions {
    /// What it is called.
    pub label: &'static str,
    /// Whether a list has to hold something.
    pub required: bool,
    /// Whether a piece of a placed part may be picked for it too (see
    /// [`Arguments::edits`] and [`Arguments::borrows`]).
    pub placed: bool,
    /// For a reference that may stay empty: what it shows while it is.
    pub empty: Option<&'static str>,
    /// What the two states of a yes-or-no are called: not so, and so.
    pub options: Option<(&'static str, &'static str)>,
    /// Whether a yes-or-no shows as the small button that turns
    /// something the other way.
    pub flip: bool,
    /// The icon beside its caption, where it is not what the caption's
    /// words say (see [`crate::widgets::label_icon`]).
    pub icon: Option<&'static str>,
    /// The icons of the two states of a yes-or-no: not so, and so.
    pub icons: Option<(&'static str, &'static str)>,
}

impl FieldOptions {
    /// `widget` with the icon these options say beside its caption, if
    /// they say one.
    fn iconed<A: 'static>(&self, widget: Widget<A>) -> Widget<A> {
        let Some(icon) = self.icon else {
            return widget;
        };
        match widget {
            Widget::NumericInput(w) => w.with_icon(icon).into(),
            Widget::Choice(w) => w.with_icon(icon).into(),
            Widget::ReferenceInput(w) => w.with_icon(icon).into(),
            Widget::ReferenceList(w) => w.with_icon(icon).into(),
            other => other,
        }
    }
}

/// The fields, one below the other, those that stand beside the one
/// before them (marked so) in a row with it.
pub fn rows<A: 'static>(fields: Vec<(bool, Widget<A>)>) -> Vec<Widget<A>> {
    let mut rows: Vec<Vec<Widget<A>>> = Vec::new();
    for (beside, field) in fields {
        match rows.last_mut() {
            Some(row) if beside => row.push(field),
            _ => rows.push(vec![field]),
        }
    }
    let one = |mut row: Vec<Widget<A>>| match row.len() {
        1 => row.remove(0),
        _ => crate::widgets::HBox::new(row).into(),
    };
    rows.into_iter().map(one).collect()
}

/// The fields in their [`rows`], those one after another of the same
/// group (named; the empty name is none) in a [`Group`](crate::widgets::Group)
/// headed by its name: the parts of a dialog.
pub fn grouped<A: 'static>(fields: Vec<(&'static str, bool, Widget<A>)>) -> Vec<Widget<A>> {
    // (Each part: its name, and its fields, each beside the one before
    // or not.)
    type Part<A> = (&'static str, Vec<(bool, Widget<A>)>);
    let mut parts: Vec<Part<A>> = Vec::new();
    for (group, beside, field) in fields {
        match parts.last_mut() {
            Some((g, part)) if *g == group => part.push((beside, field)),
            _ => parts.push((group, vec![(beside, field)])),
        }
    }
    let mut out = Vec::new();
    for (group, part) in parts {
        if group.is_empty() {
            out.extend(rows(part));
        } else {
            out.push(crate::widgets::Group::new(group, rows(part)).into());
        }
    }
    out
}

/// A value that is one of a few, to choose among: a kind, a way.
pub trait Choices: Copy + PartialEq + 'static {
    /// All of them, in the order they are offered.
    const ALL: &'static [Self];

    /// What this one is called.
    fn label(self) -> &'static str;

    /// The icon it shows as, by name, if it has one: a choice whose
    /// options all have one shows them as pictures.
    fn icon(self) -> Option<&'static str> {
        None
    }
}

/// The icons of `of`, for a choice among them.
fn icons_of<T: Choices>(of: &[T]) -> Vec<Option<&'static str>> {
    of.iter().map(|c| c.icon()).collect()
}

/// A type an argument can be of: what it refers to, and the widget
/// that edits it.
pub trait Field: Sized + Clone + 'static {
    /// What it refers to.
    fn sources(&self, out: &mut Vec<Source>) {
        let _ = out;
    }

    /// The same, to change.
    fn sources_mut<'a>(&'a mut self, out: &mut Vec<&'a mut Source>) {
        let _ = out;
    }

    /// Of what it refers to, leaves only what `keep` takes (a field that
    /// has to refer to something stays as it is).
    fn keep(&mut self, keep: &dyn Fn(&Source) -> bool) {
        let _ = keep;
    }

    /// The widget that edits it: entering `x` produces `put(x)`.
    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        context: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A>;
}

fn kind_of<V: Refers>() -> ReferenceKind {
    V::KINDS.first().copied().unwrap_or(ReferenceKind::Body)
}

impl<V: Refers + 'static> Field for Reference<V> {
    fn sources(&self, out: &mut Vec<Source>) {
        out.push(self.source.clone());
    }

    fn sources_mut<'a>(&'a mut self, out: &mut Vec<&'a mut Source>) {
        out.push(&mut self.source);
    }

    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        _: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        let value = Some(self.source.clone());
        let field = ReferenceInput::of_kind(options.label, kind_of::<V>(), value, move |s| {
            put(Reference::new(s))
        })
        .taking(V::KINDS)
        .of_placed(options.placed);
        options.iconed(field.into())
    }
}

impl<V: Refers + 'static> Field for Option<Reference<V>> {
    fn sources(&self, out: &mut Vec<Source>) {
        out.extend(self.iter().map(|r| r.source.clone()));
    }

    fn sources_mut<'a>(&'a mut self, out: &mut Vec<&'a mut Source>) {
        out.extend(self.iter_mut().map(|r| &mut r.source));
    }

    fn keep(&mut self, keep: &dyn Fn(&Source) -> bool) {
        self.take_if(|r| !keep(&r.source));
    }

    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        _: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        let value = self.as_ref().map(|r| r.source.clone());
        let pick = put.clone();
        let field = ReferenceInput::of_kind(options.label, kind_of::<V>(), value, move |s| {
            pick(Some(Reference::new(s)))
        })
        .taking(V::KINDS)
        .of_placed(options.placed);
        options.iconed(match options.empty {
            Some(empty) => field.optional(empty, move || put(None)).into(),
            None => field.into(),
        })
    }
}

impl<V: Refers + 'static> Field for Vec<Reference<V>> {
    fn sources(&self, out: &mut Vec<Source>) {
        out.extend(self.iter().map(|r| r.source.clone()));
    }

    fn sources_mut<'a>(&'a mut self, out: &mut Vec<&'a mut Source>) {
        out.extend(self.iter_mut().map(|r| &mut r.source));
    }

    fn keep(&mut self, keep: &dyn Fn(&Source) -> bool) {
        self.retain(|r| keep(&r.source));
    }

    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        _: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        let values = self.iter().map(|r| r.source.clone()).collect();
        let list = ReferenceList::new(options.label, V::KINDS.to_vec(), values, move |all| {
            put(all.into_iter().map(Reference::new).collect())
        })
        .of_placed(options.placed)
        .when_empty(options.empty);
        options.iconed(if options.required {
            list.required().into()
        } else {
            list.into()
        })
    }
}

/// The bodies a step works on: a list, that says what none picked means.
impl Field for Targets {
    fn sources(&self, out: &mut Vec<Source>) {
        self.0.sources(out);
    }

    fn sources_mut<'a>(&'a mut self, out: &mut Vec<&'a mut Source>) {
        self.0.sources_mut(out);
    }

    fn keep(&mut self, keep: &dyn Fn(&Source) -> bool) {
        self.0.keep(keep);
    }

    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        context: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        self.0
            .widget(options, context, move |all| put(Targets(all)))
    }
}

impl Field for Measure {
    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        context: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        options.iconed(NumericInput::measure(options.label, self, context.parameters, put).into())
    }
}

impl Field for f64 {
    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        _: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        options.iconed(NumericInput::new(options.label, *self, put).into())
    }
}

impl Field for usize {
    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        _: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        // (A count: what is entered, not below nothing.)
        let field =
            NumericInput::integer(options.label, *self as i64, move |x| put(x.max(0) as usize));
        options.iconed(field.into())
    }
}

impl Field for bool {
    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        _: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        if options.flip {
            let now = *self;
            let key = crate::Hotkey::key('X');
            return crate::widgets::ToolButton::new("flip", "Flip", key, move || put(!now))
                .with_hint("Go the other way")
                .into();
        }
        let (no, yes) = options.options.unwrap_or(("No", "Yes"));
        let options_of = vec![no.to_owned(), yes.to_owned()];
        let choice = Choice::new(options.label, options_of, usize::from(*self), move |i| {
            put(i == 1)
        });
        let choice = match options.icons {
            Some((no, yes)) => choice.with_icons(vec![Some(no), Some(yes)]),
            None => choice,
        };
        options.iconed(choice.into())
    }
}

impl<T: Choices + Clone> Field for T {
    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        _: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        let labels = T::ALL.iter().map(|c| c.label().to_owned()).collect();
        let chosen = T::ALL.iter().position(|c| c == self).unwrap_or(0);
        let first = *self;
        let choice = Choice::new(options.label, labels, chosen, move |i| {
            put(T::ALL.get(i).copied().unwrap_or(first))
        })
        .with_icons(icons_of(T::ALL));
        options.iconed(choice.into())
    }
}

/// Measures in a row: along x, y and z (as many of those as there are).
impl<const N: usize> Field for [Measure; N] {
    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        context: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        // (Called as the label says, `Width|Depth|Height`, if it names
        // as many.)
        let said: Vec<&str> = options.label.split('|').collect();
        let labels = if said.len() == N {
            said
        } else {
            ["X", "Y", "Z", "W"].into_iter().cycle().take(N).collect()
        };
        let fields = labels.into_iter().enumerate().map(|(k, label)| {
            let (all, put) = (self.clone(), put.clone());
            let field = NumericInput::measure(label, &self[k], context.parameters, move |x| {
                let mut new = all.clone();
                new[k] = x;
                put(new)
            });
            options.iconed(field.into())
        });
        crate::widgets::HBox::new(fields.collect()).into()
    }
}

/// The widget that chooses `value` among `of`, those of its kind that
/// are offered here.
pub fn among<T: Choices, A: 'static>(
    value: &T,
    of: &[T],
    options: &FieldOptions,
    _: &EditContext<'_>,
    put: impl Fn(T) -> A + Clone + 'static,
) -> Widget<A> {
    let labels = of.iter().map(|c| c.label().to_owned()).collect();
    let chosen = of.iter().position(|c| c == value).unwrap_or(0);
    let icons = icons_of(of);
    let (of, first) = (of.to_vec(), *value);
    let choice = Choice::new(options.label, labels, chosen, move |i| {
        put(of.get(i).copied().unwrap_or(first))
    })
    .with_icons(icons);
    options.iconed(choice.into())
}

/// A text: a path, a name.
impl Field for String {
    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        _: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        crate::widgets::TextInput::new(options.label, self.clone(), put).into()
    }
}

/// A share in percent, or all of it (shown as 100): how much of a body
/// shows, of one drawn see-through.
impl Field for Option<u8> {
    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        _: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        let field =
            NumericInput::integer(options.label, i64::from(self.unwrap_or(100)), move |x| {
                put((x < 100).then_some(x.clamp(0, 100) as u8))
            });
        options.iconed(field.into())
    }
}

/// A colour, or none.
impl Field for Option<[u8; 3]> {
    fn widget<A: 'static>(
        &self,
        options: &FieldOptions,
        _: &EditContext<'_>,
        put: impl Fn(Self) -> A + Clone + 'static,
    ) -> Widget<A> {
        crate::widgets::ColourInput::new(options.label, *self, put).into()
    }
}

/// The widget that chooses `value` among `names`; with what an empty
/// one shows as (`options.empty`), none of them may be chosen too.
pub fn one_of<A: 'static>(
    value: &Option<String>,
    names: Vec<String>,
    options: &FieldOptions,
    _: &EditContext<'_>,
    put: impl Fn(Option<String>) -> A + Clone + 'static,
) -> Widget<A> {
    let none = usize::from(options.empty.is_some());
    let chosen = value
        .as_ref()
        .and_then(|v| names.iter().position(|n| n == v));
    let mut labels: Vec<String> = options.empty.iter().map(|e| (*e).to_owned()).collect();
    labels.extend(names.iter().cloned());
    let choice = Choice::new(
        options.label,
        labels,
        chosen.map_or(0, |i| i + none),
        move |i| put(i.checked_sub(none).and_then(|i| names.get(i).cloned())),
    );
    options.iconed(choice.into())
}
