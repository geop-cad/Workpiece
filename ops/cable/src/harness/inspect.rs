//! The panel beside a harness's diagram: what is selected on it, to be
//! changed there; with nothing selected, the harness as a whole.

use std::rc::Rc;

use workpiece_core::widgets::{
    Button, Check, Choice, ColourInput, HBox, Label, Mood, NumericInput, Table, TextInput,
    ToolButton, VBox, Widget,
};
use workpiece_core::world::harness::{
    Colouring, Component, ComponentPart, ComponentPort, Gravity, HarnessWire, Pattern, WireType,
};
use workpiece_core::world::wiring::{Pair, Pairing, Pin};
use workpiece_core::{Edit, EditContext, Hotkey};
use workpiece_ops_standard::{Entry, Family};

use super::diagram::{Paper, part_said};
use super::{
    Bench, Change, HarnessState, Pointing, Selected, connectors, library, ports, presets, wired,
};
use crate::connector::{self, limit};

type Fields = Vec<Widget<Change>>;

fn label(label: &str, text: impl Into<String>, mood: Mood) -> Widget<Change> {
    Label::new(label, text.into(), mood).into()
}

/// The panel of `bench`.
pub(super) fn panel(bench: &Rc<Bench>, context: &EditContext<'_>) -> Widget<Change> {
    let harness = &bench.args.harness;
    let fields = match (&bench.state.adding, &bench.state.selected) {
        (Some(family), _) => adding(bench, *family),
        (_, Some(Selected::Component(id))) => harness
            .components
            .iter()
            .position(|c| c.id == *id)
            .map(|k| component(bench, k, context)),
        (_, Some(Selected::Wire(id))) => harness
            .wires
            .iter()
            .position(|w| w.id == *id)
            .map(|k| wire(bench, k)),
        (_, Some(Selected::Kind(id))) => harness
            .types
            .iter()
            .position(|t| t.id == *id)
            .map(|k| kind(bench, k)),
        (_, Some(Selected::Connector(k))) => own_connector(bench, *k),
        (_, Some(Selected::Rule(k))) => rule(bench, *k),
        (None, None) => None,
    }
    .unwrap_or_else(|| whole(bench));
    VBox::new(fields).into()
}

/// The library, to add components from.
fn adding(bench: &Rc<Bench>, family: Option<Family>) -> Option<Fields> {
    let families: Vec<Family> = Family::ALL
        .into_iter()
        .filter(|f| !wired(Some(*f)).is_empty())
        .collect();
    let mut options = vec!["All components".to_owned()];
    options.extend(families.iter().map(|f| f.label().to_owned()));
    let at = family
        .and_then(|f| families.iter().position(|o| *o == f))
        .map_or(0, |k| k + 1);
    let on = bench.clone();
    let choice = Choice::new("Show", options, at, move |k| {
        Edit::state(HarnessState {
            adding: Some(k.checked_sub(1).map(|k| families[k])),
            ..on.state.clone()
        })
    })
    .drop_down();
    let entries = wired(family);
    let labels = entries.iter().map(Entry::label).collect();
    let shown = entries.clone();
    let on = bench.clone();
    let list = Choice::new("", labels, usize::MAX, move |k| {
        let entry = &entries[k];
        let component = library(entry.kind, entry.size);
        if component.ports.is_empty() {
            return on.refused(format!(
                "{} has no ports: no wire goes to it",
                part_said(&component.part)
            ));
        }
        let mut args = on.args.clone();
        args.add(component);
        // (On with the next.)
        Edit::both(
            args,
            HarnessState {
                refused: None,
                ..on.state.clone()
            },
        )
    })
    .searched()
    .with_models(move |i| shown[i].modelled());
    Some(vec![
        label("", "Click each component the harness joins", Mood::Plain),
        choice.into(),
        list.into(),
    ])
}

/// The harness as a whole.
fn whole(bench: &Rc<Bench>) -> Fields {
    let harness = &bench.args.harness;
    let mut out: Fields = Vec::new();
    let count = |done: usize, all: usize| {
        let mood = if done == all {
            Mood::Good
        } else {
            Mood::Warning
        };
        (format!("{done} of {all}"), mood)
    };
    let placed = harness
        .components
        .iter()
        .filter(|c| bench.status.placed.contains_key(&c.id))
        .count();
    let routed = harness
        .wires
        .iter()
        .filter(|w| bench.status.routed.contains_key(&w.id))
        .count();
    let (text, mood) = count(placed, harness.components.len());
    out.push(label("Placed", text, mood));
    let (text, mood) = count(routed, harness.wires.len());
    out.push(label("Routed", text, mood));
    let on = bench.clone();
    let options = Paper::ALL.iter().map(|p| format!("{p:?}")).collect();
    let at = Paper::ALL
        .iter()
        .position(|p| *p == bench.args.paper)
        .unwrap_or(0);
    out.push(
        Choice::new("Sheet", options, at, move |k| {
            let mut args = on.args.clone();
            args.paper = Paper::ALL[k];
            Edit::args(args)
        })
        .drop_down()
        .into(),
    );
    // The type new wires get.
    let mut options = vec!["That fits the ports".to_owned()];
    options.extend(harness.types.iter().map(|t| t.name.clone()));
    let at = bench
        .state
        .kind
        .as_ref()
        .and_then(|id| harness.types.iter().position(|t| t.id == *id))
        .map_or(0, |k| k + 1);
    let on = bench.clone();
    out.push(
        Choice::new("New wires", options, at, move |k| {
            let kind = k
                .checked_sub(1)
                .and_then(|k| on.args.harness.types.get(k))
                .map(|t| t.id.clone());
            Edit::state(HarnessState {
                kind,
                ..on.state.clone()
            })
        })
        .buttons()
        .into(),
    );
    // What it says of its own, each to be opened by a click.
    let list = |out: &mut Fields, heading: &str, all: Vec<(String, Selected)>| {
        if !all.is_empty() {
            out.push(label("", heading, Mood::Plain));
        }
        for (name, what) in all {
            let on = bench.clone();
            out.push(
                Button::new(name, move || Edit::state(on.selecting(Some(what.clone())))).into(),
            );
        }
    };
    let types = harness.types.iter();
    list(
        &mut out,
        "Wire types",
        types
            .map(|t| (t.name.clone(), Selected::Kind(t.id.clone())))
            .collect(),
    );
    let own = harness.rules.connectors.iter().enumerate();
    list(
        &mut out,
        "Connectors of its own",
        own.map(|(k, f)| (f.name.clone(), Selected::Connector(k)))
            .collect(),
    );
    let pairs = harness.rules.pairs.iter().enumerate();
    list(
        &mut out,
        "Rules",
        pairs
            .map(|(k, p)| (rule_said(p), Selected::Rule(k)))
            .collect(),
    );
    let problems = bench.problems.clone();
    if problems.is_empty() && !harness.wires.is_empty() {
        out.push(label(
            "Check",
            "Every plug and pin goes together",
            Mood::Good,
        ));
    }
    for problem in problems {
        let mood = match problem.gravity {
            Gravity::Error => Mood::Error,
            Gravity::Warning => Mood::Warning,
        };
        out.push(label("", problem.text, mood));
        let (on, id) = (bench.clone(), problem.wire);
        out.push(
            Button::new("Show it", move || {
                Edit::state(on.selecting(Some(Selected::Wire(id.clone()))))
            })
            .into(),
        );
    }
    out
}

/// The component `k`.
fn component(bench: &Rc<Bench>, k: usize, context: &EditContext<'_>) -> Fields {
    let harness = &bench.args.harness;
    let c = &harness.components[k];
    let on = bench.clone();
    let mut out: Fields = vec![
        TextInput::new("Name", c.name.clone(), move |name| {
            on.changed(|h| h.components[k].name = name)
        })
        .into(),
        label("Part", part_said(&c.part), Mood::Plain),
        match bench.status.placed.get(&c.id) {
            Some(step) => label("Placed", format!("as {step}"), Mood::Good),
            None => label(
                "Placed",
                "not yet: place it from the harness, or designate a part that is there",
                Mood::Warning,
            ),
        },
    ];
    if let ComponentPart::File { path, variant } = &c.part {
        of_file(bench, k, (path, variant.as_ref()), context, &mut out);
    }
    if c.part != ComponentPart::Any {
        for port in &c.ports {
            out.push(label(&port.name, port_said(port), Mood::Plain));
        }
        return out;
    }
    // Its ports, to say: what the part that is chosen for it has to have.
    for (j, port) in c.ports.iter().enumerate() {
        own_port(bench, k, j, port, &mut out);
    }
    let on = bench.clone();
    out.push(
        ToolButton::new("mate-add", "Add a port", Hotkey::shift('A'), move || {
            on.changed(|h| {
                let ports = &mut h.components[k].ports;
                let name = (1..)
                    .map(|n| format!("port {n}"))
                    .find(|n| ports.iter().all(|p| p.name != *n))
                    .unwrap_or_default();
                ports.push(ComponentPort {
                    name,
                    ..ComponentPort::default()
                });
            })
        })
        .with_hint("Another place where a wire goes in")
        .into(),
    );
    out
}

/// The fields of the component `k` that is the part `path` of the
/// project, or its variant: which variant, and its ports as the part has
/// them now, where they are others than the diagram says.
fn of_file(
    bench: &Rc<Bench>,
    k: usize,
    (path, variant): (&str, Option<&String>),
    context: &EditContext<'_>,
    out: &mut Fields,
) {
    let c = &bench.args.harness.components[k];
    let variants = context.parts.variants(path);
    if !variants.is_empty() || variant.is_some() {
        let mut options = vec![None];
        options.extend(variants.into_iter().map(Some));
        let at = options.iter().position(|o| o.as_ref() == variant);
        let names = options
            .iter()
            .map(|o| o.clone().unwrap_or_else(|| "Default".to_owned()))
            .collect();
        let on = bench.clone();
        out.push(
            Choice::new("Variant", names, at.unwrap_or(usize::MAX), move |j| {
                on.changed(|h| {
                    if let ComponentPart::File { variant, .. } = &mut h.components[k].part {
                        variant.clone_from(&options[j]);
                    }
                })
            })
            .buttons()
            .into(),
        );
    }
    let Some(has) = context.parts.wired().get(path).cloned() else {
        return;
    };
    let (now, own) = (ports(&has), connectors(&has));
    let rules = &bench.args.harness.rules;
    let known = own.iter().all(|f| rules.connectors.contains(f));
    if now == c.ports && known {
        return;
    }
    out.push(label(
        "",
        "The part has other ports now than the diagram says",
        Mood::Warning,
    ));
    let (on, variant) = (bench.clone(), variant.cloned());
    out.push(
        Button::new("Take its ports from the part", move || {
            let mut args = on.args.clone();
            args.from_part(k, variant.clone(), now.clone(), &own);
            Edit::args(args)
        })
        .into(),
    );
}

/// What a port is, in words.
fn port_said(port: &ComponentPort) -> String {
    let mut said = port.connector.clone();
    if let Some(tail) = port.tail {
        said.push_str(&format!(", on a lead of its own, {tail:.0} long"));
    }
    if !port.pins.is_empty() {
        let pins: Vec<&str> = port.pins.iter().map(|p| p.name.as_str()).collect();
        said.push_str(&format!(" ({})", pins.join(", ")));
    }
    said
}

/// The fields of the port `j` of the component `k`, which is said by
/// hand.
fn own_port(bench: &Rc<Bench>, k: usize, j: usize, port: &ComponentPort, out: &mut Fields) {
    let on = bench.clone();
    out.push(
        TextInput::new("Port", port.name.clone(), move |name| {
            // The wires that go to it go to it still.
            on.changed(|h| {
                let c: &mut Component = &mut h.components[k];
                if name.trim().is_empty() || c.port(&name).is_some() {
                    return;
                }
                let was = std::mem::replace(&mut c.ports[j].name, name.clone());
                let id = c.id.clone();
                for end in h.wires.iter_mut().flat_map(|w| &mut w.ends) {
                    if end.component == id && end.port == was {
                        end.port.clone_from(&name);
                    }
                }
            })
        })
        .into(),
    );
    let rules = &bench.args.harness.rules;
    let on = bench.clone();
    out.extend(connector::fields(
        "Connector",
        &port.connector,
        "any",
        rules,
        Rc::new(move |text| on.changed(|h| h.components[k].ports[j].connector = text)),
    ));
    let on = bench.clone();
    out.push(limit("Own lead", port.tail, move |tail| {
        on.changed(|h| h.components[k].ports[j].tail = tail)
    }));
    let (on, id, name) = (
        bench.clone(),
        bench.args.harness.components[k].id.clone(),
        port.name.clone(),
    );
    let (pitch, was) = (
        rules.read(&port.connector).map_or(2.54, |f| f.family.pitch),
        port.pins.clone(),
    );
    out.extend(connector::pins(
        &port.pins,
        Rc::new(move |mut pins: Vec<Pin>| {
            // (One taken out: the wires that go to the others still do.)
            let gone = (pins.len() + 1 == was.len()).then(|| {
                pins.iter()
                    .zip(&was)
                    .position(|(a, b)| a != b)
                    .unwrap_or(pins.len())
            });
            on.changed(|h| {
                if let Some(gone) = gone {
                    h.without_pin(&id, &name, gone);
                }
                Pin::in_rows(&mut pins, pitch, 1);
                h.components[k].ports[j].pins = pins;
            })
        }),
    ));
    let on = bench.clone();
    out.push(
        ToolButton::new(
            "mate-remove",
            "Remove this port",
            Hotkey::shift('X'),
            move || {
                on.changed(|h| {
                    let c = &mut h.components[k];
                    let gone = c.ports.remove(j).name;
                    let id = c.id.clone();
                    h.wires
                        .retain(|w| w.ends.iter().all(|e| e.component != id || e.port != gone));
                })
            },
        )
        .with_hint("With the wires that go to it")
        .into(),
    );
}

/// The wire `k`.
fn wire(bench: &Rc<Bench>, k: usize) -> Fields {
    let harness = &bench.args.harness;
    let w: &HarnessWire = &harness.wires[k];
    let on = bench.clone();
    let mut out: Fields = vec![
        TextInput::new("Label", w.label.clone(), move |text| {
            on.changed(|h| h.wires[k].label = text)
        })
        .into(),
    ];
    let types: Vec<String> = harness.types.iter().map(|t| t.id.clone()).collect();
    let at = types
        .iter()
        .position(|t| *t == w.kind)
        .unwrap_or(usize::MAX);
    let names = harness.types.iter().map(|t| t.name.clone()).collect();
    let on = bench.clone();
    out.push(
        Choice::new("Type", names, at, move |j| {
            on.changed(|h| h.wires[k].kind.clone_from(&types[j]))
        })
        .buttons()
        .into(),
    );
    let (on, id) = (bench.clone(), w.kind.clone());
    out.push(
        Button::new("Change the type", move || {
            Edit::state(on.selecting(Some(Selected::Kind(id.clone()))))
        })
        .into(),
    );
    match bench.status.routed.get(&w.id) {
        Some((step, Some(length))) => out.push(label(
            "Routed",
            format!("as {step}, {} long", bench.status.length_said(*length)),
            Mood::Good,
        )),
        Some((step, None)) => out.push(label("Routed", format!("as {step}"), Mood::Good)),
        None => out.push(label("Routed", "not yet", Mood::Warning)),
    }
    for (which, end) in w.ends.iter().enumerate() {
        let caption = if which == 0 { "From" } else { "To" };
        out.push(label(caption, harness.end_said(end), Mood::Plain));
        let plug = harness
            .plug(w, which)
            .unwrap_or_else(|| "the part's own lead".to_owned());
        out.push(label("Plug", plug, Mood::Plain));
    }
    // Which pin each conductor joins at either end.
    if let Some(kind) = harness.kind(&w.kind) {
        let ports = [harness.port(&w.ends[0]), harness.port(&w.ends[1])];
        let columns = ["", "From", "To"].map(str::to_owned).to_vec();
        let mut table = Table::new(columns).showing(kind.conductors.len().clamp(1, 12));
        for j in 0..kind.conductors.len() {
            let mut cells: Fields = vec![label("", format!("{}", j + 1), Mood::Plain)];
            for (which, port) in ports.iter().enumerate() {
                let at = w.ends[which].pin(j);
                let name = at.map_or_else(
                    || "none".to_owned(),
                    |p| {
                        port.and_then(|port| port.pins.get(p))
                            .map_or_else(|| format!("{}", p + 1), |pin| pin.name.clone())
                    },
                );
                // (Clicked, the next pin clicked in the diagram is it.)
                let asking = Pointing::Pin(w.id.clone(), j, which);
                let picking = bench.state.pointing.as_ref() == Some(&asking);
                let on = bench.clone();
                let said = if picking {
                    "click a pin…".to_owned()
                } else {
                    name
                };
                cells.push(
                    Button::new(said, move || {
                        Edit::state(HarnessState {
                            pointing: (!picking).then(|| asking.clone()),
                            refused: None,
                            ..on.state.clone()
                        })
                    })
                    .into(),
                );
            }
            table = table.row(cells, None);
        }
        out.push(table.into());
        out.push(label(
            "",
            "Click a pin here, then the one it is to be in the diagram; or drag the wire's end there",
            Mood::Plain,
        ));
    }
    for problem in bench.problems.iter().filter(|p| p.wire == w.id) {
        let mood = match problem.gravity {
            Gravity::Error => Mood::Error,
            Gravity::Warning => Mood::Warning,
        };
        out.push(label("", problem.text.clone(), mood));
    }
    out
}

/// A rule in words: `GND – KEY go together`.
fn rule_said(pair: &Pair) -> String {
    let [a, b] = &pair.names;
    let goes = if pair.goes { "go" } else { "do not go" };
    format!("{a} – {b} {goes} together")
}

/// The connector of its own `k`.
fn own_connector(bench: &Rc<Bench>, k: usize) -> Option<Fields> {
    let rules = &bench.args.harness.rules;
    let family = rules.connectors.get(k)?;
    let on = bench.clone();
    let set = move |family| {
        let mut args = on.args.clone();
        match args.connector(k, family) {
            Ok(()) => Edit::args(args),
            Err(why) => on.refused(why),
        }
    };
    Some(connector::own(family, rules, Rc::new(set)))
}

/// The rule `k`.
fn rule(bench: &Rc<Bench>, k: usize) -> Option<Fields> {
    let pair = bench.args.harness.rules.pairs.get(k)?;
    let with = |f: fn(&mut Pair, String)| {
        let on = bench.clone();
        move |text| on.changed(|h| f(&mut h.rules.pairs[k], text))
    };
    let on = bench.clone();
    let of = Choice::new(
        "About",
        ["Connectors", "Pins"].map(str::to_owned).to_vec(),
        usize::from(pair.of == Pairing::Pins),
        move |of| {
            on.changed(|h| {
                h.rules.pairs[k].of = [Pairing::Connectors, Pairing::Pins][of];
            })
        },
    )
    .buttons();
    let on = bench.clone();
    let goes = Choice::new(
        "They",
        ["Go together", "Do not"].map(str::to_owned).to_vec(),
        usize::from(!pair.goes),
        move |no| on.changed(|h| h.rules.pairs[k].goes = no == 0),
    )
    .buttons();
    let hint = match pair.of {
        Pairing::Connectors => {
            "By their families: which half and how many contacts are checked besides, but where a rule has them go together, only the contacts"
        }
        Pairing::Pins => "By the names of the pins, on whichever component",
    };
    Some(vec![
        label("Rule", rule_said(pair), Mood::Plain),
        of.into(),
        TextInput::new("This", pair.names[0].clone(), with(|p, t| p.names[0] = t)).into(),
        TextInput::new("And", pair.names[1].clone(), with(|p, t| p.names[1] = t)).into(),
        goes.into(),
        TextInput::new("Why", pair.why.clone(), with(|p, t| p.why = t)).into(),
        label("", hint, Mood::Plain),
    ])
}

const PATTERNS: [(Pattern, &str); 4] = [
    (Pattern::Plain, "Plain"),
    (Pattern::Stripe, "Stripe"),
    (Pattern::Spiral, "Spiral"),
    (Pattern::Rings, "Rings"),
];

/// The fields of a colouring: its colour, how it is marked, and the
/// colour of that.
fn colouring(is: Colouring, set: impl Fn(Colouring) -> Change + Clone + 'static) -> Fields {
    let (colour, pattern, mark) = (set.clone(), set.clone(), set);
    let options = PATTERNS.iter().map(|p| p.1.to_owned()).collect();
    let at = PATTERNS.iter().position(|p| p.0 == is.pattern).unwrap_or(0);
    let mut out: Fields = vec![
        ColourInput::new("", Some(is.colour), move |c| {
            colour(Colouring {
                colour: c.unwrap_or(is.colour),
                ..is
            })
        })
        .into(),
        Choice::new("", options, at, move |k| {
            pattern(Colouring {
                pattern: PATTERNS[k].0,
                ..is
            })
        })
        .drop_down()
        .into(),
    ];
    if is.pattern == Pattern::Plain {
        out.push(label("", "", Mood::Plain));
    } else {
        out.push(
            ColourInput::new("", Some(is.mark), move |c| {
                mark(Colouring {
                    mark: c.unwrap_or(is.mark),
                    ..is
                })
            })
            .into(),
        );
    }
    out
}

/// The type of wire `k`.
fn kind(bench: &Rc<Bench>, k: usize) -> Fields {
    let harness = &bench.args.harness;
    let t: &WireType = &harness.types[k];
    let used = harness.wires.iter().filter(|w| w.kind == t.id).count();
    let on = bench.clone();
    let mut out: Fields = vec![
        TextInput::new("Name", t.name.clone(), move |name| {
            on.changed(|h| h.types[k].name = name)
        })
        .into(),
        label(
            "Used",
            workpiece_core::world::wiring::counted(used, "wire"),
            Mood::Plain,
        ),
    ];
    let mut gauges = vec!["Its own size".to_owned()];
    gauges.extend(presets::gauges());
    let at = (0..gauges.len() - 1)
        .position(|g| {
            let mut like = t.clone();
            presets::gauged(&mut like, g);
            like.diameter == t.diameter && like.bend_radius == t.bend_radius
        })
        .map_or(0, |g| g + 1);
    let on = bench.clone();
    out.push(
        Choice::new("Conductors", gauges, at, move |g| {
            on.changed(|h| {
                if let Some(g) = g.checked_sub(1) {
                    presets::gauged(&mut h.types[k], g);
                }
            })
        })
        .drop_down()
        .into(),
    );
    let on = bench.clone();
    out.push(
        NumericInput::new("Diameter", t.diameter, move |d| {
            on.changed(|h| h.types[k].diameter = d.max(0.1))
        })
        .into(),
    );
    let on = bench.clone();
    out.push(
        NumericInput::new("Bend radius", t.bend_radius, move |r| {
            on.changed(|h| h.types[k].bend_radius = r.max(0.0))
        })
        .into(),
    );
    // Its conductors, in the order of the pins they go to.
    let columns = ["", "Colour", "Marked", "With", ""]
        .map(str::to_owned)
        .to_vec();
    let mut table = Table::new(columns).showing(t.conductors.len().clamp(1, 12));
    for (j, conductor) in t.conductors.iter().enumerate() {
        let on = bench.clone();
        let mut cells: Fields = vec![label("", format!("{}", j + 1), Mood::Plain)];
        cells.extend(colouring(*conductor, move |c| {
            on.changed(|h| h.types[k].conductors[j] = c)
        }));
        let on = bench.clone();
        cells.push(
            ToolButton::new(
                "mate-remove",
                "Remove this conductor",
                Hotkey::shift('X'),
                move || {
                    on.changed(|h| {
                        let t = &mut h.types[k];
                        if t.conductors.len() > 1 {
                            t.conductors.remove(j);
                        }
                    })
                },
            )
            .disabled((t.conductors.len() == 1).then(|| "A wire has a conductor".to_owned()))
            .into(),
        );
        table = table.row(cells, None);
    }
    out.push(table.into());
    let on = bench.clone();
    out.push(
        ToolButton::new(
            "mate-add",
            "Add a conductor",
            Hotkey::shift('A'),
            move || {
                on.changed(|h| {
                    let t = &mut h.types[k];
                    t.conductors.push(Colouring::default());
                })
            },
        )
        .with_hint("Say then how thick the wire is with it")
        .into(),
    );
    let on = bench.clone();
    out.push(
        Check::new("In a jacket", t.jacket.is_some(), move |yes| {
            on.changed(|h| h.types[k].jacket = yes.then(Colouring::default))
        })
        .with_hint("Its conductors in one sleeve; without, they are twisted together")
        .into(),
    );
    if let Some(jacket) = t.jacket {
        let on = bench.clone();
        out.push(
            HBox::new(colouring(jacket, move |c| {
                on.changed(|h| h.types[k].jacket = Some(c))
            }))
            .into(),
        );
    }
    let on = bench.clone();
    out.push(
        Check::new("Shielded", t.shielded, move |yes| {
            on.changed(|h| h.types[k].shielded = yes)
        })
        .with_hint("A shield about its conductors: for connectors that ask for one")
        .into(),
    );
    if t.conductors.len() > 1 && t.jacket.is_none() {
        let on = bench.clone();
        out.push(
            Check::new("Twisted", !t.straight, move |yes| {
                on.changed(|h| h.types[k].straight = !yes)
            })
            .with_hint("Its conductors wound around each other; without, they run side by side")
            .into(),
        );
    }
    // What it stands, and how long it may be: nothing is not said.
    type Limit = fn(&mut WireType, Option<f64>);
    let limits: [(&str, Option<f64>, Limit); 4] = [
        ("Current, A", t.current, |t, v| t.current = v),
        ("Voltage, V", t.voltage, |t, v| t.voltage = v),
        ("Shortest length", t.lengths[0], |t, v| t.lengths[0] = v),
        ("Longest length", t.lengths[1], |t, v| t.lengths[1] = v),
    ];
    for (caption, is, set) in limits {
        let on = bench.clone();
        out.push(limit(caption, is, move |v| {
            on.changed(|h| set(&mut h.types[k], v))
        }));
    }
    for (which, caption) in ["Plug at the start", "Plug at the end"].iter().enumerate() {
        let on = bench.clone();
        out.extend(connector::fields(
            caption,
            &t.plugs[which],
            "what the port takes",
            &harness.rules,
            Rc::new(move |text| on.changed(|h| h.types[k].plugs[which] = text)),
        ));
    }
    out
}
