//! The [`Port`] step: where a cable plugs in.

use anyhow::Context;
use workpiece_core::widgets::{ConnectorInput, NumericInput, TextInput, Widget};
use workpiece_core::world::wiring::{Fitting, Pin};
use workpiece_core::world::{Datum, DatumFrame, World};
use workpiece_core::{Builder, EditContext, Made, Operation, Source};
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
}

/// Where a cable plugs in: a frame of its own (called as the step), and
/// the port.
pub type Port = workpiece_core::Step<PortArgs>;

impl workpiece_core::Arguments for PortArgs {
    fn references(&self) -> Vec<Source> {
        self.at
            .iter()
            .filter(|a| a.instance.is_empty())
            .map(|a| a.source.clone())
            .collect()
    }

    fn references_mut(&mut self) -> Vec<&mut Source> {
        self.at
            .iter_mut()
            .filter(|a| a.instance.is_empty())
            .map(|a| &mut a.source)
            .collect()
    }

    fn fields(&self, _: &EditContext<'_>) -> Vec<Widget<Self>> {
        let (at, connector, lead) = (self.clone(), self.clone(), self.clone());
        let (pins, tail) = (self.clone(), self.clone());
        vec![
            ConnectorInput::new(
                "At",
                self.at.as_ref().map(Anchor::describe),
                move |picked| PortArgs {
                    at: Anchor::picked(&picked).or_else(|| at.at.clone()),
                    ..at.clone()
                },
            )
            .into(),
            TextInput::new("Connector", self.connector.clone(), move |text| PortArgs {
                connector: text,
                ..connector.clone()
            })
            .into(),
            NumericInput::new("Lead", self.lead, move |value| PortArgs {
                lead: value.max(0.0),
                ..lead.clone()
            })
            .into(),
            TextInput::new("Pins", self.pins.clone(), move |text| PortArgs {
                pins: text,
                ..pins.clone()
            })
            .into(),
            NumericInput::new("Own lead", self.tail.unwrap_or(0.0), move |value| {
                PortArgs {
                    tail: (value > 0.0).then_some(value),
                    ..tail.clone()
                }
            })
            .into(),
        ]
    }
}

impl PortArgs {
    /// The port it is, at `frame`.
    pub fn said(&self, frame: workpiece_core::Pose) -> workpiece_core::world::Port {
        workpiece_core::world::Port {
            frame,
            connector: self.connector.clone(),
            lead: self.lead.max(0.0),
            pins: self.pins_read(),
            tail: self.tail.filter(|t| *t > 0.0),
        }
    }

    /// Its pins as they are said, in a row at the pitch of its connector.
    fn pins_read(&self) -> Vec<Pin> {
        let pitch = Fitting::read(&self.connector).map_or(2.54, |f| f.family.pitch);
        Pin::list(&self.pins, pitch, 1)
    }
}

impl Operation for PortArgs {
    const KIND: &'static str = "Port";
    type EditState = ();

    fn make<'a>(&'a self, id: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>> {
        let at = self
            .at
            .as_ref()
            .context("pick where the port is: a frame, a hole's rim or a face")?;
        let frame = at.frame_in(builder.world())?;
        let mut made = Made::datum(id, Datum::Frame(DatumFrame::from_pose(frame)?));
        made.ports.push((id.to_owned(), self.said(frame)));
        Ok(made)
    }

    fn summary(&self) -> String {
        self.connector.clone()
    }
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
