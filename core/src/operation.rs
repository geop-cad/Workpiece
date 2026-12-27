//! Modelling operations.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use crate::builder::{Builder, Cache};
use crate::handles::{Board, Handle};
use crate::measure::Parameters;
use crate::reference::Source;
use crate::widgets::{MapFn, ToolButton, Widget};
use crate::world::{DatumPlane, World};

/// Where an operation's dialog is shown while it is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    /// In a popup beside the viewport: a few fields.
    #[default]
    Popup,
    /// In the ribbon at the top, in place of the tools: an operation that
    /// is a workbench of its own, like a sketch.
    Ribbon,
    /// In the ribbon, and the operation's [`Board`] in place of the
    /// model: an operation edited on a sheet of its own, like a
    /// drawing.
    Workbench,
}

/// What an operation is edited against: the world it will be applied to,
/// and what earlier builds of the part worked out.
#[derive(Clone, Copy)]
pub struct EditContext<'a> {
    /// The world the operation will be applied to. Shared, so handlers
    /// that need it later (to project an edge that is picked) can keep it.
    pub world: &'a Arc<World>,
    /// The world with the operation applied, as it was built last: how
    /// what the step makes lies to the rest. The world before it where it
    /// was not built.
    pub made: &'a Arc<World>,
    /// The part's cache of solved values (see [`Cache`]).
    pub cache: &'a Cache,
    /// The part's parameters, as it is by default: what formulas entered
    /// in the dialog are valued with.
    pub parameters: &'a Parameters,
    /// The parts that can be placed.
    pub parts: &'a dyn Parts,
    /// The name of the step being edited (what it makes is called
    /// after it); empty where no step is.
    pub step: &'a str,
}

/// What the part an operation is edited in says of itself, and what the
/// workspace says that the operation may want to know: what a sheet's
/// title block writes, what a parts list names.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    /// The part's name: what its file is called.
    pub name: String,
    /// The unit its lengths are in.
    pub unit: crate::Unit,
    /// What it is made of, where nothing else is said.
    pub material: Option<String>,
    /// What it says of itself, by property: its own values, and what
    /// the properties are by default.
    pub properties: BTreeMap<String, String>,
    /// The properties that are one of a few, with what they may be.
    pub choices: BTreeMap<String, Vec<String>>,
    /// What the parts placed in it are called, by the names they are
    /// placed under.
    pub placed: BTreeMap<String, String>,
    /// How dense the materials are, by name, in kilograms a cubic metre.
    pub densities: BTreeMap<String, f64>,
    /// Its steps, in order: the kind and the id of each.
    pub steps: Vec<(&'static str, String)>,
    /// What the parts it places that place parts themselves (its
    /// subassemblies) say of themselves, by the id of the step that
    /// places each: how they are put together, for instructions that go
    /// into them.
    pub parts: BTreeMap<String, Facts>,
    /// What its steps carry out of what an earlier one asks for (see
    /// [`Operation::carries_out`]): by that step's id and what of it, the
    /// id of the step that does.
    pub carried_out: BTreeMap<String, BTreeMap<String, String>>,
    /// What the steps of a kind share across the workspace, by kind (see
    /// [`Edit::shared`]): the templates of drawings.
    pub shared: BTreeMap<String, serde_json::Value>,
}

/// Follows the step `from` being renamed `to` in `instance`, the names of
/// placed parts down to one: the first is that of the step that places
/// it, or begins with it (`row/2`).
pub fn follow_instance(instance: &mut [String], from: &str, to: &str) {
    if let Some(first) = instance.first_mut()
        && let Some(rest) = first.strip_prefix(from)
        && (rest.is_empty() || rest.starts_with('/'))
    {
        *first = format!("{to}{rest}");
    }
}

/// What an operation can know about the other parts while it is edited.
pub trait Parts {
    /// What the part being edited says of itself (see [`Facts`]).
    fn facts(&self) -> Facts {
        Facts::default()
    }

    /// The names of the variants of the part at `path`.
    fn variants(&self, path: &str) -> Vec<String>;

    /// Whether the part at `path` places others: an assembly.
    fn is_assembly(&self, path: &str) -> bool {
        let _ = path;
        false
    }

    /// The names of the materials there are to choose from.
    fn materials(&self) -> Vec<String> {
        Vec::new()
    }

    /// The names of the bodies of `variant` of the part at `path` (the
    /// part as it is by default, for `None`), as far as they are known
    /// without building it.
    fn bodies(&self, path: &str, variant: Option<&str>) -> Vec<String> {
        let _ = (path, variant);
        Vec::new()
    }

    /// The parts there are that have ports of their own, by path, with
    /// those by name: as far as their steps say, without building them.
    fn wired(&self) -> BTreeMap<String, BTreeMap<String, crate::world::Port>> {
        BTreeMap::new()
    }

    /// How the 3D view looks at the part being edited when it is asked
    /// (in the part's frame): what a field that takes the view takes,
    /// when it is clicked. `None` where there is no view.
    fn camera(&self) -> Option<Camera> {
        None
    }
}

/// How the 3D view looks at the part being edited, asked when it is
/// wanted (see [`Parts::camera`]).
pub type Camera = Rc<dyn Fn() -> Option<crate::world::Viewpoint>>;

/// No parts: for editing outside a workspace.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoParts;

impl Parts for NoParts {
    fn variants(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
}

impl<'a> EditContext<'a> {
    /// A context outside a workspace: no parameters, no other parts.
    pub fn standalone(world: &'a Arc<World>, cache: &'a Cache) -> Self {
        Self {
            world,
            made: world,
            cache,
            parameters: &crate::measure::NO_PARAMETERS,
            parts: &NoParts,
            step: "",
        }
    }
}

/// What the step has in its part's [`Cache`]: its entries, by their names
/// after the step's id.
pub type Kept = Vec<(String, Vec<f64>)>;

/// What an edit changes: the operation's arguments, the state of the edit
/// session, what the operation keeps in its part's cache, or several of
/// them.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit<A, S> {
    /// The new arguments, if they change. Recorded for undo, and saved.
    pub args: Option<A>,
    /// The new session state, if it changes.
    pub state: Option<S>,
    /// What the step keeps in the cache from now on, if that changes:
    /// all its entries. For what a step works out and the user may also
    /// set by hand (where a placed part is). Recorded for undo, and
    /// saved, like the arguments.
    pub kept: Option<Kept>,
    /// What the part says of itself from now on, by property, where the
    /// step's dialog has a field for that (a cell of a sheet's title
    /// block that says a property of the part).
    pub properties: Vec<(String, String)>,
    /// What the steps of this kind share across the workspace from now
    /// on, if that changes (see [`Facts::shared`]).
    pub shared: Option<serde_json::Value>,
}

impl<A, S> Edit<A, S> {
    /// New arguments.
    pub fn args(args: A) -> Self {
        Self {
            args: Some(args),
            state: None,
            kept: None,
            properties: Vec::new(),
            shared: None,
        }
    }

    /// A new session state.
    pub fn state(state: S) -> Self {
        Self {
            args: None,
            state: Some(state),
            kept: None,
            properties: Vec::new(),
            shared: None,
        }
    }

    /// What the step keeps in the cache from now on.
    pub fn kept(kept: Kept) -> Self {
        Self {
            args: None,
            state: None,
            kept: Some(kept),
            properties: Vec::new(),
            shared: None,
        }
    }

    /// What the part says of itself as the property `name` from now on.
    pub fn says(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            args: None,
            state: None,
            kept: None,
            properties: vec![(name.into(), value.into())],
            shared: None,
        }
    }

    /// What the steps of this kind share across the workspace from now
    /// on.
    pub fn shared(shared: serde_json::Value) -> Self {
        Self {
            args: None,
            state: None,
            kept: None,
            properties: Vec::new(),
            shared: Some(shared),
        }
    }

    /// New arguments and a new session state.
    pub fn both(args: A, state: S) -> Self {
        Self {
            args: Some(args),
            state: Some(state),
            kept: None,
            properties: Vec::new(),
            shared: None,
        }
    }
}

/// What an operation shows while it is edited: a dialog and named 3D
/// handles in the viewport, producing messages of type `M` (see
/// [`crate::widgets`]). An operation's visualization produces its new
/// arguments.
pub struct EditVisualization<M> {
    /// The dialog's root widget.
    pub dialog: Widget<M>,
    /// Where the dialog is shown.
    pub placement: Placement,
    /// For a dialog in the ribbon: the fields of what is selected in
    /// the step (a sketch's dimension, its curves), shown in a panel at
    /// the side as other steps' dialogs are; `None` while nothing is.
    pub inspector: Option<Widget<M>>,
    /// What the context menu (the right or middle button, held) offers for what is selected
    /// in the operation, e.g. the constraints a sketch's selection takes.
    pub menu: Vec<ToolButton<M>>,
    /// Viewport handles, by name (ordered, so drawing is deterministic).
    pub handles: BTreeMap<String, Handle<M>>,
    /// What a click on nothing in the scene does, by the ray of the
    /// pointer, for a step that is placed that way (a dimension's text
    /// stands where it is clicked): the step is done with that, and the
    /// next of its kind starts — as a sketch's dimension tool goes on.
    pub place: Option<Placer<M>>,
    /// The sheet the step is edited on in place of the model, for a
    /// step that is a [workbench](Placement::Workbench).
    pub board: Option<Board<M>>,
    /// What the step is of beyond what is picked in its dialog, by
    /// name in the world it is applied to: the edges a blend takes
    /// along with those picked (their tangent chain). Outlined with
    /// what is picked while the step is edited, in another colour.
    pub implied: Vec<String>,
    /// Fields shown in the scene, each where what it is of is: a
    /// side's continuity chosen beside the side.
    pub pinned: Vec<Pinned<M>>,
    /// What the 3D view plays while the step is edited: parts going in
    /// (see [`crate::playback`]).
    pub playback: Option<crate::playback::Playback>,
    /// Placed parts, by name, that do not show and cannot be picked while
    /// the step is edited: taken off, where an assembly is taken apart by
    /// clicking.
    pub off: Vec<String>,
    /// The files the step can be written as, offered beside its dialog
    /// (a step edited on a sheet offers the sheet's own).
    pub exports: Vec<crate::handles::Export>,
    /// Whether something the step was asked for is being worked out beside
    /// the interface (see [`crate::beside`]).
    pub working: bool,
    /// What has come of that: taken once, as if the user had done it.
    pub arrived: Option<M>,
}

/// A field of a step shown in the scene, at a place in the part's own
/// coordinates, while the step is edited.
pub struct Pinned<M> {
    /// Where it stands.
    pub at: crate::math::Point3,
    /// The field.
    pub widget: Widget<M>,
}

/// What a click on nothing does, by the ray of the pointer (see
/// [`EditVisualization::place`]); nothing while the step is not ready
/// for it.
pub type Placer<M> = Rc<dyn Fn(&crate::ray::Ray) -> Option<M>>;

impl<M: 'static> EditVisualization<M> {
    /// A visualization with `dialog` and the viewport `handles`, by name.
    pub fn new(dialog: impl Into<Widget<M>>, handles: BTreeMap<String, Handle<M>>) -> Self {
        Self {
            dialog: dialog.into(),
            placement: Placement::Popup,
            inspector: None,
            menu: Vec::new(),
            handles,
            place: None,
            board: None,
            implied: Vec::new(),
            pinned: Vec::new(),
            playback: None,
            off: Vec::new(),
            exports: Vec::new(),
            working: false,
            arrived: None,
        }
    }

    /// The same visualization, with `widget` shown in the scene at `at`
    /// (see [`Self::pinned`]).
    #[must_use]
    pub fn pinning(mut self, at: crate::math::Point3, widget: impl Into<Widget<M>>) -> Self {
        self.pinned.push(Pinned {
            at,
            widget: widget.into(),
        });
        self
    }

    /// The same visualization, of a step edited on the sheet `board` in
    /// place of the model, its dialog in the ribbon.
    #[must_use]
    pub fn on_board(mut self, board: Board<M>) -> Self {
        self.placement = Placement::Workbench;
        self.board = Some(board);
        self
    }

    /// The same visualization, saying that the step is of `implied`
    /// too (see [`Self::implied`]).
    #[must_use]
    pub fn implying(mut self, implied: Vec<String>) -> Self {
        self.implied = implied;
        self
    }

    /// The same visualization, of a step that a click on nothing in
    /// the scene places (see [`Self::place`]).
    #[must_use]
    pub fn placed_by(mut self, place: impl Fn(&crate::ray::Ray) -> Option<M> + 'static) -> Self {
        self.place = Some(Rc::new(place));
        self
    }

    /// The same visualization, its dialog shown in the ribbon.
    #[must_use]
    pub fn in_ribbon(mut self) -> Self {
        self.placement = Placement::Ribbon;
        self
    }

    /// The same visualization, with `inspector` in the panel at the side
    /// (see [`Self::inspector`]).
    #[must_use]
    pub fn with_inspector(mut self, inspector: Option<Widget<M>>) -> Self {
        self.inspector = inspector;
        self
    }

    /// The same visualization, offering `menu` in the context menu.
    #[must_use]
    pub fn with_menu(mut self, menu: Vec<ToolButton<M>>) -> Self {
        self.menu = menu;
        self
    }

    /// The same visualization, its messages converted by `f`.
    pub fn map<N: 'static>(self, f: impl Fn(M) -> N + 'static) -> EditVisualization<N> {
        let f: MapFn<M, N> = Rc::new(f);
        EditVisualization {
            dialog: self.dialog.map_rc(&f),
            placement: self.placement,
            inspector: self.inspector.map(|w| w.map_rc(&f)),
            menu: self.menu.into_iter().map(|t| t.map_rc(&f)).collect(),
            handles: self
                .handles
                .into_iter()
                .map(|(name, h)| (name, h.map_rc(&f)))
                .collect(),
            place: self.place.map(|place| {
                let f = f.clone();
                Rc::new(move |ray: &crate::ray::Ray| place(ray).map(|m| f(m))) as Placer<N>
            }),
            board: self.board.map(|board| board.map_rc(&f)),
            off: self.off,
            implied: self.implied,
            pinned: self
                .pinned
                .into_iter()
                .map(|p| Pinned {
                    at: p.at,
                    widget: p.widget.map_rc(&f),
                })
                .collect(),
            playback: self.playback,
            exports: self.exports,
            working: self.working,
            arrived: self.arrived.map(|m| f(m)),
        }
    }
}

/// A body an operation made, as what writes it: the builder has it
/// written into the world, under the name it gets.
pub trait Shape: Send + Sync {
    /// Writes the body into `topo`, called `name`.
    fn write(&self, topo: &mut crate::world::topo::Topo, name: &str) -> anyhow::Result<()>;
}

impl<F> Shape for F
where
    F: Fn(&mut crate::world::topo::Topo, &str) -> anyhow::Result<()> + Send + Sync,
{
    fn write(&self, topo: &mut crate::world::topo::Topo, name: &str) -> anyhow::Result<()> {
        self(topo, name)
    }
}

/// The error of a step that failed after it had made something: what it
/// got, in a world of its own, to show as the step is edited (a surface
/// that cannot be run through its guides closely enough, drawn where
/// it is), and why it failed.
#[derive(Debug)]
pub struct Attempted {
    /// What it got.
    pub world: std::sync::Arc<crate::world::World>,
    /// Why it failed.
    pub why: String,
}

impl Attempted {
    /// What `made` holds of bodies, written into a world of their own,
    /// and why the step failed.
    pub fn of(made: &Made<'_>, why: String) -> Self {
        let mut world = crate::world::World::new();
        for (name, body) in &made.bodies {
            let _ = body.write(&mut world.topo, name);
        }
        Self {
            world: std::sync::Arc::new(world),
            why,
        }
    }

    /// What `error` (or what it was said of) got, if it is an attempt.
    pub fn in_error(error: &anyhow::Error) -> Option<&Self> {
        error.chain().find_map(|e| e.downcast_ref::<Self>())
    }
}

impl std::fmt::Display for Attempted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for Attempted {}

/// What an operation made, for the builder to put in the world.
#[derive(Default)]
pub struct Made<'a> {
    /// Datums, by the names they get.
    pub datums: Vec<(String, crate::world::Datum)>,
    /// The bodies that are no more: those it changed are among them,
    /// and made again.
    pub removed: Vec<String>,
    /// Bodies, by the names they get, in the order they are made.
    pub bodies: Vec<(String, Box<dyn Shape + 'a>)>,
    /// Which bodies are flat patterns, by name, each with the annotations
    /// it makes that are said of it (see [`World::flat_patterns`]).
    pub flat_patterns: Vec<(String, Vec<String>)>,
    /// Sketches, by the names they get.
    pub profiles: Vec<(String, crate::world::Profile)>,
    /// Joints between placed parts.
    pub joints: Vec<crate::world::Joint>,
    /// Couplings of joints.
    pub couplings: Vec<crate::world::Coupling>,
    /// What steps keep in the part's cache from now on: by step, all
    /// its entries.
    pub kept: Vec<(String, Kept)>,
    /// Placed parts, by name: as they are from now on, or (none) gone.
    pub instances: Vec<(String, Option<crate::world::Instance>)>,
    /// Joints there were, as they are from now on, each in place of
    /// the one of its name (one held where it is driven to).
    pub joints_changed: Vec<crate::world::Joint>,
    /// What is said of the model, by the names it gets.
    pub annotations: Vec<(String, crate::world::Annotation)>,
    /// How bodies and faces look from now on, by their names: each over
    /// what was said of it before.
    pub looks: Vec<(String, crate::world::Look)>,
    /// Threads said of faces, not cut into them, by the names they
    /// get.
    pub threads: Vec<(String, crate::world::Thread)>,
    /// Ports, by the names they get.
    pub ports: Vec<(String, crate::world::Port)>,
    /// Cables, by the names they get.
    pub cables: Vec<(String, crate::world::Cable)>,
    /// Wire harnesses, by the names they get.
    pub harnesses: Vec<(String, crate::world::Harness)>,
    /// Placed parts said to be a harness's components (see
    /// [`World::designated`]).
    pub designated: Vec<(String, Vec<String>)>,
    /// Named views of the model, by the names they get.
    pub views: Vec<(String, crate::world::Viewpoint)>,
    /// Where the model is cut open, by the names the cuts get.
    pub sections: Vec<(String, crate::world::Cutting)>,
    /// Mass properties asked for, by the names they get.
    pub masses: Vec<(String, crate::world::MassProperties)>,
    /// What went wrong without failing the step (a solid of a file left
    /// out, as it cannot be read): by the step it is of, what it says.
    pub warnings: Vec<(String, String)>,
}

impl<'a> Made<'a> {
    /// Whether it makes nothing at all: what an output's step makes
    /// (see [`Operation::output`]).
    pub fn is_empty(&self) -> bool {
        let Self {
            datums,
            removed,
            bodies,
            flat_patterns,
            profiles,
            joints,
            couplings,
            kept,
            instances,
            joints_changed,
            annotations,
            looks,
            threads,
            ports,
            cables,
            harnesses,
            designated,
            views,
            sections,
            masses,
            warnings,
        } = self;
        datums.is_empty()
            && removed.is_empty()
            && flat_patterns.is_empty()
            && bodies.is_empty()
            && profiles.is_empty()
            && joints.is_empty()
            && couplings.is_empty()
            && kept.is_empty()
            && instances.is_empty()
            && joints_changed.is_empty()
            && annotations.is_empty()
            && looks.is_empty()
            && threads.is_empty()
            && ports.is_empty()
            && cables.is_empty()
            && harnesses.is_empty()
            && designated.is_empty()
            && views.is_empty()
            && sections.is_empty()
            && masses.is_empty()
            && warnings.is_empty()
    }

    /// The one datum `datum`, to be called `name`.
    pub fn datum(name: impl Into<String>, datum: impl Into<crate::world::Datum>) -> Self {
        Self {
            datums: vec![(name.into(), datum.into())],
            ..Self::default()
        }
    }

    /// The one body `shape`, to be called `name`.
    pub fn body(name: impl Into<String>, shape: impl Shape + 'a) -> Self {
        Self::default().and(name, shape)
    }

    /// The same, and the body `shape`, to be called `name`.
    #[must_use]
    pub fn and(mut self, name: impl Into<String>, shape: impl Shape + 'a) -> Self {
        self.bodies.push((name.into(), Box::new(shape)));
        self
    }

    /// Puts it in `world`, and what it keeps in `cache`. Fails if
    /// something of it is there already under its name.
    pub fn put(self, world: &mut World, cache: &mut Cache) -> anyhow::Result<()> {
        let made = self;
        for (name, datum) in made.datums {
            anyhow::ensure!(!world.datums.contains_key(&name), "datum {name:?} exists");
            world.datums.insert(name, datum);
        }
        // (Writing is no reading of what is there.)
        let watched = world.topo.pause();
        let removed: Vec<_> = made
            .removed
            .iter()
            .filter_map(|name| world.topo.resolve(name))
            .collect();
        world.topo.remove_bodies(&removed);
        let written = made
            .bodies
            .iter()
            .try_for_each(|(name, shape)| shape.write(&mut world.topo, name));
        world.topo.resume(watched);
        written?;
        for (body, notes) in made.flat_patterns {
            world.flat_patterns.entry(body).or_default().extend(notes);
        }
        for (name, profile) in made.profiles {
            anyhow::ensure!(
                !world.profiles.contains_key(&name),
                "sketch {name:?} exists"
            );
            world.profiles.insert(name, profile);
        }
        for (name, instance) in made.instances {
            match instance {
                Some(instance) => drop(world.instances.insert(name, instance)),
                None => drop(world.instances.remove(&name)),
            }
        }
        for joint in made.joints_changed {
            match world.joints.iter_mut().find(|j| j.name == joint.name) {
                Some(was) => *was = joint,
                None => anyhow::bail!("there is no joint {} to change", joint.name),
            }
        }
        world.joints.extend(made.joints);
        world.couplings.extend(made.couplings);
        world.annotations.extend(made.annotations);
        world.threads.extend(made.threads);
        world.ports.extend(made.ports);
        world.cables.extend(made.cables);
        world.harnesses.extend(made.harnesses);
        world.designated.extend(made.designated);
        for (name, look) in made.looks {
            let now = match world.looks.get(&name) {
                Some(was) => look.over(was),
                None => look,
            };
            world.looks.insert(name, now);
        }
        world.views.extend(made.views);
        world.sections.extend(made.sections);
        world.masses.extend(made.masses);
        for (step, warning) in made.warnings {
            world.warnings.entry(step).or_default().push(warning);
        }
        for (step, entries) in made.kept {
            cache.replace(&step, entries);
        }
        Ok(())
    }
}

/// A step of a part's program: an operation's arguments, under the id
/// the step has in its part. What the step makes is named after its id.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Step<A> {
    /// The step's id, unique within its part.
    pub id: String,
    /// What the step is told to do.
    pub args: A,
}

impl<A> Step<A> {
    /// The step `id` with `args`.
    pub fn with(id: impl Into<String>, args: A) -> Self {
        Self {
            id: id.into(),
            args,
        }
    }
}

impl<A: Operation> Step<A> {
    /// Applies the step to the world `builder` builds: what it makes
    /// (see [`Operation::make`]) is put there.
    pub fn apply(&self, builder: &mut dyn Builder) -> anyhow::Result<()> {
        self.args.check()?;
        let made = self.args.make(&self.id, builder)?;
        builder.put(made)
    }
}

/// A modelling operation: the arguments of a [`Step`], and what a step
/// with them makes.
///
/// Arguments are what the user asked for: they are saved, and every change
/// to them can be undone. They refer to existing geometry through
/// [`crate::Reference`]s and resolve them through the [`Builder`].
///
/// An operation changes nothing itself: [`make`](Self::make) is a function
/// of the arguments and of what it reads of the world, and says what is
/// made of them. The builder puts that into the world.
///
/// Two more kinds of state keep the arguments clean:
///
/// * What an operation *works out* from its arguments (a sketch's solved
///   points) goes into the part's [`Cache`] (see [`Made::kept`]), and is
///   the starting point the next time.
/// * What only matters *while it is edited* (the tool in use, what is
///   selected inside it) is its [`EditState`](Operation::EditState).
///
/// While the user edits a step, it shows an [`EditVisualization`] whose
/// messages are [`Edit`]s: new arguments, a new edit state, or both.
pub trait Operation: crate::Arguments {
    /// What the kind of operation is called: what a part's file calls
    /// its steps of this kind (`"Extrude"`). It stays when the type is
    /// renamed.
    const KIND: &'static str;

    /// The state of an edit session that is not part of the arguments:
    /// the tool in use, a half-drawn line, what is selected inside the
    /// operation. It lives while the operation is edited; it is neither
    /// saved nor undone. `()` for operations that have none.
    type EditState: Clone + Default + PartialEq + std::fmt::Debug + 'static;

    /// What the step `id` with these arguments makes, of the world as
    /// `builder` lets it read it: a function of the arguments and of
    /// what it reads, changing nothing. What it reads it reads through
    /// `builder`, which notes it: with the same of it the operation
    /// makes the same, and a builder need not ask again. Operations
    /// that place other parts build them through `builder`.
    fn make<'a>(&'a self, id: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>>;

    /// What the arguments refer to: the sources of their references. A
    /// datum referred to is *used*, so the UI hides it by default. What
    /// the arguments say they refer to, unless the operation knows
    /// better.
    fn refers(&self) -> Vec<Source> {
        crate::Arguments::references(self)
    }

    /// The same sources, for pointing them elsewhere: after a rename of
    /// the operation that makes what they point at.
    fn refers_mut(&mut self) -> Vec<&mut Source> {
        crate::Arguments::references_mut(self)
    }

    /// As an assembly feature: the operation as it is done to the part
    /// placed as `instance`, of all it edits only what is of that part.
    /// What it then makes of that part's bodies is made of the part.
    #[must_use]
    fn done_to(&self, instance: &str) -> Self {
        let mut done = self.clone();
        done.keep_edits(&|source| source.instance() == Some(instance));
        done
    }

    /// As an assembly feature: what of the operation is done in the
    /// assembly itself — to those of its own bodies it edits, or, for
    /// one that places parts too, all of it. Nothing, for one that edits
    /// placed parts only.
    fn done_here(&self) -> Option<Self> {
        let mut done = self.clone();
        done.keep_edits(&|source| source.instance().is_none());
        (!done.edits().is_empty()).then_some(done)
    }

    /// What the operation does, in a few words, for a list of steps
    /// ("3 along z, 2 apart"). Nothing, unless it says.
    fn summary(&self) -> String {
        String::new()
    }

    /// The dialog and handles that edit the operation, for an edit session
    /// in `state`, placed against `context` (the world the operation will
    /// be applied to; [`EditContext::step`] is the step's id). Their
    /// messages change the arguments, the session state, or both. The
    /// fields of the arguments, one below the other, unless the
    /// operation lays out its own.
    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        state: &Self::EditState,
    ) -> EditVisualization<Edit<Self, Self::EditState>> {
        let _ = state;
        let fields = crate::Arguments::fields(self, context);
        EditVisualization::new(crate::widgets::VBox::new(fields), BTreeMap::new()).map(Edit::args)
    }

    /// The plane the operation is edited in, if it has one: the view turns
    /// to face it when the edit starts.
    fn edit_plane(&self, context: &EditContext<'_>) -> Option<DatumPlane> {
        let _ = context;
        None
    }

    /// The part it places in this one, if it places one: its path, and
    /// the variant it is placed as. What is built depends on that part
    /// as it is.
    fn placed(&self) -> Option<(&str, Option<&str>)> {
        None
    }

    /// The placed part whose mirror image it places in this one, if it
    /// places one: the name that is placed under. A parts list calls the
    /// image after it.
    fn image_of(&self) -> Option<&str> {
        None
    }

    /// What it carries out of what an earlier step asks for: that step's
    /// id, and what of it. A wire harness asks for its components to be
    /// placed and its wires laid; its diagram shows, though it comes
    /// before the steps that do so, what is done (see
    /// [`Facts::carried_out`]).
    fn carries_out(&self) -> Option<(&str, String)> {
        None
    }

    /// Follows the step `from` being renamed `to`, where the arguments
    /// name what it makes other than by a [`Source`]: the placed parts
    /// down to a port. The sources they refer to follow by themselves.
    fn follow(&mut self, from: &str, to: &str) {
        let _ = (from, to);
    }

    /// Follows the library part placed as `from`, which is `to` by now
    /// (see [`follow`](Self::follow)), in what its own faces and edges are
    /// called: they begin with the name of the step that places it.
    fn follow_inside(&mut self, from: &str, to: &str) {
        let _ = (from, to);
    }

    /// The files it reads, besides parts: what is built depends on
    /// them as they are on disk.
    fn files(&self) -> Vec<&str> {
        Vec::new()
    }

    /// Whether what it keeps in the part's cache is settled only after
    /// the part's last step — where the parts of an assembly end up —
    /// so that no step starts from it.
    fn settles(&self) -> bool {
        false
    }

    /// Whether it is one of the part's outputs: made of the part as its
    /// program leaves it, and making nothing of it — a drawing, a
    /// rendering, assembly instructions (in time, results of
    /// simulations). Such steps are kept apart from the program, in
    /// [`Part::outputs`](../workpiece_part/struct.Part.html), and run
    /// after it, each by itself, against the part built whole: none can
    /// come between steps that build. What places the part is the same
    /// whatever they say, and is not built again when they change. Its
    /// [`make`](Self::make) reads the world and puts nothing in it (an
    /// output that would is a fault, said where it runs).
    fn output(&self) -> bool {
        false
    }
}

/// The dialog and handles that edit `op`'s arguments against `world`,
/// outside an edit session (no cache, the default edit state): their
/// messages are the edited arguments. For tests and tools that look at an
/// operation's fields; messages that change only the edit state panic.
pub fn edit_arguments<A: Operation>(op: &Step<A>, world: &World) -> EditVisualization<A> {
    let world = Arc::new(world.clone());
    let cache = Cache::default();
    let context = EditContext {
        step: &op.id,
        ..EditContext::standalone(&world, &cache)
    };
    op.args
        .visualize_edit(&context, &A::EditState::default())
        .map(|edit| edit.args.expect("an edit of the arguments"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::Standalone;
    use crate::widgets::{Button, VBox};
    use crate::world::{Datum, DatumPlane};

    impl crate::Arguments for Datum {
        fn references(&self) -> Vec<Source> {
            Vec::new()
        }

        fn references_mut(&mut self) -> Vec<&mut Source> {
            Vec::new()
        }

        fn fields(&self, _: &EditContext<'_>) -> Vec<Widget<Self>> {
            Vec::new()
        }
    }

    /// A minimal operation: a datum, made under the step's id.
    impl Operation for Datum {
        const KIND: &'static str = "AddDatum";
        type EditState = ();

        fn make<'a>(&'a self, id: &'a str, _: &dyn Builder) -> anyhow::Result<Made<'a>> {
            Ok(Made::datum(id, *self))
        }

        fn visualize_edit(
            &self,
            _: &EditContext<'_>,
            (): &(),
        ) -> EditVisualization<Edit<Datum, ()>> {
            EditVisualization::new(
                VBox::new(vec![
                    Button::new("xy", || Edit::args(DatumPlane::xy().into())).into(),
                ]),
                BTreeMap::new(),
            )
        }
    }

    #[test]
    fn operations_make_what_the_builder_puts_and_edit_their_args() -> anyhow::Result<()> {
        let mut builder = Standalone::new();
        let mut op = Step::with("top", Datum::from(DatumPlane::yz()));
        op.apply(&mut builder)?;
        assert!(builder.world.datums.contains_key("top"));
        assert!(op.apply(&mut builder).is_err());

        let world = Arc::new(builder.world.clone());
        let cache = Cache::default();
        let context = EditContext::standalone(&world, &cache);
        let edit = op.args.visualize_edit(&context, &());
        assert!(edit.handles.is_empty());
        let Widget::VBox(vbox) = edit.dialog else {
            anyhow::bail!("expected a vbox");
        };
        let Some(Widget::Button(button)) = vbox.children.first() else {
            anyhow::bail!("expected a button");
        };
        op.args = button.click().args.expect("new arguments");
        assert_eq!(op.args, Datum::Plane(DatumPlane::xy()));
        Ok(())
    }
}

#[cfg(test)]
mod attempted_tests {
    use super::*;

    #[test]
    fn what_a_failed_step_got_is_found_through_what_is_said_of_it() {
        let made = Made {
            bodies: vec![(
                "sheet".to_owned(),
                Box::new(|_: &mut crate::world::topo::Topo, _: &str| anyhow::Ok(()))
                    as Box<dyn Shape>,
            )],
            ..Made::default()
        };
        let error = anyhow::Error::new(Attempted::of(&made, "off by 1e-3".into()))
            .context("operation \"loft1\"");
        let found = Attempted::in_error(&error).expect("the attempt");
        assert_eq!(found.why, "off by 1e-3");
        assert_eq!(format!("{error:#}"), "operation \"loft1\": off by 1e-3");
        assert!(Attempted::in_error(&anyhow::anyhow!("plain")).is_none());
    }
}
