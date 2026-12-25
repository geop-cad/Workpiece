//! What the steps that carry a harness out share: which harness it is,
//! what of it is placed, and its diagram shown to pick from.

use std::rc::Rc;

use anyhow::Context;
use workpiece_core::handles::{Board, CanvasEventKind, CanvasShape, Tone};
use workpiece_core::widgets::{Choice, Group, HBox, Label, Mood, Widget};
use workpiece_core::world::World;
use workpiece_core::world::cable::world_at;
use workpiece_core::world::harness::{Component, Harness, component_key};
use workpiece_core::{Edit, EditContext, EditVisualization};

use super::diagram::{Diagram, Paper, Spot, Status};

/// The harness of the step `id`.
pub(crate) fn harness<'a>(world: &'a World, id: &str) -> anyhow::Result<&'a Harness> {
    anyhow::ensure!(
        !world.harnesses.is_empty(),
        "there is no wire harness before this step: say one in a diagram first"
    );
    world
        .harnesses
        .get(id)
        .with_context(|| format!("there is no wire harness {id:?}"))
}

/// The component `id` of the harness `harness`.
pub(crate) fn component<'a>(
    world: &'a World,
    harness_id: &str,
    id: &str,
) -> anyhow::Result<&'a Component> {
    harness(world, harness_id)?
        .component(id)
        .with_context(|| format!("the harness {harness_id} has no component {id:?} any more"))
}

/// The harness a tool starts with: the last there is.
pub(crate) fn last(world: &World) -> String {
    world
        .harnesses
        .keys()
        .next_back()
        .cloned()
        .unwrap_or_default()
}

/// Which placed part is the component `component`: its names from
/// `world` down.
pub(crate) fn instance_of<'a>(
    world: &'a World,
    harness: &str,
    component: &str,
) -> Option<&'a [String]> {
    world
        .designated
        .get(&component_key(harness, component))
        .map(Vec::as_slice)
}

/// Whether the placed part at `instance` may be the component
/// `component` of the harness `harness`: it has its ports, and neither
/// is another's already. Why not, if not.
pub(crate) fn may_be(
    world: &World,
    harness: &str,
    component: &Component,
    instance: &[String],
) -> Result<(), String> {
    let said = instance.join(" › ");
    let Some(within) = world_at(world, instance) else {
        return Err(format!("there is no placed part {said}"));
    };
    if let Some(is) = instance_of(world, harness, &component.id) {
        return Err(format!(
            "{} is placed already, as {}",
            component.name,
            is.join(" › ")
        ));
    }
    let taken = world.designated.iter().find(|(_, i)| *i == instance);
    if let Some((key, _)) = taken {
        let name = key
            .rsplit_once('/')
            .and_then(|(h, c)| world.harnesses.get(h)?.component(c))
            .map_or(key.as_str(), |c| c.name.as_str());
        return Err(format!("{said} is {name} already"));
    }
    let Some(of) = world.harnesses.get(harness) else {
        return Err(format!("there is no wire harness {harness:?}"));
    };
    of.fits(component, within.designation.as_deref(), &within.ports)
}

/// What the pointer does on a diagram that is picked from.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PickState {
    /// What it is on.
    pub(crate) hover: Option<Spot>,
    /// Why what was clicked last was not taken.
    pub(crate) refused: Option<String>,
}

/// The field that says which harness a step is of; nothing, where there
/// is but one.
pub(crate) fn harness_field<M: 'static>(
    world: &World,
    is: &str,
    set: impl Fn(String) -> M + 'static,
) -> Option<Widget<M>> {
    let mut names: Vec<String> = world.harnesses.keys().cloned().collect();
    if names.len() < 2 && names.iter().any(|n| n == is) {
        return None;
    }
    let at = names.iter().position(|n| n == is).unwrap_or_else(|| {
        names.push("(none)".to_owned());
        names.len() - 1
    });
    let options = names.clone();
    Some(
        Choice::new("Harness", options, at, move |k| set(names[k].clone()))
            .buttons()
            .into(),
    )
}

/// A diagram to pick something of it from.
pub(crate) struct Picking<'a, M> {
    /// The harness, by the name of its step.
    pub harness: &'a str,
    /// What to do, in words.
    pub hint: &'a str,
    /// How the pointer stands.
    pub state: &'a PickState,
    /// The fields beside it: which harness it is, other ways to pick.
    pub fields: Vec<Widget<M>>,
    /// What there is to pick, and why it cannot be, where it cannot.
    pub spots: Vec<(Spot, Result<(), String>)>,
}

/// The diagram `picking` shown: `take` picks something of it, `keep` keeps
/// how the pointer stands.
pub(crate) fn from_diagram<A: 'static, S: 'static>(
    context: &EditContext<'_>,
    picking: Picking<'_, Edit<A, S>>,
    take: impl Fn(&Spot) -> Edit<A, S> + 'static,
    keep: impl Fn(PickState) -> S + 'static,
) -> EditVisualization<Edit<A, S>> {
    let Picking {
        harness: id,
        hint,
        state,
        fields,
        spots,
    } = picking;
    let status = Status::of(&context.parts.facts(), context.cache, id);
    let empty = Harness::default();
    let harness = context.world.harnesses.get(id).unwrap_or(&empty);
    // (The smallest sheet that all of it is on.)
    let paper = Paper::ALL
        .into_iter()
        .find(|p| {
            let [w, h] = p.size();
            harness.components.iter().all(|c| {
                let size = super::diagram::box_size(c);
                c.at[0] + size[0] <= w && c.at[1] + size[1] <= h
            })
        })
        .unwrap_or(Paper::A0);
    let laid = Rc::new(Diagram::of(harness, paper.size()));
    let ink = Rc::new(laid.ink(harness, &status));
    let spots = Rc::new(spots);
    // What of the diagram a spot stands for.
    let stands = {
        let spots = spots.clone();
        move |spot: Spot| -> Option<(Spot, Result<(), String>)> {
            let spot = match spot {
                Spot::Port(component, ..) => Spot::Component(component),
                spot => spot,
            };
            spots.iter().find(|(s, _)| *s == spot).cloned()
        }
    };
    let (on, found, was) = (laid.clone(), stands, state.clone());
    let mut board = Board::new(laid.size, ink, move |event| {
        let spot = on.spot(event.at, 6.0 * event.view.pixel).and_then(&found);
        match event.kind {
            CanvasEventKind::Hover => {
                let hover = spot.map(|(s, _)| s);
                (hover != was.hover).then(|| {
                    Edit::state(keep(PickState {
                        hover,
                        ..was.clone()
                    }))
                })
            }
            CanvasEventKind::Click => match spot? {
                (spot, Ok(())) => Some(take(&spot)),
                (_, Err(why)) => Some(Edit::state(keep(PickState {
                    refused: Some(why),
                    ..was.clone()
                }))),
            },
            _ => None,
        }
    });
    let hover = state.hover.clone();
    let reason = hover
        .as_ref()
        .and_then(|h| spots.iter().find(|(s, _)| s == h))
        .and_then(|(_, r)| r.clone().err());
    board.tip = match (&hover, reason) {
        (Some(_), Some(why)) => Some(why),
        (Some(_), None) => Some("Click to take it".to_owned()),
        _ => None,
    };
    board.problem.clone_from(&state.refused);
    board.named = super::named(harness, &laid, None);
    let (on, harness) = (laid, harness.clone());
    board.draw = Rc::new(move |_| {
        let mut shapes = super::marks(&harness.problems(), &on, None, hover.as_ref());
        // What there is to pick: marked.
        for (spot, may) in spots.iter() {
            if may.is_ok() {
                for points in on.outline(spot) {
                    shapes.push(CanvasShape::Polyline {
                        points,
                        tone: Tone::Selected,
                        width: 1.8,
                        dashed: true,
                    });
                }
            }
        }
        shapes
    });
    let said = match &state.refused {
        Some(why) => Label::new("", why.clone(), Mood::Error),
        None => Label::new("", hint, Mood::Plain),
    };
    let fields: Vec<Widget<Edit<A, S>>> = fields.into_iter().chain([said.into()]).collect();
    let dialog = HBox::new(vec![Group::new("Harness", fields).into()]);
    EditVisualization::new(dialog, Default::default()).on_board(board)
}
