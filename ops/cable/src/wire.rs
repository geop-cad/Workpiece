//! The [`HarnessWire`] step: a wire of a harness, routed through the
//! assembly between the parts its ends are designated as.

use std::rc::Rc;

use anyhow::Context;
use workpiece_core::beside::Beside;
use workpiece_core::operation::follow_instance;
use workpiece_core::widgets::{
    Label, Mood, NumericInput, PortInput, PortOffer, ToolButton, VBox, Widget,
};
use workpiece_core::world::cable::Wired;
use workpiece_core::world::harness::{Harness, HarnessWire as Wire, WireType};
use workpiece_core::world::{Cable, Plug, World};
use workpiece_core::{
    Arguments, Builder, Edit, EditContext, EditVisualization, Hotkey, Made, Operation, Parameters,
    Source,
};
use workpiece_ops_instances::assembly::cut_lengths;

use crate::cable::{PortRef, cut_again};
use crate::harness::diagram::{Spot, Status, WIRE};
use crate::harness::pick::{self, PickState, Picking};
use crate::place::no_references;
use crate::route::{self, RouteState, Via};

/// The arguments of [`HarnessWire`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HarnessWireArgs {
    /// The harness, by the name of its step.
    pub harness: String,
    /// The wire, by its id there; none while it is to be picked.
    pub wire: String,
    /// The points it is routed by, in order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<Via>,
    /// How much longer than the shortest smooth way it is cut, in percent.
    pub slack: f64,
}

impl Default for HarnessWireArgs {
    fn default() -> Self {
        Self {
            harness: String::new(),
            wire: String::new(),
            via: Vec::new(),
            slack: 2.0,
        }
    }
}

/// A wire of a harness, routed: from port to port on the placed parts
/// that are its components, as thick, as stiff, in the colours and with
/// the plugs the diagram says.
pub type HarnessWire = workpiece_core::Step<HarnessWireArgs>;

no_references!(HarnessWireArgs);

/// What is going on while a wire of a harness is edited.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HarnessWireState {
    /// Whether another wire is being picked.
    pub picking: bool,
    /// The diagram it is picked from.
    pub(crate) pick: PickState,
    /// Whether it is picked in the view, by a port it ends at, and not in
    /// the diagram.
    pub in_view: bool,
    /// Its route.
    pub route: RouteState,
    /// The way it is to find by itself, if it was asked to: for what the
    /// step was then, and what comes of it.
    pub(crate) finding: Option<(HarnessWireArgs, Finding)>,
    /// Why it could not be routed by itself, if it was asked to be.
    pub refused: Option<String>,
}

/// A wire's way being found: the wire by it, or why there is none.
type Finding = Beside<Result<HarnessWireArgs, String>>;

/// Whether both ends of `wire` are placed, by `placed`; which is not.
fn ends_placed(
    harness: &Harness,
    wire: &Wire,
    placed: impl Fn(&str) -> bool,
) -> Result<(), String> {
    for end in &wire.ends {
        if !placed(&end.component) {
            let name = harness
                .component(&end.component)
                .map_or(end.component.as_str(), |c| c.name.as_str());
            return Err(format!(
                "{} goes to {name}, which is not placed yet: place it from the harness, or designate the part that is it",
                wire.label
            ));
        }
    }
    Ok(())
}

/// The plug called `name` on a wire `diameter` thick: as large as that
/// connector is, where it is known or one of `harness`'s own.
fn plug(harness: &Harness, name: Option<String>, diameter: f64) -> Plug {
    let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_default();
    if name.is_empty() {
        return Plug {
            name,
            diameter: 0.0,
            length: 0.0,
            own: None,
        };
    }
    let family = harness.rules.read(&name).map(|f| f.family);
    // (One that is not known: a sleeve about the wire.)
    let mut plug = Plug {
        own: family.filter(|f| harness.rules.connectors.contains(f)),
        name,
        diameter: diameter * 1.8,
        length: diameter * 4.0,
    };
    if let Some(hull) = plug.hull(true) {
        plug.sized(&hull);
    }
    plug
}

impl HarnessWireArgs {
    /// The wire it is, and its type.
    fn said<'a>(&self, harness: &'a Harness) -> anyhow::Result<(&'a Wire, &'a WireType)> {
        let wire = harness.wire(&self.wire).with_context(|| {
            format!(
                "the harness {} has no wire {:?} any more",
                self.harness, self.wire
            )
        })?;
        let kind = harness
            .kind(&wire.kind)
            .with_context(|| format!("the type of the wire {} is gone: choose one", wire.label))?;
        Ok((wire, kind))
    }

    /// The cable it makes in `world`, its lengths still to cut.
    pub fn cable(&self, world: &World, parameters: &Parameters) -> anyhow::Result<Cable> {
        let harness = pick::harness(world, &self.harness)?;
        let (wire, kind) = self.said(harness)?;
        let cores = kind.conductors.len();
        ends_placed(harness, wire, |c| {
            pick::instance_of(world, &self.harness, c).is_some()
        })
        .map_err(|why| anyhow::anyhow!("{why}"))?;
        let end = |which: usize| -> anyhow::Result<_> {
            let end = &wire.ends[which];
            let instance = pick::instance_of(world, &self.harness, &end.component)
                .context("its part is not placed")?;
            let mut point = PortRef {
                instance: instance.to_vec(),
                port: end.port.clone(),
            }
            .point(world)?;
            // (Onto the pins it goes to, of those that are wired one by
            // one; a housing goes into the middle of its port.)
            if harness
                .port(end)
                .is_some_and(|p| p.pin_by_pin(&harness.rules))
            {
                point.pins = (0..cores).filter_map(|k| end.pin(k)).collect();
            }
            Ok(point)
        };
        let mut points = vec![end(0)?];
        for via in &self.via {
            points.push(via.point(world, &route::resolve(parameters))?);
        }
        points.push(end(1)?);
        let look = kind.jacket.or(kind.conductors.first().copied());
        Ok(Cable {
            points,
            lengths: Vec::new(),
            diameter: kind.diameter.max(0.1),
            bend_radius: kind.bend_radius.max(0.0),
            slack: self.slack.max(0.0) / 100.0,
            colour: look.unwrap_or_default().colour,
            kind: kind.name.clone(),
            label: wire.label.clone(),
            plugs: [0, 1].map(|which| {
                let mut plug = plug(harness, harness.plug(wire, which), kind.diameter);
                // (Plugged onto a lead of the port's, it is not at the port.)
                if harness
                    .port(&wire.ends[which])
                    .is_some_and(|p| p.tail.is_some())
                {
                    plug.length = 0.0;
                }
                plug
            }),
            wired: Some(Wired {
                harness: self.harness.clone(),
                wire: self.wire.clone(),
                conductors: kind.conductors.clone(),
                straight: kind.straight,
                jacket: kind.jacket,
                lead: self.lead(harness),
            }),
        })
    }

    /// It by a way of its own, round what is in `world` (what is there by
    /// the step `id`, which it is made by): the points it is routed by
    /// are those [`crate::find`] finds.
    pub fn routed(&self, world: &World, parameters: &Parameters, id: &str) -> anyhow::Result<Self> {
        self.routed_while(world, parameters, id, &|| true)
    }

    /// The same, given up once it is no longer `wanted`.
    fn routed_while(
        &self,
        world: &World,
        parameters: &Parameters,
        id: &str,
        wanted: &dyn Fn() -> bool,
    ) -> anyhow::Result<Self> {
        let mut new = self.clone();
        new.via = Vec::new();
        let cable = new.cable(world, parameters)?;
        new.via = crate::find::find_while(world, &cable, id, wanted)?
            .into_iter()
            .map(Via::open)
            .collect();
        Ok(new)
    }

    /// The ends of `wires` (each with why it cannot be routed, if it
    /// cannot) that are placed in `world`, each with its wire: to pick
    /// the wire by, at the port it goes to.
    fn offers(
        &self,
        world: &World,
        harness: &Harness,
        wires: &[(String, Result<(), String>)],
    ) -> Vec<(String, PortOffer)> {
        let ports = crate::port::offers(world, |_, _, _| None);
        let mut out = Vec::new();
        for (id, may) in wires {
            let Some(wire) = harness.wire(id) else {
                continue;
            };
            for (which, end) in wire.ends.iter().enumerate() {
                let Some(instance) = pick::instance_of(world, &self.harness, &end.component) else {
                    continue;
                };
                let Some(port) = ports
                    .iter()
                    .find(|p| p.instance == instance && p.port == end.port)
                else {
                    continue;
                };
                out.push((
                    id.clone(),
                    PortOffer {
                        said: format!(
                            "{}: {} to {}",
                            wire.label,
                            harness.end_said(end),
                            harness.end_said(&wire.ends[1 - which])
                        ),
                        refused: may.clone().err(),
                        ..port.clone()
                    },
                ));
            }
        }
        out
    }

    /// The lead of its own the port it goes to has, which it is not to be
    /// longer than — or those of both, where the one plugs into the other.
    fn lead(&self, harness: &Harness) -> Option<(String, f64)> {
        let wire = harness.wire(&self.wire)?;
        let mut leads = wire
            .ends
            .iter()
            .enumerate()
            .filter(|(which, _)| harness.is_own_lead(wire, *which))
            .filter_map(|(_, end)| Some((harness.end_said(end), harness.port(end)?.tail?)));
        let first = leads.next()?;
        Some(match leads.next() {
            Some(other) => (
                format!("{} and of {} together", first.0, other.0),
                first.1 + other.1,
            ),
            None => first,
        })
    }
}

impl Operation for HarnessWireArgs {
    const KIND: &'static str = "HarnessWire";
    type EditState = HarnessWireState;

    fn make<'a>(&'a self, id: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>> {
        let world = builder.world();
        pick::harness(world, &self.harness)?;
        anyhow::ensure!(
            !self.wire.is_empty(),
            "click the wire to route in the diagram"
        );
        let twice = world.cables.iter().find(|(_, c)| {
            c.wired
                .as_ref()
                .is_some_and(|w| w.harness == self.harness && w.wire == self.wire)
        });
        if let Some((step, cable)) = twice {
            anyhow::bail!("{} is routed already, by {step}", cable.label);
        }
        let cable = self.cable(world, builder.parameters())?;
        let mut made = Made::default();
        made.cables.push((id.to_owned(), cable));
        Ok(made)
    }

    /// (It is cut to length once the parts are where they end up.)
    fn settles(&self) -> bool {
        true
    }

    fn carries_out(&self) -> Option<(&str, String)> {
        (!self.wire.is_empty()).then(|| (self.harness.as_str(), format!("{WIRE}{}", self.wire)))
    }

    fn follow(&mut self, from: &str, to: &str) {
        if self.harness == from {
            to.clone_into(&mut self.harness);
        }
        for via in &mut self.via {
            follow_instance(&mut via.instance, from, to);
        }
    }

    fn summary(&self) -> String {
        match self.wire.is_empty() {
            true => "its wire to pick".to_owned(),
            false => format!("{} of {}", self.wire, self.harness),
        }
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        state: &HarnessWireState,
    ) -> EditVisualization<Edit<Self, HarnessWireState>> {
        let world = context.world.clone();
        let status = Status::of(&context.parts.facts(), context.cache, &self.harness);
        let args = self.clone();
        let field = pick::harness_field(&world, &self.harness, move |harness| {
            Edit::args(Self {
                harness,
                wire: String::new(),
                via: Vec::new(),
                ..args.clone()
            })
        });
        // The wires there are, and why one cannot be routed (again).
        let empty = Harness::default();
        let harness = world.harnesses.get(&self.harness).unwrap_or(&empty);
        let wires: Vec<(String, Result<(), String>)> = harness
            .wires
            .iter()
            .map(|w| {
                let routed = status.routed.get(&w.id).filter(|(s, _)| s != context.step);
                let may = match routed {
                    Some((step, _)) => Err(format!("{} is routed already, by {step}", w.label)),
                    None => ends_placed(harness, w, |c| {
                        pick::instance_of(&world, &self.harness, c).is_some()
                    }),
                };
                (w.id.clone(), may)
            })
            .collect();
        // Another way to say which: in the diagram, or in the view.
        let other = |in_view: bool| {
            let state = HarnessWireState {
                picking: true,
                in_view,
                ..HarnessWireState::default()
            };
            let (label, icon, key, hint) = if in_view {
                (
                    "Pick in the view",
                    "port",
                    'V',
                    "Click a port that the wire goes to, on a part that is placed",
                )
            } else {
                (
                    "Pick in the diagram",
                    "harness",
                    'H',
                    "Click the wire where it is drawn in the harness's diagram",
                )
            };
            ToolButton::new(icon, label, Hotkey::shift(key), move || {
                Edit::state(state.clone())
            })
            .with_hint(hint)
        };
        let back = (!self.wire.is_empty()).then(|| {
            ToolButton::new(
                "harness-wire",
                "Back to the wire",
                Hotkey::shift('W'),
                || Edit::state(HarnessWireState::default()),
            )
            .into()
        });
        // The wire `id` picked: the one it was keeps its way, another goes
        // its own.
        let args = self.clone();
        let picked = move |id: &str| {
            let args = if args.wire == id {
                args.clone()
            } else {
                Self {
                    wire: id.to_owned(),
                    via: Vec::new(),
                    ..args.clone()
                }
            };
            Edit::both(args, HarnessWireState::default())
        };
        let picking = self.wire.is_empty() || state.picking;
        if picking && state.in_view {
            // Each end that is placed of every wire, at the port it is on.
            let offers = Rc::new(self.offers(&world, harness, &wires));
            let mut fields: Vec<Widget<_>> = field.into_iter().collect();
            let hint = if offers.is_empty() {
                "No part that a wire goes to is placed yet"
            } else {
                "Click a port: the wire that goes to it is routed. Where several do, Tab goes through them"
            };
            fields.push(Label::new("", hint, Mood::Plain).into());
            let all = offers.clone();
            let ids: Vec<String> = all.iter().map(|(id, _)| id.clone()).collect();
            let offers = Rc::new(all.iter().map(|(_, offer)| offer.clone()).collect());
            fields.push(PortInput::new("Wire at", None, offers, move |k| picked(&ids[k])).into());
            fields.push(other(false).into());
            fields.extend(back);
            return EditVisualization::new(VBox::new(fields), Default::default());
        }
        if picking {
            let spots = wires
                .into_iter()
                .map(|(id, may)| (Spot::Wire(id), may))
                .collect();
            let (again, route) = (state.picking, state.route);
            return pick::from_diagram(
                context,
                Picking {
                    harness: &self.harness,
                    hint: "Click the wire to route: those whose ends are placed are marked",
                    state: &state.pick,
                    fields: field
                        .into_iter()
                        .chain([other(true).into()])
                        .chain(back)
                        .collect(),
                    spots,
                },
                move |spot| match spot {
                    Spot::Wire(id) => picked(id),
                    _ => Edit::state(HarnessWireState::default()),
                },
                move |pick| HarnessWireState {
                    picking: again,
                    pick,
                    in_view: false,
                    route,
                    ..HarnessWireState::default()
                },
            );
        }
        let mut fields: Vec<Widget<Edit<Self, HarnessWireState>>> = field.into_iter().collect();
        // Which wire it is. (Another goes its own way.)
        let said = harness.wire(&self.wire).map_or_else(
            || format!("{} is gone from the harness", self.wire),
            |w| {
                format!(
                    "{}: {} to {}",
                    w.label,
                    harness.end_said(&w.ends[0]),
                    harness.end_said(&w.ends[1])
                )
            },
        );
        fields.push(Label::new("Wire", said, Mood::Plain).into());
        fields.push(other(false).into());
        fields.push(other(true).into());
        let plain = |label: &str, text: String| Label::new(label, text, Mood::Plain).into();
        if let Ok((wire, kind)) = self.said(harness) {
            fields.push(plain(
                "Type",
                format!(
                    "{}, Ø{}, bent to {} at most",
                    kind.name, kind.diameter, kind.bend_radius
                ),
            ));
            let plug = |which| {
                harness
                    .plug(wire, which)
                    .unwrap_or_else(|| "the part's own lead".to_owned())
            };
            fields.push(plain("Plugs", format!("{} – {}", plug(0), plug(1))));
        }
        if let Some((_, Some(length))) = status.routed.get(&self.wire) {
            fields.push(plain("Length", format!("{length:.0}")));
            if let Ok((wire, kind)) = self.said(harness)
                && let Some(why) =
                    kind.too_long(length - harness.onto_leads(wire), |l| status.length_said(l))
            {
                fields.push(Label::new("", why, Mood::Warning).into());
            }
        }
        let args = self.clone();
        fields.push(
            NumericInput::new("Slack, %", self.slack, move |slack| {
                Edit::args(Self {
                    slack: slack.max(0.0),
                    ..args.clone()
                })
            })
            .into(),
        );
        let (args, pick) = (self.clone(), state.pick.clone());
        let changed = route::changing(
            move |via| Self {
                via,
                ..args.clone()
            },
            move |route| HarnessWireState {
                pick: pick.clone(),
                picking: false,
                in_view: false,
                route,
                ..HarnessWireState::default()
            },
        );
        // By itself: round what is in its way.
        // (Not what was asked for before the step was changed.)
        let finding = state.finding.as_ref().filter(|(of, _)| of == self);
        let found = finding.map(|(_, finding)| {
            let (args, now) = (self.clone(), world.clone());
            let (parameters, step) = (context.parameters.clone(), context.step.to_owned());
            finding.look(move |wanted| {
                args.routed_while(&now, &parameters, &step, &|| wanted.still())
                    .map_err(|why| format!("{why:#}"))
            })
        });
        let (working, found) = (found == Some(None), found.flatten());
        let args = self.clone();
        fields.push(
            ToolButton::new("cable-route", "Route it", Hotkey::shift('R'), move || {
                Edit::state(HarnessWireState {
                    finding: Some((args.clone(), Finding::default())),
                    ..HarnessWireState::default()
                })
            })
            .disabled(working.then(|| "It is finding its way".to_owned()))
            .with_hint("Finds its way by itself: round the parts and the other wires that are there, bent no tighter than it may be. Place the parts first")
            .into(),
        );
        if working {
            let text = "Finding its way round the parts…";
            fields.push(Label::new("", text, Mood::Plain).into());
        }
        if let Some(why) = &state.refused {
            fields.push(Label::new("", why.clone(), Mood::Warning).into());
        }
        fields.extend(route::fields(&self.via, state.route, context, &changed));
        fields.push(cut_again());
        let mut shown = EditVisualization::new(VBox::new(fields), Default::default());
        shown.working = working;
        shown.arrived = found.map(|found| match found {
            Ok(routed) => Edit::both(routed, HarnessWireState::default()),
            Err(why) => Edit::state(HarnessWireState {
                refused: Some(why),
                ..HarnessWireState::default()
            }),
        });
        if let Ok(mut cable) = self.cable(&world, context.parameters) {
            cable.lengths = cut_lengths(context.step, &cable, context.cache).unwrap_or_default();
            if let Some(handle) = route::handle(&world, &cable, &self.via, state.route, changed) {
                shown.handles.insert("wire".into(), handle);
            }
        }
        shown
    }
}
