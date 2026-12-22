//! What a model weighs: its solid bodies and those of the parts placed
//! in it, each by the material it is made of.

use std::collections::BTreeMap;

use workpiece_core::world::topo::BodyKind;
use workpiece_core::{Unit, World};

/// What the solid bodies of a world and of the parts placed in it weigh.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Weight {
    /// What those whose material is known weigh, in kilograms.
    pub kg: f64,
    /// The solid bodies whose material is not known (or not in the
    /// library): their names, within the parts they are placed in
    /// (`brg/bearing`).
    pub unweighed: Vec<String>,
}

/// What the solid bodies of `world` and of the parts placed in it (and
/// in those) weigh, each by its own material — the body's, else its
/// part's — and `densities` (kg/m³, by material). Lengths are in
/// `unit`.
pub fn weight(world: &World, unit: Unit, densities: &BTreeMap<String, f64>) -> Weight {
    let cubic = (unit.millimetres() / 1000.0).powi(3);
    let mut all = Weight::default();
    weigh(world, cubic, densities, "", &mut all);
    all
}

fn weigh(
    world: &World,
    cubic: f64,
    densities: &BTreeMap<String, f64>,
    within: &str,
    all: &mut Weight,
) {
    let topo = &world.topo;
    for (id, body) in topo.bodies().iter() {
        if body.kind != BodyKind::Solid || world.is_flat_pattern(id) {
            continue;
        }
        let (Some(name), Ok(solid)) = (topo.name_of(id), workpiece_boolean::read(topo, id)) else {
            continue;
        };
        let density = world
            .body_look(name)
            .material
            .and_then(|m| densities.get(&m).copied());
        match density {
            Some(d) => all.kg += workpiece_boolean::measure(&solid).volume * cubic * d,
            None => all.unweighed.push(format!("{within}{name}")),
        }
    }
    for (name, instance) in &world.instances {
        // (A placed part's lengths are the assembly's: it is placed as
        // it is.)
        weigh(
            &instance.world,
            cubic,
            densities,
            &format!("{within}{name}/"),
            all,
        );
    }
}

/// How a mass is written in a title block: kilograms (grams under one),
/// or pounds for an inch part; `≥` before it where some bodies are not
/// weighed, nothing where none is.
/// `kg` is what `bodies` solid bodies weigh but `unweighed` of them.
pub fn mass_text(kg: f64, unweighed: usize, bodies: usize, unit: Unit) -> String {
    if bodies == unweighed {
        return String::new();
    }
    let at_least = if unweighed == 0 { "" } else { "≥ " };
    match unit {
        Unit::Inch => format!("{at_least}{:.2} lb", kg / 0.453_592_37),
        _ if kg >= 1.0 => format!("{at_least}{kg:.2} kg"),
        _ => format!("{at_least}{:.1} g", kg * 1000.0),
    }
}

/// How many solid bodies `world` and the parts placed in it have.
pub fn solid_bodies(world: &World) -> usize {
    let own = world
        .topo
        .bodies()
        .iter()
        .filter(|(id, b)| b.kind == BodyKind::Solid && !world.is_flat_pattern(*id))
        .count();
    own + world
        .instances
        .values()
        .map(|i| solid_bodies(&i.world))
        .sum::<usize>()
}
