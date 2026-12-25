//! The [`HarnessDiagram`] step: a wire harness said in a diagram. The
//! components stand on a sheet as boxes with their ports; a wire is
//! dragged from port to port, in a type that fits what the pins carry,
//! or in one that is chosen. What is placed and routed in the assembly
//! shows as that; what does not go together is said.

pub(crate) mod diagram;
mod export;
mod inspect;
pub(crate) mod pick;
pub(crate) mod presets;
mod said;

use std::rc::Rc;
use std::sync::Arc;

use workpiece_core::handles::{Board, CanvasEvent, CanvasEventKind, CanvasShape, Ink, Tone};
use workpiece_core::math::Point2;
use workpiece_core::widgets::{FileInput, Group, HBox, Label, Mood, ToolButton, Widget};
use workpiece_core::world::harness::{
    Component, ComponentPart, ComponentPort, Gravity, Harness, HarnessWire, Problem, WireEnd,
};
use workpiece_core::world::wiring::{Family, Pair, Pairing, Rules, counted};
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
    /// A connector of its own, by its place among them.
    Connector(usize),
    /// A rule about what goes together, by its place among them.
    Rule(usize),
}

/// What the next click on a diagram says, while a tool asks for one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pointing {
    /// Where a new wire starts; then, that being said, where it ends.
    Wire(Option<Spot>),
    /// The ports or the pins a new rule is about, one after the other.
    Rule(Option<Spot>),
    /// The pin that a conductor of a wire goes to: the wire by its id, the
    /// conductor by its place, and at which end.
    Pin(String, usize, usize),
}

/// What is dragged on a diagram.
#[derive(Debug, Clone, PartialEq)]
pub enum Dragged {
    /// A component, by its id, held at this far from its corner.
    Component(String, [f64; 2]),
    /// A new wire, from a port, its other end at the pointer.
    Wire(Spot, [f64; 2]),
    /// An end of a wire, held by a conductor: the wire by its id, which
    /// end and which conductor, and where the pointer is.
    End(String, usize, usize, [f64; 2]),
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
    /// What the next click is to say, if a tool asks for one.
    pub pointing: Option<Pointing>,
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
    /// What is wrong with it: by itself, and as its wires are cut.
    problems: Vec<Problem>,
}

/// What is wrong with `harness`, of which `status` is there: also with
/// how long its wires are.
fn problems(harness: &Harness, status: &Status) -> Vec<Problem> {
    let mut all = harness.problems();
    for wire in &harness.wires {
        let Some((_, Some(laid))) = status.routed.get(&wire.id) else {
            continue;
        };
        let Some(kind) = harness.kind(&wire.kind) else {
            continue;
        };
        let length = (laid - harness.onto_leads(wire)).max(0.0);
        if let Some(why) = kind.too_long(length, |l| status.length_said(l)) {
            all.push(Problem {
                gravity: Gravity::Warning,
                wire: wire.id.clone(),
                text: format!("{}: {why}", wire.label),
            });
        }
    }
    all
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

/// What the diagram has of a part: its ports, and the connectors of its
/// own that they have.
type OfPart = (Vec<ComponentPort>, Vec<Arc<Family>>);

/// The connectors of its own that a part with the ports `of` says.
fn connectors(
    of: &std::collections::BTreeMap<String, workpiece_core::world::Port>,
) -> Vec<Arc<Family>> {
    let mut all: Vec<Arc<Family>> = Vec::new();
    for own in of.values().filter_map(|port| port.own.as_ref()) {
        if all.iter().all(|f| f.name != own.name) {
            all.push(own.clone());
        }
    }
    all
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
            (Some(i), None) => vec![[*i, best(&harness.rules, pa, *i, pb)]],
            (None, Some(j)) => vec![[best(&harness.rules, pb, *j, pa), *j]],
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
        let fitting = presets::fitting(pa, pb, pairs, &harness.rules);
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

    /// Has the conductor `core` of the wire `id` go to the pin `pin` of
    /// the port at its end `which`; the conductor that was there takes the
    /// place it had.
    pub fn assign(&mut self, id: &str, which: usize, core: usize, pin: usize) {
        let cores = self
            .harness
            .wire(id)
            .and_then(|w| self.harness.kind(&w.kind))
            .map_or(1, |t| t.conductors.len());
        let Some(wire) = self.harness.wires.iter_mut().find(|w| w.id == id) else {
            return;
        };
        let end = &mut wire.ends[which];
        let mut pins: Vec<usize> = (0..cores).map(|c| end.pin(c).unwrap_or(c)).collect();
        if core >= pins.len() {
            return;
        }
        if let Some(other) = pins.iter().position(|q| *q == pin) {
            pins[other] = pins[core];
        }
        pins[core] = pin;
        end.pins = pins;
    }

    /// Has the end `which` of the wire `id`, held by its conductor `core`,
    /// go to `to`: to another pin of its port that conductor alone; to
    /// another port all of it, each conductor to the pin that goes best
    /// with the one at its other end.
    pub fn moved(&mut self, id: &str, which: usize, core: usize, to: &Spot) -> Result<(), String> {
        let Spot::Port(component, port, pin) = to else {
            return Err("a wire ends at a port".to_owned());
        };
        let harness = &self.harness;
        let wire = harness.wire(id).ok_or("that wire is gone")?;
        let is = |end: &WireEnd| end.component == *component && end.port == *port;
        if is(&wire.ends[which]) {
            if let Some(pin) = pin {
                self.assign(id, which, core, *pin);
            }
            return Ok(());
        }
        if is(&wire.ends[1 - which]) {
            return Err("a wire goes from one port to another".to_owned());
        }
        let mut end = WireEnd {
            component: component.clone(),
            port: port.clone(),
            pins: Vec::new(),
        };
        let rules = &harness.rules;
        let there = harness.port(&end).ok_or("that port is gone")?;
        let cores = harness.kind(&wire.kind).map_or(1, |t| t.conductors.len());
        let contacts = there.contacts(rules);
        if cores > contacts {
            return Err(format!(
                "{} has {}, and the wire {}",
                harness.end_said(&end),
                counted(contacts, "pin"),
                counted(cores, "conductor")
            ));
        }
        let far = &wire.ends[1 - which];
        let other = harness.port(far);
        // (The one it is held by first, onto the pin it is dropped on.)
        let mut pins: Vec<Option<usize>> = vec![None; cores];
        if let (Some(pin), Some(held)) = (pin, pins.get_mut(core)) {
            *held = Some(*pin);
        }
        let mut order: Vec<(u32, usize, usize)> = Vec::new();
        for k in 0..cores {
            let at = far.pin(k).and_then(|p| other?.pins.get(p));
            for (p, pin) in there.pins.iter().enumerate() {
                order.push((at.map_or(0, |at| rules.likes(at, pin)), k, p));
            }
        }
        order.sort_by_key(|&(likes, k, p)| (std::cmp::Reverse(likes), k, p));
        for (likes, k, p) in order {
            if likes > 0 && pins[k].is_none() && !pins.contains(&Some(p)) {
                pins[k] = Some(p);
            }
        }
        // (Those that go with none: onto what is left, in order.)
        for k in 0..cores {
            if pins[k].is_none() {
                pins[k] = (0..contacts).find(|p| !pins.contains(&Some(*p)));
            }
        }
        let pins: Vec<usize> = pins.into_iter().flatten().collect();
        if pins.iter().enumerate().any(|(k, p)| k != *p) {
            end.pins = pins;
        }
        if let Some(wire) = self.harness.wires.iter_mut().find(|w| w.id == id) {
            wire.ends[which] = end;
        }
        Ok(())
    }

    /// Says by a new rule the other of what holds now of the two that `a`
    /// and `b` are: ports (of their connectors), or pins; which it is
    /// among the rules.
    pub fn rule(&mut self, a: &Spot, b: &Spot) -> Result<usize, String> {
        let harness = &mut self.harness;
        let (Spot::Port(ca, pa, ia), Spot::Port(cb, pb, ib)) = (a, b) else {
            return Err("a rule is about two ports, or two pins: click those".to_owned());
        };
        let port = |c: &str, p: &str| {
            harness
                .component(c)
                .and_then(|c| c.port(p))
                .ok_or_else(|| "that port is gone".to_owned())
        };
        let (x, y) = (port(ca, pa)?, port(cb, pb)?);
        let rules = &harness.rules;
        let pair = match (ia, ib) {
            (Some(i), Some(j)) => {
                let (Some(i), Some(j)) = (x.pins.get(*i), y.pins.get(*j)) else {
                    return Err("that pin is gone".to_owned());
                };
                Pair {
                    of: Pairing::Pins,
                    names: [i.name.clone(), j.name.clone()],
                    goes: rules.clash(i, j).is_some(),
                    why: String::new(),
                }
            }
            (None, None) => {
                if x.connector.trim().is_empty() || y.connector.trim().is_empty() {
                    return Err(
                        "a port with no connector said: say first which one it has".to_owned()
                    );
                }
                let family = |words: &str| {
                    rules
                        .read(words)
                        .map_or_else(|| words.trim().to_owned(), |f| f.family.name.clone())
                };
                let names = [family(&x.connector), family(&y.connector)];
                // (Whether their halves go together, whichever is which.)
                let plug = |port: &ComponentPort| match rules.read(&port.connector) {
                    Some(f) => f.mate(port.contacts(rules)).words(),
                    None => port.connector.clone(),
                };
                Pair {
                    of: Pairing::Connectors,
                    names,
                    goes: rules.goes(&plug(x), &y.connector).is_err(),
                    why: String::new(),
                }
            }
            _ => {
                return Err(
                    "a rule is about two ports, by their names, or about two pins: not one of each"
                        .to_owned(),
                );
            }
        };
        // (Said already: that one, the other way about.)
        let known = harness.rules.pairs.iter().position(|p| {
            p.of == pair.of
                && (p.names == pair.names
                    || p.names == [pair.names[1].clone(), pair.names[0].clone()])
        });
        if let Some(k) = known {
            harness.rules.pairs[k].goes = pair.goes;
            return Ok(k);
        }
        harness.rules.pairs.push(pair);
        Ok(harness.rules.pairs.len() - 1)
    }

    /// Has its own connector `k` be `family`: called anew, everything that
    /// says it by its name says it by the new one. Why not, where it
    /// cannot be.
    pub fn connector(&mut self, k: usize, family: Family) -> Result<(), String> {
        let harness = &mut self.harness;
        let was = harness
            .rules
            .connectors
            .get(k)
            .cloned()
            .ok_or("that connector is gone")?;
        // (Only a name that is one, and no other's.)
        let taken = harness
            .rules
            .connectors
            .iter()
            .enumerate()
            .any(|(j, f)| j != k && f.name.eq_ignore_ascii_case(&family.name));
        if family.name.trim().is_empty() {
            return Err("a connector has a name".to_owned());
        }
        if taken {
            return Err(format!("there is a connector {} already", family.name));
        }
        if family.name != was.name
            && let Some(says) = harness.components.iter().find(|c| {
                c.part != ComponentPart::Any
                    && c.ports.iter().any(|p| {
                        let read = harness.rules.read(&p.connector);
                        read.is_some_and(|f| f.family.name == was.name)
                    })
            })
        {
            return Err(format!(
                "{} calls its connector {}: call it anew there, then take the ports from the part again",
                says.name, was.name
            ));
        }
        let before = harness.rules.clone();
        let family = Arc::new(family);
        let again = |words: &mut String| {
            if let Some(mut fitting) = before.read(words)
                && fitting.family.name == was.name
            {
                if fitting.contacts == was.contacts {
                    fitting.contacts = family.contacts;
                }
                fitting.family = family.clone();
                *words = fitting.words();
            }
        };
        if was.name != family.name || was.contacts != family.contacts {
            let ports = harness.components.iter_mut().flat_map(|c| {
                // (A part's own ports say what the part says.)
                let own = c.part == ComponentPart::Any;
                c.ports.iter_mut().filter(move |_| own)
            });
            for port in ports {
                again(&mut port.connector);
            }
            for plug in harness.types.iter_mut().flat_map(|t| &mut t.plugs) {
                again(plug);
            }
        }
        if was.name != family.name {
            let rules = &mut harness.rules;
            let pairs = rules
                .pairs
                .iter_mut()
                .filter(|p| p.of == Pairing::Connectors);
            for name in pairs.flat_map(|p| &mut p.names) {
                if name.trim().eq_ignore_ascii_case(&was.name) {
                    name.clone_from(&family.name);
                }
            }
            for other in &mut rules.connectors {
                if other.goes_into.contains(&was.name) {
                    for name in &mut Arc::make_mut(other).goes_into {
                        if *name == was.name {
                            name.clone_from(&family.name);
                        }
                    }
                }
            }
        }
        harness.rules.connectors[k] = family;
        Ok(())
    }

    /// Has the component `k` be the part `path` as it is now, or its
    /// variant `variant`: with the ports `ports` and the connectors `own`
    /// that it says; the wires whose port it has still go there.
    pub fn from_part(
        &mut self,
        k: usize,
        variant: Option<String>,
        ports: Vec<ComponentPort>,
        own: &[Arc<Family>],
    ) {
        let harness = &mut self.harness;
        let Some(component) = harness.components.get_mut(k) else {
            return;
        };
        if let ComponentPart::File { variant: is, .. } = &mut component.part {
            *is = variant;
        }
        component.ports = ports;
        for family in own {
            let known = &mut harness.rules.connectors;
            match known
                .iter_mut()
                .find(|f| f.name.eq_ignore_ascii_case(&family.name))
            {
                Some(was) => was.clone_from(family),
                None => known.push(family.clone()),
            }
        }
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
            Selected::Connector(k) => {
                let Some(gone) = harness.rules.connectors.get(*k) else {
                    return Ok(());
                };
                let is = |words: &str| {
                    harness
                        .rules
                        .read(words)
                        .is_some_and(|f| f.family.name == gone.name)
                };
                let ports = harness.components.iter().flat_map(|c| &c.ports);
                let used = ports.filter(|p| is(&p.connector)).count()
                    + harness
                        .types
                        .iter()
                        .flat_map(|t| &t.plugs)
                        .filter(|p| is(p))
                        .count();
                if used > 0 {
                    return Err(format!(
                        "{} is said by {}: give them another connector first",
                        gone.name,
                        counted(used, "port or plug")
                    ));
                }
                harness.rules.connectors.remove(*k);
            }
            Selected::Rule(k) => {
                if *k < harness.rules.pairs.len() {
                    harness.rules.pairs.remove(*k);
                }
            }
        }
        Ok(())
    }
}

/// The pin of `there` that the pin `pin` of `here` goes with best: the
/// first, where it goes with none.
fn best(rules: &Rules, here: &ComponentPort, pin: usize, there: &ComponentPort) -> usize {
    let Some(pin) = here.pins.get(pin) else {
        return 0;
    };
    (0..there.pins.len())
        .max_by_key(|&k| (rules.likes(pin, &there.pins[k]), std::cmp::Reverse(k)))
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
            // (An end of the wire that is selected, by its handle.)
            if let Some(Selected::Wire(id)) = &state.selected
                && let Some((which, core, _)) = bench
                    .laid
                    .knobs(id)
                    .into_iter()
                    .map(|(which, core, at)| (which, core, at.distance(event.at)))
                    .filter(|(_, _, d)| *d <= reach.clamp(KNOB, 2.0))
                    .min_by(|a, b| a.2.total_cmp(&b.2))
            {
                return to(HarnessState {
                    dragged: Some(Dragged::End(id.clone(), which, core, event.at.to_array())),
                    refused: None,
                    ..state.clone()
                });
            }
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
            Dragged::End(id, which, core, _) => to(HarnessState {
                dragged: Some(Dragged::End(id, which, core, event.at.to_array())),
                hover: spot,
                ..state.clone()
            }),
        },
        CanvasEventKind::Release => match state.dragged.clone()? {
            Dragged::Component(..) => to(HarnessState {
                dragged: None,
                ..state.clone()
            }),
            Dragged::End(id, which, core, _) => {
                let still = HarnessState {
                    dragged: None,
                    ..state.clone()
                };
                let Some(at @ Spot::Port(..)) = spot else {
                    return to(still);
                };
                let mut args = bench.args.clone();
                Some(match args.moved(&id, which, core, &at) {
                    Ok(()) => Edit::both(args, still),
                    Err(why) => bench.refused(why),
                })
            }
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
        CanvasEventKind::Click if state.pointing.is_some() => pointed(bench, spot),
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

/// How near a wire's handle is grabbed, in millimetres of the sheet.
const KNOB: f64 = 1.4;

/// What a click on `spot` does while a tool asks for one.
fn pointed(bench: &Bench, spot: Option<Spot>) -> Option<Change> {
    let state = &bench.state;
    let pointing = state.pointing.clone()?;
    let going_on = |pointing: Option<Pointing>, selected: Option<Selected>| HarnessState {
        pointing,
        ..bench.selecting(selected)
    };
    let Some(at @ Spot::Port(..)) = spot else {
        return Some(bench.refused("click a port, or a pin of one"));
    };
    let mut args = bench.args.clone();
    Some(match pointing {
        Pointing::Wire(None) => Edit::state(going_on(Some(Pointing::Wire(Some(at))), None)),
        Pointing::Rule(None) => Edit::state(going_on(Some(Pointing::Rule(Some(at))), None)),
        Pointing::Wire(Some(from)) => match args.connect(&from, &at, state.kind.as_deref()) {
            // (On with the next.)
            Ok(id) => Edit::both(
                args,
                going_on(Some(Pointing::Wire(None)), Some(Selected::Wire(id))),
            ),
            Err(why) => bench.refused(why),
        },
        Pointing::Rule(Some(from)) => match args.rule(&from, &at) {
            Ok(k) => Edit::both(args, going_on(None, Some(Selected::Rule(k)))),
            Err(why) => bench.refused(why),
        },
        Pointing::Pin(id, core, which) => {
            let end = &bench.args.harness.wire(&id)?.ends[which];
            match &at {
                Spot::Port(c, p, Some(pin)) if *c == end.component && *p == end.port => {
                    args.assign(&id, which, core, *pin);
                    Edit::both(args, going_on(None, Some(Selected::Wire(id))))
                }
                _ => bench.refused(format!(
                    "click a pin of {}; to have the wire end elsewhere, drag its end there",
                    bench.args.harness.end_said(end)
                )),
            }
        }
    })
}

/// What is said beside the pointer.
fn tip(
    harness: &Harness,
    problems: &[Problem],
    laid: &Status,
    spot: Option<&Spot>,
) -> Option<String> {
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
            for problem in problems.iter().filter(|p| p.wire == *id) {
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
    problems: &[Problem],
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
    for problem in problems {
        let tone = match problem.gravity {
            Gravity::Error => Tone::Conflict,
            Gravity::Warning => Tone::Hover,
        };
        if said.insert(problem.wire.clone())
            && let Some(at) = laid.at(&Spot::Wire(problem.wire.clone()))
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
        let known: Vec<(String, OfPart)> = context
            .parts
            .wired()
            .iter()
            .map(|(path, has)| (path.clone(), (ports(has), connectors(has))))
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
            let (ports, own) = has(&path).unwrap_or_default();
            if ports.is_empty() {
                return on.refused(format!(
                    "{path} has no ports: open it and say with the Port tool where a wire plugs in"
                ));
            }
            let mut args = on.args.clone();
            for connector in &own {
                args.harness.rules.take_up(connector);
            }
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
    // Wires drawn by clicking, one pin and the other.
    let tool = |pointing: Pointing, on_now: bool| {
        let on = bench.clone();
        move || {
            Edit::state(HarnessState {
                pointing: (!on_now).then(|| pointing.clone()),
                ..on.selecting(None)
            })
        }
    };
    let wiring = matches!(state.pointing, Some(Pointing::Wire(_)));
    let draw = ToolButton::new(
        "harness-wire",
        "Draw wires",
        Hotkey::key('W'),
        tool(Pointing::Wire(None), wiring),
    )
    .active(wiring)
    .with_hint("Click a port, or one pin of it, then the one it is wired to. Without this tool, a wire is dragged from one to the other");
    let ruling = matches!(state.pointing, Some(Pointing::Rule(_)));
    let rule = ToolButton::new(
        "wiring-rule",
        "Rule",
        Hotkey::key('R'),
        tool(Pointing::Rule(None), ruling),
    )
    .active(ruling)
    .with_hint("Click two ports, or two pins: the rule says that their connectors, or pins of these names, go together where they are taken not to, and that they do not where they are taken to");
    let on = bench.clone();
    let connector = ToolButton::new("wiring-connector", "Connector", Hotkey::key('C'), move || {
        let mut args = on.args.clone();
        let own = crate::connector::fresh(&args.harness.rules);
        args.harness.rules.connectors.push(Arc::new(own));
        let k = args.harness.rules.connectors.len() - 1;
        Edit::both(args, on.selecting(Some(Selected::Connector(k))))
    })
    .with_hint("A connector of your own: what it is called, how many contacts it has, what goes into it and how much it carries");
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
    let delete =
        ToolButton::new("delete", "Delete", Hotkey::named(Key::Delete), move || {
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
        .disabled(state.selected.is_none().then(|| {
            "Select a component, a wire, a type of wire, a connector or a rule".to_owned()
        }));
    let harness = &bench.args.harness;
    let hint = match &state.pointing {
        Some(Pointing::Wire(None)) => "Click the port or the pin a wire starts at".to_owned(),
        Some(Pointing::Wire(Some(_))) => "Click the port or the pin it goes to".to_owned(),
        Some(Pointing::Rule(None)) => "Click the first port or pin the rule is about".to_owned(),
        Some(Pointing::Rule(Some(_))) => "Click the second".to_owned(),
        Some(Pointing::Pin(id, core, which)) => {
            let end = harness.wire(id).map(|w| harness.end_said(&w.ends[*which]));
            format!(
                "Click the pin of {} that conductor {} goes to",
                end.unwrap_or_default(),
                core + 1
            )
        }
        None if matches!(state.selected, Some(Selected::Wire(_))) => {
            "Drag a handle at the wire's end to another pin, or to another port".to_owned()
        }
        None => "Drag from a port (or a pin) to another to wire them".to_owned(),
    };
    let said = match &state.refused {
        Some(why) => Label::new("", why.clone(), Mood::Error),
        None => Label::new("", hint, Mood::Plain),
    };
    HBox::new(vec![
        Group::new("Components", vec![library.into(), own.into(), file.into()]).into(),
        Group::new("Wires", vec![kind.into(), draw.into(), said.into()]).into(),
        Group::new("What goes together", vec![connector.into(), rule.into()]).into(),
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
        let problems = problems(&self.harness, &status);
        let bench = Rc::new(Bench {
            problems,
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
                &on.problems,
                &on.laid,
                selected.as_ref(),
                on.state.hover.as_ref(),
            );
            // The handles of the wire that is selected.
            if let Some(Selected::Wire(id)) = &on.state.selected {
                for (which, core, at) in on.laid.knobs(id) {
                    let held = match (&on.state.dragged, &on.state.pointing) {
                        (Some(Dragged::End(_, w, c, _)), _) => (*w, *c) == (which, core),
                        (_, Some(Pointing::Pin(_, c, w))) => (*w, *c) == (which, core),
                        _ => false,
                    };
                    shapes.push(CanvasShape::Dot {
                        at,
                        tone: if held { Tone::Hover } else { Tone::Selected },
                        size: if held { 10.0 } else { 8.0 },
                    });
                    if held && let Some(Dragged::End(_, _, _, to)) = &on.state.dragged {
                        shapes.push(CanvasShape::Polyline {
                            points: vec![at, Point2::from_array(*to)],
                            tone: Tone::Preview,
                            width: 2.5,
                            dashed: false,
                        });
                    }
                }
            }
            // What was clicked first, of the two a tool asks for.
            if let Some(Pointing::Wire(Some(first)) | Pointing::Rule(Some(first))) =
                &on.state.pointing
            {
                for points in on.laid.outline(first) {
                    shapes.push(CanvasShape::Polyline {
                        points,
                        tone: Tone::Selected,
                        width: 2.5,
                        dashed: false,
                    });
                }
            }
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
        board.tip = tip(
            &self.harness,
            &bench.problems,
            &bench.status,
            state.hover.as_ref(),
        );
        board.problem = state
            .refused
            .clone()
            .or_else(|| bench.problems.first().map(|p| p.text.clone()));
        board.exports = export::exports(&bench, &ink);
        board.named = named(&self.harness, &bench.laid, state.selected.as_ref());
        EditVisualization::new(ribbon(&bench, context), Default::default())
            .with_inspector(Some(inspect::panel(&bench, context)))
            .on_board(board)
    }
}

/// Where what is on the diagram is, by name: a component by its name, a
/// port and a pin after it, a wire by its label; of the wire that is
/// `selected`, the handles of its conductors, at its start and its end.
pub(crate) fn named(
    harness: &Harness,
    laid: &Diagram,
    selected: Option<&Selected>,
) -> Vec<(String, Point2)> {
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
    if let Some(Selected::Wire(id)) = selected
        && let Some(wire) = harness.wire(id)
    {
        for (which, core, at) in laid.knobs(id) {
            let end = ["start", "end"][which];
            out.push((format!("{} › {} › {end}", wire.label, core + 1), at));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use workpiece_core::world::wiring::Pin;

    use super::*;

    fn component(name: &str, ports: &[(&str, &str, &str)]) -> Component {
        Component {
            name: name.into(),
            ports: ports
                .iter()
                .map(|(name, connector, pins)| ComponentPort {
                    name: (*name).into(),
                    connector: (*connector).into(),
                    pins: Pin::list(pins, 2.54, 1),
                    tail: None,
                })
                .collect(),
            ..Component::default()
        }
    }

    #[test]
    fn an_end_of_a_wire_is_moved_to_another_port() -> Result<(), String> {
        let mut args = HarnessArgs::default();
        let bus = "GND, 5V, SDA, SCL";
        let a = args.add(component("a", &[("bus", "Dupont 4-pin male", bus)]));
        let b = args.add(component(
            "b",
            &[
                ("one", "Dupont 4-pin male", "VCC 5V in, GND, SCL, SDA"),
                (
                    "two",
                    "Dupont 6-pin male",
                    "D9, SCL, SDA, NC, VCC 5V in, GND",
                ),
                ("small", "Dupont 2-pin male", "VCC 5V in, GND"),
            ],
        ));
        let port = |c: &str, p: &str, pin| Spot::Port(c.into(), p.into(), pin);
        let wire = args.connect(&port(&a, "bus", None), &port(&b, "one", None), None)?;
        assert_eq!(args.harness.problems(), []);
        // Each conductor to what goes with the pin at its other end.
        args.moved(&wire, 1, 0, &port(&b, "two", None))?;
        let end = args.harness.wires[0].ends[1].clone();
        assert_eq!(
            (end.port.as_str(), &end.pins[..]),
            ("two", &[5, 4, 2, 1][..])
        );
        assert_eq!(args.harness.problems(), []);
        // Dropped on a pin, the one it is held by goes there.
        args.moved(&wire, 1, 3, &port(&b, "one", Some(3)))?;
        assert_eq!(args.harness.wires[0].ends[1].pins[3], 3);
        // On a pin of its own port that conductor alone, the two swapped.
        args.moved(&wire, 1, 3, &port(&b, "one", Some(2)))?;
        assert_eq!(args.harness.problems(), []);
        // Not where it does not fit, nor onto its own other end.
        let before = args.clone();
        let why = args.moved(&wire, 1, 0, &port(&b, "small", None));
        assert!(why.is_err_and(|w| w.contains("2 pins")));
        assert!(args.moved(&wire, 1, 0, &port(&a, "bus", None)).is_err());
        assert_eq!(args, before);
        Ok(())
    }

    #[test]
    fn a_part_that_changed_gives_its_ports_anew() {
        let mut args = HarnessArgs::default();
        let mut gadget = component("gadget", &[("in", "Acme male", "GND, 5V in")]);
        gadget.part = ComponentPart::File {
            path: "gadget.wpc".into(),
            variant: None,
        };
        let family = |current| {
            Arc::new(Family {
                name: "Acme".into(),
                current: Some(current),
                ..Family::default()
            })
        };
        args.harness.rules.take_up(&family(1.0));
        args.add(gadget);
        // It is the part that says what its connector is called.
        let called = Family {
            name: "Beta".into(),
            ..Family::default()
        };
        assert!(args.connector(0, called).is_err());
        let now = component("", &[("in", "Acme male", "GND, 12V in")]).ports;
        args.from_part(0, Some("long".into()), now.clone(), &[family(2.0)]);
        assert_eq!(args.harness.components[0].ports, now);
        assert_eq!(args.harness.rules.connectors, [family(2.0)]);
        assert_eq!(
            diagram::part_said(&args.harness.components[0].part),
            "gadget.wpc [long]"
        );
    }
}
