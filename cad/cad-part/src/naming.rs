//! References that outlive their names.
//!
//! What a step refers to of a body it names by the body's history:
//! `extrude2/side/e7`, the side swept from the sketch's seventh curve.
//! Such a name is lost when the history upstream is changed so that
//! the same piece comes about another way (the sketch redrawn, a step
//! put in before). So that the step still finds it, where each piece a
//! step refers to *is* is kept in the part's cache whenever the name
//! resolves ([`settle`] notes it); when the name resolves no longer,
//! the piece of the same kind that is now nearest to there is taken in
//! its place, if one is clearly it — nearer by half than any other, and
//! not far from where the lost one was. (Not so a face of a mesh: its
//! name is its own, so that face is gone, and what is beside it is
//! another. Only what is in its very place is taken.)

use std::collections::BTreeMap;

use serde_json::Value;
use workpiece_core::math::Point3;
use workpiece_core::world::topo::{CoedgeKind, EntityId, Topo};
use workpiece_core::{AnyOperation, Cache, Source, World};

/// A reference of a step that lost what it named and was pointed at
/// what is now where that was.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Repair {
    /// The step.
    pub step: String,
    /// What it referred to, by a name that is no more.
    pub from: Source,
    /// What it refers to instead.
    pub to: Source,
}

/// The owner, in a part's cache, of where what the step `id` refers to
/// is.
pub(crate) fn owner(id: &str) -> String {
    format!("{id}@refs")
}

/// What kind of piece `id` is, as a number to keep, and a point of it:
/// a vertex's place, an edge's middle, the middle of what goes around
/// a face.
fn place(topo: &Topo, id: EntityId) -> Option<(f64, Point3)> {
    let middle = |edge| {
        let e = topo.edge(edge)?;
        Some(topo.curve(e.curve)?.point_at(0.5 * (e.t0 + e.t1)))
    };
    match id {
        EntityId::Vertex(v) => Some((0.0, topo.vertex(v)?.point)),
        EntityId::Edge(e) => Some((1.0, middle(e)?)),
        EntityId::Face(f) => {
            let face = topo.face(f)?;
            let around = face
                .loops
                .iter()
                .filter_map(|&l| topo.loop_(l))
                .flat_map(|l| &l.coedges);
            let points: Vec<Point3> = around
                .filter_map(|&c| match topo.coedge(c)?.kind {
                    CoedgeKind::Edge { edge, .. } => middle(edge),
                    CoedgeKind::Pole { vertex, .. } => Some(topo.vertex(vertex)?.point),
                })
                .collect();
            let n = points.len() as f64;
            (n > 0.0).then(|| (2.0, points.into_iter().sum::<Point3>() / n))
        }
        _ => None,
    }
}

/// The name of the piece of kind `kind` that is where `at` was, if one
/// clearly is, no farther off than `most` of the size of all there is.
fn found(topo: &Topo, kind: f64, at: Point3, most: f64) -> Option<String> {
    let mut nearest: Vec<(f64, &str)> = topo
        .names()
        .iter()
        .filter_map(|(name, id)| {
            let (its, point) = place(topo, id)?;
            (its == kind).then(|| ((point - at).length(), name))
        })
        .collect();
    nearest.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (distance, name) = *nearest.first()?;
    // How large what there is is: what "not far" is measured by.
    let points = topo.vertices().iter().map(|(_, v)| v.point);
    let (lo, hi) = points.fold(
        (
            Point3::splat(f64::INFINITY),
            Point3::splat(f64::NEG_INFINITY),
        ),
        |(lo, hi), p| (lo.min(p), hi.max(p)),
    );
    let size = (hi - lo).length();
    let next = nearest.get(1).map_or(f64::INFINITY, |n| n.0);
    let clearly = distance <= 1e-9 * size.max(1.0) || 2.0 * distance < next;
    (size.is_finite() && distance <= most * size && clearly).then(|| name.to_owned())
}

/// What the faces of some meshes were called and are: of each mesh its
/// step, and by each old name (`f84`) the new (`f26y`).
pub(crate) type Renamed = [(String, BTreeMap<String, String>)];

/// Calls the faces of meshes by their new names in all that `value` says,
/// the names of its entries too.
pub(crate) fn rename_faces(value: &mut Value, renamed: &Renamed) {
    match value {
        Value::String(text) => {
            if let Some(now) = with_new_names(text, renamed) {
                *text = now;
            }
        }
        Value::Array(all) => all.iter_mut().for_each(|v| rename_faces(v, renamed)),
        Value::Object(all) => {
            for (key, mut own) in std::mem::take(all) {
                rename_faces(&mut own, renamed);
                all.insert(with_new_names(&key, renamed).unwrap_or(key), own);
            }
        }
        _ => {}
    }
}

/// `text` with the new names of faces, if it has an old one: a face
/// `m/f84`, or one between those an edge or a corner is
/// (`m/edge[f26+f84]`; in their order, as those are called).
fn with_new_names(text: &str, renamed: &Renamed) -> Option<String> {
    let mut now = text.to_owned();
    for (id, names) in renamed {
        let start = format!("{id}/");
        if !now.contains(&start) {
            continue;
        }
        let mut made = String::with_capacity(now.len());
        // Whether what is in the brackets here is of this mesh, and where
        // in `made` they start.
        let mut brackets: Vec<(bool, usize)> = Vec::new();
        let mut word = String::new();
        let mut own = false;
        let end = |made: &mut String, word: &mut String, own: bool, within: bool| {
            let (face, quarters) = word.split_at(word.find('.').unwrap_or(word.len()));
            let new = names.get(face).filter(|_| own || within);
            // (A face that was a quarter of a face is one still.)
            made.push_str(new.map_or(face, String::as_str));
            made.push_str(quarters);
            word.clear();
        };
        for c in now.chars() {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' {
                word.push(c);
                continue;
            }
            let within = brackets.last().is_some_and(|b| b.0) && !made.ends_with('/');
            let is_mesh = c == '/' && word == *id;
            let of_mesh = own;
            end(&mut made, &mut word, own, within);
            own = is_mesh;
            match c {
                '[' => brackets.push((of_mesh, made.len() + 1)),
                ']' => {
                    if let Some((_, from)) = brackets.pop() {
                        let mut between: Vec<&str> = made[from..].split('+').collect();
                        if !made[from..].contains('[') {
                            between.sort_unstable();
                            let sorted = between.join("+");
                            made.truncate(from);
                            made.push_str(&sorted);
                        }
                    }
                }
                _ => {}
            }
            made.push(c);
        }
        end(&mut made, &mut word, own, false);
        now = made;
    }
    (now != text).then_some(now)
}

/// Notes in `cache` where what `op` refers to is in `world`, the world
/// it is about to be applied to. Where a name it refers to resolves no
/// longer, and what it named was noted before, the piece that is there
/// now is referred to instead: the operation so pointed is returned
/// (nothing, if all its names resolve or nothing is found for them).
pub(crate) fn settle(
    op: &AnyOperation,
    world: &World,
    cache: &mut Cache,
    found_again: &mut Vec<Repair>,
) -> Option<AnyOperation> {
    let topo = &world.topo;
    let owner = owner(op.id());
    let mut noted: Vec<(String, Vec<f64>)> = Vec::new();
    let mut pointed: Option<AnyOperation> = None;
    for source in op.references() {
        let Source::Topology(name) = &source else {
            continue;
        };
        let kept = cache.get(&format!("{owner}/{name}")).map(<[f64]>::to_vec);
        let now = match topo.referred(name) {
            Some(id) => place(topo, id),
            None => {
                // Lost: what is where it was.
                let most = if workpiece_boolean::io::of_mesh(name) {
                    1e-3
                } else {
                    0.1
                };
                let lost = kept.as_deref().filter(|k| k.len() == 4);
                let other =
                    lost.and_then(|k| found(topo, k[0], Point3::new(k[1], k[2], k[3]), most));
                other.and_then(|other| {
                    let at = place(topo, topo.referred(&other)?);
                    let to = Source::Topology(other);
                    pointed
                        .get_or_insert_with(|| op.clone())
                        .retarget(&source, &to);
                    found_again.push(Repair {
                        step: op.id().to_owned(),
                        from: source.clone(),
                        to,
                    });
                    at
                })
            }
        };
        // (Where it is now; or, still lost, where it was.)
        let entry = now.map(|(kind, p)| vec![kind, p.x, p.y, p.z]).or(kept);
        noted.extend(entry.map(|e| (name.clone(), e)));
    }
    if !noted.is_empty() || cache.of(&owner).next().is_some() {
        cache.replace(&owner, noted);
    }
    pointed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_of_meshes_are_called_by_their_new_names_everywhere() {
        let names = [("f58", "f0y"), ("f84", "f26y")];
        let names = names.map(|(a, b)| (a.to_owned(), b.to_owned()));
        let renamed = [("subd1".to_owned(), BTreeMap::from(names))];
        for (was, now) in [
            ("subd1/f84", "subd1/f26y"),
            ("subd1/f84.2.1", "subd1/f26y.2.1"),
            ("shell1@refs/subd1/f84", "shell1@refs/subd1/f26y"),
            ("subd1/edge[f0.2+f58.1]", "subd1/edge[f0.2+f0y.1]"),
            ("subd1/edge[f3+f84]", "subd1/edge[f26y+f3]"),
            (
                "shell1/edge[subd1/f3+subd1/f84]",
                "shell1/edge[subd1/f26y+subd1/f3]",
            ),
        ] {
            assert_eq!(with_new_names(was, &renamed).as_deref(), Some(now));
        }
        for other in [
            "subd1/f26",
            "subd2/f84",
            "subd1",
            "f84",
            "subd1/f840",
            "shell1/f84",
        ] {
            assert_eq!(with_new_names(other, &renamed), None, "{other}");
        }
    }
}
