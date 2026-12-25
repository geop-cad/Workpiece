//! The [`HarnessDiagram`] step: a wire harness said in a diagram. The
//! components stand on a sheet as boxes with their ports; a wire is
//! dragged from port to port, in a type that fits what the pins carry,
//! or in one that is chosen. What is placed and routed in the assembly
//! shows as that; what does not go together is said.

pub(crate) mod diagram;
mod export;
mod inspect;
pub(crate) mod pick;
mod presets;
mod said;

use std::rc::Rc;

use workpiece_core::handles::{Board, CanvasEvent, CanvasEventKind, CanvasShape, Ink, Tone};
use workpiece_core::math::Point2;
use workpiece_core::widgets::{Choice, FileInput, Group, HBox, Label, Mood, ToolButton, Widget};
use workpiece_core::world::harness::{
    Component, ComponentPart, ComponentPort, Gravity, Harness, HarnessWire, WireEnd,
};
use workpiece_core::{
    Builder, Edit, EditContext, EditVisualization, Hotkey, Key, Made, Operation, Source,
};
use workpiece_ops_standard::{Entry, StandardKind, ports_of};

use diagram::{Diagram, MARGIN, Paper, Spot, Status, box_size};

/// The arguments of [`HarnessDiagram`].
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, try_from = "said::Said")]
pub struct HarnessArgs {
    /// What the diagram says.
    pub harness: Harness,
    /// The sheet it is on.
    pub paper: Paper,
}

/// A wire harness, said in a diagram: see the module's documentation.
pub type HarnessDiagram = workpiece_core::Step<HarnessArgs>;

/// What of a diagram is selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selected {
    /// A component, by its id.
    Component(String),
    /// A wire, by its id.
    Wire(String),
    /// A type of wire, by its id.
    Kind(String),
}

/// What is dragged on a diagram.
#[derive(Debug, Clone, PartialEq)]
pub enum Dragged {
    /// A component, by its id, held at this far from its corner.
    Component(String, [f64; 2]),
    /// A new wire, from a port, its other end at the pointer.
    Wire(Spot, [f64; 2]),
}

/// What is going on while a diagram is edited.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HarnessState {
    /// What is selected.
    pub selected: Option<Selected>,
    /// What is dragged.
    pub dragged: Option<Dragged>,
    /// What the pointer is on.
    pub hover: Option<Spot>,
    /// Whether components are being added from the library, and the
    /// family of parts that shows of it.
    pub adding: Option<Option<workpiece_ops_standard::Family>>,
    /// The type new wires get, by its id; what fits their ports while
    /// none is chosen.
    pub kind: Option<String>,
    /// Why what was asked last was not done.
    pub refused: Option<String>,
}

type Change = Edit<HarnessArgs, HarnessState>;

/// The diagram as it is worked on.
struct Bench {
    args: HarnessArgs,
    state: HarnessState,
    laid: Diagram,
    status: Status,
}

impl Bench {
    /// The state with `selected` selected and nothing else going on.
    fn selecting(&self, selected: Option<Selected>) -> HarnessState {
        HarnessState {
            selected,
            kind: self.state.kind.clone(),
            hover: self.state.hover.clone(),
            ..HarnessState::default()
        }
    }

    /// The diagram changed by `f`, what is selected as it is.
    fn changed(&self, f: impl FnOnce(&mut Harness)) -> Change {
        let mut args = self.args.clone();
        f(&mut args.harness);
        Edit::args(args)
    }

    /// The same, with the state `state` after it.
    fn changed_to(&self, state: HarnessState, f: impl FnOnce(&mut Harness)) -> Change {
        let mut args = self.args.clone();
        f(&mut args.harness);
        Edit::both(args, state)
    }

    /// Nothing done, and why.
    fn refused(&self, why: impl Into<String>) -> Change {
        Edit::state(HarnessState {
            refused: Some(why.into()),
            dragged: None,
            ..self.state.clone()
        })
    }
}

impl workpiece_core::Arguments for HarnessArgs {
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

/// The ports of a part as those of a component.
fn ports(
    of: &std::collections::BTreeMap<String, workpiece_core::world::Port>,
) -> Vec<ComponentPort> {
    of.iter()
        .map(|(name, port)| ComponentPort::of(name, port))
        .collect()
}

/// The part of the library of `kind` and `size` as a component.
pub(crate) fn library(kind: StandardKind, size: &str) -> Component {
    Component {
        name: kind.label().to_owned(),
        part: ComponentPart::Library {
            kind: kind.name(),
            size: size.to_owned(),
            designation: kind.designation(size, 0.0),
        },
        ports: ports(&ports_of(kind, size)),
        ..Component::default()
    }
}

/// The first place on `paper` where the box of `component` stands clear
/// of the others of `harness`, by its upper left corner: column by
/// column.
fn free(harness: &Harness, paper: Paper, component: &Component) -> Option<[f64; 2]> {
    let [width, height] = paper.size();
    let [w, h] = box_size(component);
    let apart = 45.0;
    let taken: Vec<([f64; 2], [f64; 2])> = harness
        .components
        .iter()
        .map(|c| (c.at, box_size(c)))
        .collect();
    let mut x = MARGIN + 6.0;
    while x + w <= width - MARGIN {
        let mut y = MARGIN + 6.0;
        while y + h <= height - MARGIN {
            let clear = taken.iter().all(|(at, size)| {
                x >= at[0] + size[0] + apart
                    || at[0] >= x + w + apart
                    || y >= at[1] + size[1] + 8.0
                    || at[1] >= y + h + 8.0
            });
            if clear {
                return Some([x, y]);
            }
            y += 4.0;
        }
        x += 6.0;
    }
    None
}

impl HarnessArgs {
    /// Puts `component` on the sheet, where there is room (on a larger
    /// sheet, where there is none); its id.
    pub fn add(&mut self, mut component: Component) -> String {
        component.id = self.harness.fresh_component();
        component.name = self.harness.fresh_name(&component.name);
        let sheets = Paper::ALL.into_iter().filter(|p| *p >= self.paper);
        let place = sheets
            .into_iter()
            .find_map(|p| Some((p, free(&self.harness, p, &component)?)));
        // (On the largest sheet, full: over the others, to be dragged.)
        (self.paper, component.at) = place.unwrap_or((Paper::A0, [MARGIN, MARGIN]));
        let id = component.id.clone();
        self.harness.components.push(component);
        id
    }

    /// Joins the ports (or single pins) `from` and `to` with a new wire:
    /// of the type `kind` where that has as many conductors, else of one
    /// that fits what they carry. Its id; or why there is none.
    pub fn connect(
        &mut self,
        from: &Spot,
        to: &Spot,
        kind: Option<&str>,
    ) -> Result<String, String> {
        let (Spot::Port(a, port_a, pin_a), Spot::Port(b, port_b, pin_b)) = (from, to) else {
            return Err("a wire goes from a port to a port".to_owned());
        };
        if (a, port_a) == (b, port_b) {
            return Err("a wire goes from one port to another".to_owned());
        }
        let end = |component: &str, port: &str| WireEnd {
            component: component.to_owned(),
            port: port.to_owned(),
            pins: Vec::new(),
        };
        let ends = [end(a, port_a), end(b, port_b)];
        let harness = &self.harness;
        let (Some(pa), Some(pb)) = (harness.port(&ends[0]), harness.port(&ends[1])) else {
            return Err("a wire goes from a port to a port".to_owned());
        };
        let pairs = match (pin_a, pin_b) {
            (Some(i), Some(j)) => vec![[*i, *j]],
            // One pin, to the one it goes with best on the other port.
            (Some(i), None) => vec![[*i, best(pa, *i, pb)]],
            (None, Some(j)) => vec![[best(pb, *j, pa), *j]],
            (None, None) => harness.joined(&ends[0], &ends[1]),
        };
        self.join(ends, &pairs, kind)
    }

    /// A new wire between `ends`, joining the pins `pairs`: see
    /// [`connect`](Self::connect).
    fn join(
        &mut self,
        mut ends: [WireEnd; 2],
        pairs: &[[usize; 2]],
        kind: Option<&str>,
    ) -> Result<String, String> {
        let harness = &self.harness;
        let (Some(pa), Some(pb)) = (harness.port(&ends[0]), harness.port(&ends[1])) else {
            return Err("a wire goes from a port to a port".to_owned());
        };
        let chosen = kind
            .and_then(|id| harness.kind(id))
            .filter(|t| t.conductors.len() == pairs.len())
            .map(|t| t.id.clone());
        let fitting = presets::fitting(pa, pb, pairs);
        for (which, end) in ends.iter_mut().enumerate() {
            // (One after the other from the first: nothing to say.)
            if pairs.iter().enumerate().any(|(k, pair)| pair[which] != k) {
                end.pins = pairs.iter().map(|pair| pair[which]).collect();
            }
        }
        let kind = chosen.unwrap_or_else(|| presets::taken_up(&mut self.harness, fitting));
        let (id, label) = self.harness.fresh_wire();
        self.harness.wires.push(HarnessWire {
            id: id.clone(),
            label,
            kind,
            ends,
        });
        Ok(id)
    }

    /// Takes `selected` away: a component with the wires that go to it.
    /// Why not, where it cannot go.
    pub fn remove(&mut self, selected: &Selected) -> Result<(), String> {
        let harness = &mut self.harness;
        match selected {
            Selected::Component(id) => {
                harness.components.retain(|c| c.id != *id);
                harness
                    .wires
                    .retain(|w| w.ends.iter().all(|e| e.component != *id));
            }
            Selected::Wire(id) => harness.wires.retain(|w| w.id != *id),
            Selected::Kind(id) => {
                let used = harness.wires.iter().filter(|w| w.kind == *id).count();
                if used > 0 {
                    return Err(format!(
                        "{} of this type: give them another first",
                        match used {
                            1 => "a wire is".to_owned(),
                            n => format!("{n} wires are"),
                        }
                    ));
                }
                harness.types.retain(|t| t.id != *id);
            }
        }
        Ok(())
    }
}

/// The pin of `there` that the pin `pin` of `here` goes with best: the
/// first, where it goes with none.
fn best(here: &ComponentPort, pin: usize, there: &ComponentPort) -> usize {
    let Some(pin) = here.pins.get(pin) else {
        return 0;
    };
    (0..there.pins.len())
        .max_by_key(|&k| (pin.likes(&there.pins[k]), std::cmp::Reverse(k)))
        .unwrap_or(0)
}

/// What the pointer does on the sheet.
fn handle(bench: &Bench, event: CanvasEvent) -> Option<Change> {
    let state = &bench.state;
    let reach = 5.0 * event.view.pixel;
    let spot = bench.laid.spot(event.at, reach);
    let to = |state: HarnessState| Some(Edit::state(state));
    match event.kind {
        CanvasEventKind::Hover => (spot != state.hover).then(|| {
            Edit::state(HarnessState {
                hover: spot,
                ..state.clone()
            })
        }),
        CanvasEventKind::Press => {
            let dragged = match spot.clone()? {
                Spot::Component(id) => {
                    let at = bench.args.harness.component(&id)?.at;
                    let held = [event.at.x - at[0], bench.laid.size[1] - event.at.y - at[1]];
                    Dragged::Component(id, held)
                }
                port @ Spot::Port(..) => Dragged::Wire(port, event.at.to_array()),
                Spot::Wire(_) => return None,
            };
            to(HarnessState {
                dragged: Some(dragged),
                refused: None,
                ..state.clone()
            })
        }
        CanvasEventKind::Drag => match state.dragged.clone()? {
            Dragged::Component(id, held) => {
                let k = bench
                    .args
                    .harness
                    .components
                    .iter()
                    .position(|c| c.id == id)?;
                let size = box_size(&bench.args.harness.components[k]);
                let to = [
                    event.at.x - held[0],
                    bench.laid.size[1] - event.at.y - held[1],
                ];
                // (To the millimetre, and on the sheet.)
                let at: [f64; 2] = std::array::from_fn(|i| {
                    let most = (bench.laid.size[i] - MARGIN - size[i]).max(MARGIN);
                    to[i].round().clamp(MARGIN, most)
                });
                let after = HarnessState {
                    selected: Some(Selected::Component(id)),
                    adding: None,
                    ..state.clone()
                };
                Some(bench.changed_to(after, |h| h.components[k].at = at))
            }
            Dragged::Wire(from, _) => to(HarnessState {
                dragged: Some(Dragged::Wire(from, event.at.to_array())),
                hover: spot,
                ..state.clone()
            }),
        },
        CanvasEventKind::Release => match state.dragged.clone()? {
            Dragged::Component(..) => to(HarnessState {
                dragged: None,
                ..state.clone()
            }),
            Dragged::Wire(from, _) => {
                let still = HarnessState {
                    dragged: None,
                    ..state.clone()
                };
                match spot {
                    Some(at @ Spot::Port(..)) if at != from => {
                        let mut args = bench.args.clone();
                        match args.connect(&from, &at, state.kind.as_deref()) {
                            Ok(id) => Some(Edit::both(
                                args,
                                HarnessState {
                                    selected: Some(Selected::Wire(id)),
                                    ..still
                                },
                            )),
                            Err(why) => Some(bench.refused(why)),
                        }
                    }
                    _ => to(still),
                }
            }
        },
        CanvasEventKind::Click => {
            let selected = spot.map(|spot| match spot {
                Spot::Component(id) | Spot::Port(id, ..) => Selected::Component(id),
                Spot::Wire(id) => Selected::Wire(id),
            });
            to(bench.selecting(selected))
        }
        _ => None,
    }
}

/// What is said beside the pointer.
fn tip(harness: &Harness, laid: &Status, spot: Option<&Spot>) -> Option<String> {
    Some(match spot? {
        Spot::Component(id) => {
            let c = harness.component(id)?;
            match laid.placed.get(id) {
                Some(step) => format!("{}: placed as {step}", c.name),
                None => format!("{}: to place", c.name),
            }
        }
        Spot::Port(id, port, pin) => {
            let c = harness.component(id)?;
            let p = c.port(port)?;
            match pin.and_then(|k| p.pins.get(k)) {
                Some(pin) => format!("{} › {port} › {}", c.name, pin.words()),
                None => format!("{} › {port}: {}", c.name, p.connector),
            }
        }
        Spot::Wire(id) => {
            let wire = harness.wire(id)?;
            let mut said = format!(
                "{}: {} to {}",
                wire.label,
                harness.end_said(&wire.ends[0]),
                harness.end_said(&wire.ends[1])
            );
            for problem in harness.problems().iter().filter(|p| p.wire == *id) {
                said.push('\n');
                said.push_str(&problem.text);
            }
            said
        }
    })
}

/// What is drawn over the sheet: `selected` and `hover` marked, and what
/// is wrong with the wires.
pub(crate) fn marks(
    harness: &Harness,
    laid: &Diagram,
    selected: Option<&Spot>,
    hover: Option<&Spot>,
) -> Vec<CanvasShape> {
    let mut shapes = Vec::new();
    let mut mark = |spot: &Spot, tone: Tone, width: f32| {
        for points in laid.outline(spot) {
            shapes.push(CanvasShape::Polyline {
                points,
                tone,
                width,
                dashed: false,
            });
        }
    };
    if let Some(spot) = hover {
        mark(spot, Tone::Hover, 1.5);
    }
    if let Some(spot) = selected {
        mark(spot, Tone::Selected, 2.5);
    }
    let mut said = std::collections::BTreeSet::new();
    for problem in harness.problems() {
        let tone = match problem.gravity {
            Gravity::Error => Tone::Conflict,
            Gravity::Warning => Tone::Hover,
        };
        if said.insert(problem.wire.clone())
            && let Some(at) = laid.at(&Spot::Wire(problem.wire))
        {
            shapes.push(CanvasShape::Text {
                at: at + Point2::new(0.0, 4.5),
                along: Point2::X,
                text: "!".into(),
                upper: String::new(),
                lower: String::new(),
                tone,
                badge: true,
            });
        }
    }
    shapes
}

/// The tools of the workbench.
fn ribbon(bench: &Rc<Bench>, context: &EditContext<'_>) -> Widget<Change> {
    let state = &bench.state;
    let on = bench.clone();
    let library = ToolButton::new(
        "standard",
        "Component",
        Hotkey::key('A'),
        move || {
            Edit::state(HarnessState {
                adding: match on.state.adding {
                    Some(_) => None,
                    None => Some(None),
                },
                ..on.selecting(None)
            })
        },
    )
    .active(state.adding.is_some())
    .large()
    .with_hint("Add components from the library: search it at the side, and click each that the harness joins");
    let on = bench.clone();
    let own = ToolButton::new("harness-own", "Own component", Hotkey::key('O'), move || {
        let mut args = on.args.clone();
        let id = args.add(Component {
            name: "Component".to_owned(),
            ports: vec![ComponentPort {
                name: "port".to_owned(),
                ..ComponentPort::default()
            }],
            ..Component::default()
        });
        Edit::both(args, on.selecting(Some(Selected::Component(id))))
    })
    .with_hint("A component said by its ports only: any part that has them is one, designated once it is placed");
    // A part of the project, with the ports it has.
    let on = bench.clone();
    let has = {
        // (Of every part there is: the one chosen is among them by the
        // time it is taken.)
        let known: Vec<(String, Vec<ComponentPort>)> = context
            .parts
            .wired()
            .iter()
            .map(|(path, has)| (path.clone(), ports(has)))
            .collect();
        move |path: &str| {
            known
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, has)| has.clone())
        }
    };
    let file = FileInput::new(
        "Of the project",
        "",
        workpiece_ops_instances::PART_EXTENSION,
        move |path: String| {
            let ports = has(&path).unwrap_or_default();
            if ports.is_empty() {
                return on.refused(format!(
                    "{path} has no ports: open it and say with the Port tool where a wire plugs in"
                ));
            }
            let mut args = on.args.clone();
            let stem = path.rsplit('/').next().unwrap_or(&path);
            let name = stem.strip_suffix(".wpc").unwrap_or(stem).to_owned();
            let id = args.add(Component {
                name,
                part: ComponentPart::File {
                    path: path.clone(),
                    variant: None,
                },
                ports,
                ..Component::default()
            });
            Edit::both(args, on.selecting(Some(Selected::Component(id))))
        },
    );
    // The type new wires get.
    let harness = &bench.args.harness;
    let mut options = vec!["That fits the ports".to_owned()];
    options.extend(harness.types.iter().map(|t| t.name.clone()));
    let at = state
        .kind
        .as_ref()
        .and_then(|id| harness.types.iter().position(|t| t.id == *id))
        .map_or(0, |k| k + 1);
    let on = bench.clone();
    let kinds = Choice::new("New wires", options, at, move |k| {
        let id = k
            .checked_sub(1)
            .and_then(|k| on.args.harness.types.get(k))
            .map(|t| t.id.clone());
        Edit::state(HarnessState {
            kind: id.clone(),
            ..on.selecting(id.map(Selected::Kind))
        })
    });
    let on = bench.clone();
    let kind = ToolButton::new("harness-wire-type", "Wire type", Hotkey::key('T'), move || {
        let mut args = on.args.clone();
        let mut new = workpiece_core::world::harness::WireType::default();
        presets::gauged(&mut new, 4);
        new.id = args.harness.fresh_type();
        let id = new.id.clone();
        args.harness.types.push(new);
        Edit::both(
            args,
            HarnessState {
                kind: Some(id.clone()),
                ..on.selecting(Some(Selected::Kind(id)))
            },
        )
    })
    .large()
    .with_hint("A new type of wire: its conductors and their colours, how thick it is, how tight it bends, its plugs. A wire that is drawn without one gets a type that fits its ports");
    let on = bench.clone();
    let delete = ToolButton::new("delete", "Delete", Hotkey::named(Key::Delete), move || {
        let Some(selected) = &on.state.selected else {
            return Edit::state(on.state.clone());
        };
        let mut args = on.args.clone();
        match args.remove(selected) {
            Ok(()) => Edit::both(args, on.selecting(None)),
            Err(why) => on.refused(why),
        }
    })
    .large()
    .with_hint("Take what is selected off the diagram; a component with its wires")
    .disabled(
        state
            .selected
            .is_none()
            .then(|| "Select a component, a wire or a type of wire".to_owned()),
    );
    let said = match &state.refused {
        Some(why) => Label::new("", why.clone(), Mood::Error),
        None => Label::new(
            "",
            "Drag from a port (or a pin) to another to wire them",
            Mood::Plain,
        ),
    };
    HBox::new(vec![
        Group::new("Components", vec![library.into(), own.into(), file.into()]).into(),
        Group::new("Wires", vec![kind.into(), kinds.into(), said.into()]).into(),
        Group::new("Edit", vec![delete.into()]).into(),
    ])
    .into()
}

/// The parts of the library that are wired up, of the family `family` if
/// one is chosen.
fn wired(family: Option<workpiece_ops_standard::Family>) -> Vec<Entry> {
    workpiece_ops_standard::catalogue()
        .into_iter()
        .filter(|e| e.kind.wired() && family.is_none_or(|f| e.kind.family() == f))
        .collect()
}

impl Operation for HarnessArgs {
    const KIND: &'static str = "Harness";
    type EditState = HarnessState;

    fn make<'a>(&'a self, id: &'a str, _: &dyn Builder) -> anyhow::Result<Made<'a>> {
        let mut made = Made::default();
        for problem in self.harness.problems() {
            made.warnings.push((id.to_owned(), problem.text));
        }
        made.harnesses.push((id.to_owned(), self.harness.clone()));
        Ok(made)
    }

    fn summary(&self) -> String {
        use workpiece_core::world::wiring::counted;
        format!(
            "{}, {}",
            counted(self.harness.components.len(), "component"),
            counted(self.harness.wires.len(), "wire")
        )
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        state: &HarnessState,
    ) -> EditVisualization<Change> {
        let status = Status::of(&context.parts.facts(), context.cache, context.step);
        let laid = Diagram::of(&self.harness, self.paper.size());
        let ink: Rc<Vec<Ink>> = Rc::new(laid.ink(&self.harness, &status));
        let bench = Rc::new(Bench {
            args: self.clone(),
            state: state.clone(),
            laid,
            status,
        });
        let on = bench.clone();
        let mut board = Board::new(bench.laid.size, ink.clone(), move |event| {
            handle(&on, event)
        });
        let on = bench.clone();
        board.draw = Rc::new(move |_| {
            let selected = match &on.state.selected {
                Some(Selected::Component(id)) => Some(Spot::Component(id.clone())),
                Some(Selected::Wire(id)) => Some(Spot::Wire(id.clone())),
                _ => None,
            };
            let mut shapes = marks(
                &on.args.harness,
                &on.laid,
                selected.as_ref(),
                on.state.hover.as_ref(),
            );
            if let Some(Dragged::Wire(from, to)) = &on.state.dragged
                && let Some(at) = on.laid.at(from)
            {
                // (From the side of its box towards the pointer.)
                let to = Point2::from_array(*to);
                let left = on
                    .laid
                    .outline(from)
                    .first()
                    .and_then(|o| o.first().copied())
                    .filter(|lo| to.x < (lo.x + at.x) / 2.0);
                let at = left.map_or(at, |lo| Point2::new(lo.x, at.y));
                shapes.push(CanvasShape::Polyline {
                    points: vec![at, to],
                    tone: Tone::Preview,
                    width: 2.5,
                    dashed: false,
                });
            }
            shapes
        });
        board.tip = tip(&self.harness, &bench.status, state.hover.as_ref());
        board.problem = state
            .refused
            .clone()
            .or_else(|| self.harness.problems().into_iter().next().map(|p| p.text));
        board.exports = export::exports(&bench, &ink);
        board.named = named(&self.harness, &bench.laid);
        EditVisualization::new(ribbon(&bench, context), Default::default())
            .with_inspector(Some(inspect::panel(&bench)))
            .on_board(board)
    }
}

/// Where what is on the diagram is, by name: a component by its name, a
/// port and a pin after it, a wire by its label.
pub(crate) fn named(harness: &Harness, laid: &Diagram) -> Vec<(String, Point2)> {
    let mut out = Vec::new();
    let mut put = |name: String, spot: Spot| {
        if let Some(at) = laid.at(&spot) {
            out.push((name, at));
        }
    };
    for c in &harness.components {
        put(c.name.clone(), Spot::Component(c.id.clone()));
        for port in &c.ports {
            let spot = |pin| Spot::Port(c.id.clone(), port.name.clone(), pin);
            let name = format!("{} › {}", c.name, port.name);
            put(name.clone(), spot(None));
            for (k, pin) in port.pins.iter().enumerate() {
                put(format!("{name} › {}", pin.name), spot(Some(k)));
            }
        }
    }
    for w in &harness.wires {
        put(w.label.clone(), Spot::Wire(w.id.clone()));
    }
    out
}
