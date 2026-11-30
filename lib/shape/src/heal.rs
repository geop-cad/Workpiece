//! Faces taken off a body, and the faces around them closed over where
//! they were — a hole or a pocket filled, a boss removed, a chamfer or a
//! round taken back to the edge it was cut from.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, ensure};
use workpiece_boolean::model::{Edge, Face, Use, Walk};
use workpiece_boolean::{Op, Solid, combine, measure};
use workpiece_core::math::Point2;

/// `solid` without its faces `faces`: where they met the faces that
/// stay, those are closed over — each rim of what is deleted has to lie
/// in one face (a hole's mouth in a plate's top, a boss's foot on it).
/// What the deleted faces and those covers enclose is filled in, if it
/// was a hollow of the body, or taken off, if it stood out of it.
///
/// Where a rim runs on from one face into the next (a chamfer between
/// two sides, a round about a rim, a notch through a side), the faces
/// beside what is deleted are run on until they meet.
pub fn faces_deleted(solid: &Solid, faces: &[usize]) -> anyhow::Result<Solid> {
    ensure!(!faces.is_empty(), "pick the faces to delete");
    let gone: BTreeSet<usize> = faces.iter().copied().collect();
    ensure!(
        gone.len() < solid.faces.len(),
        "a body is more than the faces deleted"
    );
    let covered = covered_over(solid, &gone);
    if covered.is_ok() {
        return covered;
    }
    run_on_to_meet(solid, &gone)
}

/// `solid` without its faces `gone`, the faces beside them run on until
/// they meet over where those were. What is put there (or taken off) is
/// what is within some distance of the deleted faces — outside the body
/// or inside it — and not past a face that is run on; the distance is
/// the least for which nothing but the faces run on bounds it. Where no
/// distance does, a face beside them on a surface that closes on itself
/// (a cylinder, a cone, a ball, a torus) is taken as all of its surface
/// instead, and the distances are tried again.
fn run_on_to_meet(solid: &Solid, gone: &BTreeSet<usize>) -> anyhow::Result<Solid> {
    use crate::thick::{opening, run_on, slab};
    // The faces beside what is deleted, each with its edges there.
    let mut beside: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut theirs: BTreeSet<usize> = BTreeSet::new();
    for &f in gone {
        for step in solid.faces[f].loops.iter().flatten() {
            if let Walk::Edge { edge, .. } = step.walk {
                theirs.insert(edge);
            }
        }
    }
    let mut size = 0.0_f64;
    let mut corners: Vec<workpiece_core::math::Point3> = Vec::new();
    for &e in &theirs {
        let edge = &solid.edges[e];
        for k in 0..=8 {
            let t = edge.range.0 + (edge.range.1 - edge.range.0) * f64::from(k) / 8.0;
            corners.push(edge.curve.point_at(t));
        }
    }
    for a in &corners {
        for b in &corners {
            size = size.max(a.distance(*b));
        }
    }
    ensure!(size > 0.0, "what is deleted has no size");
    for (f, face) in solid.faces.iter().enumerate() {
        if gone.contains(&f) {
            continue;
        }
        for step in face.loops.iter().flatten() {
            if let Walk::Edge { edge, .. } = step.walk
                && theirs.contains(&edge)
            {
                let edges = beside.entry(f).or_default();
                if !edges.contains(&edge) {
                    edges.push(edge);
                }
            }
        }
    }
    ensure!(
        !beside.is_empty(),
        "no face is beside what is deleted to close it over"
    );
    // Outside edges about it first say that the body grows over it.
    let rims = beside.values().flatten();
    let (mut outside, mut inside) = (0, 0);
    for &e in rims {
        match opening(solid, e) {
            Some(a) if a > std::f64::consts::PI => inside += 1,
            Some(_) => outside += 1,
            None => {}
        }
    }
    let before = measure(solid).volume;
    let attempt = |grow: bool, reach: f64, whole: bool| -> anyhow::Result<Option<Solid>> {
        let way = if grow { 1.0 } else { -1.0 };
        let mut plug = Solid::default();
        for &f in gone {
            // (As far as it can be moved, if not that far: a round
            // boss's side no further than to its middle.)
            let mut by = reach;
            let part = loop {
                match slab(solid, f, way * by, &format!("heal/gone{f}")) {
                    Ok(part) => break part,
                    Err(e) if by < reach / 16.0 => return Err(e),
                    Err(_) => by /= 2.0,
                }
            };
            plug = combine(Op::Union, &plug, &part)?.solid;
        }
        // Places the deleted faces come to as they are moved off
        // themselves: a face beside them is in the way of that where
        // one of those is past it.
        let mut moved = Vec::new();
        for &f in gone {
            let face = &solid.faces[f];
            let inner = crate::surface::inside(solid, f);
            for step in face.loops.iter().flatten() {
                let (a, b) = solid.span(step);
                for k in 0..=8 {
                    let uv = step.pcurve.point_at(a + (b - a) * f64::from(k) / 8.0);
                    let n = crate::thick::normal(&face.surface, uv);
                    let out = if face.outward { n } else { -n };
                    let from = face.surface.point_at(uv.x, uv.y);
                    for share in [0.5, 0.999] {
                        moved.push(from + out * (way * reach * share));
                        if let Some(inner) = inner {
                            moved.push(inner + (from - inner) * 0.5 + out * (way * reach * share));
                        }
                    }
                }
            }
        }
        let near = solid.tolerance().max(size * 1e-9);
        let mut run: Vec<std::sync::Arc<workpiece_core::world::topo::NurbsSurface>> = Vec::new();
        for (&f, edges) in &beside {
            workpiece_core::cancel::checkpoint();
            // (As thick as it can be, if not that: a bore no further
            // than to its middle.)
            let past_of = |wider: &Solid| -> anyhow::Result<Solid> {
                let mut thick = reach * 1.25;
                loop {
                    match slab(wider, 0, way * thick, &format!("heal/beside{f}")) {
                        Ok(past) => return Ok(past),
                        Err(e) if thick < reach / 16.0 => return Err(e),
                        Err(_) => thick /= 2.0,
                    }
                }
            };
            let mut pieces = Vec::new();
            if whole && closes(&solid.faces[f].surface) {
                // All of its surface, run on past its rims where it has
                // them (a cone's ends): what is left of a cone's side
                // beside a flat on it does not run on to close by its
                // edges, which bend too tightly to be moved so far.
                let mut wider = crate::surface::whole(&solid.faces[f].surface, "heal/whole")?;
                for face in &mut wider.faces {
                    face.outward = solid.faces[f].outward;
                }
                let mut walked = vec![0; wider.edges.len()];
                for step in wider.faces.iter().flat_map(|x| x.loops.iter().flatten()) {
                    if let Walk::Edge { edge, .. } = step.walk {
                        walked[edge] += 1;
                    }
                }
                let rims: Vec<(usize, f64)> = (0..wider.edges.len())
                    .filter(|&e| walked[e] == 1)
                    .map(|e| (e, reach * 3.0))
                    .collect();
                if !rims.is_empty()
                    && let Ok(on) = run_on(&wider, 0, &rims)
                {
                    wider = on;
                }
                let past = past_of(&wider)?;
                pieces.push((wider, past));
            } else {
                // Run on across all its edges there at once, around the
                // corners between them (where a round's pieces meet a
                // ball's); or, if that is not made, across each alone.
                let all: Vec<(usize, f64)> = edges.iter().map(|&e| (e, reach * 3.0)).collect();
                let together = (edges.len() > 1)
                    .then(|| {
                        let wider = run_on(solid, f, &all).ok()?;
                        let past = past_of(&wider).ok()?;
                        Some((wider, past))
                    })
                    .flatten();
                match together {
                    Some(both) => pieces.push(both),
                    None => {
                        for &e in edges {
                            let wider = run_on(solid, f, &[(e, reach * 3.0)])?;
                            let past = past_of(&wider)?;
                            pieces.push((wider, past));
                        }
                    }
                }
            }
            for (wider, past) in pieces {
                run.push(wider.faces[0].surface.clone());
                let placer = workpiece_boolean::Placer::new(&past);
                let within = |p: &workpiece_core::math::Point3| {
                    placer.side(*p, near) == Some(workpiece_boolean::Side::In)
                };
                if !moved.iter().any(within) {
                    continue;
                }
                plug = combine(Op::Cut, &plug, &past)?.solid;
            }
            if plug.is_empty() {
                return Ok(None);
            }
        }
        let op = if grow { Op::Union } else { Op::Cut };
        let mut made = combine(op, solid, &plug)?.solid;
        // Nothing of what it was built of may show, but the faces run
        // on (and what lies in a face of the body); nor a face that
        // was to go.
        let of = |n: &str| -> Option<String> {
            let f = n.strip_prefix("heal/beside")?.strip_suffix("/near")?;
            solid.faces[f.parse::<usize>().ok()?].name.clone()
        };
        let own = |n: &String| !n.starts_with("heal/");
        // (A wall of what was put there that lies in a face run on
        // is as good as that: all along its edges, and in its middle —
        // a flat across a ball is bounded by the ball, and is not it.)
        let lies_in = |made: &Solid, k: usize| {
            let f = &made.faces[k];
            let mut points: Vec<workpiece_core::math::Point3> = Vec::new();
            for step in f.loops.iter().flatten() {
                let (a, b) = made.span(step);
                for k in 0..=4 {
                    let uv = step.pcurve.point_at(a + (b - a) * f64::from(k) / 4.0);
                    points.push(f.surface.point_at(uv.x, uv.y));
                }
            }
            points.extend(crate::surface::inside(made, k));
            run.iter().any(|surface| {
                let ((u0, u1), (v0, v1)) = surface.domain();
                points.iter().all(|&p| {
                    (0..9).any(|g| {
                        let guess = Point2::new(
                            u0 + (u1 - u0) * (0.5 + f64::from(g % 3)) / 3.0,
                            v0 + (v1 - v0) * (0.5 + f64::from(g / 3)) / 3.0,
                        );
                        workpiece_boolean::geometry::foot(surface, p, guess).1 <= near * 16.0
                    })
                })
            })
        };
        let stray = |made: &Solid, k: usize| {
            let f = &made.faces[k];
            let mut names = f.name.iter().chain(&f.also);
            f.name.is_some() && names.all(|n| !own(n) && !n.ends_with("/near")) && !lies_in(made, k)
        };
        // (By a name only a face that was to go had: one a face that
        // stays has too — two blends' faces called alike — tells
        // nothing.)
        let went = |f: &Face| {
            let mut names = f.name.iter().chain(&f.also);
            names.any(|n| {
                let called = |g: &usize| solid.faces[*g].name.as_ref() == Some(n);
                gone.iter().any(called)
                    && !(0..solid.faces.len()).any(|g| !gone.contains(&g) && called(&g))
            })
        };
        if made.is_empty()
            || (0..made.faces.len()).any(|k| stray(&made, k) || went(&made.faces[k]))
            || (measure(&made).volume > before) != grow
        {
            return Ok(None);
        }
        for face in &mut made.faces {
            let names: Vec<String> = face.name.iter().chain(&face.also).cloned().collect();
            let mut kept: Vec<String> = names.iter().filter(|n| own(n)).cloned().collect();
            for n in names.iter().filter_map(|n| of(n)) {
                if !kept.contains(&n) {
                    kept.push(n);
                }
            }
            if face.name.is_some() {
                face.also = kept.split_off(1.min(kept.len()));
                face.name = kept.pop();
            }
        }
        Ok(Some(made))
    };
    let mut why = None;
    for grow in if inside > outside {
        [false, true]
    } else {
        [true, false]
    } {
        for (k, whole) in (-6..=1)
            .map(|k| (k, false))
            .chain((-6..=1).map(|k| (k, true)))
        {
            match attempt(grow, size * 2.0_f64.powi(k), whole) {
                Ok(Some(made)) => return Ok(made),
                Ok(None) => {}
                Err(e) => why = why.or(Some(e)),
            }
        }
    }
    Err(why
        .unwrap_or_else(|| anyhow::anyhow!("the faces around it do not meet"))
        .context("the faces around what is deleted could not be run on to close it over"))
}

/// Whether `surface` closes on itself one way or the other (a
/// cylinder's or a cone's around, a ball's, a torus's).
fn closes(surface: &workpiece_core::world::topo::NurbsSurface) -> bool {
    let ((u0, u1), (v0, v1)) = surface.domain();
    let points = surface.control_points();
    let size = points
        .iter()
        .map(|p| p.distance(points[0]))
        .fold(0.0, f64::max);
    [false, true].into_iter().any(|v| {
        [0.2, 0.5, 0.7].into_iter().all(|k| {
            let (a, b) = if v {
                let u = u0 + (u1 - u0) * k;
                (surface.point_at(u, v0), surface.point_at(u, v1))
            } else {
                let w = v0 + (v1 - v0) * k;
                (surface.point_at(u0, w), surface.point_at(u1, w))
            };
            a.distance(b) <= size * 1e-9
        })
    })
}

/// As [`faces_deleted`], where each rim of what is deleted lies in one
/// face: closed over in that face, as it is.
fn covered_over(solid: &Solid, gone: &BTreeSet<usize>) -> anyhow::Result<Solid> {
    let gone = gone.clone();
    // Which faces walk each edge.
    let mut beside: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); solid.edges.len()];
    for (f, face) in solid.faces.iter().enumerate() {
        for step in face.loops.iter().flatten() {
            if let Walk::Edge { edge, .. } = step.walk {
                beside[edge].insert(f);
            }
        }
    }
    let rim = |edge: usize| {
        let of = &beside[edge];
        of.iter().any(|f| gone.contains(f)) && of.iter().any(|f| !gone.contains(f))
    };
    // The plug: the deleted faces, as they are.
    let mut plug = Solid::default();
    let mut vertices: BTreeMap<usize, usize> = BTreeMap::new();
    let mut edges: BTreeMap<usize, usize> = BTreeMap::new();
    let mut taken = |plug: &mut Solid, step: &Use| -> Use {
        let mut vertex = |plug: &mut Solid, v: usize| {
            *vertices.entry(v).or_insert_with(|| {
                plug.vertices.push(solid.vertices[v].clone());
                plug.vertices.len() - 1
            })
        };
        let walk = match step.walk {
            Walk::Edge { edge, reversed } => {
                let e = &solid.edges[edge];
                let ends = [vertex(plug, e.ends[0]), vertex(plug, e.ends[1])];
                let edge = *edges.entry(edge).or_insert_with(|| {
                    plug.edges.push(Edge { ends, ..e.clone() });
                    plug.edges.len() - 1
                });
                Walk::Edge { edge, reversed }
            }
            Walk::Pole { vertex: v, range } => Walk::Pole {
                vertex: vertex(plug, v),
                range,
            },
        };
        Use {
            walk,
            pcurve: step.pcurve.clone(),
        }
    };
    for &f in &gone {
        let face = &solid.faces[f];
        let loops = face
            .loops
            .iter()
            .map(|l| l.iter().map(|step| taken(&mut plug, step)).collect())
            .collect();
        plug.faces.push(Face {
            loops,
            smooth: Vec::new(),
            ..face.clone()
        });
    }
    // Its covers: of each face that stays, the loops that are all rim,
    // walked the other way. (A loop that is rim only in part — what is
    // deleted reaches the face's own edge — is not closed over yet.)
    let mut covered = 0;
    let rims = (0..solid.edges.len()).filter(|e| rim(*e)).count();
    for (g, face) in solid.faces.iter().enumerate() {
        if gone.contains(&g) {
            continue;
        }
        let mut around: Vec<(Vec<Use>, f64, Point2)> = Vec::new();
        for walk in &face.loops {
            let on_rim = |step: &Use| matches!(step.walk, Walk::Edge { edge, .. } if rim(edge));
            if !walk.iter().any(on_rim) {
                continue;
            }
            ensure!(
                walk.iter().all(on_rim),
                "what is deleted runs into the edge of {}: that is not closed over yet",
                face.name.as_deref().unwrap_or("a face")
            );
            let mut back = Vec::new();
            for step in walk.iter().rev() {
                let mut step = taken(&mut plug, step);
                if let Walk::Edge { reversed, .. } = &mut step.walk {
                    *reversed = !*reversed;
                }
                back.push(step);
                covered += 1;
            }
            // How it turns in (u, v), walked that way; and a place on it.
            let mut corners = Vec::new();
            for step in &back {
                let (a, b) = plug.span(step);
                for k in 0..16 {
                    corners.push(step.pcurve.point_at(a + (b - a) * f64::from(k) / 16.0));
                }
            }
            let area: f64 = (0..corners.len())
                .map(|k| corners[k].perp_dot(corners[(k + 1) % corners.len()]))
                .sum();
            around.push((back, area, corners[0]));
        }
        // Those that turn the cover's way are each a cover's outline;
        // the others are holes in the cover around them.
        let inside = |outline: &[Use], p: Point2| {
            let mut corners = Vec::new();
            for step in outline {
                let (a, b) = plug.span(step);
                for k in 0..16 {
                    corners.push(step.pcurve.point_at(a + (b - a) * f64::from(k) / 16.0));
                }
            }
            let mut within = false;
            for k in 0..corners.len() {
                let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
                if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
                {
                    within = !within;
                }
            }
            within
        };
        let mut covers: Vec<Vec<Vec<Use>>> = Vec::new();
        for (outline, _, _) in around.iter().filter(|a| a.1 > 0.0) {
            covers.push(vec![outline.clone()]);
        }
        for (hole, _, at) in around.iter().filter(|a| a.1 <= 0.0) {
            let cover = covers.iter_mut().find(|c| inside(&c[0], *at));
            let cover = cover.context(
                "what is deleted leaves an island of a face behind: that is not closed over yet",
            )?;
            cover.push(hole.clone());
        }
        for loops in covers {
            plug.faces.push(Face {
                surface: face.surface.clone(),
                // (Facing the body, if the plug stands on this face.)
                outward: !face.outward,
                loops,
                tolerance: face.tolerance,
                name: None,
                also: Vec::new(),
                smooth: Vec::new(),
            });
        }
    }
    ensure!(
        covered == rims,
        "what is deleted is not closed over by the faces around it"
    );
    // Standing out of the body, it is taken off; a hollow of it — its
    // faces then face into it — is filled in.
    if measure(&plug).volume > 0.0 {
        return Ok(combine(Op::Cut, solid, &plug)
            .context("taking the faces off")?
            .solid);
    }
    for face in &mut plug.faces {
        face.outward = !face.outward;
    }
    Ok(combine(Op::Union, solid, &plug)
        .context("filling in where the faces were")?
        .solid)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{PI, TAU};

    use workpiece_boolean::{Op, Solid, block, combine, measure};
    use workpiece_core::math::Point3;

    use super::faces_deleted;
    use crate::blend::{By, Section, Shape};

    fn round(size: f64) -> Shape {
        Shape::Fillet {
            by: By::Radius,
            size,
            until: None,
            section: Section::Circular,
            rho: 0.5,
            second: None,
        }
    }

    fn boxed(name: &str, from: [f64; 3], to: [f64; 3]) -> Solid {
        let size = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        block(
            name,
            Point3::from_array(from),
            [Point3::X, Point3::Y, Point3::Z],
            size,
        )
        .expect("a block")
    }

    /// The rod of `radius` about the upright line through (`x`, `y`),
    /// from `low` to `high`: its side one face turned all the way
    /// around (its seam towards +x), its ends flat.
    fn rod(x: f64, y: f64, low: f64, high: f64, radius: f64) -> Solid {
        use workpiece_core::world::topo::Curve3;
        let line = Curve3::line(
            Point3::new(x + radius, y, low),
            Point3::new(x + radius, y, high),
        )
        .expect("a line");
        let (origin, axis) = (Point3::new(x, y, 0.0), Point3::Z);
        let side = crate::surface::revolved(&line, (0.0, 1.0), origin, axis, (0.0, TAU), "rod")
            .expect("a side");
        let mut sheets = vec![side.clone()];
        for edge in side.edges.iter().filter(|e| e.ends[0] == e.ends[1]) {
            let rim = crate::fill::Side {
                curve: edge.curve.clone(),
                range: edge.range,
                across: None,
                name: None,
            };
            sheets.push(
                crate::fill::flat_over(&[rim], "end")
                    .expect("an end")
                    .expect("flat"),
            );
        }
        crate::knitted(&sheets, "rod").expect("a rod")
    }

    /// The edges of `solid` all along which `on` holds.
    fn edges_where(solid: &Solid, on: impl Fn(Point3) -> bool) -> Vec<usize> {
        (0..solid.edges.len())
            .filter(|&e| {
                let edge = &solid.edges[e];
                (0..=8).all(|k| {
                    let t = edge.range.0 + (edge.range.1 - edge.range.0) * f64::from(k) / 8.0;
                    on(edge.point(t))
                })
            })
            .collect()
    }

    /// The faces of `solid` all along whose edges `on` holds.
    fn faces_where(solid: &Solid, on: impl Fn(Point3) -> bool) -> Vec<usize> {
        (0..solid.faces.len())
            .filter(|&f| {
                solid.faces[f].loops.iter().flatten().all(|step| {
                    let (a, b) = solid.span(step);
                    (0..=8).all(|k| {
                        let uv = step.pcurve.point_at(a + (b - a) * f64::from(k) / 8.0);
                        on(solid.faces[f].surface.point_at(uv.x, uv.y))
                    })
                })
            })
            .collect()
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    fn assert_volume(solid: &Solid, volume: f64) {
        let got = measure(solid).volume;
        assert!((got / volume - 1.0).abs() < 1e-8, "{got} against {volume}");
    }

    /// The round on a hole's rim deleted: the top, its hole's rim a
    /// circle, runs on inwards (the circle alone, no seam out to it) and
    /// the bore up until they meet in the sharp rim.
    #[test]
    fn a_hole_s_rounded_rim_deleted_is_sharp_again() -> anyhow::Result<()> {
        let plate = boxed("plate", [0.0; 3], [20.0, 10.0, 10.0]);
        let drilled = combine(Op::Cut, &plate, &rod(10.0, 5.0, -1.0, 11.0, 2.0))?.solid;
        let axis = |p: Point3| libm::hypot(p.x - 10.0, p.y - 5.0);
        let rim = edges_where(&drilled, |p| near(p.z, 10.0) && near(axis(p), 2.0));
        let rounded = crate::blend_chains(&drilled, "round", &rim, &round(1.0), true)?;
        let fillet = faces_where(&rounded, |p| {
            near(libm::hypot(axis(p) - 3.0, p.z - 9.0), 1.0)
        });
        assert_eq!(fillet.len(), 1);
        assert_volume(&faces_deleted(&rounded, &fillet)?, 2000.0 - 40.0 * PI);
        Ok(())
    }

    /// A flat across a ball deleted: the ball closes over it. (The flat
    /// moved off itself is bounded by the ball all round, but is no part
    /// of it: what is put there may not stop at it.)
    #[test]
    fn a_flat_across_a_ball_deleted_closes_the_ball() -> anyhow::Result<()> {
        let ball = crate::blend::ball("ball", Point3::ZERO, 5.0)?;
        let cut = combine(
            Op::Cut,
            &ball,
            &boxed("top", [-6.0, -6.0, 3.0], [6.0, 6.0, 6.0]),
        )?;
        let flat = faces_where(&cut.solid, |p| near(p.z, 3.0));
        assert_volume(&faces_deleted(&cut.solid, &flat)?, 4.0 / 3.0 * PI * 125.0);
        Ok(())
    }

    /// The rounds of a cube's three edges at a corner, and the ball
    /// where they meet, deleted: each side runs on across both its
    /// edges at once, around the corner between them.
    #[test]
    fn rounds_meeting_at_a_corner_deleted_leave_it_sharp() -> anyhow::Result<()> {
        let cube = boxed("cube", [0.0; 3], [10.0; 3]);
        let corner = Point3::splat(10.0);
        let edges: Vec<usize> = (0..cube.edges.len())
            .filter(|&e| {
                let [a, b] = cube.edges[e].ends;
                cube.vertices[a].point.distance(corner) < 1e-6
                    || cube.vertices[b].point.distance(corner) < 1e-6
            })
            .collect();
        let rounded = crate::blend_chains(&cube, "round", &edges, &round(2.0), true)?;
        let rounds = faces_where(&rounded, |p| {
            p.to_array().iter().filter(|c| **c > 8.0 - 1e-6).count() >= 2
        });
        assert_eq!(rounds.len(), 4);
        assert_volume(&faces_deleted(&rounded, &rounds)?, 1000.0);
        Ok(())
    }

    /// A shaft with two flats along it, both deleted: each piece of its
    /// cylinder left between them runs on around, past where the
    /// cylinder's seam was (it is moved off the way they run on).
    #[test]
    fn both_flats_of_a_shaft_deleted_leave_it_round() -> anyhow::Result<()> {
        let shaft = rod(0.0, 0.0, 0.0, 20.0, 5.0);
        let right = boxed("right", [4.0, -6.0, -1.0], [6.0, 6.0, 21.0]);
        let left = boxed("left", [-6.0, -6.0, -1.0], [-4.0, 6.0, 21.0]);
        let milled = combine(Op::Cut, &combine(Op::Cut, &shaft, &right)?.solid, &left)?.solid;
        let flats = faces_where(&milled, |p| near(p.x.abs(), 4.0));
        assert_eq!(flats.len(), 2);
        assert_volume(&faces_deleted(&milled, &flats)?, PI * 25.0 * 20.0);
        Ok(())
    }

    /// An open keyway deleted: the shaft's cylinder is taken as all of
    /// its surface, its edges along the keyway too near together to be
    /// run on across one by one.
    #[test]
    fn an_open_keyway_deleted_leaves_the_shaft_whole() -> anyhow::Result<()> {
        let shaft = rod(0.0, 0.0, 0.0, 20.0, 5.0);
        let key = boxed("key", [-1.0, -6.0, 8.0], [1.0, -3.0, 21.0]);
        let keyed = combine(Op::Cut, &shaft, &key)?.solid;
        let keyway = faces_where(&keyed, |p| {
            p.z > 8.0 - 1e-6 && (near(p.y, -3.0) || near(p.x.abs(), 1.0) || near(p.z, 8.0))
        });
        assert_eq!(keyway.len(), 4);
        assert_volume(&faces_deleted(&keyed, &keyway)?, PI * 25.0 * 20.0);
        Ok(())
    }

    /// The chain of rounds about a rounded box's top deleted, the
    /// rounds of its upright edges kept: the two blends' faces are
    /// called alike, and a round kept is not taken for one deleted.
    #[test]
    fn a_chain_of_rounds_deleted_keeps_rounds_called_as_they_are() -> anyhow::Result<()> {
        let solid = boxed("box", [0.0; 3], [20.0, 12.0, 8.0]);
        let upright = edges_where(&solid, |p| {
            (near(p.x, 0.0) || near(p.x, 20.0)) && (near(p.y, 0.0) || near(p.y, 12.0))
        });
        let rounded = crate::blend_solid(&solid, "blend", &upright, &round(3.0), true)?;
        let rim = edges_where(&rounded, |p| near(p.z, 8.0));
        let chained = crate::blend_solid(&rounded, "blend", &rim, &round(1.0), true)?;
        let axes = [[3.0, 3.0], [17.0, 3.0], [17.0, 9.0], [3.0, 9.0]];
        let kept = faces_where(&chained, |p| {
            near(p.x, 0.0)
                || near(p.x, 20.0)
                || near(p.y, 0.0)
                || near(p.y, 12.0)
                || near(p.z, 0.0)
                || near(p.z, 8.0)
                || axes
                    .iter()
                    .any(|a| near(libm::hypot(p.x - a[0], p.y - a[1]), 3.0))
        });
        let chain: Vec<usize> = (0..chained.faces.len())
            .filter(|f| !kept.contains(f))
            .collect();
        assert_eq!(chain.len(), 8);
        assert_volume(
            &faces_deleted(&chained, &chain)?,
            20.0 * 12.0 * 8.0 - 4.0 * (9.0 - 9.0 * PI / 4.0) * 8.0,
        );
        Ok(())
    }

    /// A round groove turned into a shaft, deleted: what is put there is
    /// what is between the groove and the circle it is round about, the
    /// groove moved that far off itself. (How much the groove bends is
    /// told by differences, less nearly where its circle's pieces
    /// meet.)
    #[test]
    fn a_round_groove_deleted_fills_the_shaft_again() -> anyhow::Result<()> {
        use workpiece_core::world::topo::Curve3;
        let shaft = rod(0.0, 0.0, 0.0, 20.0, 5.0);
        // The circle of radius 1.5 about (5, 0, 10), across the shaft's
        // side, turned about its axis.
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let around = [
            (1.0, 0.0, 1.0),
            (1.0, 1.0, w),
            (0.0, 1.0, 1.0),
            (-1.0, 1.0, w),
            (-1.0, 0.0, 1.0),
            (-1.0, -1.0, w),
            (0.0, -1.0, 1.0),
            (1.0, -1.0, w),
            (1.0, 0.0, 1.0),
        ];
        let circle = Curve3::new(
            2,
            vec![
                0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0,
            ],
            around
                .iter()
                .map(|&(a, b, _)| Point3::new(5.0 + 1.5 * a, 0.0, 10.0 + 1.5 * b))
                .collect(),
            Some(around.iter().map(|&(_, _, w)| w).collect()),
        )?;
        let ring = crate::surface::revolved(
            &circle,
            (0.0, 1.0),
            Point3::ZERO,
            Point3::Z,
            (0.0, TAU),
            "ring",
        )?;
        let ring = crate::knitted(&[ring], "ring")?;
        let grooved = combine(Op::Cut, &shaft, &ring)?.solid;
        let groove = faces_where(&grooved, |p| {
            near(libm::hypot(libm::hypot(p.x, p.y) - 5.0, p.z - 10.0), 1.5)
        });
        assert!(!groove.is_empty());
        assert_volume(&faces_deleted(&grooved, &groove)?, PI * 25.0 * 20.0);
        Ok(())
    }
}
