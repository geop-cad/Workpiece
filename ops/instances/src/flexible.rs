//! Assemblies placed so that they still move inside: their joints are
//! joints of the assembly they are placed in too.
//!
//! Such a joint is between parts of what is placed, named by the way to
//! them: `wing/aileron` is what the assembly placed as `wing` places as
//! `aileron`. They are solved with the other parts of the outer assembly,
//! each a part of its own, and then put back where they are in the placed
//! one, whose world here is that of the part's own file but for where
//! its parts are.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use workpiece_core::Pose;
use workpiece_core::world::{Connector, Coupling, Instance, Joint, JointKind, Limits, World};

/// What `inner` is called from where the assembly it is in is placed as
/// `outer`.
pub fn within(outer: &str, inner: &str) -> String {
    format!("{outer}/{inner}")
}

/// The parts of what `world` places that its joints are between, by name.
pub fn inside(world: &World) -> BTreeSet<String> {
    world
        .joints
        .iter()
        .flat_map(|j| [&j.a.instance, &j.b.instance])
        .flatten()
        .filter(|name| !world.instances.contains_key(*name) && standing(world, name).is_some())
        .cloned()
        .collect()
}

/// The part called `name` in `world`, or in what it places (see
/// [`within`]), and where it is in `world`.
pub fn standing<'a>(world: &'a World, name: &str) -> Option<(Pose, &'a Instance)> {
    if let Some(instance) = world.instances.get(name) {
        return Some((instance.pose, instance));
    }
    // (A placed part's own name may have a stroke in it, as a copy's has:
    // each way to divide it is tried.)
    name.match_indices('/').find_map(|(at, _)| {
        let outer = world.instances.get(&name[..at])?;
        let (pose, inner) = standing(&outer.world, &name[at + 1..])?;
        Some((outer.pose * pose, inner))
    })
}

/// The way to the part called `name` in `world` (see [`within`]), from
/// the assembly down.
pub fn path(world: &World, name: &str) -> Option<Vec<String>> {
    if world.instances.contains_key(name) {
        return Some(vec![name.to_owned()]);
    }
    name.match_indices('/').find_map(|(at, _)| {
        let outer = &name[..at];
        let inner = path(&world.instances.get(outer)?.world, &name[at + 1..])?;
        Some([vec![outer.to_owned()], inner].concat())
    })
}

/// The joints and the mechanisms of `placed`, as those of the assembly it
/// is placed in as `id`. What is fixed in it is fastened to it; of parts
/// joined to each other only, the first is.
pub fn joints_of(id: &str, placed: &World) -> (Vec<Joint>, Vec<Coupling>) {
    let of = |connector: &Connector| Connector {
        instance: Some(match &connector.instance {
            Some(name) => within(id, name),
            None => id.to_owned(),
        }),
        frame: connector.frame,
    };
    let mut joints: Vec<Joint> = placed
        .joints
        .iter()
        .map(|joint| Joint {
            name: within(id, &joint.name),
            kind: joint.kind,
            a: of(&joint.a),
            b: of(&joint.b),
            limits: joint.limits,
        })
        .collect();
    // What stays put in it, and what a joint ties to that, on and on.
    let mut tied: BTreeSet<Option<String>> = BTreeSet::from([None]);
    let mut held: Vec<String> = Vec::new();
    let ends = |j: &Joint| [j.a.instance.clone(), j.b.instance.clone()];
    let mut parts: Vec<String> = Vec::new();
    for name in placed.joints.iter().flat_map(ends).flatten() {
        if !parts.contains(&name) {
            parts.push(name);
        }
    }
    let fixed = |name: &String| placed.instances.get(name).is_some_and(|i| i.fixed);
    parts.sort_by_key(|name| !fixed(name));
    for name in parts {
        if tied.contains(&Some(name.clone())) && !fixed(&name) {
            continue;
        }
        tied.insert(Some(name.clone()));
        held.push(name);
        loop {
            let before = tied.len();
            for joint in &placed.joints {
                let [a, b] = ends(joint);
                if tied.contains(&a) || tied.contains(&b) {
                    tied.extend([a, b]);
                }
            }
            if tied.len() == before {
                break;
            }
        }
    }
    for name in held {
        let Some((pose, _)) = standing(placed, &name) else {
            continue;
        };
        joints.push(Joint {
            name: within(id, &format!("{name}/held")),
            kind: JointKind::Fastened,
            a: Connector {
                instance: Some(id.to_owned()),
                frame: pose,
            },
            b: Connector {
                instance: Some(within(id, &name)),
                frame: Pose::IDENTITY,
            },
            limits: Limits::default(),
        });
    }
    let couplings = placed
        .couplings
        .iter()
        .map(|coupling| Coupling {
            name: within(id, &coupling.name),
            kind: coupling.kind,
            a: within(id, &coupling.a),
            b: within(id, &coupling.b),
        })
        .collect();
    (joints, couplings)
}

/// `connector`, told from the first of the parts `path` leads through, as
/// one of the innermost of them that moves by itself in `world`.
pub(crate) fn carried(world: &World, path: &[String], connector: Connector) -> Connector {
    if path.len() < 2 {
        return connector;
    }
    let inside = inside(world);
    let outer = path.first().and_then(|name| world.instances.get(name));
    let moving = (2..=path.len())
        .rev()
        .map(|k| path[..k].join("/"))
        .find(|name| inside.contains(name));
    let (Some(outer), Some(name)) = (outer, moving) else {
        return connector;
    };
    let Some((pose, _)) = standing(world, &name) else {
        return connector;
    };
    Connector {
        frame: pose.inverse() * outer.pose * connector.frame,
        instance: Some(name),
    }
}

/// `world` with the parts its joints name [`inside`] what it places as
/// parts of its own; `None` where there are none.
pub(crate) fn unfolded(world: &World) -> Option<World> {
    let names = inside(world);
    if names.is_empty() {
        return None;
    }
    let mut out = world.clone();
    for name in names {
        if let Some((pose, instance)) = standing(world, &name) {
            let part = Instance {
                pose,
                fixed: false,
                ..instance.clone()
            };
            out.instances.insert(name, part);
        }
    }
    Some(out)
}

/// Puts the parts of `world`, and those inside what it places, where
/// `poses` says they are in `world`.
pub fn put(world: &mut World, poses: &BTreeMap<String, Pose>) {
    for (name, instance) in &mut world.instances {
        if let Some(pose) = poses.get(name) {
            instance.pose = *pose;
        }
        let prefix = within(name, "");
        let inner: BTreeMap<String, Pose> = poses
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
            .map(|(k, pose)| {
                (
                    k[prefix.len()..].to_owned(),
                    instance.pose.inverse() * *pose,
                )
            })
            .collect();
        // (A part that is where it was, to rounding, is left as it is:
        // what is kept of a world by its stamp stays good.)
        let moved = inner
            .iter()
            .any(|(k, pose)| standing(&instance.world, k).is_some_and(|(at, _)| !same(&at, pose)));
        if moved {
            let placed = Arc::make_mut(&mut instance.world);
            put(placed, &inner);
            restamp(placed, &inner);
        }
    }
}

/// Whether two poses are one, to rounding.
fn same(a: &Pose, b: &Pose) -> bool {
    let turned = a.rotation().dot(b.rotation()).abs();
    a.translation().distance(b.translation()) <= 1e-9 && turned >= 1.0 - 1e-15
}

/// `placed` as what moves inside: another than the same placed in one
/// piece, to the steps that hold on to it.
pub(crate) fn moving(placed: Arc<World>) -> Arc<World> {
    let mut placed = placed;
    restamp(Arc::make_mut(&mut placed), &BTreeMap::new());
    placed
}

/// Stamps `world` as another than it was, with its parts at `poses`.
fn restamp(world: &mut World, poses: &BTreeMap<String, Pose>) {
    use std::hash::{Hash, Hasher};
    if world.stamp == 0 {
        return;
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    world.stamp.hash(&mut h);
    for (name, pose) in poses {
        name.hash(&mut h);
        let (at, turned) = (pose.translation(), pose.rotation());
        for x in at.to_array().into_iter().chain(turned.to_array()) {
            x.to_bits().hash(&mut h);
        }
    }
    world.stamp = h.finish().max(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly;
    use workpiece_core::math::Point3;

    fn part(at: Point3, world: World, fixed: bool) -> Instance {
        Instance {
            pose: Pose::from_translation(at),
            world: Arc::new(world),
            fixed,
            assembling: Default::default(),
        }
    }

    fn hinge(name: &str, a: (&str, Point3), b: &str) -> Joint {
        let end = |part: &str, at| Connector {
            instance: Some(part.into()),
            frame: Pose::from_translation(at),
        };
        Joint {
            name: name.into(),
            kind: JointKind::Revolute,
            a: end(a.0, a.1),
            b: end(b, Point3::ZERO),
            limits: Limits::default(),
        }
    }

    /// `inner` placed as `id`, moving inside, 100 along x.
    fn placed(id: &str, inner: World) -> World {
        let (joints, couplings) = joints_of(id, &inner);
        let mut world = World::new();
        let at = Point3::new(100.0, 0.0, 0.0);
        world.instances.insert(id.into(), part(at, inner, true));
        world.joints = joints;
        world.couplings = couplings;
        world
    }

    #[test]
    fn what_an_assembly_places_moves_in_the_one_it_is_placed_in() {
        // A flap hinged at 5 along a wing, and the wing on a plane, which
        // is itself placed: the flap turns in both, about where its hinge
        // is there, and is put so in the wing.
        let mut wing = World::new();
        wing.stamp = 3;
        let hung = Point3::new(5.0, 0.0, 0.0);
        let still = part(Point3::ZERO, World::new(), true);
        wing.instances.insert("spar".into(), still);
        wing.instances
            .insert("flap".into(), part(hung, World::new(), false));
        wing.joints.push(hinge("flap", ("spar", hung), "flap"));
        let plane = placed("wing", wing);
        let outer = placed("plane", plane.clone());

        for (world, name) in [(&plane, "wing/flap"), (&outer, "plane/wing/flap")] {
            let at = BTreeMap::from([(name.to_owned(), 30.0)]);
            let (out, solved) = assembly::posed(world, &at);
            assert!(solved.converged);
            let (before, _) = standing(world, name).expect("the flap");
            let (pose, _) = standing(&out, name).expect("the flap");
            let x = pose.rotation() * Point3::X;
            assert!((libm::atan2(x.y, x.x).to_degrees() - 30.0).abs() < 1e-6);
            assert!(pose.translation().distance(before.translation()) < 1e-9);
        }

        // Settled again from what was kept of it, it stays as turned, and
        // the wing is another world than the part's own.
        let at = BTreeMap::from([("wing/flap".to_owned(), 30.0)]);
        let (turned, _) = assembly::posed(&plane, &at);
        let mut cache = workpiece_core::Cache::default();
        assembly::keep(&mut cache, &turned, &BTreeMap::new());
        let mut again = plane;
        assembly::settle(&mut again, &mut cache);
        let (kept, _) = standing(&again, "wing/flap").expect("the flap");
        let (was, _) = standing(&turned, "wing/flap").expect("the flap");
        assert!(kept.rotation().dot(was.rotation()).abs() > 1.0 - 1e-12);
        assert_ne!(again.instances["wing"].world.stamp, 3);
        assert_eq!(again.instances["wing"].pose, turned.instances["wing"].pose);
    }
}
