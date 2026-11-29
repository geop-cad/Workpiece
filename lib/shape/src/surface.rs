//! Surfaces as sheets: faces copied off a body, edges
//! ruled, faces made whole, bounded, trimmed and rounded.

use anyhow::{Context, ensure};
use workpiece_boolean::Solid;
use workpiece_boolean::model::{Face, Use, Walk};

/// The faces `faces` of `solid` as a sheet of their own.
pub fn faces_of(solid: &Solid, faces: &[usize]) -> Solid {
    let mut out = Solid::default();
    let mut vertices = std::collections::BTreeMap::new();
    let mut edges = std::collections::BTreeMap::new();
    for &f in faces {
        let face = &solid.faces[f];
        let mut loops = Vec::new();
        for walk in &face.loops {
            let mut steps = Vec::new();
            for step in walk {
                let mut vertex = |out: &mut Solid, v: usize| {
                    *vertices.entry(v).or_insert_with(|| {
                        out.vertices.push(solid.vertices[v].clone());
                        out.vertices.len() - 1
                    })
                };
                let walk = match step.walk {
                    Walk::Edge { edge, reversed } => {
                        let e = &solid.edges[edge];
                        let ends = [vertex(&mut out, e.ends[0]), vertex(&mut out, e.ends[1])];
                        let edge = *edges.entry(edge).or_insert_with(|| {
                            out.edges
                                .push(workpiece_boolean::model::Edge { ends, ..e.clone() });
                            out.edges.len() - 1
                        });
                        Walk::Edge { edge, reversed }
                    }
                    Walk::Pole { vertex: v, range } => Walk::Pole {
                        vertex: vertex(&mut out, v),
                        range,
                    },
                };
                steps.push(Use {
                    walk,
                    pcurve: step.pcurve.clone(),
                });
            }
            loops.push(steps);
        }
        out.faces.push(Face {
            loops,
            smooth: Vec::new(),
            ..face.clone()
        });
    }
    out
}

/// The surface the piece of `curve` over `range` sweeps moved by `by`
/// without turning: one face, ruled from the curve to itself that far
/// on.
pub fn ruled(
    curve: &workpiece_core::world::topo::Curve3,
    range: (f64, f64),
    by: workpiece_core::math::Point3,
    id: &str,
) -> anyhow::Result<Solid> {
    use std::sync::Arc;
    use workpiece_boolean::model::{Edge, Vertex};
    use workpiece_core::math::Point2;
    use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface};
    ensure!(by.length() > 0.0 && by.is_finite(), "swept some way");
    let near = curve.trimmed(range.0, range.1)?;
    let far = Curve3::new(
        near.degree(),
        near.knots().to_vec(),
        near.control_points().iter().map(|p| *p + by).collect(),
        Some(near.weights().to_vec()),
    )?;
    let (mut points, mut weights) = (Vec::new(), Vec::new());
    for k in 0..near.control_points().len() {
        for c in [&near, &far] {
            points.push(c.control_points()[k]);
            weights.push(c.weights()[k]);
        }
    }
    let surface = NurbsSurface::new(
        near.degree(),
        1,
        near.knots().to_vec(),
        vec![0.0, 0.0, 1.0, 1.0],
        near.control_points().len(),
        2,
        points,
        Some(weights),
    )?;
    let (t0, t1) = range;
    let (a, b) = (near.point_at(t0), near.point_at(t1));
    let tolerance = by.length() * 1e-9;
    let closed = a.distance(b) <= tolerance;
    let mut out = Solid::default();
    let vertex = |out: &mut Solid, point| {
        out.vertices.push(Vertex {
            point,
            tolerance: tolerance * 4.0,
            name: None,
        });
        out.vertices.len() - 1
    };
    let (v0, w0) = (vertex(&mut out, a), vertex(&mut out, a + by));
    let (v1, w1) = if closed {
        (v0, w0)
    } else {
        (vertex(&mut out, b), vertex(&mut out, b + by))
    };
    let edge = |out: &mut Solid, curve: Curve3, range, ends, name: &str| {
        out.edges.push(Edge {
            curve: Arc::new(curve),
            range,
            ends,
            tolerance,
            name: Some(format!("{id}/{name}")),
            also: Vec::new(),
        });
        out.edges.len() - 1
    };
    let along = edge(&mut out, near, range, [v0, v1], "near");
    let beyond = edge(&mut out, far, range, [w0, w1], "far");
    let first = edge(
        &mut out,
        Curve3::line(a, a + by)?,
        (0.0, 1.0),
        [v0, w0],
        "start",
    );
    let last = if closed {
        first
    } else {
        edge(
            &mut out,
            Curve3::line(b, b + by)?,
            (0.0, 1.0),
            [v1, w1],
            "end",
        )
    };
    let line =
        |from: (f64, f64), to: (f64, f64), range: (f64, f64)| -> anyhow::Result<Arc<Curve2>> {
            Ok(Arc::new(Curve2::new(
                1,
                vec![range.0, range.0, range.1, range.1],
                vec![Point2::new(from.0, from.1), Point2::new(to.0, to.1)],
                None,
            )?))
        };
    let step = |edge, reversed, pcurve| Use {
        walk: Walk::Edge { edge, reversed },
        pcurve,
    };
    let walk = vec![
        step(along, false, line((t0, 0.0), (t1, 0.0), range)?),
        step(last, false, line((t1, 0.0), (t1, 1.0), (0.0, 1.0))?),
        step(beyond, true, line((t0, 1.0), (t1, 1.0), range)?),
        step(first, true, line((t0, 0.0), (t0, 1.0), (0.0, 1.0))?),
    ];
    out.faces.push(Face {
        surface: Arc::new(surface),
        outward: true,
        loops: vec![walk],
        tolerance,
        name: Some(format!("{id}/face")),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    Ok(out)
}

/// The surface the piece of `curve` over `range` sweeps turned about the
/// axis through `origin` along `axis`, from the angle `start` (where the
/// curve is turned to first) on through `angle` (2π: all the way
/// around), right-handed about the axis: one face, u along the curve,
/// v around. An end of the curve on the axis is a pole of it.
pub fn revolved(
    curve: &workpiece_core::world::topo::Curve3,
    range: (f64, f64),
    origin: workpiece_core::math::Point3,
    axis: workpiece_core::math::Point3,
    (start, angle): (f64, f64),
    id: &str,
) -> anyhow::Result<Solid> {
    use std::sync::Arc;
    use workpiece_boolean::model::{Edge, Vertex};
    use workpiece_core::math::{Point2, Point3};
    use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface};
    let tau = std::f64::consts::TAU;
    ensure!(
        angle > 1e-9 && angle.is_finite(),
        "there is no angle to revolve through"
    );
    let axis = axis.try_normalize().context("an axis has a direction")?;
    let angle = angle.min(tau);
    let full = angle >= tau - 1e-9;
    let foot = |p: Point3| origin + axis * (p - origin).dot(axis);
    let turned = |p: Point3, a: f64| {
        let f = foot(p);
        let x = p - f;
        f + x * libm::cos(a) + axis.cross(x) * libm::sin(a)
    };
    let piece = curve.trimmed(range.0, range.1)?;
    let near = Curve3::new(
        piece.degree(),
        piece.knots().to_vec(),
        piece
            .control_points()
            .iter()
            .map(|p| turned(*p, start))
            .collect(),
        Some(piece.weights().to_vec()),
    )?;
    let (circle, knots) = crate::arcs::arc_form(angle);
    let (mut points, mut weights) = (Vec::new(), Vec::new());
    for (&p, &w) in near.control_points().iter().zip(near.weights()) {
        let f = foot(p);
        let (x, y) = (p - f, axis.cross(p - f));
        for (c, cw) in &circle {
            points.push(f + x * c.x + y * c.y);
            weights.push(w * cw);
        }
    }
    let surface = NurbsSurface::new(
        near.degree(),
        2,
        near.knots().to_vec(),
        knots,
        near.control_points().len(),
        circle.len(),
        points,
        Some(weights),
    )?;
    let (t0, t1) = range;
    let (a, b) = (near.point_at(t0), near.point_at(t1));
    let size = near
        .control_points()
        .iter()
        .map(|p| p.distance(foot(*p)))
        .fold(a.distance(b), f64::max);
    ensure!(size > 0.0, "the curve lies on the axis");
    let tolerance = size * 1e-9;
    let closed = a.distance(b) <= tolerance;
    let pole = |p: Point3| p.distance(foot(p)) <= tolerance * 16.0;
    let mut out = Solid::default();
    let vertex = |out: &mut Solid, point| {
        out.vertices.push(Vertex {
            point,
            tolerance: tolerance * 4.0,
            name: None,
        });
        out.vertices.len() - 1
    };
    // Each end where it starts and where it is turned to.
    let ends = |out: &mut Solid, p: Point3| {
        let first = vertex(out, p);
        let last = if full || pole(p) {
            first
        } else {
            vertex(out, turned(p, angle))
        };
        (first, last)
    };
    let (a0, a1) = ends(&mut out, a);
    let (b0, b1) = if closed { (a0, a1) } else { ends(&mut out, b) };
    let edge = |out: &mut Solid, curve: Curve3, range, ends, name: &str| {
        out.edges.push(Edge {
            curve: Arc::new(curve),
            range,
            ends,
            tolerance,
            name: Some(format!("{id}/{name}")),
            also: Vec::new(),
        });
        out.edges.len() - 1
    };
    let far = Curve3::new(
        near.degree(),
        near.knots().to_vec(),
        near.control_points()
            .iter()
            .map(|p| turned(*p, angle))
            .collect(),
        Some(near.weights().to_vec()),
    )?;
    let along = edge(&mut out, near, range, [a0, b0], "start");
    let beyond = if full {
        along
    } else {
        edge(&mut out, far, range, [a1, b1], "end")
    };
    // The rings the ends sweep (none for an end on the axis).
    let ring = |out: &mut Solid, p: Point3, ends: [usize; 2], name: &str| {
        let f = foot(p);
        let curve = crate::arcs::ellipse(f, p - f, axis.cross(p - f), angle);
        edge(out, curve, (0.0, 1.0), ends, name)
    };
    let ring_a = (!pole(a)).then(|| ring(&mut out, a, [a0, a1], "ring/start"));
    let ring_b = if closed {
        ring_a
    } else {
        (!pole(b)).then(|| ring(&mut out, b, [b0, b1], "ring/end"))
    };
    let line =
        |from: (f64, f64), to: (f64, f64), range: (f64, f64)| -> anyhow::Result<Arc<Curve2>> {
            Ok(Arc::new(Curve2::new(
                1,
                vec![range.0, range.0, range.1, range.1],
                vec![Point2::new(from.0, from.1), Point2::new(to.0, to.1)],
                None,
            )?))
        };
    let step = |edge, reversed, pcurve| Use {
        walk: Walk::Edge { edge, reversed },
        pcurve,
    };
    // (An edge's (u, v) curve runs as the edge does, whichever way it is
    // walked; a pole's, as it is walked.)
    let side = |ring: Option<usize>, at: usize, t: f64, up: bool| -> anyhow::Result<Use> {
        Ok(match ring {
            Some(ring) => step(ring, !up, line((t, 0.0), (t, 1.0), (0.0, 1.0))?),
            None => {
                let (from, to) = if up { (0.0, 1.0) } else { (1.0, 0.0) };
                Use {
                    walk: Walk::Pole {
                        vertex: at,
                        range: (0.0, 1.0),
                    },
                    pcurve: line((t, from), (t, to), (0.0, 1.0))?,
                }
            }
        })
    };
    let walk = vec![
        step(along, false, line((t0, 0.0), (t1, 0.0), range)?),
        side(ring_b, b0, t1, true)?,
        step(beyond, true, line((t0, 1.0), (t1, 1.0), range)?),
        side(ring_a, a0, t0, false)?,
    ];
    out.faces.push(Face {
        surface: Arc::new(surface),
        outward: true,
        loops: vec![walk],
        tolerance,
        name: Some(format!("{id}/face")),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    Ok(out)
}

/// All of `surface` as one face, bounded by its four sides: each an
/// edge of its own, or none where the side is one point (a pole: a
/// sphere's, a cone's apex), or one edge with the side across from it
/// where the two are the same curve (a seam: where a sphere or a
/// cylinder closes on itself), walked both ways. A surface closed all
/// round (a sphere, a torus) is a closed sheet: a solid as it is.
pub fn whole(
    surface: &std::sync::Arc<workpiece_core::world::topo::NurbsSurface>,
    id: &str,
) -> anyhow::Result<Solid> {
    use std::sync::Arc;
    use workpiece_boolean::model::{Edge, Vertex};
    use workpiece_core::math::{Point2, Point3};
    use workpiece_core::world::topo::{Curve2, Curve3};
    let (p, q) = surface.degrees();
    let (nu, nv) = surface.counts();
    let (ku, kv) = surface.knots();
    let ((u0, u1), (v0, v1)) = surface.domain();
    let at = |i: usize, j: usize| {
        (
            surface.control_points()[i * nv + j],
            surface.weights()[i * nv + j],
        )
    };
    // Its sides, walked around it with the face on the left: along u
    // at the first v (south), along v at the last u (east), back along
    // u at the last v (north) and back along v at the first u (west).
    // Each as its curve, which runs up its parameter, the corners it
    // runs between, and its ends in (u, v).
    let along_u = |j: usize| -> anyhow::Result<Curve3> {
        let (points, weights): (Vec<_>, Vec<_>) = (0..nu).map(|i| at(i, j)).unzip();
        Ok(Curve3::new(p, ku.to_vec(), points, Some(weights))?)
    };
    let along_v = |i: usize| -> anyhow::Result<Curve3> {
        let (points, weights): (Vec<_>, Vec<_>) = (0..nv).map(|j| at(i, j)).unzip();
        Ok(Curve3::new(q, kv.to_vec(), points, Some(weights))?)
    };
    let sides = [
        (
            along_u(0)?,
            (u0, u1),
            [0, 1],
            [(u0, v0), (u1, v0)],
            false,
            "south",
        ),
        (
            along_v(nu - 1)?,
            (v0, v1),
            [1, 2],
            [(u1, v0), (u1, v1)],
            false,
            "east",
        ),
        (
            along_u(nv - 1)?,
            (u0, u1),
            [3, 2],
            [(u0, v1), (u1, v1)],
            true,
            "north",
        ),
        (
            along_v(0)?,
            (v0, v1),
            [0, 3],
            [(u0, v0), (u0, v1)],
            true,
            "west",
        ),
    ];
    let corners = [
        surface.point_at(u0, v0),
        surface.point_at(u1, v0),
        surface.point_at(u1, v1),
        surface.point_at(u0, v1),
    ];
    // How big it is: across the farthest of places spread over it.
    let spread: Vec<Point3> = (0..=4)
        .flat_map(|i| (0..=4).map(move |j| (i, j)))
        .map(|(i, j)| {
            let f = |k: i32, a: f64, b: f64| a + (b - a) * f64::from(k) / 4.0;
            surface.point_at(f(i, u0, u1), f(j, v0, v1))
        })
        .collect();
    let size = spread
        .iter()
        .flat_map(|a| spread.iter().map(move |b| a.distance(*b)))
        .fold(0.0, f64::max);
    ensure!(size > 0.0, "the surface is one point");
    let tolerance = size * 1e-9;
    // Places along a side, from its start.
    let on = |k: usize| {
        let (curve, (a, b), ..) = &sides[k];
        (0..=16)
            .map(|n| curve.point_at(a + (b - a) * f64::from(n) / 16.0))
            .collect::<Vec<_>>()
    };
    let same = |a: &[Point3], b: &[Point3]| {
        a.iter()
            .zip(b)
            .all(|(x, y)| x.distance(*y) <= tolerance * 16.0)
    };
    let pole = |k: usize| {
        let places = on(k);
        places
            .iter()
            .all(|x| x.distance(places[0]) <= tolerance * 16.0)
    };
    let poles: [bool; 4] = std::array::from_fn(pole);
    // A seam: two sides across from each other, the same all along,
    // and not one point.
    let seam_u = !poles[1] && same(&on(1), &on(3));
    let seam_v = !poles[0] && same(&on(0), &on(2));
    // The corners as vertices, those at one place one vertex.
    let mut out = Solid::default();
    let mut vertex = [0; 4];
    for (k, point) in corners.into_iter().enumerate() {
        let known = (0..k).find(|&m| corners[m].distance(point) <= tolerance * 16.0);
        vertex[k] = match known {
            Some(m) => vertex[m],
            None => {
                out.vertices.push(Vertex {
                    point,
                    tolerance: tolerance * 4.0,
                    name: None,
                });
                out.vertices.len() - 1
            }
        };
    }
    // The edges: one for each side that is not a pole, but one for both
    // sides of a seam (the east's, or the south's).
    let mut edge_of = [None; 4];
    for (k, (curve, range, ends, _, _, name)) in sides.iter().enumerate() {
        if poles[k] || (k == 3 && seam_u) || (k == 2 && seam_v) {
            continue;
        }
        out.edges.push(Edge {
            curve: Arc::new(curve.clone()),
            range: *range,
            ends: ends.map(|c| vertex[c]),
            tolerance,
            name: Some(format!("{id}/{name}")),
            also: Vec::new(),
        });
        edge_of[k] = Some(out.edges.len() - 1);
    }
    if seam_u {
        edge_of[3] = edge_of[1];
    }
    if seam_v {
        edge_of[2] = edge_of[0];
    }
    let line =
        |from: (f64, f64), to: (f64, f64), range: (f64, f64)| -> anyhow::Result<Arc<Curve2>> {
            Ok(Arc::new(Curve2::new(
                1,
                vec![range.0, range.0, range.1, range.1],
                vec![Point2::new(from.0, from.1), Point2::new(to.0, to.1)],
                None,
            )?))
        };
    let mut walk = Vec::new();
    for (k, (_, range, ends, [from, to], reversed, _)) in sides.iter().enumerate() {
        match edge_of[k] {
            Some(edge) => walk.push(Use {
                walk: Walk::Edge {
                    edge,
                    reversed: *reversed,
                },
                pcurve: line(*from, *to, *range)?,
            }),
            None => {
                // (Walked the way the loop goes: from the side's end,
                // where it is walked back.)
                let (a, b) = if *reversed {
                    (*to, *from)
                } else {
                    (*from, *to)
                };
                let pcurve = Curve2::line(Point2::new(a.0, a.1), Point2::new(b.0, b.1))?;
                walk.push(Use {
                    walk: Walk::Pole {
                        vertex: vertex[ends[0]],
                        range: pcurve.domain(),
                    },
                    pcurve: Arc::new(pcurve),
                });
            }
        }
    }
    out.faces.push(Face {
        surface: surface.clone(),
        outward: true,
        loops: vec![walk],
        tolerance,
        name: Some(format!("{id}/face")),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    Ok(out)
}

/// The faces of `sheets` sewn into one solid, named `id`: where their
/// edges lie on each other (to a millionth of their size) they become
/// one, and the faces face out of what they enclose. Refused where an
/// edge is left free: the faces do not close around a solid.
pub fn knitted(sheets: &[Solid], id: &str) -> anyhow::Result<Solid> {
    let size = sheets
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| {
            let (lo, hi) = s.extent();
            hi - lo
        })
        .fold(0.0, |most: f64, d| most.max(d.length()));
    ensure!(size > 0.0, "there are no faces to sew");
    let (mut solid, closed) = workpiece_boolean::stitched(sheets, size * 1e-6)?;
    ensure!(
        closed,
        "the faces do not close around a solid: some of their edges meet no other face"
    );
    for (k, face) in solid.faces.iter_mut().enumerate() {
        if face.name.is_none() {
            face.name = Some(format!("{id}/f{k}"));
        }
    }
    Ok(solid)
}

/// The surface between four curves that meet end to end around it
/// (each given with the piece of it that counts): every point of it
/// blended from the four, so that it runs along each of them. One face.
pub fn between(
    sides: &[(
        std::sync::Arc<workpiece_core::world::topo::Curve3>,
        (f64, f64),
    ); 4],
    id: &str,
) -> anyhow::Result<Solid> {
    use workpiece_core::math::Point3;
    use workpiece_core::world::topo::NurbsSurface;
    let end = |k: usize, last: bool| {
        let (curve, range) = &sides[k];
        curve.point_at(if last { range.1 } else { range.0 })
    };
    let size = (0..4)
        .map(|k| end(k, false).distance(end(k, true)))
        .fold(0.0, f64::max);
    ensure!(size > 0.0, "the edges have some length");
    let near = size * 1e-6;
    // Around: each from where the one before ends (turned around, if it
    // runs the other way).
    let mut around: Vec<(usize, bool)> = vec![(0, false)];
    let mut at = end(0, true);
    let mut left = vec![1, 2, 3];
    while !left.is_empty() {
        let next = left
            .iter()
            .position(|&k| end(k, false).distance(at) <= near || end(k, true).distance(at) <= near);
        let next = next.context("the four edges do not meet end to end around one face")?;
        let k = left.remove(next);
        let flipped = end(k, false).distance(at) > near;
        at = end(k, !flipped);
        around.push((k, flipped));
    }
    ensure!(
        at.distance(end(0, false)) <= near,
        "the four edges do not close around one face"
    );
    // Along each, from 0 to 1 the way it is walked.
    let on = |n: usize, t: f64| {
        let (k, flipped) = around[n];
        let (curve, (a, b)) = &sides[k];
        let t = if flipped { 1.0 - t } else { t };
        curve.point_at(a + (b - a) * t)
    };
    // South and north run along u, west and east along v.
    let south = |u: f64| on(0, u);
    let east = |v: f64| on(1, v);
    let north = |u: f64| on(2, 1.0 - u);
    let west = |v: f64| on(3, 1.0 - v);
    let corners = [south(0.0), south(1.0), north(1.0), north(0.0)];
    let blend = |u: f64, v: f64| -> Point3 {
        let ruled_v = south(u) * (1.0 - v) + north(u) * v;
        let ruled_u = west(v) * (1.0 - u) + east(v) * u;
        let flat = corners[0] * ((1.0 - u) * (1.0 - v))
            + corners[1] * (u * (1.0 - v))
            + corners[2] * (u * v)
            + corners[3] * ((1.0 - u) * v);
        ruled_v + ruled_u - flat
    };
    // As a bicubic surface as close to that as anything here.
    let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    let start: Vec<Point3> = (0..4)
        .flat_map(|i| (0..4).map(move |j| (i, j)))
        .map(|(i, j)| blend(i as f64 / 3.0, j as f64 / 3.0))
        .collect();
    let like = NurbsSurface::new(3, 3, knots.clone(), knots, 4, 4, start, None)?;
    let surface = crate::thick::refit(&like, &blend, size * 1e-8)?;
    whole(&std::sync::Arc::new(surface), id)
}

/// What of `sheet` is behind the plane through `origin` (`normal`
/// pointing to its front): its faces cut where the plane crosses them.
/// Nothing, for a sheet all in front.
pub fn trimmed(
    sheet: &Solid,
    origin: workpiece_core::math::Point3,
    normal: workpiece_core::math::Point3,
) -> anyhow::Result<Solid> {
    let (lo, hi) = sheet.extent();
    let reach = (hi - lo).length();
    ensure!(reach > 0.0, "the surface has some size");
    // The sheet as a thin solid, cut as solids are; of what is left,
    // the faces in the sheet's own surfaces.
    let all: Vec<usize> = (0..sheet.faces.len()).collect();
    let thin = crate::thick::thicken(sheet, &all, reach * 1e-3, false, true)?;
    let far = reach * 2.0 + lo.distance(origin) + hi.distance(origin);
    let x = normal.any_orthonormal_vector();
    let y = normal.cross(x);
    let corner = origin - (x + y + normal) * far;
    let behind =
        workpiece_boolean::block("trim", corner, [x, y, normal], [far * 2.0, far * 2.0, far])?;
    let cut = workpiece_boolean::combine(workpiece_boolean::Op::Intersect, &thin, &behind)?.solid;
    // (Which of the sheet's faces a face left is a piece of: by the
    // name it came with, which stays with it through the cut.)
    let kept: Vec<usize> = (0..cut.faces.len())
        .filter(|&f| tag_of(&cut.faces[f]).is_some())
        .collect();
    let mut out = faces_of(&cut, &kept);
    for face in &mut out.faces {
        if let Some(was) = tag_of(face).map(|k| &sheet.faces[k]) {
            face.outward = was.outward;
            face.name = was.name.clone();
            face.also = was.also.clone();
        }
    }
    Ok(out)
}

/// Which face of the sheet that was thickened `face` is a piece of, if
/// it is one: told by its name, which says so (`thick/s0/f3/near`, the
/// sheet's fourth face itself) and stays with it through what is done
/// to the solid — cut, rounded, made one with another in its plane.
pub(crate) fn tag_of(face: &Face) -> Option<usize> {
    let names = face.name.iter().chain(&face.also);
    let mut places = names.filter_map(|name| {
        let whole = name.split('#').next()?;
        let of = whole.strip_prefix("thick/s")?.strip_suffix("/near")?;
        of.split_once("/f")?.1.parse().ok()
    });
    places.next()
}

/// A point of face `face` of `solid` that is on none of its edges.
pub fn inside(solid: &Solid, face: usize) -> Option<workpiece_core::math::Point3> {
    let it = &solid.faces[face];
    let ((u0, u1), (v0, v1)) = it.surface.domain();
    let reach = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    for step in it.loops.iter().flatten() {
        let (from, to) = step.pcurve.domain();
        let middle = (from + to) / 2.0;
        let at = step.pcurve.point_at(middle);
        let along = step.pcurve.point_at(middle + (to - from) * 1e-3) - at;
        // The face is to the left of its edges as they are walked.
        let walked = match step.walk {
            Walk::Edge { reversed: true, .. } => -along,
            _ => along,
        };
        let Some(left) = workpiece_core::math::Point2::new(-walked.y, walked.x).try_normalize()
        else {
            continue;
        };
        for share in [1e-2, 1e-3] {
            let uv =
                at + left * workpiece_core::math::Point2::new(u1 - u0, v1 - v0).length() * share;
            let p = it.surface.point_at(uv.x.clamp(u0, u1), uv.y.clamp(v0, v1));
            let off_edges = solid.edges.iter().all(|e| {
                let near = (0..=8).map(|k| {
                    let t = e.range.0 + (e.range.1 - e.range.0) * f64::from(k) / 8.0;
                    e.curve.point_at(t).distance(p)
                });
                near.fold(f64::INFINITY, f64::min) > reach * 1e-6
            });
            if off_edges && workpiece_boolean::lies_on(solid, face, p, reach * 1e-9) {
                return Some(p);
            }
        }
    }
    None
}

/// `sheet` with its edges `edges` (each between two of its faces)
/// rounded to `radius`: the faces cut back to where the round leaves
/// them, the round between them. Its faces are called `{id}/…`.
pub fn rounded(sheet: &Solid, edges: &[usize], radius: f64, id: &str) -> anyhow::Result<Solid> {
    ensure!(radius > 0.0, "a round has some radius");
    let shape = crate::BlendShape::Fillet {
        by: crate::By::Radius,
        size: radius,
        until: None,
        section: crate::Section::Circular,
        rho: 0.5,
    };
    blended_sheet(sheet, edges, &shape, id)
}

/// `sheet` with its edges `edges` (each between two of its faces)
/// blended as `shape` says — rounded or cut off — as a solid's edges
/// are: the faces cut back to where the blend leaves them, the blend
/// between them. Its faces are called `{id}/…`.
pub fn blended_sheet(
    sheet: &Solid,
    edges: &[usize],
    shape: &crate::BlendShape,
    id: &str,
) -> anyhow::Result<Solid> {
    let size = match *shape {
        crate::BlendShape::Fillet { size, until, .. } => size.max(until.unwrap_or(0.0)),
        crate::BlendShape::Chamfer { first, second } => first.max(second),
    };
    ensure!(size > 0.0, "a blend has some size");
    // The sheet as a solid behind its faces, thick enough to hold the
    // blend; its edges blended as a solid's are; of what is left, the
    // sheet's own faces and the blends.
    let all: Vec<usize> = (0..sheet.faces.len()).collect();
    let thin = crate::thick::thicken(sheet, &all, -size * 2.0, false, true)
        .context("the surface is too tight for a blend this big")?;
    // Which of the sheet's faces a face of a solid is a piece of: by
    // the name the sheet's face was given for this, which stays with
    // it through the thickening and the round (faces in one plane,
    // made one, are known by the names of both).
    let on = |solid: &Solid, f: usize| tag_of(&solid.faces[f]);
    // Which faces walk each edge, of the sheet and of the solid.
    let beside = |solid: &Solid, edge: usize| -> Vec<usize> {
        (0..solid.faces.len())
            .filter(|&f| {
                let steps = solid.faces[f].loops.iter().flatten();
                steps
                    .into_iter()
                    .any(|s| matches!(s.walk, Walk::Edge { edge: e, .. } if e == edge))
            })
            .collect()
    };
    let mut found = Vec::new();
    for &edge in edges {
        let pair = beside(sheet, edge);
        ensure!(
            pair.len() == 2,
            "a blend is between two faces: pick an edge inside the surface"
        );
        let same = (0..thin.edges.len()).find(|&e| {
            let mut faces: Vec<Option<usize>> =
                beside(&thin, e).iter().map(|&f| on(&thin, f)).collect();
            faces.sort();
            faces == [Some(pair[0].min(pair[1])), Some(pair[0].max(pair[1]))]
        });
        found.push(same.context("the edge is lost in the surface's thickness")?);
    }
    let made = crate::blend_solid(&thin, id, &found, shape, false)?;
    // (What the thickening made is called after it; the rounds, after
    // this.)
    let known = |f: &Face| f.name.as_deref().is_some_and(|n| n.starts_with("thick/"));
    let kept: Vec<usize> = (0..made.faces.len())
        .filter(|&f| on(&made, f).is_some() || !known(&made.faces[f]))
        .collect();
    let mut out = faces_of(&made, &kept);
    for f in 0..out.faces.len() {
        if let Some(was) = on(&out, f) {
            out.faces[f].name = sheet.faces[was].name.clone();
            out.faces[f].also = sheet.faces[was].also.clone();
        }
    }
    Ok(out)
}
