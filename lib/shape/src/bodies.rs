//! The bodies an operation works on, and what becomes of them and its
//! tool.

use anyhow::Context;
use workpiece_boolean::{Op, Solid, combine, read};
use workpiece_core::math::Point3;
use workpiece_core::world::topo::{BodyId, BodyKind, FaceId, Topo};

/// What a new solid does to the bodies there are.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Combine {
    /// Nothing: it is a body of its own.
    #[default]
    NewBody,
    /// It is added to them.
    Join,
    /// It is cut out of them.
    Cut,
    /// Only what they have in common with it stays.
    Intersect,
}

impl Combine {
    /// Every way, in the order they are offered.
    pub const ALL: [Combine; 4] = [
        Combine::NewBody,
        Combine::Join,
        Combine::Cut,
        Combine::Intersect,
    ];

    /// What it becomes when what is made turns around to go the other
    /// way: what was joined on is cut out, and what was cut out joined
    /// on.
    pub fn turned(self) -> Combine {
        match self {
            Combine::Join => Combine::Cut,
            Combine::Cut => Combine::Join,
            other => other,
        }
    }

    /// Its name.
    pub fn label(self) -> &'static str {
        match self {
            Combine::NewBody => "New body",
            Combine::Join => "Join",
            Combine::Cut => "Cut",
            Combine::Intersect => "Intersect",
        }
    }
}

/// The named solid bodies of `topo`, in the order they were made.
pub fn solids(topo: &Topo) -> Vec<(BodyId, String)> {
    topo.bodies()
        .iter()
        .filter(|(_, body)| body.kind == BodyKind::Solid)
        .filter_map(|(id, _)| Some((id, topo.name_of(id)?.to_owned())))
        .collect()
}

/// The solid bodies an operation works on: those `target` names, or — if
/// it names none — every one but its own tool `tool`.
pub fn targets(
    topo: &Topo,
    tool: &str,
    target: &workpiece_core::Targets,
) -> anyhow::Result<Vec<(BodyId, String)>> {
    let all = solids(topo);
    if target.is_empty() {
        return Ok(all.into_iter().filter(|(_, name)| name != tool).collect());
    }
    let mut found: Vec<(BodyId, String)> = Vec::new();
    for source in &target.0 {
        // (Of a placed part it is a body of this world only while the
        // step is done to that part.)
        let body = all
            .iter()
            .find(|(_, name)| source.source.instance().is_none() && name == source.name())
            .with_context(|| format!("there is no solid body {:?}", source.source.described()))?;
        if !found.contains(body) {
            found.push(body.clone());
        }
    }
    Ok(found)
}

/// The solid body face `face` is of.
pub fn body_of(topo: &Topo, face: FaceId) -> Option<BodyId> {
    solids(topo)
        .into_iter()
        .map(|(body, _)| body)
        .find(|&body| topo.body_faces(body).is_some_and(|f| f.contains(&face)))
}

/// How far `bodies` reach from `origin` along `direction`: the farthest
/// of their edges' points. `None` without bodies.
pub fn reach(topo: &Topo, bodies: &[BodyId], origin: Point3, direction: Point3) -> Option<f64> {
    let mut farthest: Option<f64> = None;
    for &body in bodies {
        for face in topo.body_faces(body).unwrap_or_default() {
            let loops = topo.face(face).map_or(&[][..], |f| &f.loops);
            let coedges = loops
                .iter()
                .filter_map(|&l| topo.loop_(l))
                .flat_map(|l| &l.coedges);
            for edge in coedges.filter_map(|&c| topo.coedge(c)?.edge_id()) {
                let Some((edge, curve)) = topo
                    .edge(edge)
                    .and_then(|e| Some((e, topo.curve(e.curve)?)))
                else {
                    continue;
                };
                for k in 0..=16 {
                    let t = edge.t0 + (edge.t1 - edge.t0) * f64::from(k) / 16.0;
                    let along = (curve.point_at(t) - origin).dot(direction);
                    farthest = Some(farthest.map_or(along, |f| f.max(along)));
                }
            }
        }
    }
    farthest
}

/// Puts the solid `tool` of operation `id` into `topo` the way `mode`
/// says: as a body of its own, or joined to, cut out of, or intersected
/// with `targets`. A body changed keeps its name; joined bodies become
/// the first of them.
pub fn settle_into(
    topo: &Topo,
    out: &mut Out<'_>,
    id: &str,
    tool: Solid,
    mode: Combine,
    targets: &[(BodyId, String)],
) -> anyhow::Result<()> {
    let op = match mode {
        Combine::NewBody => {
            out.write(&tool, id);
            return Ok(());
        }
        Combine::Join => {
            let mut all = tool;
            let mut name = None;
            for (body, target) in targets {
                let outcome = combine(Op::Union, &read(topo, *body)?, &all)
                    .with_context(|| format!("joining {target}"))?;
                // Bodies it does not reach stay as they are.
                if outcome.touched {
                    out.remove(topo, *body);
                    all = outcome.solid;
                    name.get_or_insert_with(|| target.clone());
                }
            }
            out.write(&all, name.as_deref().unwrap_or(id));
            return Ok(());
        }
        Combine::Cut => Op::Cut,
        Combine::Intersect => Op::Intersect,
    };
    anyhow::ensure!(!targets.is_empty(), "there is no solid body to work on");
    for (body, target) in targets {
        let what = if op == Op::Cut {
            "cutting"
        } else {
            "intersecting"
        };
        let outcome =
            combine(op, &read(topo, *body)?, &tool).with_context(|| format!("{what} {target}"))?;
        if op == Op::Cut && !outcome.touched {
            continue;
        }
        out.remove(topo, *body);
        if !outcome.solid.is_empty() {
            out.write(&outcome.solid, target);
        }
    }
    Ok(())
}

/// The lump of `tool` that begins at its start: of what is left of it
/// outside `stops` (the bodies it runs into), the piece with its face
/// `{id}/start`. Fails if nothing stops it.
pub fn up_to(topo: &Topo, id: &str, tool: &Solid, stops: &[BodyId]) -> anyhow::Result<Solid> {
    let mut rest = tool.clone();
    for &stop in stops {
        rest = combine(Op::Cut, &rest, &read(topo, stop)?)?.solid;
    }
    let (start, end) = (format!("{id}/start"), format!("{id}/end"));
    let has = |lump: &Solid, name: &str| {
        lump.faces.iter().any(|f| {
            f.name
                .as_deref()
                .is_some_and(|n| n == name || n.starts_with(&format!("{name}#")))
        })
    };
    let lump = rest
        .lumps()?
        .into_iter()
        .find(|lump| has(lump, &start))
        .context("the sketch is inside what it should extrude up to")?;
    anyhow::ensure!(!has(&lump, &end), "nothing lies ahead to extrude up to");
    Ok(lump)
}

/// The lump of what `tool` has in common with `targets` that is nearest
/// to `origin` along `direction`: what a cut up to the next face removes.
pub fn first_common(
    topo: &Topo,
    tool: &Solid,
    targets: &[(BodyId, String)],
    origin: Point3,
    direction: Point3,
) -> anyhow::Result<Solid> {
    let mut lumps: Vec<(f64, Solid)> = Vec::new();
    for (body, _) in targets {
        let common = combine(Op::Intersect, tool, &read(topo, *body)?)?.solid;
        for lump in common.lumps()? {
            let near = lump
                .vertices
                .iter()
                .map(|v| (v.point - origin).dot(direction))
                .fold(f64::INFINITY, f64::min);
            lumps.push((near, lump));
        }
    }
    let first = lumps.iter().map(|l| l.0).fold(f64::INFINITY, f64::min);
    anyhow::ensure!(first.is_finite(), "nothing lies ahead to cut");
    // (What begins as near as the nearest is of the same wall: a
    // profile across a gap meets the wall on both sides of it.)
    let (lo, hi) = tool.extent();
    let within = (hi - lo).length() * 1e-6;
    let mut all = lumps.into_iter().filter(|l| l.0 <= first + within);
    let mut cut = all.next().context("nothing lies ahead to cut")?.1;
    for (_, more) in all {
        cut = combine(Op::Union, &cut, &more)?.solid;
    }
    Ok(cut)
}

impl workpiece_core::Choices for Combine {
    const ALL: &'static [Self] = &Self::ALL;

    fn label(self) -> &'static str {
        Self::label(self)
    }

    fn icon(self) -> Option<&'static str> {
        Some(match self {
            Combine::NewBody => "combine-new",
            Combine::Join => "combine-join",
            Combine::Cut => "combine-cut",
            Combine::Intersect => "combine-intersect",
        })
    }
}

/// The named solid and surface bodies of `topo` that what `names` refer
/// to is of — a body, or a face, an edge or a vertex of one — in the
/// order they were made.
pub fn bodies_with<S: AsRef<str>>(topo: &Topo, names: &[S]) -> Vec<(BodyId, String)> {
    let mut owners: Vec<BodyId> = names
        .iter()
        .filter_map(|name| topo.owner(topo.referred(name.as_ref())?))
        .collect();
    owners.sort();
    owners.dedup();
    owners
        .into_iter()
        .filter(|&body| {
            topo.body(body)
                .is_some_and(|b| matches!(b.kind, BodyKind::Solid | BodyKind::Sheet))
        })
        .filter_map(|body| Some((body, topo.name_of(body)?.to_owned())))
        .collect()
}

/// The named solid bodies of `topo` that what `names` refer to is of —
/// a body, or a face, an edge or a vertex of one — in the order they
/// were made. Only those are read of by what goes through them for
/// what it was told to work on.
pub fn solids_with<S: AsRef<str>>(topo: &Topo, names: &[S]) -> Vec<(BodyId, String)> {
    let mut owners: Vec<BodyId> = names
        .iter()
        .filter_map(|name| topo.owner(topo.referred(name.as_ref())?))
        .collect();
    owners.sort();
    owners.dedup();
    owners
        .into_iter()
        .filter(|&body| topo.body(body).is_some_and(|b| b.kind == BodyKind::Solid))
        .filter_map(|body| Some((body, topo.name_of(body)?.to_owned())))
        .collect()
}

pub use workpiece_boolean::Out;

/// What a new surface does to the surfaces there are.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Joined {
    /// It is sewn to the surfaces whose free edges it runs along, along
    /// all it shares with them: one surface with them (named as the
    /// first of them) — a closed one, still a surface, where that closes
    /// it all around (Solidify makes it a solid).
    #[default]
    Join,
    /// It is a surface of its own, sewn to nothing.
    New,
}

impl workpiece_core::Choices for Joined {
    const ALL: &'static [Self] = &[Joined::Join, Joined::New];

    fn label(self) -> &'static str {
        match self {
            Joined::Join => "Join",
            Joined::New => "New surface",
        }
    }

    fn icon(self) -> Option<&'static str> {
        Some(match self {
            Joined::Join => "combine-join",
            Joined::New => "combine-new",
        })
    }
}

/// How far apart two edges may lie and still be sewn as one, for sheets
/// as large as `size` across: a millionth of that (each edge's own
/// tolerance comes on top).
pub fn sewing_reach(size: f64) -> f64 {
    size * 1e-6
}

/// Whether some free edge of `a` lies on a free edge of `b` along a
/// stretch (their middles on each other), within `within` and their
/// tolerances: the two have something to be sewn along.
pub fn touching(a: &Solid, b: &Solid, within: f64) -> bool {
    let free = |s: &Solid| -> Vec<usize> {
        let mut times = vec![0; s.edges.len()];
        for step in s.faces.iter().flat_map(|f| f.loops.iter().flatten()) {
            if let workpiece_boolean::model::Walk::Edge { edge, .. } = step.walk {
                times[edge] += 1;
            }
        }
        (0..s.edges.len()).filter(|e| times[*e] == 1).collect()
    };
    let (fa, fb) = (free(a), free(b));
    // The distance from `p` to the edge, by its points and then steps
    // along it.
    let off = |e: &workpiece_boolean::model::Edge, p: Point3| {
        let (t0, t1) = e.range;
        let mut best = (f64::INFINITY, t0);
        for k in 0..=48 {
            let t = t0 + (t1 - t0) * f64::from(k) / 48.0;
            let d = e.curve.point_at(t).distance(p);
            if d < best.0 {
                best = (d, t);
            }
        }
        let mut t = best.1;
        for _ in 0..20 {
            let (q, dq) = e.curve.derivative_at(t);
            let step = (p - q).dot(dq) / dq.length_squared().max(f64::MIN_POSITIVE);
            t = (t + step).clamp(t0, t1);
        }
        e.curve.point_at(t).distance(p)
    };
    let on = |x: &Solid, xs: &[usize], y: &Solid, ys: &[usize]| {
        xs.iter().any(|&i| {
            let e = &x.edges[i];
            let mid = e.point(e.middle());
            ys.iter().any(|&j| {
                let f = &y.edges[j];
                off(f, mid) <= within + e.tolerance + f.tolerance
            })
        })
    };
    on(a, &fa, b, &fb) || on(b, &fb, a, &fa)
}

/// The curve bodies of `topo` each of whose edges `sheet` has as an
/// edge (running from end to end of it, on it within the edges'
/// tolerances): those edges of `sheet` are made theirs — named as they
/// are, their own names kept besides — so that the curves are the
/// surface's edges, not lines on top of them. The bodies, to remove.
pub fn taking_curves(topo: &Topo, sheet: &mut Solid) -> Vec<BodyId> {
    let size = {
        let (lo, hi) = sheet.extent();
        (hi - lo).length()
    };
    let mut taken = Vec::new();
    let mut names: Vec<(usize, String, Vec<String>)> = Vec::new();
    for (body, b) in topo.bodies().iter() {
        if b.kind != BodyKind::Wire || b.free_edges.is_empty() {
            continue;
        }
        let mut found = Vec::new();
        for &e in &b.free_edges {
            let Some(edge) = topo.edge(e) else { break };
            let Some(curve) = topo.curve(edge.curve) else {
                break;
            };
            let Some(name) = topo.name_of(e) else { break };
            let at = |f: f64| curve.point_at(edge.t0 + (edge.t1 - edge.t0) * f);
            let within = |tolerance: f64| (tolerance + edge.tolerance) * 2.0 + size * 1e-6;
            let matched = (0..sheet.edges.len()).find(|&k| {
                let other = &sheet.edges[k];
                if found.iter().any(|(j, _, _)| *j == k) {
                    return false;
                }
                let reach = within(other.tolerance);
                let (a, c) = other.range;
                let ends = [other.curve.point_at(a), other.curve.point_at(c)];
                let (p, q) = (at(0.0), at(1.0));
                let same = (p.distance(ends[0]) <= reach && q.distance(ends[1]) <= reach)
                    || (p.distance(ends[1]) <= reach && q.distance(ends[0]) <= reach);
                if !same {
                    return false;
                }
                // (All along: each point of the curve near the edge.)
                let line = other.curve.polyline(a, c);
                (1..8).all(|j| {
                    let x = at(f64::from(j) / 8.0);
                    line.windows(2)
                        .map(|w| {
                            let d = w[1] - w[0];
                            let t = ((x - w[0]).dot(d) / d.length_squared().max(1e-300))
                                .clamp(0.0, 1.0);
                            (w[0] + d * t).distance(x)
                        })
                        .fold(f64::INFINITY, f64::min)
                        <= reach.max(size * 1e-4)
                })
            });
            match matched {
                Some(k) => found.push((
                    k,
                    name.to_owned(),
                    topo.also_of(e).into_iter().map(str::to_owned).collect(),
                )),
                None => break,
            }
        }
        if found.len() == b.free_edges.len() {
            taken.push(body);
            names.extend(found);
        }
    }
    for (k, name, also) in names {
        let edge = &mut sheet.edges[k];
        if let Some(own) = edge.name.take() {
            edge.also.push(own);
        }
        edge.also.extend(also);
        edge.name = Some(name);
    }
    taken
}

/// Puts the new surface `sheet` (of the step `id`) where `joined` says:
/// sewn to the surfaces of `topo` whose free edges it runs along — their
/// edges split where it shares only part of one — as one surface with
/// them under the first one's name; or, with [`Joined::New`] or where it
/// touches none, a surface of its own called `id`.
pub fn put_sheet(
    topo: &Topo,
    out: &mut workpiece_boolean::Out<'_>,
    sheet: &Solid,
    id: &str,
    joined: Joined,
) -> anyhow::Result<()> {
    if joined == Joined::New {
        out.write_sheet(sheet, id);
        return Ok(());
    }
    // The curves it runs along, end to end, are its edges: not a curve
    // and an edge of it on top of each other.
    let mut sheet = sheet.clone();
    for body in taking_curves(topo, &mut sheet) {
        out.remove(topo, body);
    }
    let sheet = &sheet;
    let size_of = |s: &Solid| {
        let (lo, hi) = s.extent();
        (hi - lo).length()
    };
    let mut around: Vec<(BodyId, Solid)> = Vec::new();
    for (body, b) in topo.bodies().iter() {
        if b.kind != BodyKind::Sheet || topo.name_of(body).is_none() {
            continue;
        }
        let Ok(there) = workpiece_boolean::read_sheet(topo, body) else {
            continue;
        };
        let within = sewing_reach(size_of(&there).max(size_of(sheet)));
        if touching(sheet, &there, within) {
            around.push((body, there));
        }
    }
    if around.is_empty() {
        out.write_sheet(sheet, id);
        return Ok(());
    }
    let mut parts: Vec<Solid> = around.iter().map(|(_, s)| s.clone()).collect();
    parts.push(sheet.clone());
    let size = parts.iter().map(size_of).fold(0.0, f64::max);
    let (sewn, _) = workpiece_boolean::stitched_splitting(&parts, sewing_reach(size))
        .context("sewing the surface to those it runs along")?;
    let name = topo
        .name_of(around[0].0)
        .context("a surface without a name")?
        .to_owned();
    for (body, _) in &around {
        out.remove(topo, *body);
    }
    out.write_sheet(&sewn, &name);
    Ok(())
}
