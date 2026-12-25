//! The steps that say which placed part is which component of a harness:
//! [`Designate`], of a part that is there, and [`HarnessPart`], which
//! places one out of the diagram.

use anyhow::Context;
use workpiece_core::operation::follow_instance;
use workpiece_core::playback::Playback;
use workpiece_core::widgets::{ConnectorInput, Group, Label, Mood, ToolButton, VBox, Widget};
use workpiece_core::world::World;
use workpiece_core::world::cable::world_at;
use workpiece_core::world::harness::{ComponentPart, component_key};
use workpiece_core::{
    Arguments, Builder, Edit, EditContext, EditVisualization, Hotkey, Made, Operation, Source,
};
use workpiece_ops_instances::{Hold, placing};
use workpiece_ops_standard::{Detail, StandardKind, seat_mate, world_of};

use crate::harness::diagram::{COMPONENT, Spot, Status, part_said};
use crate::harness::pick::{self, PickState, Picking};

/// The arguments of [`Designate`].
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DesignateArgs {
    /// The harness, by the name of its step.
    pub harness: String,
    /// The component, by its id there.
    pub component: String,
    /// The placed part that is it, by its names from the assembly down.
    pub instance: Vec<String>,
}

/// Says that a placed part is a component of a harness: the wires that go
/// to the one go to the other. Refused where the part has not the
/// component's ports.
pub type Designate = workpiece_core::Step<DesignateArgs>;

macro_rules! no_references {
    ($args:ty) => {
        impl Arguments for $args {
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
    };
}
pub(crate) use no_references;

no_references!(DesignateArgs);
no_references!(HarnessPartArgs);

/// The components of the harness `id`, by their ids, with what is said of
/// each in a list and why it cannot be chosen, if it cannot: `may` says
/// that of those that are not placed by another step than `step`.
fn components(
    context: &EditContext<'_>,
    id: &str,
    may: impl Fn(&workpiece_core::world::harness::Component) -> Result<(), String>,
) -> Vec<(String, String, Result<(), String>)> {
    let status = Status::of(&context.parts.facts(), context.cache, id);
    let Some(harness) = context.world.harnesses.get(id) else {
        return Vec::new();
    };
    harness
        .components
        .iter()
        .map(|c| {
            let may = match status.placed.get(&c.id).filter(|s| *s != context.step) {
                Some(step) => Err(format!("{} is placed already, as {step}", c.name)),
                None => may(c),
            };
            let said = format!("{} · {}", c.name, part_said(&c.part));
            (c.id.clone(), said, may)
        })
        .collect()
}

/// The line that says which component is chosen, and the button that has
/// another picked in the diagram.
fn component_field<M: 'static>(
    said: Option<String>,
    again: impl Fn() -> M + 'static,
) -> [Widget<M>; 2] {
    let line = match said {
        Some(said) => Label::new("Component", said, Mood::Plain),
        None => Label::new("Component", "none yet", Mood::Warning),
    };
    let pick = ToolButton::new("harness", "Pick in the diagram", Hotkey::shift('H'), again)
        .with_hint("Click the component where it is drawn in the harness's diagram");
    [line.into(), pick.into()]
}

/// What is going on while a part is designated.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DesignateState {
    /// Whether the component is being picked in the diagram.
    pub picking: bool,
    /// How the pointer stands there.
    pub(crate) pick: PickState,
}

impl DesignateArgs {
    /// With `instance` the part, and the component it may be: the one
    /// said, if it may be that; else the first it may be.
    fn being(&self, context: &EditContext<'_>, instance: Vec<String>) -> Self {
        let may = components(context, &self.harness, |c| {
            pick::may_be(context.world, &self.harness, c, &instance)
        });
        let fits = |id: &str| may.iter().any(|(i, _, may)| i == id && may.is_ok());
        let component = if fits(&self.component) {
            self.component.clone()
        } else {
            may.iter()
                .find(|(_, _, may)| may.is_ok())
                .map_or(self.component.clone(), |(id, _, _)| id.clone())
        };
        Self {
            harness: self.harness.clone(),
            component,
            instance,
        }
    }
}

/// The placed part that something picked at `instance` stands for: the
/// first of those it is in that has ports; the innermost, where none has.
fn with_ports(world: &World, instance: &[String]) -> Vec<String> {
    (1..=instance.len())
        .find(|k| world_at(world, &instance[..*k]).is_some_and(|w| !w.ports.is_empty()))
        .map_or(instance.to_vec(), |k| instance[..k].to_vec())
}

impl Operation for DesignateArgs {
    const KIND: &'static str = "Designate";
    type EditState = DesignateState;

    fn make<'a>(&'a self, _: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>> {
        let world = builder.world();
        pick::harness(world, &self.harness)?;
        anyhow::ensure!(
            !self.instance.is_empty(),
            "pick the placed part that is a component of the harness"
        );
        anyhow::ensure!(
            !self.component.is_empty(),
            "pick in the diagram the component of the harness that {} is",
            self.instance.join(" › ")
        );
        let component = pick::component(world, &self.harness, &self.component)?;
        pick::may_be(world, &self.harness, component, &self.instance)
            .map_err(|why| anyhow::anyhow!("{why}"))?;
        let mut made = Made::default();
        made.designated.push((
            component_key(&self.harness, &self.component),
            self.instance.clone(),
        ));
        Ok(made)
    }

    fn carries_out(&self) -> Option<(&str, String)> {
        (!self.component.is_empty() && !self.instance.is_empty()).then(|| {
            (
                self.harness.as_str(),
                format!("{COMPONENT}{}", self.component),
            )
        })
    }

    fn follow(&mut self, from: &str, to: &str) {
        if self.harness == from {
            to.clone_into(&mut self.harness);
        }
        follow_instance(&mut self.instance, from, to);
    }

    fn summary(&self) -> String {
        match self.instance.is_empty() {
            true => "its part to pick".to_owned(),
            false => format!("{} is of {}", self.instance.join(" › "), self.harness),
        }
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        state: &DesignateState,
    ) -> EditVisualization<Edit<Self, DesignateState>> {
        let world = context.world.clone();
        let list = components(context, &self.harness, |c| match self.instance.is_empty() {
            true => Ok(()),
            false => pick::may_be(&world, &self.harness, c, &self.instance),
        });
        if state.picking {
            // The diagram, to click the component on.
            let spots = list
                .into_iter()
                .map(|(id, _, may)| (Spot::Component(id), may))
                .collect();
            let args = self.clone();
            let back = ToolButton::new("harness", "Back to the part", Hotkey::shift('H'), || {
                Edit::state(DesignateState::default())
            });
            let args_kept = self.clone();
            return pick::from_diagram(
                context,
                Picking {
                    harness: &self.harness,
                    hint: "Click the component that the part is: those it may be are marked",
                    state: &state.pick,
                    fields: vec![back.into()],
                    spots,
                },
                move |spot| {
                    let component = match spot {
                        Spot::Component(id) => id.clone(),
                        _ => args.component.clone(),
                    };
                    Edit::both(
                        Self {
                            component,
                            ..args_kept.clone()
                        },
                        DesignateState::default(),
                    )
                },
                |pick| DesignateState {
                    picking: true,
                    pick,
                },
            );
        }
        let mut fields: Vec<Widget<Edit<Self, DesignateState>>> = Vec::new();
        let args = self.clone();
        fields.extend(pick::harness_field(&world, &self.harness, move |harness| {
            Edit::args(Self {
                harness,
                component: String::new(),
                ..args.clone()
            })
        }));
        // The part, clicked in the view; the component it is follows,
        // where it says itself which.
        let part = (!self.instance.is_empty()).then(|| self.instance.join(" › "));
        let known: Vec<(Vec<String>, Self)> = crate::port::ports_in(&world)
            .into_iter()
            .map(|(instance, _, _)| instance)
            .filter(|instance| !instance.is_empty())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|instance| (instance.clone(), self.being(context, instance)))
            .collect();
        let (args, all) = (self.clone(), world.clone());
        fields.push(
            ConnectorInput::new("Part", part, move |picked| {
                let instance = with_ports(&all, &picked.instance);
                if instance.is_empty() {
                    return Edit::args(args.clone());
                }
                let being = known.iter().find(|(i, _)| *i == instance);
                Edit::args(being.map_or_else(
                    || Self {
                        instance: instance.clone(),
                        ..args.clone()
                    },
                    |(_, being)| being.clone(),
                ))
            })
            .into(),
        );
        let none = !self.instance.is_empty() && list.iter().all(|(_, _, may)| may.is_err());
        let why = list.iter().find_map(|(_, _, may)| may.clone().err());
        let said = list
            .iter()
            .find(|(id, _, _)| *id == self.component)
            .map(|(_, said, _)| said.clone());
        // (Several it may be: the first is taken, and the others said.)
        let may = list.iter().filter(|(_, _, may)| may.is_ok()).count();
        let picking = DesignateState {
            picking: true,
            ..state.clone()
        };
        fields.extend(component_field(said, move || Edit::state(picking.clone())));
        if !self.instance.is_empty() && may > 1 {
            let text = format!("It may be any of {may} components: pick which, if not this one");
            fields.push(Label::new("", text, Mood::Plain).into());
        }
        if none && let Some(why) = why {
            let text = format!("It is none of the harness: {why}");
            fields.push(Label::new("", text, Mood::Warning).into());
        }
        EditVisualization::new(VBox::new(fields), Default::default())
    }
}

/// The file of a part of the project that a component is.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PartFile {
    /// Its path.
    pub path: String,
    /// Its variant, if not the part as it is by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

/// The arguments of [`HarnessPart`].
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HarnessPartArgs {
    /// The harness, by the name of its step.
    pub harness: String,
    /// The component, by its id there; none while it is to be picked.
    pub component: String,
    /// The file of the part it is, if it is a part of the project: what
    /// this step is built from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<PartFile>,
    /// How it is held where it is put.
    pub hold: Hold,
}

/// Places the part a component of a harness is — one of the library or a
/// part of the project — and designates it as that component.
pub type HarnessPart = workpiece_core::Step<HarnessPartArgs>;

/// What of a harness part's edit is not kept with it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HarnessPartState {
    /// Whether another component is being picked in the diagram.
    pub picking: bool,
    /// The diagram it is picked from.
    pub(crate) pick: PickState,
    /// How many times its going in was asked to be shown.
    pub(crate) previews: u32,
}

impl HarnessPartArgs {
    /// The component `id` of the harness as it is in `world`, held as such
    /// a part is at first.
    fn of(&self, world: &World, id: &str) -> Self {
        let component = pick::component(world, &self.harness, id).ok();
        let (file, hold) = match component.map(|c| &c.part) {
            Some(ComponentPart::File { path, variant }) => (
                Some(PartFile {
                    path: path.clone(),
                    variant: variant.clone(),
                }),
                Hold::to_pick(),
            ),
            Some(ComponentPart::Library { kind, .. }) => (
                None,
                StandardKind::named(kind).map_or_else(Hold::to_pick, |kind| Hold {
                    mates: vec![seat_mate(kind)],
                    ..Hold::default()
                }),
            ),
            _ => (None, Hold::to_pick()),
        };
        Self {
            harness: self.harness.clone(),
            component: id.to_owned(),
            file,
            // (Another component goes where the one before it went.)
            hold: if !self.hold.mated() {
                hold
            } else {
                self.hold.clone()
            },
        }
    }
}

/// Whether a part can be placed for `component`; why not, if not.
fn placeable(component: &workpiece_core::world::harness::Component) -> Result<(), String> {
    match &component.part {
        ComponentPart::Any => Err(format!(
            "{} is no part in particular: place one with its ports, and designate it",
            component.name
        )),
        _ => Ok(()),
    }
}

impl Operation for HarnessPartArgs {
    const KIND: &'static str = "HarnessPart";
    type EditState = HarnessPartState;

    fn settles(&self) -> bool {
        true
    }

    fn placed(&self) -> Option<(&str, Option<&str>)> {
        let file = self.file.as_ref()?;
        Some((&file.path, file.variant.as_deref()))
    }

    fn make<'a>(&'a self, id: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>> {
        let world = builder.world();
        pick::harness(world, &self.harness)?;
        anyhow::ensure!(
            !self.component.is_empty(),
            "click the component to place in the diagram"
        );
        let component = pick::component(world, &self.harness, &self.component)?;
        let part = match (&component.part, &self.file) {
            (ComponentPart::Library { kind, size, .. }, _) => {
                let kind = StandardKind::named(kind)
                    .with_context(|| format!("the library has no kind of part {kind:?}"))?;
                std::sync::Arc::new(world_of(id, kind, size, 0.0, Detail::Simple)?)
            }
            (ComponentPart::File { path, variant }, Some(file))
                if *path == file.path && *variant == file.variant =>
            {
                builder.build(path, variant.as_deref())?
            }
            (ComponentPart::File { path, .. }, _) => anyhow::bail!(
                "{} is the part {path} in the diagram now: choose the component again",
                component.name
            ),
            (ComponentPart::Any, _) => anyhow::bail!(
                "{} is no part in particular: place one with its ports, and designate it",
                component.name
            ),
        };
        if let Some(is) = pick::instance_of(world, &self.harness, &self.component) {
            anyhow::bail!(
                "{} is placed already, as {}",
                component.name,
                is.join(" › ")
            );
        }
        pick::harness(world, &self.harness)?
            .fits(component, part.designation.as_deref(), &part.ports)
            .map_err(|why| anyhow::anyhow!("{why}"))?;
        let mut made = Made::default();
        placing::place(&mut made, builder, id, part, &self.hold)?;
        made.designated.push((
            component_key(&self.harness, &self.component),
            vec![id.to_owned()],
        ));
        Ok(made)
    }

    fn carries_out(&self) -> Option<(&str, String)> {
        (!self.component.is_empty()).then(|| {
            (
                self.harness.as_str(),
                format!("{COMPONENT}{}", self.component),
            )
        })
    }

    fn follow(&mut self, from: &str, to: &str) {
        if self.harness == from {
            to.clone_into(&mut self.harness);
        }
        for mate in &mut self.hold.mates {
            if let Some(onto) = &mut mate.onto {
                follow_instance(&mut onto.instance, from, to);
            }
        }
    }

    fn summary(&self) -> String {
        match self.component.is_empty() {
            true => "its component to pick".to_owned(),
            false => format!("{} of {}{}", self.component, self.harness, self.hold.said()),
        }
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        state: &HarnessPartState,
    ) -> EditVisualization<Edit<Self, HarnessPartState>> {
        let world = context.world.clone();
        let args = self.clone();
        let field = pick::harness_field(&world, &self.harness, move |harness| {
            Edit::args(Self {
                harness,
                component: String::new(),
                file: None,
                ..args.clone()
            })
        });
        let list = components(context, &self.harness, placeable);
        if self.component.is_empty() || state.picking {
            // The diagram, to click the component on.
            let spots = list
                .into_iter()
                .map(|(id, _, may)| (Spot::Component(id), may))
                .collect();
            let (args, previews) = (self.clone(), state.previews);
            let done = HarnessPartState {
                previews,
                ..HarnessPartState::default()
            };
            let picking = state.picking;
            let mut fields: Vec<Widget<_>> = field.into_iter().collect();
            if !self.component.is_empty() {
                let done = done.clone();
                let back = ToolButton::new(
                    "harness",
                    "Back to the part",
                    Hotkey::shift('H'),
                    move || Edit::state(done.clone()),
                );
                fields.push(back.into());
            }
            return pick::from_diagram(
                context,
                Picking {
                    harness: &self.harness,
                    hint: "Click the component to place: those still to place are marked",
                    state: &state.pick,
                    fields,
                    spots,
                },
                move |spot| {
                    let picked = match spot {
                        Spot::Component(id) => args.of(&world, id),
                        _ => args.clone(),
                    };
                    Edit::both(picked, done.clone())
                },
                move |pick| HarnessPartState {
                    picking,
                    pick,
                    previews,
                },
            );
        }
        let mut part: Vec<Widget<Edit<Self, HarnessPartState>>> = field.into_iter().collect();
        let said = list
            .into_iter()
            .find(|(id, _, _)| *id == self.component)
            .map(|(_, said, _)| said);
        // (How it is held stays for the one picked instead.)
        let picking = HarnessPartState {
            picking: true,
            ..state.clone()
        };
        part.extend(component_field(said, move || Edit::state(picking.clone())));
        let mut groups = vec![Group::new("Part", part).into()];
        let seat = pick::component(&world, &self.harness, &self.component)
            .ok()
            .and_then(|c| match &c.part {
                ComponentPart::Library { kind, .. } => StandardKind::named(kind),
                _ => None,
            })
            .map(seat_mate);
        let args = self.clone();
        let with = move |hold| {
            Edit::args(Self {
                hold,
                ..args.clone()
            })
        };
        let (pose, gizmo) = placing::placement(context.step, context, &self.hold, with.clone());
        let again = HarnessPartState {
            previews: state.previews + 1,
            ..state.clone()
        };
        groups.extend(placing::placing_groups(
            &self.hold,
            context,
            seat.as_ref(),
            pose,
            with,
            move || Edit::state(again.clone()),
        ));
        let mut shown = EditVisualization::new(VBox::new(groups), gizmo);
        if state.previews > 0 {
            shown.playback = Some(Playback::Inserting {
                instance: context.step.to_owned(),
                run: state.previews,
            });
        }
        shown
    }
}
