//! What a step does to a world, kept so that the step is not applied
//! again where it would do the same.
//!
//! A step's result depends on its arguments and on what it
//! reads of the world while it is applied, which the builder notes
//! ([`workpiece_core::Trace`]): [`input`] hashes that. What it then did is the [`Effect`]: the datums, sketches,
//! placed parts and bodies it made, changed and removed, found by
//! comparing the world before and after ([`Index`]). Where the same
//! step meets the same input again — after an edit to something it does
//! not read, in another order of steps, in a variant that changes
//! nothing of it — its effect is applied instead of the step.
//!
//! Bodies are compared and kept whole. An effect is only kept if it can
//! be applied to the same end: the bodies it makes are solids (they are
//! kept as [`Solid`]s) and come after every body it leaves alone, as
//! they do when they are written again.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

use workpiece_boolean::Solid;
use workpiece_core::world::topo::hashed::{Hashed, body, edge, face, vertex};
use workpiece_core::world::topo::{BodyId, BodyKind, CoedgeKind, EntityId, Topo};
use workpiece_core::world::{Coupling, Datum, Instance, Joint, Profile};
use workpiece_core::{Read, Source, World};

fn text(value: &impl std::fmt::Debug) -> u64 {
    let mut h = Hashed::new();
    format!("{value:?}").hash(&mut h);
    h.finish()
}

/// The bodies of `topo` that have a name, in the order they were made.
fn bodies(topo: &Topo) -> Vec<(String, BodyId)> {
    topo.bodies()
        .ids()
        .filter_map(|b| Some((topo.name_of(b)?.to_owned(), b)))
        .collect()
}

/// What a world holds, each thing by its name with what it is, hashed:
/// to tell what a step changed.
pub(crate) struct Index {
    datums: BTreeMap<String, u64>,
    profiles: BTreeMap<String, u64>,
    instances: BTreeMap<String, u64>,
    /// In the order they were made.
    bodies: Vec<(String, u64)>,
    joints: u64,
    couplings: u64,
    flat_patterns: BTreeMap<String, BTreeSet<String>>,
    annotations: BTreeMap<String, u64>,
    looks: BTreeMap<String, u64>,
    threads: BTreeMap<String, u64>,
    ports: BTreeMap<String, u64>,
    cables: BTreeMap<String, u64>,
    harnesses: BTreeMap<String, u64>,
    designated: BTreeMap<String, u64>,
    views: BTreeMap<String, u64>,
    sections: BTreeMap<String, u64>,
    masses: BTreeMap<String, u64>,
}

fn placed(instance: &Instance) -> u64 {
    text(&(instance.world.stamp, instance.pose, instance.fixed))
}

impl Index {
    pub(crate) fn of(world: &World) -> Self {
        Index {
            datums: world
                .datums
                .iter()
                .map(|(n, d)| (n.clone(), text(d)))
                .collect(),
            profiles: world
                .profiles
                .iter()
                .map(|(n, p)| (n.clone(), text(p)))
                .collect(),
            instances: world
                .instances
                .iter()
                .map(|(n, i)| (n.clone(), placed(i)))
                .collect(),
            bodies: bodies(&world.topo)
                .into_iter()
                .map(|(name, id)| (name, body(&world.topo, id)))
                .collect(),
            joints: text(&world.joints),
            couplings: text(&world.couplings),
            flat_patterns: world.flat_patterns.clone(),
            annotations: world
                .annotations
                .iter()
                .map(|(n, a)| (n.clone(), text(a)))
                .collect(),
            looks: world
                .looks
                .iter()
                .map(|(n, l)| (n.clone(), text(l)))
                .collect(),
            threads: world
                .threads
                .iter()
                .map(|(n, t)| (n.clone(), text(t)))
                .collect(),
            ports: world
                .ports
                .iter()
                .map(|(n, p)| (n.clone(), text(p)))
                .collect(),
            cables: world
                .cables
                .iter()
                .map(|(n, c)| (n.clone(), text(c)))
                .collect(),
            harnesses: world
                .harnesses
                .iter()
                .map(|(n, h)| (n.clone(), text(h)))
                .collect(),
            designated: world
                .designated
                .iter()
                .map(|(n, d)| (n.clone(), text(d)))
                .collect(),
            views: world
                .views
                .iter()
                .map(|(n, v)| (n.clone(), text(v)))
                .collect(),
            sections: world
                .sections
                .iter()
                .map(|(n, c)| (n.clone(), text(c)))
                .collect(),
            masses: world
                .masses
                .iter()
                .map(|(n, m)| (n.clone(), text(m)))
                .collect(),
        }
    }

    /// The same without the bodies: for telling what else a step
    /// changed, where the bodies it wrote are known.
    pub(crate) fn light(world: &World) -> Self {
        let mut all = World::new();
        all.datums.clone_from(&world.datums);
        all.profiles.clone_from(&world.profiles);
        all.instances.clone_from(&world.instances);
        all.joints.clone_from(&world.joints);
        all.couplings.clone_from(&world.couplings);
        all.flat_patterns.clone_from(&world.flat_patterns);
        all.annotations.clone_from(&world.annotations);
        all.looks.clone_from(&world.looks);
        all.threads.clone_from(&world.threads);
        all.ports.clone_from(&world.ports);
        all.cables.clone_from(&world.cables);
        all.harnesses.clone_from(&world.harnesses);
        all.designated.clone_from(&world.designated);
        all.views.clone_from(&world.views);
        all.sections.clone_from(&world.sections);
        all.masses.clone_from(&world.masses);
        Self::of(&all)
    }

    fn all(&self) -> u64 {
        let mut h = Hashed::new();
        self.datums.hash(&mut h);
        self.profiles.hash(&mut h);
        self.instances.hash(&mut h);
        // (Whatever order the bodies were made in.)
        let by_name: BTreeMap<&str, u64> =
            self.bodies.iter().map(|b| (b.0.as_str(), b.1)).collect();
        by_name.hash(&mut h);
        (self.joints, self.couplings).hash(&mut h);
        self.flat_patterns.hash(&mut h);
        self.annotations.hash(&mut h);
        self.looks.hash(&mut h);
        self.threads.hash(&mut h);
        self.ports.hash(&mut h);
        self.cables.hash(&mut h);
        self.harnesses.hash(&mut h);
        self.designated.hash(&mut h);
        self.views.hash(&mut h);
        self.sections.hash(&mut h);
        self.masses.hash(&mut h);
        h.finish()
    }
}

/// The body each face, edge and vertex of `topo` is of.
fn owners(topo: &Topo) -> HashMap<EntityId, BodyId> {
    let mut of = HashMap::new();
    for (_, id) in bodies(topo) {
        for f in topo.body_faces(id).unwrap_or_default() {
            of.insert(f.into(), id);
            let Some(face) = topo.face(f) else {
                continue;
            };
            let coedges = face
                .loops
                .iter()
                .filter_map(|&l| topo.loop_(l))
                .flat_map(|l| &l.coedges);
            for &c in coedges {
                match topo.coedge(c).map(|c| c.kind) {
                    Some(CoedgeKind::Edge { edge, .. }) => {
                        of.insert(edge.into(), id);
                        if let Some(e) = topo.edge(edge) {
                            of.insert(e.start.into(), id);
                            of.insert(e.end.into(), id);
                        }
                    }
                    Some(CoedgeKind::Pole { vertex, .. }) => {
                        of.insert(vertex.into(), id);
                    }
                    None => {}
                }
            }
        }
    }
    of
}

/// A world that steps may have read before, to tell whether it still
/// has what they read ([`input`](Self::input)).
pub(crate) struct Now<'a> {
    world: &'a World,
    /// The bodies looked at so far, hashed: a step that refers to a
    /// hundred edges of a body reads that body a hundred times.
    bodies: HashMap<BodyId, u64>,
    /// See [`owners`].
    owners: Option<HashMap<EntityId, BodyId>>,
}

impl<'a> Now<'a> {
    pub(crate) fn of(world: &'a World) -> Self {
        Self {
            world,
            bodies: HashMap::new(),
            owners: None,
        }
    }

    fn body(&mut self, id: BodyId) -> u64 {
        *self
            .bodies
            .entry(id)
            .or_insert_with(|| body(&self.world.topo, id))
    }

    /// What `source` names, hashed; with `whole`, the body a piece of
    /// topology is of instead of the piece.
    fn named(&mut self, h: &mut Hashed, source: &Source, whole: bool) {
        let world = self.world;
        format!("{source:?}").hash(h);
        match source {
            Source::Datum(name) => world.datums.get(name).map(text).hash(h),
            Source::FrameAxis { frame, .. } => world.datums.get(frame).map(text).hash(h),
            // (A curve of a sketch, `sketch1/e7`: the sketch it is of.)
            Source::Profile(name) => world.profile_named(name).map(|(p, _)| text(p)).hash(h),
            Source::Topology(name) => {
                let topo = &world.topo;
                let Some(id) = topo.referred(name) else {
                    "missing".hash(h);
                    return;
                };
                if whole {
                    let owners = self.owners.get_or_insert_with(|| owners(topo));
                    if let Some(owner) = owners.get(&id).copied() {
                        self.body(owner).hash(h);
                        return;
                    }
                }
                match id {
                    EntityId::Body(b) => self.body(b).hash(h),
                    EntityId::Face(f) => face(h, topo, f),
                    EntityId::Edge(e) => edge(h, topo, e),
                    EntityId::Vertex(v) => vertex(h, topo, v),
                    other => format!("{other:?}").hash(h),
                }
            }
            // Something of a placed part: the part as it was built, and
            // where it is.
            Source::Placed { instance, .. } => world.instances.get(instance).map(placed).hash(h),
        }
    }

    /// What a step that read `reads` of a world depends on of this
    /// one, hashed: the same, where it would read the same again.
    pub(crate) fn input(&mut self, reads: &[Read]) -> u64 {
        let world = self.world;
        let mut h = Hashed::new();
        if reads.contains(&Read::Everything) {
            Index::of(world).all().hash(&mut h);
            return h.finish();
        }
        for read in reads {
            match read {
                Read::Source(source) => self.named(&mut h, source, false),
                Read::Owner(source) => self.named(&mut h, source, true),
                Read::Body(name) => {
                    name.hash(&mut h);
                    let id = world.topo.names().id_of(name);
                    let id = id.and_then(|id| BodyId::try_from(id).ok());
                    id.map(|b| self.body(b)).hash(&mut h);
                }
                Read::Listing => {
                    for (name, id) in bodies(&world.topo) {
                        name.hash(&mut h);
                        format!("{:?}", world.topo.body(id).map(|b| b.kind)).hash(&mut h);
                    }
                }
                Read::Instance(name) => {
                    name.hash(&mut h);
                    world.instances.get(name).map(placed).hash(&mut h);
                }
                Read::Placed => {
                    let names: Vec<&String> = world.instances.keys().collect();
                    names.hash(&mut h);
                }
                Read::Reach(name) => {
                    name.hash(&mut h);
                    let reach = world.instances.get(name).and_then(Instance::reach);
                    reach.map(|(lo, hi)| (text(&lo), text(&hi))).hash(&mut h);
                }
                Read::Joint(name) => {
                    name.hash(&mut h);
                    world
                        .joints
                        .iter()
                        .find(|j| j.name == *name)
                        .map(text)
                        .hash(&mut h);
                }
                Read::Bodies => {
                    let all: BTreeMap<String, u64> = bodies(&world.topo)
                        .into_iter()
                        .map(|(name, id)| (name, self.body(id)))
                        .collect();
                    all.hash(&mut h);
                }
                Read::Everything => {}
            }
        }
        h.finish()
    }
}

/// What a step that read `reads` of a world depends on of `world`,
/// hashed (see [`Now::input`]).
pub(crate) fn input(world: &World, reads: &[Read]) -> u64 {
    Now::of(world).input(reads)
}
/// What a step did to a world.
pub(crate) struct Effect {
    datums: Vec<(String, Option<Datum>)>,
    profiles: Vec<(String, Option<Profile>)>,
    instances: Vec<(String, Option<Instance>)>,
    /// The bodies gone (or changed, and so made again).
    gone: Vec<String>,
    /// The bodies made, in order.
    made: Vec<(String, Solid)>,
    joints: Vec<(String, Option<Joint>)>,
    couplings: Vec<(String, Option<Coupling>)>,
    annotations: Vec<(String, Option<workpiece_core::world::Annotation>)>,
    flat_patterns: Vec<(String, Option<BTreeSet<String>>)>,
    looks: Vec<(String, Option<workpiece_core::world::Look>)>,
    threads: Vec<(String, Option<workpiece_core::world::Thread>)>,
    ports: Vec<(String, Option<workpiece_core::world::Port>)>,
    cables: Vec<(String, Option<workpiece_core::world::Cable>)>,
    harnesses: Vec<(String, Option<workpiece_core::world::Harness>)>,
    designated: Vec<(String, Option<Vec<String>>)>,
    views: Vec<(String, Option<workpiece_core::world::Viewpoint>)>,
    sections: Vec<(String, Option<workpiece_core::world::Cutting>)>,
    masses: Vec<(String, Option<workpiece_core::world::MassProperties>)>,
    /// What the step left in the part's cache.
    cache: Vec<(String, Vec<f64>)>,
}

/// What is in `after` and not (so) in `before`, with what it is now,
/// and what is only in `before`, with nothing.
fn changed<T: Clone>(
    before: &BTreeMap<String, u64>,
    after: &BTreeMap<String, u64>,
    now: &BTreeMap<String, T>,
) -> Vec<(String, Option<T>)> {
    let mut out: Vec<(String, Option<T>)> = after
        .iter()
        .filter(|(name, hash)| before.get(*name) != Some(*hash))
        .filter_map(|(name, _)| Some((name.clone(), Some(now.get(name)?.clone()))))
        .collect();
    out.extend(
        before
            .keys()
            .filter(|name| !after.contains_key(*name))
            .map(|name| (name.clone(), None)),
    );
    out
}

/// [`changed`], of what is small enough to be compared as it is.
fn renamed<T: Clone + PartialEq>(
    before: &BTreeMap<String, T>,
    now: &BTreeMap<String, T>,
) -> Vec<(String, Option<T>)> {
    let gone = before.keys().filter(|name| !now.contains_key(*name));
    now.iter()
        .filter(|(name, value)| before.get(*name) != Some(*value))
        .map(|(name, value)| (name.clone(), Some(value.clone())))
        .chain(gone.map(|name| (name.clone(), None)))
        .collect()
}

/// [`changed`], of what is listed in the order it was made (joints): only
/// what the step itself added, changed or took away. The others are not
/// its doing, and may be other ones where it is applied again.
fn relisted<T: Clone + PartialEq>(
    before: &[T],
    now: &[T],
    name: impl Fn(&T) -> &String,
) -> Vec<(String, Option<T>)> {
    let had = |of: &[T], one: &T| of.iter().any(|o| name(o) == name(one));
    let gone = before.iter().filter(|one| !had(now, one));
    now.iter()
        .filter(|one| !before.contains(one))
        .map(|one| (name(one).clone(), Some(one.clone())))
        .chain(gone.map(|one| (name(one).clone(), None)))
        .collect()
}

/// Does to `list` what [`relisted`] found: what is there already is
/// changed where it stands, what is new comes at the end.
fn relist<T: Clone>(
    list: &mut Vec<T>,
    changes: &[(String, Option<T>)],
    name: impl Fn(&T) -> &String,
) {
    for (called, value) in changes {
        let at = list.iter().position(|one| name(one) == called);
        match (at, value) {
            (Some(at), Some(value)) => {
                if let Some(one) = list.get_mut(at) {
                    one.clone_from(value);
                }
            }
            (None, Some(value)) => list.push(value.clone()),
            (Some(at), None) => {
                list.remove(at);
            }
            (None, None) => {}
        }
    }
}

impl Effect {
    /// What made `world` of the world `before` was taken of: `cache` is
    /// what the step left in the part's cache. `None` if it cannot be
    /// kept to be applied again.
    ///
    /// `wrote` are the bodies the step wrote, as the world noted them
    /// (see [`Topo::take_written`]): the others are as they were in
    /// `was`, the world before, and are not looked at.
    pub(crate) fn of(
        before: &Index,
        was: &World,
        world: &World,
        wrote: &std::collections::BTreeSet<String>,
        cache: Vec<(String, Vec<f64>)>,
    ) -> Option<Self> {
        let after = Index::light(world);
        let now = bodies(&world.topo);
        // (That holds: no body changed that the step is not said to
        // have written.)
        debug_assert!(
            {
                let old: BTreeMap<String, u64> = bodies(&was.topo)
                    .into_iter()
                    .map(|(name, id)| (name, body(&was.topo, id)))
                    .collect();
                let new: BTreeMap<String, u64> = now
                    .iter()
                    .map(|(name, id)| (name.clone(), body(&world.topo, *id)))
                    .collect();
                let names = old.keys().chain(new.keys());
                names
                    .filter(|n| old.get(*n) != new.get(*n))
                    .all(|n| wrote.contains(n))
            },
            "a body changed that was not written: {wrote:?}"
        );
        let gone: Vec<String> = bodies(&was.topo)
            .into_iter()
            .map(|(name, _)| name)
            .filter(|name| wrote.contains(name))
            .collect();
        // What it made has to come after all it left alone: that is
        // where it is put when the effect is applied.
        let fresh = |name: &str| wrote.contains(name);
        let first = now.iter().position(|(n, _)| fresh(n));
        if let Some(first) = first
            && now[first..].iter().any(|(n, _)| !fresh(n))
        {
            return None;
        }
        let topo = &world.topo;
        let mut made = Vec::new();
        for (name, _) in &now[first.unwrap_or(now.len())..] {
            let id = topo.resolve::<BodyId>(name)?;
            if topo.body(id)?.kind != BodyKind::Solid {
                return None;
            }
            made.push((name.clone(), workpiece_boolean::read(topo, id).ok()?));
        }
        Some(Effect {
            datums: changed(&before.datums, &after.datums, &world.datums),
            profiles: changed(&before.profiles, &after.profiles, &world.profiles),
            instances: changed(&before.instances, &after.instances, &world.instances),
            gone,
            made,
            joints: relisted(&was.joints, &world.joints, |j| &j.name),
            couplings: relisted(&was.couplings, &world.couplings, |c| &c.name),
            annotations: changed(&before.annotations, &after.annotations, &world.annotations),
            flat_patterns: renamed(&was.flat_patterns, &world.flat_patterns),
            looks: changed(&before.looks, &after.looks, &world.looks),
            threads: changed(&before.threads, &after.threads, &world.threads),
            ports: changed(&before.ports, &after.ports, &world.ports),
            cables: changed(&before.cables, &after.cables, &world.cables),
            harnesses: changed(&before.harnesses, &after.harnesses, &world.harnesses),
            designated: changed(&before.designated, &after.designated, &world.designated),
            views: changed(&before.views, &after.views, &world.views),
            sections: changed(&before.sections, &after.sections, &world.sections),
            masses: changed(&before.masses, &after.masses, &world.masses),
            cache,
        })
    }

    /// Makes the bodies the step made in `world` (the world it was
    /// applied to) what applying the effect makes them: written from
    /// what is kept of them, so that a world is the same whether its
    /// steps were applied or found kept.
    pub(crate) fn settle(&self, world: &mut World) -> anyhow::Result<()> {
        for (name, _) in &self.made {
            if let Some(id) = world.topo.resolve::<BodyId>(name) {
                workpiece_boolean::remove(&mut world.topo, id);
            }
        }
        for (name, solid) in &self.made {
            workpiece_boolean::write(&mut world.topo, solid, name)?;
        }
        Ok(())
    }

    /// Does to `world` what the step did; what it left in the cache is
    /// returned, to be kept as the step's.
    pub(crate) fn apply(&self, world: &mut World) -> anyhow::Result<&[(String, Vec<f64>)]> {
        fn put<T: Clone>(into: &mut BTreeMap<String, T>, from: &[(String, Option<T>)]) {
            for (name, value) in from {
                match value {
                    Some(value) => {
                        into.insert(name.clone(), value.clone());
                    }
                    None => {
                        into.remove(name);
                    }
                }
            }
        }
        put(&mut world.datums, &self.datums);
        put(&mut world.profiles, &self.profiles);
        put(&mut world.instances, &self.instances);
        for name in &self.gone {
            if let Some(id) = world.topo.resolve::<BodyId>(name) {
                workpiece_boolean::remove(&mut world.topo, id);
            }
        }
        for (name, solid) in &self.made {
            workpiece_boolean::write(&mut world.topo, solid, name)?;
        }
        relist(&mut world.joints, &self.joints, |j| &j.name);
        relist(&mut world.couplings, &self.couplings, |c| &c.name);
        put(&mut world.annotations, &self.annotations);
        put(&mut world.flat_patterns, &self.flat_patterns);
        put(&mut world.looks, &self.looks);
        put(&mut world.threads, &self.threads);
        put(&mut world.ports, &self.ports);
        put(&mut world.cables, &self.cables);
        put(&mut world.harnesses, &self.harnesses);
        put(&mut world.designated, &self.designated);
        put(&mut world.views, &self.views);
        put(&mut world.sections, &self.sections);
        put(&mut world.masses, &self.masses);
        Ok(&self.cache)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_met_again_leaves_the_others_joints() {
        // A step that added "lid" and changed "arm" in one world does just
        // that in another, which has a joint more by then.
        let one = |name: &str, value: i32| (name.to_owned(), value);
        let before = [one("arm", 1), one("old", 1)];
        let after = [one("arm", 2), one("lid", 1)];
        let changes = relisted(&before, &after, |j| &j.0);
        let mut other = vec![one("hinge", 1), one("old", 1), one("arm", 1)];
        relist(&mut other, &changes, |j| &j.0);
        assert_eq!(other, [one("hinge", 1), one("arm", 2), one("lid", 1)]);
    }
}
