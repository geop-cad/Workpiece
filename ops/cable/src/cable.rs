//! The [`Cable`] step: a cable from one port to another, routed over the
//! parts of an assembly.

use std::rc::Rc;

use anyhow::Context;
use workpiece_core::operation::follow_instance;
use workpiece_core::widgets::{
    ColourInput, NumericInput, PortInput, TextInput, ToolButton, VBox, Widget,
};
use workpiece_core::world::cable::world_at;
use workpiece_core::world::wiring::Rules;
use workpiece_core::world::{CablePoint, Plug, Through, World};
use workpiece_core::{
    Builder, Edit, EditContext, EditVisualization, Hotkey, Made, Operation, Parameters, Source,
};

use crate::port::offers;
use crate::route::{self, RouteState, Via};

/// A port, by the placed parts it is on and its name.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PortRef {
    /// The placed parts it is on, from the assembly down.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instance: Vec<String>,
    /// The port's name, in the world of the last of them.
    pub port: String,
}

impl PortRef {
    fn describe(&self) -> String {
        let mut all = self.instance.clone();
        all.push(self.port.clone());
        all.join(" › ")
    }
}

/// The arguments of [`Cable`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CableArgs {
    /// The port it starts at.
    #[serde(default)]
    pub from: Option<PortRef>,
    /// The port it ends at.
    #[serde(default)]
    pub to: Option<PortRef>,
    /// The points it is routed by, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<Via>,
    /// How thick it is.
    pub diameter: f64,
    /// How tight it may bend.
    pub bend_radius: f64,
    /// How much longer than the shortest smooth way it is cut, in percent.
    pub slack: f64,
    /// Its colour.
    pub colour: [u8; 3],
    /// What it is: its type and conductors.
    #[serde(default)]
    pub kind: String,
    /// What a parts list and its label call it.
    #[serde(default)]
    pub label: String,
    /// The connectors at its start and its end.
    #[serde(default)]
    pub plugs: [String; 2],
    /// How thick the connectors are.
    pub plug_diameter: f64,
    /// How long the connectors are.
    pub plug_length: f64,
}

impl Default for CableArgs {
    fn default() -> Self {
        Self {
            from: None,
            to: None,
            via: Vec::new(),
            diameter: 6.0,
            bend_radius: 30.0,
            slack: 5.0,
            colour: [30, 30, 32],
            kind: String::new(),
            label: String::new(),
            plugs: [String::new(), String::new()],
            plug_diameter: 14.0,
            plug_length: 30.0,
        }
    }
}

/// A cable from one port to another, routed by points: see the crate's
/// documentation.
pub type Cable = workpiece_core::Step<CableArgs>;

impl workpiece_core::Arguments for CableArgs {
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

impl PortRef {
    /// It as an end of a cable in `world`, the cable's.
    pub(crate) fn point(&self, world: &World) -> anyhow::Result<CablePoint> {
        let within = world_at(world, &self.instance)
            .with_context(|| format!("no placed part {}", self.instance.join(" › ")))?;
        let found = within
            .ports
            .get(&self.port)
            .with_context(|| format!("no port {}", self.describe()))?;
        Ok(CablePoint {
            instance: self.instance.clone(),
            at: found.frame.translation(),
            through: Through::Port(self.port.clone()),
            pins: Vec::new(),
        })
    }
}

impl CableArgs {
    /// Its points in `world`, the cable's: the ports and what it is
    /// routed by.
    fn points(&self, world: &World, parameters: &Parameters) -> anyhow::Result<Vec<CablePoint>> {
        let port = |p: &Option<PortRef>, which: &str| -> anyhow::Result<CablePoint> {
            p.as_ref()
                .with_context(|| format!("pick the port it {which}"))?
                .point(world)
        };
        let mut points = vec![port(&self.from, "starts at")?];
        for via in &self.via {
            points.push(via.point(world, &route::resolve(parameters))?);
        }
        points.push(port(&self.to, "ends at")?);
        Ok(points)
    }

    /// The cable it makes in `world`, its lengths still to cut (see
    /// [`workpiece_ops_instances::assembly::settle`]).
    pub fn cable(
        &self,
        world: &World,
        parameters: &Parameters,
    ) -> anyhow::Result<workpiece_core::world::Cable> {
        anyhow::ensure!(self.diameter > 0.0, "a cable is thicker than nothing");
        // A connector there is a hull of, or that is the port's own, is as
        // large as that; another as the fields say.
        let plug = |name: &str, end: &Option<PortRef>| {
            let own = end.as_ref().and_then(|end| {
                let port = world_at(world, &end.instance)?.ports.get(&end.port)?;
                let own = port.own.clone()?;
                let is = Rules::of(Some(&own)).read(name)?.family.name == own.name;
                is.then_some(own)
            });
            let mut plug = Plug {
                name: name.to_owned(),
                diameter: self.plug_diameter.max(self.diameter),
                length: self.plug_length.max(0.0),
                own,
            };
            if let Some(hull) = plug.hull(false) {
                plug.sized(&hull);
            }
            plug
        };
        Ok(workpiece_core::world::Cable {
            points: self.points(world, parameters)?,
            lengths: Vec::new(),
            diameter: self.diameter,
            bend_radius: self.bend_radius.max(0.0),
            slack: self.slack.max(0.0) / 100.0,
            colour: self.colour,
            kind: self.kind.clone(),
            label: self.label.clone(),
            plugs: [
                plug(&self.plugs[0], &self.from),
                plug(&self.plugs[1], &self.to),
            ],
            wired: None,
        })
    }
}

impl Operation for CableArgs {
    const KIND: &'static str = "Cable";
    type EditState = RouteState;

    fn make<'a>(&'a self, id: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>> {
        let world = builder.world();
        let cable = self.cable(world, builder.parameters())?;
        let mut made = Made::default();
        made.cables.push((id.to_owned(), cable));
        Ok(made)
    }

    /// (It is cut to length once the parts are where they end up.)
    fn settles(&self) -> bool {
        true
    }

    fn follow(&mut self, from: &str, to: &str) {
        let ends = [&mut self.from, &mut self.to];
        let ends = ends.into_iter().flatten().map(|p| &mut p.instance);
        for instance in ends.chain(self.via.iter_mut().map(|v| &mut v.instance)) {
            follow_instance(instance, from, to);
        }
    }

    fn summary(&self) -> String {
        let ends = match (&self.from, &self.to) {
            (Some(a), Some(b)) => format!("{} to {}", a.describe(), b.describe()),
            _ => "its ends to pick".to_owned(),
        };
        format!("Ø{}, {ends}", self.diameter)
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        state: &RouteState,
    ) -> EditVisualization<Edit<Self, RouteState>> {
        let world = context.world.clone();
        let args = self.clone();
        let end = |which: usize| {
            let args = args.clone();
            let ends = [&self.from, &self.to];
            // Every port there is; one it cannot end at says why.
            let offers = Rc::new(offers(&world, |instance, name, port| {
                let is = |p: &Option<PortRef>| {
                    p.as_ref()
                        .is_some_and(|p| p.instance == instance && p.port == name)
                };
                if is(ends[1 - which]) {
                    let other = if which == 0 { "ends" } else { "starts" };
                    return Some(format!("the cable {other} there"));
                }
                let plug = self.plugs[which].trim();
                if plug.is_empty() || port.connector.is_empty() {
                    return None;
                }
                Rules::of(port.own.as_ref())
                    .goes(plug, &port.connector)
                    .err()
            }));
            let label = if which == 0 { "From" } else { "To" };
            let picked = ends[which].as_ref().map(PortRef::describe);
            let all = offers.clone();
            PortInput::new(label, picked, offers, move |k| {
                let port = Some(PortRef {
                    instance: all[k].instance.clone(),
                    port: all[k].port.clone(),
                });
                let mut new = args.clone();
                if which == 0 {
                    new.from = port;
                } else {
                    new.to = port;
                }
                Edit::args(new)
            })
        };
        let num = |label: &str,
                   value: f64,
                   set: fn(&mut CableArgs, f64)|
         -> Widget<Edit<Self, RouteState>> {
            let args = args.clone();
            NumericInput::new(label, value, move |v| {
                let mut new = args.clone();
                set(&mut new, v);
                Edit::args(new)
            })
            .into()
        };
        let text = |label: &str,
                    value: &str,
                    set: fn(&mut CableArgs, String)|
         -> Widget<Edit<Self, RouteState>> {
            let args = args.clone();
            TextInput::new(label, value, move |v| {
                let mut new = args.clone();
                set(&mut new, v);
                Edit::args(new)
            })
            .into()
        };
        let mut fields: Vec<Widget<Edit<Self, RouteState>>> = vec![
            end(0).into(),
            end(1).into(),
            num("Diameter", self.diameter, |a, v| a.diameter = v.max(0.1)),
            num("Bend radius", self.bend_radius, |a, v| {
                a.bend_radius = v.max(0.0)
            }),
            num("Slack, %", self.slack, |a, v| a.slack = v.max(0.0)),
            {
                let args = args.clone();
                ColourInput::new("Colour", Some(self.colour), move |c| {
                    let mut new = args.clone();
                    if let Some(c) = c {
                        new.colour = c;
                    }
                    Edit::args(new)
                })
                .into()
            },
            text("Type", &self.kind, |a, v| a.kind = v),
            text("Label", &self.label, |a, v| a.label = v),
            text("Connector at the start", &self.plugs[0], |a, v| {
                a.plugs[0] = v
            }),
            text("Connector at the end", &self.plugs[1], |a, v| {
                a.plugs[1] = v
            }),
            num("Connector diameter", self.plug_diameter, |a, v| {
                a.plug_diameter = v.max(0.0)
            }),
            num("Connector length", self.plug_length, |a, v| {
                a.plug_length = v.max(0.0)
            }),
        ];
        // The route: its points, and the cable as it lies, to drag.
        let args = self.clone();
        let changed = route::changing(
            move |via| Self {
                via,
                ..args.clone()
            },
            |state| state,
        );
        fields.extend(route::fields(&self.via, *state, context, &changed));
        fields.push(cut_again());
        let mut shown = EditVisualization::new(VBox::new(fields), Default::default());
        if let Ok(cable) = self.cable(&world, context.parameters)
            && let Some(handle) = route::handle(&world, &cable, &self.via, *state, changed)
        {
            shown.handles.insert("cable".into(), handle);
        }
        shown
    }
}

/// The button that has a cable cut again, for where the parts are now.
pub(crate) fn cut_again<A: 'static, S: 'static>() -> Widget<Edit<A, S>> {
    ToolButton::new("cable-cut", "Cut it again", Hotkey::shift('C'), || {
        Edit::kept(Vec::new())
    })
    .with_hint("As long as it has to be where the parts are now: a cable keeps the length it was cut to as they move")
    .into()
}
