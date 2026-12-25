//! A wire harness, as its diagram says it: the components it joins with
//! their ports, the types of wire, and the wires from port to port.
//!
//! The diagram is the one place all of this is said. A placed part is
//! *designated* as one of its components ([`World::designated`]), and a
//! routed wire is told by its name in the diagram: what plug it has, how
//! thick it is and what colour is read here, wherever it is drawn.
//!
//! [`World::designated`]: super::World::designated

use std::collections::BTreeMap;

use super::cable::Port;
use super::wiring::{Fitting, Manner, Pin, counted};

/// What part a component is.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub enum ComponentPart {
    /// Any with its ports: a part made or chosen later.
    #[default]
    Any,
    /// One of the library of standard parts.
    Library {
        /// Its kind, as a standard part's step writes it.
        kind: String,
        /// Its size.
        size: String,
        /// What a parts list calls it: what a part placed is told by.
        designation: String,
    },
    /// A part of the project.
    File {
        /// Its path.
        path: String,
        /// Its variant, if not the part as it is by default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        variant: Option<String>,
    },
}

/// A port of a component: what the part placed for it has to have.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct ComponentPort {
    /// Its name, as the part calls it.
    pub name: String,
    /// The connector it has (see [`Fitting`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub connector: String,
    /// Its pins, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<Pin>,
    /// How long a lead of its own it has, the connector at its end; none
    /// where the connector is on the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<f64>,
}

impl ComponentPort {
    /// The port `port` of a part, called `name` there.
    pub fn of(name: &str, port: &Port) -> Self {
        Self {
            name: name.to_owned(),
            connector: port.connector.clone(),
            pins: port.pins.clone(),
            tail: port.tail,
        }
    }

    /// How many contacts it has.
    pub fn contacts(&self) -> usize {
        match self.pins.len() {
            0 => Fitting::read(&self.connector).map_or(1, |f| f.contacts),
            n => n,
        }
    }

    /// Whether each of its pins may be wired by itself: a header's, a
    /// terminal's; a housing is plugged in whole.
    pub fn pin_by_pin(&self) -> bool {
        Fitting::read(&self.connector).is_none_or(|f| {
            matches!(
                f.family.manner,
                Manner::Row | Manner::Terminal | Manner::WireEnd
            )
        })
    }
}

/// A component of a harness.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Component {
    /// What it is told by; it stays when the component is renamed.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// What part it is.
    pub part: ComponentPart,
    /// Its ports.
    pub ports: Vec<ComponentPort>,
    /// Where it stands on the diagram: its upper left corner, in
    /// millimetres.
    pub at: [f64; 2],
}

impl Component {
    /// Its port `name`.
    pub fn port(&self, name: &str) -> Option<&ComponentPort> {
        self.ports.iter().find(|p| p.name == name)
    }
}

/// How the colour of a wire is broken by a second one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Pattern {
    /// It is not.
    #[default]
    Plain,
    /// A stripe along it.
    Stripe,
    /// A stripe that winds around it.
    Spiral,
    /// Rings, one after another.
    Rings,
}

/// A colour, and the one it is marked with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Colouring {
    /// The colour, as a screen has it.
    pub colour: [u8; 3],
    /// The colour it is marked with.
    #[serde(default)]
    pub mark: [u8; 3],
    /// How it is marked.
    #[serde(default)]
    pub pattern: Pattern,
}

impl Default for Colouring {
    fn default() -> Self {
        Self::plain([30, 30, 32])
    }
}

impl Colouring {
    /// One colour, not marked.
    pub const fn plain(colour: [u8; 3]) -> Self {
        Self {
            colour,
            mark: [255, 255, 255],
            pattern: Pattern::Plain,
        }
    }
}

/// A type of wire.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WireType {
    /// What it is told by.
    pub id: String,
    /// What it is called: `22 AWG silicone`.
    pub name: String,
    /// How thick it is, all of it.
    pub diameter: f64,
    /// How tight it may bend, measured to its middle.
    pub bend_radius: f64,
    /// Its conductors, in the order of the pins they go to.
    pub conductors: Vec<Colouring>,
    /// Its jacket, if its conductors are in one; without, they are
    /// twisted together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jacket: Option<Colouring>,
    /// The connectors at its start and at its end; one that is not said
    /// is what goes into the port there.
    #[serde(default)]
    pub plugs: [String; 2],
}

impl Default for WireType {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: "Wire".to_owned(),
            diameter: 1.7,
            bend_radius: 5.0,
            conductors: vec![Colouring::default()],
            jacket: None,
            plugs: Default::default(),
        }
    }
}

/// Where a wire of a harness ends.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct WireEnd {
    /// The component, by its id.
    pub component: String,
    /// Its port, by name.
    pub port: String,
    /// The pin each conductor goes to, by its place in the port; none
    /// said, the first conductor to the first pin and so on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<usize>,
}

impl WireEnd {
    /// The pin the conductor `k` goes to.
    pub fn pin(&self, k: usize) -> Option<usize> {
        if self.pins.is_empty() {
            Some(k)
        } else {
            self.pins.get(k).copied()
        }
    }
}

/// A wire of a harness.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HarnessWire {
    /// What it is told by; it stays when the wire is relabelled.
    pub id: String,
    /// What its label says: `W1`.
    pub label: String,
    /// Its type, by its id.
    pub kind: String,
    /// Where it starts and where it ends.
    pub ends: [WireEnd; 2],
}

/// How bad something is that is wrong with a harness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gravity {
    /// To be looked at.
    Warning,
    /// It does harm, or cannot be put together.
    Error,
}

/// Something wrong with a harness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// How bad it is.
    pub gravity: Gravity,
    /// The wire it is of, by its id.
    pub wire: String,
    /// What is wrong.
    pub text: String,
}

/// A wire harness (see the module's documentation).
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Harness {
    /// The components it joins.
    pub components: Vec<Component>,
    /// The types of wire it is made of.
    pub types: Vec<WireType>,
    /// Its wires.
    pub wires: Vec<HarnessWire>,
}

/// `stem` with the least number after it that none of `taken` has.
fn fresh<'a>(stem: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    (1..)
        .map(|n| format!("{stem}{n}"))
        .find(|id| taken.clone().all(|t| t != id))
        .expect("unbounded range")
}

impl Harness {
    /// The component `id`.
    pub fn component(&self, id: &str) -> Option<&Component> {
        self.components.iter().find(|c| c.id == id)
    }

    /// The type of wire `id`.
    pub fn kind(&self, id: &str) -> Option<&WireType> {
        self.types.iter().find(|t| t.id == id)
    }

    /// The wire `id`.
    pub fn wire(&self, id: &str) -> Option<&HarnessWire> {
        self.wires.iter().find(|w| w.id == id)
    }

    /// The port a wire ends at.
    pub fn port(&self, end: &WireEnd) -> Option<&ComponentPort> {
        self.component(&end.component)?.port(&end.port)
    }

    /// An id no component has.
    pub fn fresh_component(&self) -> String {
        fresh("c", self.components.iter().map(|c| c.id.as_str()))
    }

    /// An id no type of wire has.
    pub fn fresh_type(&self) -> String {
        fresh("t", self.types.iter().map(|t| t.id.as_str()))
    }

    /// An id and a label no wire has.
    pub fn fresh_wire(&self) -> (String, String) {
        (
            fresh("w", self.wires.iter().map(|w| w.id.as_str())),
            fresh("W", self.wires.iter().map(|w| w.label.as_str())),
        )
    }

    /// `name`, with a number after it where a component has it already.
    pub fn fresh_name(&self, name: &str) -> String {
        if self.components.iter().all(|c| c.name != name) {
            return name.to_owned();
        }
        (2..)
            .map(|n| format!("{name} {n}"))
            .find(|n| self.components.iter().all(|c| c.name != *n))
            .expect("unbounded range")
    }

    /// Where a wire ends, in words: `ESC 1 › battery`.
    pub fn end_said(&self, end: &WireEnd) -> String {
        let component = self
            .component(&end.component)
            .map_or(end.component.as_str(), |c| c.name.as_str());
        format!("{component} › {}", end.port)
    }

    /// The pins of the port at `end` that wires go to, but for the wire
    /// `but`.
    fn taken(&self, end: &WireEnd, but: &str) -> Vec<usize> {
        let mut taken = Vec::new();
        for wire in self.wires.iter().filter(|w| w.id != but) {
            let cores = self.kind(&wire.kind).map_or(1, |t| t.conductors.len());
            for e in &wire.ends {
                if e.component == end.component && e.port == end.port {
                    taken.extend((0..cores).filter_map(|k| e.pin(k)));
                }
            }
        }
        taken
    }

    /// The pins of the ports at `a` and `b` that a new wire would join,
    /// pair by pair: each free pin of the port with fewer to the one it
    /// goes with best on the other ([`Pin::likes`]); two housings alike
    /// joined straight, pin to pin, where that is no clash.
    pub fn joined(&self, a: &WireEnd, b: &WireEnd) -> Vec<[usize; 2]> {
        let (Some(pa), Some(pb)) = (self.port(a), self.port(b)) else {
            return Vec::new();
        };
        let (na, nb) = (pa.contacts(), pb.contacts());
        let straight: Vec<[usize; 2]> = (0..na.min(nb)).map(|k| [k, k]).collect();
        if pa.pins.is_empty() || pb.pins.is_empty() {
            return straight;
        }
        let clashes = straight
            .iter()
            .any(|[i, j]| pa.pins[*i].clash(&pb.pins[*j]).is_some());
        if na == nb && !clashes {
            return straight;
        }
        let (busy_a, busy_b) = (self.taken(a, ""), self.taken(b, ""));
        let free = |port: &ComponentPort, busy: &[usize], k: usize| {
            !port.pin_by_pin() || !busy.contains(&k)
        };
        let mut all: Vec<(u32, usize, usize)> = Vec::new();
        for (i, x) in pa.pins.iter().enumerate() {
            for (j, y) in pb.pins.iter().enumerate() {
                let likes = x.likes(y);
                if likes > 0 && free(pa, &busy_a, i) && free(pb, &busy_b, j) {
                    all.push((likes, i, j));
                }
            }
        }
        // (The best first; of those as good, in the ports' order.)
        all.sort_by_key(|&(likes, i, j)| (std::cmp::Reverse(likes), i, j));
        let mut pairs: Vec<[usize; 2]> = Vec::new();
        for (_, i, j) in all {
            if pairs.iter().all(|p| p[0] != i && p[1] != j) {
                pairs.push([i, j]);
            }
        }
        pairs.sort_unstable();
        if pairs.is_empty() { straight } else { pairs }
    }

    /// Whether `wire` is, at its end `which`, the lead that the port there
    /// comes with: its plug goes into the far port by itself. Where it
    /// does not, the wire is one more, plugged onto the lead.
    pub fn is_own_lead(&self, wire: &HarnessWire, which: usize) -> bool {
        let said = self
            .kind(&wire.kind)
            .is_some_and(|kind| !kind.plugs[which].trim().is_empty());
        let (Some(here), Some(there)) = (
            self.port(&wire.ends[which]),
            self.port(&wire.ends[1 - which]),
        ) else {
            return false;
        };
        let goes_in = match (
            Fitting::read(&here.connector),
            Fitting::read(&there.connector),
        ) {
            (Some(a), Some(b)) => a.mates(&b).is_ok(),
            _ => true,
        };
        here.tail.is_some() && !said && goes_in
    }

    /// How much of the way of `wire` is leads that its ports come with and
    /// that it is plugged onto.
    pub fn onto_leads(&self, wire: &HarnessWire) -> f64 {
        [0, 1]
            .into_iter()
            .filter(|which| !self.is_own_lead(wire, *which))
            .filter_map(|which| self.port(&wire.ends[which])?.tail)
            .sum()
    }

    /// The plug of `wire` at its end `which`, as the wire's type says it
    /// or as the port there takes it; none where the port's own lead is
    /// the wire. In words where the port's connector is none that is
    /// known.
    pub fn plug(&self, wire: &HarnessWire, which: usize) -> Option<String> {
        let kind = self.kind(&wire.kind)?;
        let said = &kind.plugs[which];
        if !said.trim().is_empty() {
            return Some(said.clone());
        }
        let (here, there) = (self.port(&wire.ends[which])?, {
            self.port(&wire.ends[1 - which])?
        });
        if self.is_own_lead(wire, which) {
            return None;
        }
        // (The far port's own lead ends in its own plug.)
        if self.is_own_lead(wire, 1 - which) {
            return Some(there.connector.clone());
        }
        Some(match Fitting::read(&here.connector) {
            Some(port) => port.mate(kind.conductors.len()).words(),
            None => here.connector.clone(),
        })
    }

    /// Everything that is wrong with it, wire by wire.
    pub fn problems(&self) -> Vec<Problem> {
        self.wires
            .iter()
            .flat_map(|wire| {
                self.wire_problems(wire)
                    .into_iter()
                    .map(|(bad, text)| Problem {
                        gravity: if bad {
                            Gravity::Error
                        } else {
                            Gravity::Warning
                        },
                        wire: wire.id.clone(),
                        text: format!("{}: {text}", wire.label),
                    })
            })
            .collect()
    }

    /// What is wrong with `wire`: whether it does harm, and what.
    fn wire_problems(&self, wire: &HarnessWire) -> Vec<(bool, String)> {
        let mut out = Vec::new();
        let Some(kind) = self.kind(&wire.kind) else {
            return vec![(true, "its type is gone: choose one".to_owned())];
        };
        let ends = [self.port(&wire.ends[0]), self.port(&wire.ends[1])];
        for (end, port) in wire.ends.iter().zip(&ends) {
            if port.is_none() {
                out.push((true, format!("there is no port {}", self.end_said(end))));
            }
        }
        let [Some(a), Some(b)] = ends else {
            return out;
        };
        if wire.ends[0] == wire.ends[1] {
            out.push((true, "it ends where it starts".to_owned()));
        }
        let cores = kind.conductors.len();
        for (which, port) in [a, b].into_iter().enumerate() {
            let at = self.end_said(&wire.ends[which]);
            // The plug, into the port it goes to.
            if let (Some(plug), Some(into)) = (
                self.plug(wire, which).and_then(|p| Fitting::read(&p)),
                Fitting::read(&port.connector),
            ) && let Err(why) = plug.mates(&into)
            {
                out.push((true, format!("at {at}, {why}")));
            }
            if (0..cores).any(|k| wire.ends[which].pin(k).is_none_or(|p| p >= port.contacts())) {
                out.push((
                    true,
                    format!(
                        "{} for the {} of {at}",
                        counted(cores, "conductor"),
                        counted(port.contacts(), "pin")
                    ),
                ));
            }
            let taken = self.taken(&wire.ends[which], &wire.id);
            // (Several wires go under one screw or on one pad.)
            let shared =
                Fitting::read(&port.connector).is_some_and(|f| f.family.manner == Manner::Terminal);
            let twice = if port.pin_by_pin() {
                (0..cores).any(|k| wire.ends[which].pin(k).is_some_and(|p| taken.contains(&p)))
            } else {
                !taken.is_empty()
            };
            if twice && !shared {
                out.push((true, format!("another wire is plugged into {at} already")));
            }
        }
        // A lead whose plug is meant for another: the wire goes between.
        if (a.tail.is_some() || b.tail.is_some())
            && kind.plugs.iter().all(|p| p.trim().is_empty())
            && let (Some(x), Some(y)) = (Fitting::read(&a.connector), Fitting::read(&b.connector))
            && [x, y]
                .iter()
                .all(|f| matches!(f.family.manner, Manner::Keyed | Manner::Row))
            && let Err(why) = x.mates(&y)
        {
            out.push((
                false,
                format!("{why}: it is an adapter between the two, to be made"),
            ));
        }
        for k in 0..cores {
            let pin = |which: usize, port: &'_ ComponentPort| {
                port.pins.get(wire.ends[which].pin(k)?).cloned()
            };
            if let (Some(x), Some(y)) = (pin(0, a), pin(1, b))
                && let Some(clash) = x.clash(&y)
            {
                out.push(clash);
            }
        }
        out
    }

    /// Whether a part with the ports `ports`, called `designation`, is
    /// one for the component `component`; where it is not, why.
    pub fn fits(
        component: &Component,
        designation: Option<&str>,
        ports: &BTreeMap<String, Port>,
    ) -> Result<(), String> {
        if let ComponentPart::Library {
            designation: wanted,
            ..
        } = &component.part
            && designation != Some(wanted.as_str())
        {
            return Err(format!(
                "{} is a {wanted}, and this part is {}",
                component.name,
                match designation {
                    Some(d) => format!("a {d}"),
                    None => "none of the library's".to_owned(),
                }
            ));
        }
        for port in &component.ports {
            let Some(has) = ports.get(&port.name) else {
                return Err(format!(
                    "{} has a port {:?}, and this part has {}",
                    component.name,
                    port.name,
                    if ports.is_empty() {
                        "no ports".to_owned()
                    } else {
                        let names: Vec<&str> = ports.keys().map(String::as_str).collect();
                        format!("only {}", names.join(", "))
                    }
                ));
            };
            let same = match (
                Fitting::read(&port.connector),
                Fitting::read(&has.connector),
            ) {
                (Some(a), Some(b)) => a == b,
                _ => port
                    .connector
                    .trim()
                    .eq_ignore_ascii_case(has.connector.trim()),
            };
            if !same && !port.connector.trim().is_empty() {
                return Err(format!(
                    "the port {:?} of {} is a {}, and this part's a {}",
                    port.name,
                    component.name,
                    port.connector,
                    if has.connector.is_empty() {
                        "port with no connector said"
                    } else {
                        &has.connector
                    }
                ));
            }
        }
        Ok(())
    }
}

/// What a component of a harness is called among those that are placed
/// (see [`World::designated`](super::World::designated)).
pub fn component_key(harness: &str, component: &str) -> String {
    format!("{harness}/{component}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(name: &str, connector: &str, pins: &str) -> ComponentPort {
        ComponentPort {
            name: name.into(),
            connector: connector.into(),
            pins: Pin::list(pins, 2.54, 1),
            tail: None,
        }
    }

    fn component(id: &str, ports: Vec<ComponentPort>) -> Component {
        Component {
            id: id.into(),
            name: id.to_uppercase(),
            ports,
            ..Component::default()
        }
    }

    fn end(component: &str, port: &str) -> WireEnd {
        WireEnd {
            component: component.into(),
            port: port.into(),
            pins: Vec::new(),
        }
    }

    /// A board with a header, a sensor, a servo on a lead of its own.
    fn harness() -> Harness {
        Harness {
            components: vec![
                component(
                    "board",
                    vec![
                        port("header", "Dupont 6-pin male", "3V3, 5V, GND, SDA, SCL, D9"),
                        port("power", "XT60 male", "GND, VIN 7-25V in"),
                    ],
                ),
                component(
                    "sensor",
                    vec![port(
                        "pins",
                        "Dupont 4-pin male",
                        "VCC 3-5.5V in, GND, SCL, SDA",
                    )],
                ),
                component(
                    "servo",
                    vec![ComponentPort {
                        tail: Some(250.0),
                        ..port("lead", "Servo 3-pin female", "GND, V+ 4.8-6V in, PWM")
                    }],
                ),
                component("pack", vec![port("power", "XT60 female", "GND, BAT 11.1V")]),
            ],
            types: vec![
                WireType {
                    id: "one".into(),
                    ..WireType::default()
                },
                WireType {
                    id: "two".into(),
                    conductors: vec![Colouring::default(); 2],
                    ..WireType::default()
                },
                WireType {
                    id: "four".into(),
                    conductors: vec![Colouring::default(); 4],
                    ..WireType::default()
                },
            ],
            wires: Vec::new(),
        }
    }

    fn wire(kind: &str, ends: [WireEnd; 2]) -> HarnessWire {
        HarnessWire {
            id: "w1".into(),
            label: "W1".into(),
            kind: kind.into(),
            ends,
        }
    }

    #[test]
    fn a_new_wire_joins_the_pins_that_go_together() {
        let h = harness();
        // Power to power, ground to ground, each line of the bus to its
        // own: wherever they stand.
        let pairs = h.joined(&end("sensor", "pins"), &end("board", "header"));
        assert_eq!(pairs, [[0, 0], [1, 2], [2, 4], [3, 3]]);
        // Two plugs alike: straight.
        let pairs = h.joined(&end("pack", "power"), &end("board", "power"));
        assert_eq!(pairs, [[0, 0], [1, 1]]);
    }

    #[test]
    fn what_does_not_go_together_is_said() {
        let mut h = harness();
        let good = wire("two", [end("pack", "power"), end("board", "power")]);
        h.wires = vec![good.clone()];
        assert_eq!(h.problems(), []);
        // (What it is plugged in with: the other half of each.)
        assert_eq!(h.plug(&good, 0).as_deref(), Some("XT60 male"));
        assert_eq!(h.plug(&good, 1).as_deref(), Some("XT60 female"));
        // The wrong way round: a short.
        let mut crossed = good.clone();
        crossed.ends[1].pins = vec![1, 0];
        h.wires = vec![crossed];
        let found = h.problems();
        assert!(
            found.len() == 2 && found.iter().all(|p| p.gravity == Gravity::Error),
            "{found:?}"
        );
        // Plugs that do not fit, and more conductors than pins.
        h.types[2].plugs[0] = "JST-XH 4-pin female".into();
        h.wires = vec![wire("four", [end("pack", "power"), end("board", "power")])];
        let found: Vec<String> = h.problems().into_iter().map(|p| p.text).collect();
        assert!(
            found.iter().any(|t| t.contains("does not go into")),
            "{found:?}"
        );
        assert!(
            found.iter().any(|t| t.contains("4 conductors")),
            "{found:?}"
        );
        // Two wires in one plug.
        let mut again = good.clone();
        again.id = "w2".into();
        h.wires = vec![good, again];
        assert!(h.problems().iter().all(|p| p.text.contains("already")));
        // A port that is gone, a type that is gone.
        h.wires = vec![wire("two", [end("pack", "gone"), end("board", "power")])];
        assert!(h.problems()[0].text.contains("no port PACK › gone"));
        h.wires = vec![wire("none", [end("pack", "power"), end("board", "power")])];
        assert_eq!(h.problems().len(), 1);
    }

    #[test]
    fn a_lead_of_its_own_ends_in_its_own_plug() {
        let mut h = harness();
        h.types.push(WireType {
            id: "three".into(),
            conductors: vec![Colouring::default(); 3],
            ..WireType::default()
        });
        let mut lead = wire("three", [end("servo", "lead"), end("board", "header")]);
        lead.ends[1].pins = vec![2, 1, 5];
        assert_eq!(h.plug(&lead, 0), None);
        assert_eq!(h.plug(&lead, 1).as_deref(), Some("Servo 3-pin female"));
        h.wires = vec![lead];
        assert_eq!(h.problems(), []);
        // Into a socket, it does not go: a wire between them would.
        h.components[0].ports[0].connector = "Dupont 6-pin female".into();
        assert!(h.problems()[0].text.contains("both female"));
    }

    #[test]
    fn a_part_is_one_for_a_component_only_with_its_ports() {
        let h = harness();
        let mut ports = BTreeMap::new();
        let pack = h.component("pack").expect("the pack");
        let why = Harness::fits(pack, None, &ports).expect_err("no ports");
        assert!(why.contains("no ports"), "{why}");
        ports.insert(
            "power".to_owned(),
            Port::new(crate::Pose::IDENTITY, "XT30 female"),
        );
        let why = Harness::fits(pack, None, &ports).expect_err("another plug");
        assert!(why.contains("XT30"), "{why}");
        ports.insert(
            "power".to_owned(),
            Port::new(crate::Pose::IDENTITY, "XT60 female"),
        );
        assert_eq!(Harness::fits(pack, None, &ports), Ok(()));
        // One of the library, by what it is called there.
        let mut named = pack.clone();
        named.part = ComponentPart::Library {
            kind: "Pack".into(),
            size: "3S".into(),
            designation: "LiPo pack 3S".into(),
        };
        assert!(Harness::fits(&named, None, &ports).is_err());
        assert_eq!(Harness::fits(&named, Some("LiPo pack 3S"), &ports), Ok(()));
    }
}
