//! The [`Port`] step: where a cable plugs in.

use std::rc::Rc;
use std::sync::Arc;

use anyhow::Context;
use workpiece_core::widgets::{
    Check, ConnectorInput, Label, Mood, NumericInput, PortOffer, Table, TextInput, ToolButton,
    Widget,
};
use workpiece_core::world::cable::placed_at;
use workpiece_core::world::wiring::{Family, Pin, Rules};
use workpiece_core::world::{Datum, DatumFrame, World};
use workpiece_core::{Builder, EditContext, Hotkey, Made, Operation, Source};
use workpiece_ops_instances::Anchor;

/// The arguments of [`Port`].
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PortArgs {
    /// Where it is: a frame on the part, z the way the cable leaves.
    #[serde(default)]
    pub at: Option<Anchor>,
    /// The connector it takes (`M12 A-coded 5-pin`).
    #[serde(default)]
    pub connector: String,
    /// How far a cable plugged in goes straight out before it may bend:
    /// the connector and its boot.
    #[serde(default)]
    pub lead: f64,
    /// Its pins in order, with commas between: the name of each, with its
    /// voltage where it has one and `in` or `out` for power it takes or
    /// gives (`GND, VCC 3.3-5V in, SCL, SDA`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pins: String,
    /// How long a lead of its own it has, the connector at its end; none
    /// where the connector is on the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<f64>,
    /// Its pins one by one, where they are not said in words: these are
    /// they then.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contacts: Vec<Pin>,
    /// In how many rows its pins stand, where they are not placed one by
    /// one: the first and the second beside each other in two.
    #[serde(default, skip_serializing_if = "one_row")]
    pub rows: usize,
    /// Where each pin's contact is on the part, by its place; one that is
    /// not picked stands in its row. Empty: they all do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub at_pins: Vec<Option<Anchor>>,
    /// The family of its connector, where that is one of its own: known
    /// to every harness the part is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<Arc<Family>>,
}

fn one_row(rows: &usize) -> bool {
    *rows < 2
}

/// Where a cable plugs in: a frame of its own (called as the step), and
/// the port.
pub type Port = workpiece_core::Step<PortArgs>;

impl workpiece_core::Arguments for PortArgs {
    fn references(&self) -> Vec<Source> {
        self.at
            .iter()
            .chain(self.at_pins.iter().flatten())
            .filter(|a| a.instance.is_empty())
            .map(|a| a.source.clone())
            .collect()
    }

    fn references_mut(&mut self) -> Vec<&mut Source> {
        self.at
            .iter_mut()
            .chain(self.at_pins.iter_mut().flatten())
            .filter(|a| a.instance.is_empty())
            .map(|a| &mut a.source)
            .collect()
    }

    fn fields(&self, _: &EditContext<'_>) -> Vec<Widget<Self>> {
        // It, changed by `f`.
        let is = Rc::new(self.clone());
        let on = |f: fn(&mut Self, f64)| {
            let is = is.clone();
            move |v: f64| {
                let mut new = (*is).clone();
                f(&mut new, v);
                new
            }
        };
        let at = is.clone();
        let mut out: Vec<Widget<Self>> = vec![
            ConnectorInput::new(
                "At",
                self.at.as_ref().map(Anchor::describe),
                move |picked| PortArgs {
                    at: Anchor::picked(&picked).or_else(|| at.at.clone()),
                    ..(*at).clone()
                },
            )
            .into(),
        ];
        // Its connector: one that is known, or one of its own.
        let rules = self.rules();
        let connector = is.clone();
        out.extend(crate::connector::fields(
            "Connector",
            &self.connector,
            "any",
            &rules,
            Rc::new(move |words| PortArgs {
                connector: words,
                ..(*connector).clone()
            }),
        ));
        if let Some(own) = &self.own {
            out.push(Label::new("", "A connector of its own", Mood::Plain).into());
            let was = is.clone();
            out.extend(crate::connector::own(
                own,
                &rules,
                Rc::new(move |family| was.with_own(family)),
            ));
            let was = is.clone();
            out.push(
                ToolButton::new(
                    "delete",
                    "No connector of its own",
                    Hotkey::shift('K'),
                    move || PortArgs {
                        own: None,
                        ..(*was).clone()
                    },
                )
                .with_hint("Takes the connector said here away; the port still says its name, which is then known only where a harness says it")
                .into(),
            );
        } else {
            let was = is.clone();
            out.push(
                ToolButton::new(
                    "wiring-connector",
                    "Connector of its own",
                    Hotkey::shift('K'),
                    move || {
                        let family = crate::connector::fresh(&Rules::default());
                        let connector = format!("{} {}-pin male", family.name, family.contacts);
                        PortArgs {
                            connector,
                            own: Some(Arc::new(family)),
                            ..(*was).clone()
                        }
                    },
                )
                .with_hint("One that is not in the list: say how many contacts it has, what it goes together with, the plug, and how much it carries. Every harness this part is in knows it")
                .into(),
            );
        }
        out.push(NumericInput::new("Lead", self.lead, on(|a, v| a.lead = v.max(0.0))).into());
        out.push(
            NumericInput::new(
                "Own lead",
                self.tail.unwrap_or(0.0),
                on(|a, v| a.tail = (v > 0.0).then_some(v)),
            )
            .into(),
        );
        // Its pins, in words or one by one.
        let pins = self.pins_read();
        let words = match self.contacts.is_empty() {
            true => self.pins.clone(),
            false => pins.iter().map(Pin::words).collect::<Vec<_>>().join(", "),
        };
        let was = is.clone();
        out.push(
            TextInput::new("Pins", words, move |text| PortArgs {
                pins: text,
                contacts: Vec::new(),
                ..(*was).clone()
            })
            .into(),
        );
        let was = is.clone();
        out.extend(crate::connector::pins(
            &pins,
            Rc::new(move |pins| was.with_pins(pins)),
        ));
        if pins.is_empty() {
            return out;
        }
        let was = is.clone();
        out.push(
            NumericInput::integer("Rows", self.rows.max(1) as i64, move |n| PortArgs {
                rows: n.clamp(1, 20) as usize,
                ..(*was).clone()
            })
            .into(),
        );
        let (was, n) = (is.clone(), pins.len());
        out.push(
            Check::new("Place each pin", !self.at_pins.is_empty(), move |yes| {
                PortArgs {
                    at_pins: if yes { vec![None; n] } else { Vec::new() },
                    ..(*was).clone()
                }
            })
            .with_hint("Point at where each contact is on the part: a face, a hole's rim, a vertex. Without, they stand in their rows about the port")
            .into(),
        );
        if self.at_pins.is_empty() {
            return out;
        }
        let columns = ["Pin", "Is at"].map(str::to_owned).to_vec();
        let mut table = Table::new(columns).showing(n.clamp(1, 12));
        for (k, pin) in pins.iter().enumerate() {
            let at = self.at_pins.get(k).cloned().flatten();
            let was = is.clone();
            let field = ConnectorInput::new(
                pin.name.clone(),
                at.as_ref().map(Anchor::describe),
                move |picked| {
                    let mut new = (*was).clone();
                    new.at_pins.resize(n, None);
                    if let Some(anchor) = Anchor::picked(&picked) {
                        new.at_pins[k] = Some(anchor);
                    }
                    new
                },
            );
            let name = Label::new("", pin.name.clone(), Mood::Plain);
            table = table.row(vec![name.into(), field.into()], None);
        }
        out.push(table.into());
        out
    }
}

impl PortArgs {
    /// The rules its connector is read by: with its own in them.
    fn rules(&self) -> Rules {
        Rules::of(self.own.as_ref())
    }

    /// With `family` its own connector: called anew, the port and its
    /// words with it.
    fn with_own(&self, family: Family) -> Self {
        let mut new = self.clone();
        let was = self.rules().read(&self.connector);
        if let Some(mut fitting) = was
            && self
                .own
                .as_ref()
                .is_some_and(|own| own.name == fitting.family.name)
        {
            // (As many contacts as it had said of it, where that was how
            // many such a one has.)
            if fitting.contacts == fitting.family.contacts {
                fitting.contacts = family.contacts;
            }
            fitting.family = Arc::new(family.clone());
            new.connector = fitting.words();
        } else if self
            .own
            .as_ref()
            .is_some_and(|own| own.name.trim().is_empty())
        {
            // (It had no name for a moment, while it was typed.)
            new.connector = format!("{} {}", family.name, self.connector.trim());
        }
        new.own = Some(Arc::new(family));
        new
    }

    /// With `pins`, one by one; those of them that are placed stay so.
    fn with_pins(&self, pins: Vec<Pin>) -> Self {
        let mut new = self.clone();
        if !new.at_pins.is_empty() {
            let was = self.pins_read();
            // (One taken out of the middle: the others keep their places.)
            if pins.len() + 1 == was.len() {
                let same = |a: &Pin, b: &Pin| a.name == b.name && a.role == b.role;
                let gone = pins
                    .iter()
                    .zip(&was)
                    .position(|(a, b)| !same(a, b))
                    .unwrap_or(pins.len());
                if gone < new.at_pins.len() {
                    new.at_pins.remove(gone);
                }
            }
            new.at_pins.resize(pins.len(), None);
        }
        new.pins = String::new();
        new.contacts = pins;
        new
    }

    /// The port it is, at `frame`.
    pub fn said(&self, frame: workpiece_core::Pose) -> workpiece_core::world::Port {
        workpiece_core::world::Port {
            frame,
            connector: self.connector.clone(),
            lead: self.lead.max(0.0),
            pins: self.pins_read(),
            tail: self.tail.filter(|t| *t > 0.0),
            own: self
                .own
                .clone()
                .filter(|family| !family.name.trim().is_empty()),
        }
    }

    /// Its pins as they are said, in rows at the pitch of its connector.
    fn pins_read(&self) -> Vec<Pin> {
        let pitch = self
            .rules()
            .read(&self.connector)
            .map_or(2.54, |f| f.family.pitch);
        if self.contacts.is_empty() {
            return Pin::list(&self.pins, pitch, self.rows);
        }
        let mut pins = self.contacts.clone();
        Pin::in_rows(&mut pins, pitch, self.rows);
        pins
    }
}

impl Operation for PortArgs {
    const KIND: &'static str = "Port";
    type EditState = ();

    fn make<'a>(&'a self, id: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>> {
        let world = builder.world();
        let at = self
            .at
            .as_ref()
            .context("pick where the port is: a frame, a hole's rim or a face")?;
        let frame = at.frame_in(world)?;
        let mut port = self.said(frame);
        for (pin, at) in port.pins.iter_mut().zip(&self.at_pins) {
            if let Some(at) = at {
                let on = at
                    .frame_in(world)
                    .with_context(|| format!("where the pin {} is", pin.name))?;
                let p = frame.inverse().transform_point(on.translation());
                pin.at = [p.x, p.y];
            }
        }
        let mut made = Made::datum(id, Datum::Frame(DatumFrame::from_pose(frame)?));
        made.ports.push((id.to_owned(), port));
        Ok(made)
    }

    fn summary(&self) -> String {
        self.connector.clone()
    }
}

/// The ports of `world` and of what is placed in it, to be picked in the
/// view: `say` says of each what it is called there, and why it cannot be
/// picked, if it cannot.
pub(crate) fn offers(
    world: &World,
    say: impl Fn(&[String], &str, &workpiece_core::world::Port) -> Option<String>,
) -> Vec<PortOffer> {
    ports_in(world)
        .into_iter()
        .filter_map(|(instance, name, port)| {
            let at = placed_at(world, &instance)? * port.frame;
            let mut said = instance.clone();
            said.push(name.clone());
            let mut said = said.join(" › ");
            if !port.connector.is_empty() {
                said.push_str(&format!(" ({})", port.connector));
            }
            Some(PortOffer {
                refused: say(&instance, &name, &port),
                instance,
                port: name,
                said,
                at,
            })
        })
        .collect()
}

/// Every port of `world` and of what is placed in it, by the placed
/// parts it is on (names from `world` down) and its name.
pub fn ports_in(world: &World) -> Vec<(Vec<String>, String, workpiece_core::world::Port)> {
    fn walk(
        world: &World,
        path: &mut Vec<String>,
        out: &mut Vec<(Vec<String>, String, workpiece_core::world::Port)>,
    ) {
        for (name, port) in &world.ports {
            out.push((path.clone(), name.clone(), port.clone()));
        }
        for (name, placed) in &world.instances {
            path.push(name.clone());
            walk(&placed.world, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(world, &mut Vec::new(), &mut out);
    out
}
