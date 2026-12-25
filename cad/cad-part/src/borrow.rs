//! Bodies of placed parts among an assembly's own: how a step of an
//! assembly works on them.
//!
//! An operation knows nothing of placed parts: it cuts, rounds, drills the
//! bodies of the world it is given. For a step of an assembly that names
//! pieces of placed parts, those parts' bodies are put into a copy of the
//! assembly's world, where they stand ([`borrowed`]), under names that say
//! whose they are (`plate:extrude1/side/e1`), and the step is made there as
//! any other. What it made of the bodies of a part it edits is then moved
//! back into the part's coordinates, under the part's own names ([`Edit`]).

use std::collections::BTreeMap;

use anyhow::Context;
use workpiece_boolean::{Sheet, Solid, read, read_sheet, write, write_sheet};
use workpiece_core::world::topo::{BodyId, BodyKind, Topo};
use workpiece_core::world::{Annotation, Look, Thread};
use workpiece_core::{Made, Pose, Source, World};

use crate::AnyOperation;

/// `name` with each name in it changed by `f`: a name of an edge or a
/// corner has those of the faces it is between
/// (`cut/edge[cut/side/e1+plate/side/e2]`).
fn renamed(name: &str, f: &dyn Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    // (After a bracket closes, what follows belongs to what is before.)
    let mut starts = true;
    while !rest.is_empty() {
        let end = rest.find(['[', '+', ']']).unwrap_or(rest.len());
        let (one, after) = rest.split_at(end);
        match starts && !one.is_empty() {
            true => out.push_str(&f(one)),
            false => out.push_str(one),
        }
        let Some(c) = after.chars().next() else {
            break;
        };
        out.push(c);
        starts = c != ']';
        rest = &after[c.len_utf8()..];
    }
    out
}

/// What the names of what is of the part placed as `instance` (names from
/// the assembly down) start with, in the assembly.
fn mark(instance: &[&str]) -> String {
    let clean = |c: char| match c {
        '[' | ']' | '+' | '/' | ':' => '_',
        c => c,
    };
    let path: Vec<String> = instance
        .iter()
        .map(|name| name.chars().map(clean).collect())
        .collect();
    format!("{}:", path.join("."))
}

/// `solid` with all its names changed by `f`.
fn with_names(mut solid: Solid, f: &dyn Fn(&str) -> String) -> Solid {
    let change = |name: &mut Option<String>| {
        if let Some(name) = name {
            *name = renamed(name, f);
        }
    };
    solid.vertices.iter_mut().for_each(|v| change(&mut v.name));
    for edge in &mut solid.edges {
        change(&mut edge.name);
        edge.also.iter_mut().for_each(|n| *n = renamed(n, f));
    }
    for face in &mut solid.faces {
        change(&mut face.name);
        face.also.iter_mut().for_each(|n| *n = renamed(n, f));
    }
    solid
}

/// Where what `source` names is: the instances down to it, their pose
/// together, the innermost one's world and what it is called there. `None`
/// for what is no piece of a placed part's bodies.
fn down<'a>(
    world: &'a World,
    source: &'a Source,
) -> Option<(Vec<&'a str>, Pose, &'a World, &'a str)> {
    let (mut path, mut pose, mut world, mut source) = (Vec::new(), Pose::IDENTITY, world, source);
    while let Source::Placed {
        instance,
        source: inner,
    } = source
    {
        let placed = world.instances.get(instance)?;
        path.push(instance.as_str());
        pose = pose * placed.pose;
        world = &placed.world;
        source = inner;
    }
    match source {
        Source::Topology(name) if !path.is_empty() => Some((path, pose, world, name)),
        _ => None,
    }
}

/// `world` with the bodies of placed parts that `op` works on in it, and
/// `op` naming them there: those it borrows (see
/// [`Arguments::borrows`](workpiece_core::Arguments::borrows)), and those
/// it edits of the part placed as `editing`.
pub(crate) fn borrowed(
    world: &World,
    op: &AnyOperation,
    editing: Option<&str>,
) -> anyhow::Result<(World, AnyOperation)> {
    let edits = op.edits().into_iter();
    let edits = edits.filter(|s| editing.is_some() && s.instance() == editing);
    let wanted: Vec<Source> = edits.chain(op.borrows()).collect();
    let mut with = world.clone();
    // The bodies there already, by the start of their names.
    let mut there: BTreeMap<String, Vec<BodyId>> = BTreeMap::new();
    for source in &wanted {
        if source.instance().is_none() {
            continue;
        }
        let (path, pose, placed, name) =
            down(world, source).with_context(|| format!("there is no {}", source.described()))?;
        let topo = &placed.topo;
        let body = topo
            .referred(name)
            .and_then(|id| topo.owner(id))
            .with_context(|| format!("there is no {}", source.described()))?;
        let mark = mark(&path);
        let bodies = there.entry(mark.clone()).or_default();
        if bodies.contains(&body) {
            continue;
        }
        let called = topo.name_of(body).context("a body without a name")?;
        let sheet = topo.body(body).is_some_and(|b| b.kind == BodyKind::Sheet);
        let solid = match sheet {
            true => read_sheet(topo, body)?,
            false => read(topo, body)?,
        };
        let marked = |name: &str| format!("{mark}{name}");
        let solid = with_names(solid.moved(&|p| pose.transform_point(p))?, &marked);
        let called = renamed(called, &marked);
        match sheet {
            true => write_sheet(&mut with.topo, &solid, &called)?,
            false => write(&mut with.topo, &solid, &called)?,
        };
        bodies.push(body);
    }
    // All that is of those bodies, by its name here.
    let mut op = op.clone();
    op.point(&mut |source| {
        let Some((path, _, placed, name)) = down(world, source) else {
            return;
        };
        let topo = &placed.topo;
        let mark = mark(&path);
        let of = topo.referred(name).and_then(|id| topo.owner(id));
        if let (Some(body), Some(bodies)) = (of, there.get(&mark))
            && bodies.contains(&body)
        {
            *source = Source::Topology(renamed(name, &|name| format!("{mark}{name}")));
        }
    });
    Ok((with, op))
}

/// What an assembly feature made of a part, in the part's coordinates.
#[derive(Default)]
pub(crate) struct Edit {
    /// The bodies it changed or made, as they are after it.
    bodies: BTreeMap<String, Body>,
    /// The bodies of the part it changed or took away.
    removed: Vec<String>,
    annotations: Vec<(String, Annotation)>,
    looks: Vec<(String, Look)>,
    threads: Vec<(String, Thread)>,
    warnings: Vec<String>,
    /// The bodies of the assembly itself that it used up.
    pub(crate) used_up: Vec<String>,
}

/// A body: a solid, or a sheet.
#[derive(Clone)]
enum Body {
    Solid(Solid),
    Sheet(Solid),
}

impl Edit {
    /// What `made`, made by the assembly's step `feature` in `world` (the
    /// assembly with the bodies of `instance`, which is at `pose`, among
    /// its own), is of the part: what is new named after `id`.
    pub(crate) fn of(
        made: Made<'_>,
        world: &World,
        pose: Pose,
        instance: &str,
        feature: &str,
        id: &str,
    ) -> anyhow::Result<Self> {
        let own = mark(&[instance]);
        let back = pose.inverse();
        let to = |name: &str| {
            if let Some(name) = name.strip_prefix(&own) {
                return name.to_owned();
            }
            match name.strip_prefix(feature) {
                Some(rest) if rest.is_empty() || rest.starts_with(['/', '#']) => {
                    format!("{id}{rest}")
                }
                // Of a body of the assembly, or of another part: what is
                // left of it on this one.
                _ => format!("{id}/{}", name.replacen(':', "/", 1)),
            }
        };
        // What the assembly has by itself is no part's.
        let assemblys =
            |name: &str| !name.starts_with(&own) && world.topo.resolve::<BodyId>(name).is_some();
        let mut edit = Self::default();
        for name in &made.removed {
            match name.strip_prefix(&own) {
                Some(_) => edit.removed.push(renamed(name, &to)),
                None if made.bodies.iter().all(|b| b.0 != *name) => {
                    edit.used_up.push(name.clone());
                }
                None => {}
            }
        }
        for (name, shape) in &made.bodies {
            if assemblys(name) {
                continue;
            }
            // (Written, to be read as what it is, whatever made it.)
            let mut topo = Topo::new();
            shape.write(&mut topo, name)?;
            for (body, b) in topo.bodies().iter() {
                let called = renamed(topo.name_of(body).unwrap_or(name), &to);
                let moved = |solid: Solid| -> anyhow::Result<Solid> {
                    let solid = solid.moved(&|p| back.transform_point(p))?;
                    Ok(with_names(solid, &to))
                };
                let body = match b.kind {
                    BodyKind::Solid => Body::Solid(moved(read(&topo, body)?)?),
                    BodyKind::Sheet => Body::Sheet(moved(read_sheet(&topo, body)?)?),
                    _ => anyhow::bail!("only solids and surfaces of a placed part are edited"),
                };
                edit.bodies.insert(called, body);
            }
        }
        // (What it says of the assembly's own bodies is not of the part.)
        for (name, note) in &made.annotations {
            let mut note = note.placed(back);
            note.each_face(&mut |face| *face = renamed(face, &to));
            edit.annotations.push((renamed(name, &to), note));
        }
        for (name, look) in &made.looks {
            edit.looks.push((renamed(name, &to), look.clone()));
        }
        for (name, thread) in &made.threads {
            edit.threads.push((
                renamed(name, &to),
                Thread {
                    face: renamed(&thread.face, &to),
                    origin: back.transform_point(thread.origin),
                    axis: back.transform_vector(thread.axis),
                    ..thread.clone()
                },
            ));
        }
        edit.warnings = made.warnings.iter().map(|w| w.1.clone()).collect();
        Ok(edit)
    }

    /// This, and `next` after it.
    pub(crate) fn and(&mut self, next: &Self) {
        for name in &next.removed {
            // (Of the part, unless it was made here before.)
            if self.bodies.remove(name).is_none() || !self.removed.contains(name) {
                self.removed.push(name.clone());
            }
        }
        let bodies = next.bodies.iter();
        self.bodies
            .extend(bodies.map(|(name, body)| (name.clone(), body.clone())));
        self.annotations.extend(next.annotations.iter().cloned());
        self.looks.extend(next.looks.iter().cloned());
        self.threads.extend(next.threads.iter().cloned());
        self.warnings.extend(next.warnings.iter().cloned());
        self.used_up.extend(next.used_up.iter().cloned());
    }

    /// Has it in `topo`, the part's (with or without it already).
    pub(crate) fn put(&self, topo: &mut Topo) -> anyhow::Result<()> {
        let names = self.removed.iter().chain(self.bodies.keys());
        let gone: Vec<BodyId> = names.filter_map(|name| topo.resolve(name)).collect();
        topo.remove_bodies(&gone);
        for (name, body) in &self.bodies {
            match body {
                Body::Solid(solid) => write(topo, solid, name)?,
                Body::Sheet(sheet) => write_sheet(topo, sheet, name)?,
            };
        }
        Ok(())
    }

    /// It as what the part's step `id` makes.
    pub(crate) fn made(&self, id: &str) -> Made<'static> {
        let shape = |body: &Body| -> Box<dyn workpiece_core::Shape> {
            match body {
                Body::Solid(solid) => Box::new(solid.clone()),
                Body::Sheet(sheet) => Box::new(Sheet(sheet.clone())),
            }
        };
        let bodies = self.bodies.iter();
        Made {
            removed: self.removed.clone(),
            bodies: bodies.map(|(n, b)| (n.clone(), shape(b))).collect(),
            annotations: self.annotations.clone(),
            looks: self.looks.clone(),
            threads: self.threads.clone(),
            warnings: self
                .warnings
                .iter()
                .map(|w| (id.to_owned(), w.clone()))
                .collect(),
            ..Made::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_name_in_a_name_is_changed() {
        let f = |name: &str| format!("<{name}>");
        for (name, now) in [
            ("body", "<body>"),
            ("a/side/e1", "<a/side/e1>"),
            (
                "a/edge[a/side/e1+b/cap/top]",
                "<a/edge>[<a/side/e1>+<b/cap/top>]",
            ),
            ("a/edge[a+b]#2", "<a/edge>[<a>+<b>]#2"),
            ("a/v[a/e[b+c]/2+d]", "<a/v>[<a/e>[<b>+<c>]/2+<d>]"),
        ] {
            assert_eq!(renamed(name, &f), now);
        }
    }
}
