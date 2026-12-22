//! Blends of free-form faces: edges between faces of any surfaces
//! rounded by a surface that meets each face tangent (G1), with its
//! curvature (G2) or with the rate its curvature changes too (G3).
//!
//! The method, along each edge rounded: at places along it, the plane
//! across it (square to it; turning, near an end where the blend runs
//! into a face it does not round, into that face's plane); in that plane
//! each face's section, and on each the point where the blend leaves it
//! — so far from the edge that the blend is as wide, reaches as far, or
//! holds a ball of the radius asked. Between the two points, the
//! section of the blend: an arc (circular), or a curve of degree five
//! (G2) or seven (G3) that leaves each face as the face's own jet there
//! says. The sections are made one surface along the edge, a NURBS
//! surface like any other. The faces are cut back to where the blend
//! leaves them (its rails); a face the blend runs into is cut along the
//! blend's end. Where every edge at a corner is rounded, the blends are
//! cut where their rails cross on the faces between them, and the hole
//! left among them is closed by a patch that meets each blend as it
//! meets the faces ([`crate::nsided`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Context, bail, ensure};
use workpiece_boolean::Solid;
use workpiece_boolean::model::{Edge, Face, Use, Vertex, Walk};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface};

use crate::blend::By;
use crate::jet::{Jet, jet_at};
use crate::nsided::{Ribbon, patched};

/// How smoothly a blend meets the faces it leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Tangent (G1), its section an arc.
    Circular,
    /// With the faces' curvature (G2).
    Curvature,
    /// With the rate their curvature changes too (G3).
    Flow,
}

impl Order {
    /// The order of the patch that closes a corner among such blends.
    fn order(self) -> usize {
        match self {
            Order::Circular => 1,
            Order::Curvature => 2,
            Order::Flow => 3,
        }
    }

    /// The degree of a section.
    fn degree(self) -> usize {
        match self {
            Order::Circular => 2,
            Order::Curvature => 5,
            Order::Flow => 7,
        }
    }
}

/// An edge to blend, and how big its blend is along it: at a share of
/// the way along it (0 at its first end, as its parameter runs, to 1).
pub struct Picked<'a> {
    /// The edge, of the solid or sheet blended.
    pub edge: usize,
    /// The blend's size there: a radius, a width or a distance, as
    /// [`By`] says.
    pub size: &'a dyn Fn(f64) -> f64,
}

/// How a blend ends.
#[derive(Debug, Clone, Copy)]
enum End {
    /// Running into a face it does not round, at a corner of three
    /// faces: cut along that face.
    Into { vertex: usize, face: usize },
    /// At a corner where every edge is blended: cut where the rails
    /// cross, the corner closed by a patch.
    Corner { vertex: usize },
    /// At the open side of a surface (where each face's other edge is
    /// free): ending in the plane of those two edges, its end left free.
    Open { vertex: usize, normal: Point3 },
}

impl End {
    /// The vertex it is at.
    fn vertex(self) -> usize {
        match self {
            End::Into { vertex, .. } | End::Corner { vertex } | End::Open { vertex, .. } => vertex,
        }
    }

    /// Whether it is cut across along its section, beside edges cut back.
    fn across(self) -> bool {
        matches!(self, End::Into { .. } | End::Open { .. })
    }
}

/// Where a face uses an edge: the face, its loop and the place in it.
type At = (usize, usize, usize);

/// A blend worked out along one edge.
struct Blended {
    edge: usize,
    /// The faces it leaves: the first where its surface's v is 0.
    faces: [usize; 2],
    /// Where each walks the edge.
    uses: [At; 2],
    /// Its surface: u along the edge (0 to 1 as the edge's parameter
    /// runs), v across from the first face to the second.
    surface: Arc<NurbsSurface>,
    /// Its rails (v = 0, v = 1), by u.
    rails: [Arc<Curve3>; 2],
    /// The rails on the faces, by u.
    pcurves: [Arc<Curve2>; 2],
    /// How far each rail strays from its face.
    off: [f64; 2],
    /// How it ends at u = 0 and at u = 1.
    ends: [End; 2],
    /// Of each rail, the part of u that stays (cut back at corners).
    keep: [(f64, f64); 2],
    /// Its sections at its ends (v from 0 to 1), each its curve.
    end_curves: [Arc<Curve3>; 2],
    /// How wide it is, about.
    width: f64,
}

/// The curve of a rational Bézier through homogeneous control points.
fn bezier(control: &[[f64; 4]]) -> anyhow::Result<Curve3> {
    let m = control.len() - 1;
    let mut knots = vec![0.0; m + 1];
    knots.extend(vec![1.0; m + 1]);
    let (points, weights): (Vec<_>, Vec<_>) = control
        .iter()
        .map(|h| (Point3::new(h[0] / h[3], h[1] / h[3], h[2] / h[3]), h[3]))
        .unzip();
    Ok(Curve3::new(m, knots, points, Some(weights))?)
}

/// The curve of `surface` along v at `u`: exactly, its control points
/// those of its rows blended as they are at `u`.
fn iso_at(surface: &NurbsSurface, u: f64) -> anyhow::Result<Curve3> {
    let (_, nv) = surface.counts();
    let (p, q) = surface.degrees();
    let (ku, kv) = surface.knots();
    let (first, basis) = crate::fit::basis(p, ku, u);
    let (mut points, mut weights) = (Vec::with_capacity(nv), Vec::with_capacity(nv));
    for j in 0..nv {
        let mut h = [0.0; 4];
        for (k, b) in basis.iter().enumerate() {
            let i = first + k;
            let w = surface.weights()[i * nv + j];
            let x = surface.control_points()[i * nv + j];
            h[0] += b * x.x * w;
            h[1] += b * x.y * w;
            h[2] += b * x.z * w;
            h[3] += b * w;
        }
        points.push(Point3::new(h[0] / h[3], h[1] / h[3], h[2] / h[3]));
        weights.push(h[3]);
    }
    Ok(Curve3::new(q, kv.to_vec(), points, Some(weights))?)
}

/// The straight line in (u, v) from `a` to `b`, over [0, 1].
fn line(a: Point2, b: Point2) -> anyhow::Result<Curve2> {
    Ok(Curve2::new(1, vec![0.0, 0.0, 1.0, 1.0], vec![a, b], None)?)
}

/// The (u, v) of the point of `surface` in the plane through `p` with
/// normal `n`, `r` from `p`: looked for from `guess`.
fn on_section(
    surface: &NurbsSurface,
    p: Point3,
    n: Point3,
    r: f64,
    guess: Point2,
) -> Option<Point2> {
    let ((u0, u1), (v0, v1)) = surface.domain();
    let span = (u1 - u0).abs().max(v1 - v0);
    let mut uv = guess;
    for _ in 0..50 {
        let (x, du, dv) = surface.derivatives_at(uv.x, uv.y);
        let d = x - p;
        let f = [d.dot(n), d.dot(d) - r * r];
        let j = [[du.dot(n), dv.dot(n)], [2.0 * d.dot(du), 2.0 * d.dot(dv)]];
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        if det.abs() < 1e-300 {
            return None;
        }
        let step = Point2::new(
            (f[0] * j[1][1] - f[1] * j[0][1]) / det,
            (j[0][0] * f[1] - j[1][0] * f[0]) / det,
        );
        // (Not too far at once.)
        let most = span * 0.05;
        let step = if step.length() > most {
            step * (most / step.length())
        } else {
            step
        };
        uv -= step;
        let slack = span * 1e-6;
        uv = Point2::new(
            uv.x.clamp(u0 - slack, u1 + slack),
            uv.y.clamp(v0 - slack, v1 + slack),
        );
        if step.length() <= span * 1e-15 {
            break;
        }
    }
    let d = surface.point_at(uv.x, uv.y) - p;
    let off = d.dot(n).abs() + (d.length() - r).abs();
    (off <= (r + 1.0) * 1e-8).then_some(uv)
}

/// The (u, v) step on `surface` at `uv` that goes `way` in space (the
/// nearest it can).
fn uv_step(surface: &NurbsSurface, uv: Point2, way: Point3) -> Point2 {
    let (_, du, dv) = surface.derivatives_at(uv.x, uv.y);
    let (a, b, c) = (du.dot(du), du.dot(dv), dv.dot(dv));
    let det = a * c - b * b;
    let (r, s) = (way.dot(du), way.dot(dv));
    if det.abs() < 1e-300 {
        return Point2::ZERO;
    }
    Point2::new((r * c - s * b) / det, (s * a - r * b) / det)
}

/// One face of an edge, at a place along it: its surface, the edge's
/// point and its (u, v) on the face, and the way into the face there.
struct FaceAt<'a> {
    surface: &'a NurbsSurface,
    uv: Point2,
    into: Point3,
    /// The last point found, to look for the next from.
    last: std::cell::Cell<Option<Point2>>,
}

impl FaceAt<'_> {
    /// The (u, v) of the face's point in the plane through `p` with
    /// normal `n`, `r` from `p` into the face: walked out to from the
    /// edge, in steps.
    fn out(&self, p: Point3, n: Point3, r: f64) -> Option<Point2> {
        // (From the last point found, if that finds it, as it does for
        // a point near it; else walked out to in steps, more and smaller
        // where fewer lose the way.)
        let found = self
            .last
            .get()
            .and_then(|last| on_section(self.surface, p, n, r, last))
            .filter(|uv| (*uv - self.uv).dot(uv_step(self.surface, self.uv, self.into)) > 0.0)
            .or_else(|| {
                [6, 24, 96]
                    .into_iter()
                    .find_map(|steps| self.out_in(p, n, r, steps))
            });
        if found.is_some() {
            self.last.set(found);
        }
        found
    }

    fn out_in(&self, p: Point3, n: Point3, r: f64, steps: usize) -> Option<Point2> {
        let mut guess = self.uv + uv_step(self.surface, self.uv, self.into) * (r / steps as f64);
        let mut found = self.uv;
        for k in 1..=steps {
            let at = r * k as f64 / steps as f64;
            found = on_section(self.surface, p, n, at, guess)?;
            // (The next from this, as far on.)
            guess = found + (found - self.uv) / k as f64;
        }
        Some(found)
    }
}

/// The section of a blend at one place: where it leaves each face, and
/// its control points (homogeneous), first face first.
#[derive(Clone)]
struct Section {
    uv: [Point2; 2],
    control: Vec<[f64; 4]>,
}

/// The jet of `surface` at `uv` going from `from` towards `towards`,
/// within the plane with normal `n` (the way it leaves for the blend).
fn jet_towards(
    surface: &NurbsSurface,
    uv: Point2,
    n: Point3,
    towards: Point3,
    step: f64,
) -> anyhow::Result<Jet> {
    let from = surface.point_at(uv.x, uv.y);
    let normal = crate::jet::normal(surface, uv).context("a face without a normal")?;
    let mut ahead = n
        .cross(normal)
        .try_normalize()
        .context("a face along the blend")?;
    if ahead.dot(towards - from) < 0.0 {
        ahead = -ahead;
    }
    Ok(jet_at(surface, uv, ahead, step).unwrap_or_else(|| Jet::straight(from, ahead)))
}

/// The control points of the section from jet `a` to jet `b` (each
/// leaving its face towards the other), of `order`, in the plane through
/// `p` with normal `n`.
fn section_between(a: &Jet, b: &Jet, order: Order, p: Point3, n: Point3) -> Vec<[f64; 4]> {
    let chord = a.point.distance(b.point);
    let turn = libm::acos(a.d1.dot(-b.d1).clamp(-1.0, 1.0));
    // The length along it, about: of an arc turning that much.
    let length = if turn > 1e-6 {
        chord * (turn / 2.0) / libm::sin(turn / 2.0)
    } else {
        chord
    };
    let flat = |x: Point3| x - n * (x - p).dot(n);
    let h = |x: Point3, w: f64| [x.x * w, x.y * w, x.z * w, w];
    match order {
        Order::Circular => {
            // The tangent lines' nearest points: the apex between them.
            let (d1, d2) = (a.d1, b.d1);
            let r = a.point - b.point;
            let (aa, bb, cc) = (d1.dot(d1), d1.dot(d2), d2.dot(d2));
            let (dd, ee) = (d1.dot(r), d2.dot(r));
            let det = aa * cc - bb * bb;
            let apex = if det.abs() > 1e-12 {
                let s = (bb * ee - cc * dd) / det;
                let t = (aa * ee - bb * dd) / det;
                (a.point + d1 * s + b.point + d2 * t) / 2.0
            } else {
                (a.point + b.point) / 2.0
            };
            let (ua, ub) = (
                (a.point - apex).try_normalize().unwrap_or(d1),
                (b.point - apex).try_normalize().unwrap_or(d2),
            );
            let gamma = libm::acos(ua.dot(ub).clamp(-1.0, 1.0));
            let w = libm::sin(gamma / 2.0).max(1e-3);
            vec![
                h(flat(a.point), 1.0),
                h(flat(apex), w),
                h(flat(b.point), 1.0),
            ]
        }
        Order::Curvature | Order::Flow => {
            let m = order.degree() as f64;
            let ends = |j: &Jet| {
                let l = length;
                let p0 = j.point;
                let p1 = p0 + j.d1 * (l / m);
                let p2 = p1 * 2.0 - p0 + j.d2 * (l * l / (m * (m - 1.0)));
                let p3 =
                    p2 * 3.0 - p1 * 3.0 + p0 + j.d3 * (l * l * l / (m * (m - 1.0) * (m - 2.0)));
                [p0, p1, p2, p3]
            };
            let (sa, sb) = (ends(a), ends(b));
            let k = if order == Order::Flow { 4 } else { 3 };
            let mut out: Vec<[f64; 4]> = sa[..k].iter().map(|x| h(flat(*x), 1.0)).collect();
            out.extend(sb[..k].iter().rev().map(|x| h(flat(*x), 1.0)));
            out
        }
    }
}

/// The topology of a solid as blending needs it.
struct Around {
    /// Of each edge, where faces walk it.
    uses: Vec<Vec<At>>,
    /// Of each vertex, the edges that end there.
    at: Vec<Vec<usize>>,
}

impl Around {
    fn of(solid: &Solid) -> Self {
        let mut uses = vec![Vec::new(); solid.edges.len()];
        for (f, face) in solid.faces.iter().enumerate() {
            for (l, walk) in face.loops.iter().enumerate() {
                for (i, step) in walk.iter().enumerate() {
                    if let Walk::Edge { edge, .. } = step.walk {
                        uses[edge].push((f, l, i));
                    }
                }
            }
        }
        let mut at = vec![Vec::new(); solid.vertices.len()];
        for (e, edge) in solid.edges.iter().enumerate() {
            for v in edge.ends {
                if !at[v].contains(&e) {
                    at[v].push(e);
                }
            }
        }
        Self { uses, at }
    }
}

/// The name of edge `e`, for what is said of it.
fn named(solid: &Solid, e: usize) -> String {
    solid.edges[e]
        .name
        .clone()
        .unwrap_or_else(|| format!("#{e}"))
}

/// The use at `at` of `solid`.
fn step_at(solid: &Solid, at: At) -> &Use {
    &solid.faces[at.0].loops[at.1][at.2]
}

/// Works out the blend of `picked` (see [`blend_of`]).
#[allow(clippy::too_many_lines)]
fn blend_of(
    solid: &Solid,
    around: &Around,
    picked: &Picked<'_>,
    all: &[usize],
    by: By,
    order: Order,
    size: f64,
) -> anyhow::Result<Blended> {
    let e = picked.edge;
    let edge = &solid.edges[e];
    let name = named(solid, e);
    ensure!(
        around.uses[e].len() == 2,
        "edge {name} is not between two faces"
    );
    let uses = [around.uses[e][0], around.uses[e][1]];
    let faces = [uses[0].0, uses[1].0];
    ensure!(faces[0] != faces[1], "edge {name} is a seam of one face");
    ensure!(edge.ends[0] != edge.ends[1], "edge {name} is closed");
    // How it ends at each end.
    let mut ends = [End::Corner { vertex: 0 }; 2];
    for (k, end) in ends.iter_mut().enumerate() {
        let v = edge.ends[k];
        let meeting = &around.at[v];
        let p = solid.vertices[v].point;
        if meeting.iter().all(|g| all.contains(g)) {
            *end = End::Corner { vertex: v };
        } else if meeting.len() == 3 && meeting.iter().filter(|g| all.contains(g)).count() == 1 {
            // The third face: of both other edges, not one of the two.
            let others: Vec<usize> = meeting.iter().copied().filter(|g| *g != e).collect();
            let faces_of =
                |g: usize| -> Vec<usize> { around.uses[g].iter().map(|u| u.0).collect() };
            let (fa, fb) = (faces_of(others[0]), faces_of(others[1]));
            let face = fa
                .iter()
                .copied()
                .find(|f| fb.contains(f) && !faces.contains(f));
            *end = match face {
                Some(face) => End::Into { vertex: v, face },
                // Both others free: the open side of a surface. The end's
                // plane is theirs.
                None if fa.len() == 1 && fb.len() == 1 => {
                    let way = |g: usize| {
                        let edge = &solid.edges[g];
                        let t = if edge.ends[0] == v {
                            edge.range.0
                        } else {
                            edge.range.1
                        };
                        edge.curve.derivative_at(t).1
                    };
                    let along = edge
                        .curve
                        .derivative_at(if k == 0 { edge.range.0 } else { edge.range.1 })
                        .1;
                    let normal = way(others[0])
                        .cross(way(others[1]))
                        .try_normalize()
                        .unwrap_or_else(|| along.normalize_or_zero());
                    End::Open { vertex: v, normal }
                }
                None => bail!(
                    "the blend of edge {name} cannot end at ({:.3}, {:.3}, {:.3}): no face there to run into",
                    p.x,
                    p.y,
                    p.z
                ),
            };
        } else {
            bail!(
                "the blend of edge {name} cannot end at ({:.3}, {:.3}, {:.3}): {} edges meet there and only some are blended",
                p.x,
                p.y,
                p.z,
                meeting.len()
            );
        }
    }
    // The plane across the edge at a share of the way along it: square
    // to it, and near an end into a face, turning into that face's plane.
    let (t0, t1) = edge.range;
    let length: f64 = (0..32)
        .map(|k| {
            let a = edge.point(t0 + (t1 - t0) * f64::from(k) / 32.0);
            let b = edge.point(t0 + (t1 - t0) * f64::from(k + 1) / 32.0);
            a.distance(b)
        })
        .sum();
    let normal_of_into = |k: usize| -> Option<Point3> {
        let nx = match ends[k] {
            End::Into { vertex, face } => {
                let surface = &solid.faces[face].surface;
                let p = solid.vertices[vertex].point;
                let (uv, _) = workpiece_boolean::geometry::foot(surface, p, Default::default());
                crate::jet::normal(surface, uv)?
            }
            End::Open { normal, .. } => normal,
            End::Corner { .. } => return None,
        };
        let t = if k == 0 { t0 } else { t1 };
        let along = edge.curve.derivative_at(t).1;
        Some(if nx.dot(along) < 0.0 { -nx } else { nx })
    };
    let into_normals = [normal_of_into(0), normal_of_into(1)];
    let plane = |s: f64| -> (Point3, Point3) {
        let t = t0 + (t1 - t0) * s;
        let (p, along) = edge.curve.derivative_at(t);
        let mut n = along.normalize_or_zero();
        let smooth = |x: f64| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        // (Turning over the last fifth of it, or a few widths.)
        let reach = (0.2_f64).max(((size * 4.0) / length).min(0.45));
        for (k, nx) in into_normals.iter().enumerate() {
            let Some(nx) = nx else { continue };
            let from_end = if k == 0 { s } else { 1.0 - s };
            let w = smooth(1.0 - from_end / reach);
            if w > 0.0 {
                n = (n * (1.0 - w) + *nx * w).normalize_or_zero();
            }
        }
        (p, n)
    };
    // The faces at a place along the edge.
    let face_at = |side: usize, s: f64| -> anyhow::Result<FaceAt<'_>> {
        let t = t0 + (t1 - t0) * s;
        let step = step_at(solid, uses[side]);
        let Walk::Edge { reversed, .. } = step.walk else {
            bail!("edge {name} is no edge");
        };
        let surface = &*solid.faces[faces[side]].surface;
        let uv = step.pcurve.point_at(t);
        let along = edge.curve.derivative_at(t).1 * if reversed { -1.0 } else { 1.0 };
        let normal = crate::jet::normal(surface, uv).context("a face without a normal")?;
        // The face is on the left of its loops, its normal up.
        let into = normal.cross(along).normalize_or_zero();
        Ok(FaceAt {
            surface,
            uv,
            into,
            last: std::cell::Cell::new(None),
        })
    };
    // The section at a share `s` of the way along.
    let section_of = |s: f64| -> anyhow::Result<Section> {
        let (p, n) = plane(s);
        let value = (picked.size)(s);
        ensure!(value > 0.0, "the blend of edge {name} has no size there");
        let at = [face_at(0, s)?, face_at(1, s)?];
        let cos = at[0].into.dot(at[1].into).clamp(-1.0, 1.0);
        let angle = libm::acos(cos);
        ensure!(
            angle > 1e-3 && angle < std::f64::consts::PI - 1e-3,
            "the faces along edge {name} run on into each other there: nothing to blend"
        );
        let out = |side: usize, r: f64| -> anyhow::Result<Point2> {
            at[side].out(p, n, r).with_context(|| {
                format!(
                    "the blend of edge {name} is too big for face {:?} beside it, {:.0}% along the edge ({r:.4} out)",
                    solid.faces[faces[side]].name,
                    s * 100.0
                )
            })
        };
        let point = |side: usize, uv: Point2| at[side].surface.point_at(uv.x, uv.y);
        let r = match by {
            By::Distance => [value, value],
            By::Width => {
                // As far out on each that the two are the width apart.
                let gap = |r: f64| -> anyhow::Result<f64> {
                    Ok(point(0, out(0, r)?).distance(point(1, out(1, r)?)) - value)
                };
                let mut a = value / (2.0 * libm::sin(angle / 2.0)).max(1e-3);
                let mut fa = gap(a)?;
                let mut b = a * 1.1;
                let mut fb = gap(b)?;
                for _ in 0..30 {
                    if fa.abs() <= value * 1e-12 || (fb - fa).abs() < 1e-300 {
                        break;
                    }
                    let c = b - fb * (b - a) / (fb - fa);
                    (a, fa) = (b, fb);
                    b = c.max(value * 1e-6);
                    fb = gap(b)?;
                }
                [b, b]
            }
            By::Radius => {
                // A ball of the radius touching both: its centre off each
                // face by the radius, towards the other face.
                let toward = [
                    if crate::jet::normal(at[0].surface, at[0].uv)
                        .is_some_and(|nn| nn.dot(at[1].into) > 0.0)
                    {
                        1.0
                    } else {
                        -1.0
                    },
                    if crate::jet::normal(at[1].surface, at[1].uv)
                        .is_some_and(|nn| nn.dot(at[0].into) > 0.0)
                    {
                        1.0
                    } else {
                        -1.0
                    },
                ];
                let centre = |side: usize, r: f64| -> anyhow::Result<Point3> {
                    let uv = out(side, r)?;
                    let nn = crate::jet::normal(at[side].surface, uv).context("no normal")?;
                    Ok(point(side, uv) + nn * (value * toward[side]))
                };
                let e1 = at[0].into;
                let e2 = n.cross(e1);
                let miss = |r: [f64; 2]| -> anyhow::Result<[f64; 2]> {
                    let d = centre(0, r[0])? - centre(1, r[1])?;
                    Ok([d.dot(e1), d.dot(e2)])
                };
                let mut r = [value / libm::tan(angle / 2.0).max(1e-3); 2];
                for _ in 0..30 {
                    let f = miss(r)?;
                    if f[0].abs() + f[1].abs() <= value * 1e-12 {
                        break;
                    }
                    let h = value * 1e-6;
                    let fa = miss([r[0] + h, r[1]])?;
                    let fb = miss([r[0], r[1] + h])?;
                    let j = [
                        [(fa[0] - f[0]) / h, (fb[0] - f[0]) / h],
                        [(fa[1] - f[1]) / h, (fb[1] - f[1]) / h],
                    ];
                    let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
                    if det.abs() < 1e-300 {
                        break;
                    }
                    let d0 = (f[0] * j[1][1] - f[1] * j[0][1]) / det;
                    let d1 = (j[0][0] * f[1] - j[1][0] * f[0]) / det;
                    r = [(r[0] - d0).max(value * 1e-6), (r[1] - d1).max(value * 1e-6)];
                }
                r
            }
        };
        let uv = [out(0, r[0])?, out(1, r[1])?];
        let q = [point(0, uv[0]), point(1, uv[1])];
        let step = q[0].distance(q[1]) * 0.05;
        let ja = jet_towards(at[0].surface, uv[0], n, q[1], step)?;
        let jb = jet_towards(at[1].surface, uv[1], n, q[0], step)?;
        Ok(Section {
            uv,
            control: section_between(&ja, &jb, order, p, n),
        })
    };
    // (Each section worked out once.)
    let made: std::cell::RefCell<BTreeMap<u64, Section>> = Default::default();
    let section = |s: f64| -> anyhow::Result<Section> {
        if let Some(found) = made.borrow().get(&s.to_bits()) {
            return Ok(found.clone());
        }
        let found = section_of(s)?;
        made.borrow_mut().insert(s.to_bits(), found.clone());
        Ok(found)
    };
    // Near a corner where every edge is blended the faces may be too
    // narrow for the blend to reach that end (it is cut back there
    // anyway, where the rails cross): it starts where it can.
    let mut span = (0.0, 1.0);
    for (k, end) in ends.iter().enumerate() {
        if !matches!(end, End::Corner { .. }) {
            continue;
        }
        let at_end = if k == 0 { 0.0 } else { 1.0 };
        if section(at_end).is_ok() {
            continue;
        }
        let mut good = 0.5;
        section(good)?;
        let mut bad = at_end;
        for _ in 0..30 {
            let mid = (bad + good) / 2.0;
            if section(mid).is_ok() {
                good = mid;
            } else {
                bad = mid;
            }
        }
        if k == 0 {
            span.0 = good + 1e-3;
        } else {
            span.1 = good - 1e-3;
        }
    }
    let share = |u: f64| span.0 + (span.1 - span.0) * u;
    // The sections: more of them while the surface through them strays
    // from those between.
    let m = order.degree();
    // (Many to begin with: a cubic through few has its curvature turn
    // at each, which the stripes of a zebra analysis show.)
    let mut count = 65;
    let (surface, pcurves, sections) = loop {
        let shares: Vec<f64> = (0..count).map(|k| k as f64 / (count - 1) as f64).collect();
        let sections: Vec<Section> = shares
            .iter()
            .map(|&u| section(share(u)))
            .collect::<Result<_, _>>()?;
        let rows: Vec<Vec<[f64; 4]>> = sections.iter().map(|x| x.control.clone()).collect();
        let free = crate::interpolate::Held::default();
        let (degree, knots, control) =
            crate::interpolate::interpolate(&shares, rows, [&free, &free])?;
        let nu = control.len();
        let mut points = Vec::with_capacity(nu * (m + 1));
        let mut weights = Vec::with_capacity(nu * (m + 1));
        for row in &control {
            for h in row {
                points.push(Point3::new(h[0] / h[3], h[1] / h[3], h[2] / h[3]));
                weights.push(h[3]);
            }
        }
        let mut kv = vec![0.0; m + 1];
        kv.extend(vec![1.0; m + 1]);
        let surface = NurbsSurface::new(
            degree,
            m,
            knots.clone(),
            kv,
            nu,
            m + 1,
            points,
            Some(weights),
        )?;
        // The rails on the faces, through the same places.
        let pcurve = |side: usize| -> anyhow::Result<Curve2> {
            let rows: Vec<Vec<[f64; 4]>> = sections
                .iter()
                .map(|x| vec![[x.uv[side].x, x.uv[side].y, 0.0, 1.0]])
                .collect();
            let (degree, knots, control) =
                crate::interpolate::interpolate(&shares, rows, [&free, &free])?;
            let points = control
                .iter()
                .map(|r| Point2::new(r[0][0], r[0][1]))
                .collect();
            Ok(Curve2::new(degree, knots, points, None)?)
        };
        let pcurves = [pcurve(0)?, pcurve(1)?];
        // Off between the places?
        let mut worst = 0.0_f64;
        for k in 0..count - 1 {
            let s = (shares[k] + shares[k + 1]) / 2.0;
            let Ok(true_section) = section(share(s)) else {
                continue;
            };
            let curve = bezier(&true_section.control)?;
            for j in 1..4 {
                let v = f64::from(j) / 4.0;
                worst = worst.max(surface.point_at(s, v).distance(curve.point_at(v)));
            }
        }
        if worst <= size * 1e-7 || count >= 257 {
            break (surface, pcurves, sections);
        }
        count = count * 2 - 1;
    };
    let _ = sections;
    let (nu, nv) = surface.counts();
    let (ku, kv) = surface.knots();
    let row = |j: usize| -> anyhow::Result<Curve3> {
        let (pts, ws): (Vec<_>, Vec<_>) = (0..nu)
            .map(|i| {
                (
                    surface.control_points()[i * nv + j],
                    surface.weights()[i * nv + j],
                )
            })
            .unzip();
        Ok(Curve3::new(
            surface.degrees().0,
            ku.to_vec(),
            pts,
            Some(ws),
        )?)
    };
    let column = |i: usize| -> anyhow::Result<Curve3> {
        let (pts, ws): (Vec<_>, Vec<_>) = (0..nv)
            .map(|j| {
                (
                    surface.control_points()[i * nv + j],
                    surface.weights()[i * nv + j],
                )
            })
            .unzip();
        Ok(Curve3::new(
            surface.degrees().1,
            kv.to_vec(),
            pts,
            Some(ws),
        )?)
    };
    let rails = [Arc::new(row(0)?), Arc::new(row(nv - 1)?)];
    let end_curves = [Arc::new(column(0)?), Arc::new(column(nu - 1)?)];
    let width = rails[0].point_at(0.5).distance(rails[1].point_at(0.5));
    Ok(Blended {
        edge: e,
        faces,
        uses,
        surface: Arc::new(surface),
        rails,
        pcurves: [Arc::new(pcurves[0].clone()), Arc::new(pcurves[1].clone())],
        off: [0.0; 2],
        ends,
        keep: [(0.0, 1.0); 2],
        end_curves,
        width,
    })
}

/// Where two curves in (u, v) cross, each looked for within its range:
/// their parameters.
fn crossing(a: &Curve2, ra: (f64, f64), b: &Curve2, rb: (f64, f64)) -> Option<(f64, f64)> {
    let n = 400;
    let at = |r: (f64, f64), k: usize| r.0 + (r.1 - r.0) * k as f64 / n as f64;
    let mut best: Option<(f64, f64, f64)> = None;
    for i in 0..n {
        let (s0, s1) = (at(ra, i), at(ra, i + 1));
        let (p0, p1) = (a.point_at(s0), a.point_at(s1));
        for j in 0..n {
            let (t0, t1) = (at(rb, j), at(rb, j + 1));
            let (q0, q1) = (b.point_at(t0), b.point_at(t1));
            // The two segments' crossing.
            let d1 = p1 - p0;
            let d2 = q1 - q0;
            let den = d1.perp_dot(d2);
            if den.abs() < 1e-300 {
                continue;
            }
            let w = q0 - p0;
            let x = w.perp_dot(d2) / den;
            let y = w.perp_dot(d1) / den;
            if (-1e-9..=1.0 + 1e-9).contains(&x) && (-1e-9..=1.0 + 1e-9).contains(&y) {
                let gap = 0.0;
                if best.is_none_or(|b| gap < b.2) {
                    best = Some((s0 + (s1 - s0) * x, t0 + (t1 - t0) * y, gap));
                }
            }
        }
    }
    let (mut s, mut t, _) = best?;
    // Newton's steps on a(s) = b(t).
    for _ in 0..30 {
        let (pa, da) = a.derivative_at(s);
        let (pb, db) = b.derivative_at(t);
        let f = pa - pb;
        let det = da.x * (-db.y) - (-db.x) * da.y;
        if det.abs() < 1e-300 {
            break;
        }
        let ds = (f.x * (-db.y) - (-db.x) * f.y) / det;
        let dt = (da.x * f.y - da.y * f.x) / det;
        s -= ds;
        t -= dt;
        if ds.abs() + dt.abs() < 1e-15 {
            break;
        }
    }
    Some((s, t))
}

/// A piece of a loop of a new face: a curve over a range, walked one way
/// or the other, its curve on the face (by the curve's parameter).
#[derive(Clone)]
struct Piece {
    curve: Arc<Curve3>,
    range: (f64, f64),
    reversed: bool,
    pcurve: Arc<Curve2>,
    tolerance: f64,
    name: Option<String>,
    also: Vec<String>,
    smooth: bool,
}

impl Piece {
    fn start(&self) -> Point3 {
        self.curve.point_at(if self.reversed {
            self.range.1
        } else {
            self.range.0
        })
    }

    fn stop(&self) -> Point3 {
        self.curve.point_at(if self.reversed {
            self.range.0
        } else {
            self.range.1
        })
    }
}

/// A face of its own of `surface` within `loops`.
fn face_sheet(
    surface: Arc<NurbsSurface>,
    outward: bool,
    name: Option<String>,
    also: Vec<String>,
    loops: Vec<Vec<Piece>>,
) -> Solid {
    let mut sheet = Solid::default();
    let mut walks = Vec::new();
    let mut worst = 0.0_f64;
    for pieces in loops {
        let first = sheet.vertices.len();
        let n = pieces.len();
        for piece in &pieces {
            worst = worst.max(piece.tolerance);
            sheet.vertices.push(Vertex {
                point: piece.start(),
                tolerance: piece.tolerance * 2.0,
                name: None,
            });
        }
        let mut walk = Vec::new();
        for (k, piece) in pieces.into_iter().enumerate() {
            let (from, to) = (first + k, first + (k + 1) % n);
            let e = sheet.edges.len();
            sheet.edges.push(Edge {
                curve: piece.curve,
                range: piece.range,
                ends: if piece.reversed {
                    [to, from]
                } else {
                    [from, to]
                },
                tolerance: piece.tolerance,
                name: piece.name,
                also: piece.also,
                smooth: piece.smooth,
            });
            walk.push(Use {
                walk: Walk::Edge {
                    edge: e,
                    reversed: piece.reversed,
                },
                pcurve: piece.pcurve,
            });
        }
        walks.push(walk);
    }
    sheet.faces.push(Face {
        surface,
        outward,
        loops: walks,
        tolerance: worst,
        name,
        also,
        smooth: Vec::new(),
    });
    sheet
}

/// `solid` (a solid or a sheet) with `picked` of its edges blended, by
/// `by` and to `order`; its new faces called `{id}/…`. With it, whether
/// it closes (no edge left free).
pub fn blended(
    solid: &Solid,
    picked: &[Picked<'_>],
    by: By,
    order: Order,
    id: &str,
) -> anyhow::Result<(Solid, bool)> {
    ensure!(!picked.is_empty(), "pick the edges to blend");
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let around = Around::of(solid);
    let all: Vec<usize> = picked.iter().map(|p| p.edge).collect();
    let largest = picked
        .iter()
        .map(|p| {
            (0..=8)
                .map(|k| (p.size)(f64::from(k) / 8.0))
                .fold(0.0, f64::max)
        })
        .fold(0.0, f64::max);
    let mut blends: Vec<Blended> = picked
        .iter()
        .map(|p| blend_of(solid, &around, p, &all, by, order, largest))
        .collect::<Result<_, _>>()?;
    let by_edge: BTreeMap<usize, usize> = blends
        .iter()
        .enumerate()
        .map(|(b, x)| (x.edge, b))
        .collect();
    // The corners: where the rails of the blends beside each face cross.
    let mut corners: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (b, blend) in blends.iter().enumerate() {
        for end in blend.ends {
            if let End::Corner { vertex } = end {
                let list = corners.entry(vertex).or_default();
                if !list.contains(&b) {
                    list.push(b);
                }
            }
        }
    }
    // At each corner, each face between two of the blends there: where
    // their rails cross on it, near the corner. Each blend is set back
    // from the corner to a little past the farther of its crossings, cut
    // across there (along its own section); each face between two is
    // cut from where one's rail stops to where the other's does; the
    // corner is closed by a patch with all those cuts for its sides.
    // (Of each corner, its faces: the face, and the two blends beside it
    // with the sides of theirs it is.)
    type Between = (usize, (usize, usize), (usize, usize));
    let mut between: BTreeMap<usize, Vec<Between>> = BTreeMap::new();
    for (&vertex, list) in &corners {
        let p = solid.vertices[vertex].point;
        let mut faces: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
        for &b in list {
            for (side, &face) in blends[b].faces.iter().enumerate() {
                faces.entry(face).or_default().push((b, side));
            }
        }
        // Of each blend, the crossing farthest from the corner.
        let mut farthest: BTreeMap<usize, f64> = BTreeMap::new();
        for (&face, on) in &faces {
            ensure!(
                on.len() == 2,
                "the blends at the corner at ({:.3}, {:.3}, {:.3}) do not meet two by two on face {:?}",
                p.x,
                p.y,
                p.z,
                solid.faces[face].name
            );
            let near = |b: usize| -> (f64, f64) {
                if solid.edges[blends[b].edge].ends[0] == vertex {
                    (0.0, 0.7)
                } else {
                    (0.3, 1.0)
                }
            };
            let ((b1, s1), (b2, s2)) = (on[0], on[1]);
            // (Where they do not cross as far as they reach — a blend that
            // could not be made up to the corner — from where they start.)
            let start = |b: usize| -> f64 {
                if solid.edges[blends[b].edge].ends[0] == vertex {
                    0.0
                } else {
                    1.0
                }
            };
            let (u1, u2) = crossing(
                &blends[b1].pcurves[s1],
                near(b1),
                &blends[b2].pcurves[s2],
                near(b2),
            )
            .unwrap_or((start(b1), start(b2)));
            for (b, u) in [(b1, u1), (b2, u2)] {
                let at_start = solid.edges[blends[b].edge].ends[0] == vertex;
                let from_corner = if at_start { u } else { 1.0 - u };
                let was = farthest.entry(b).or_insert(0.0);
                *was = was.max(from_corner);
            }
            between
                .entry(vertex)
                .or_default()
                .push((face, (b1, s1), (b2, s2)));
        }
        for (&b, &far) in &farthest {
            // A little past it: half the blend's width on.
            let length: f64 = (0..32)
                .map(|k| {
                    let r = &blends[b].rails[0];
                    r.point_at(f64::from(k) / 32.0)
                        .distance(r.point_at(f64::from(k + 1) / 32.0))
                })
                .sum();
            let set = (far + blends[b].width * 0.5 / length.max(1e-300)).clamp(0.02, 0.9);
            let at_start = solid.edges[blends[b].edge].ends[0] == vertex;
            for keep in &mut blends[b].keep {
                if at_start {
                    keep.0 = set;
                } else {
                    keep.1 = 1.0 - set;
                }
            }
        }
    }
    // How far each rail strays from its face, where it is kept.
    for blend in &mut blends {
        for side in 0..2 {
            let face = &solid.faces[blend.faces[side]].surface;
            let (a, z) = blend.keep[side];
            let mut off = 0.0_f64;
            for k in 0..=256 {
                let u = a + (z - a) * f64::from(k) / 256.0;
                let uv = blend.pcurves[side].point_at(u);
                off = off.max(
                    face.point_at(uv.x, uv.y)
                        .distance(blend.rails[side].point_at(u)),
                );
            }
            blend.off[side] = off;
        }
    }
    // Each blend's cut at a corner: its section where it is set back.
    let mut cuts: Vec<[Option<Arc<Curve3>>; 2]> = vec![[None, None]; blends.len()];
    for (cut, blend) in cuts.iter_mut().zip(&blends) {
        for (k, cut) in cut.iter_mut().enumerate() {
            if matches!(blend.ends[k], End::Corner { .. }) {
                let u = if k == 0 {
                    blend.keep[0].0
                } else {
                    blend.keep[0].1
                };
                *cut = Some(Arc::new(iso_at(&blend.surface, u)?));
            }
        }
    }
    // Each face's cut at a corner: on it, straight in its (u, v) from
    // where one blend's rail stops to where the other's does; with its
    // curve on the face. (By the corner, as the faces are listed.)
    let stop = |b: usize, side: usize, vertex: usize| -> f64 {
        let blend = &blends[b];
        if solid.edges[blend.edge].ends[0] == vertex {
            blend.keep[side].0
        } else {
            blend.keep[side].1
        }
    };
    let mut face_cuts: BTreeMap<usize, Vec<(usize, Piece, Point2, Point2)>> = BTreeMap::new();
    for (&vertex, list) in &between {
        for &(face, (b1, s1), (b2, s2)) in list {
            let surface = &solid.faces[face].surface;
            let a = blends[b1].pcurves[s1].point_at(stop(b1, s1, vertex));
            let z = blends[b2].pcurves[s2].point_at(stop(b2, s2, vertex));
            let shares: Vec<f64> = (0..=24).map(|j| f64::from(j) / 24.0).collect();
            let rows: Vec<Vec<[f64; 4]>> = shares
                .iter()
                .map(|&l| {
                    let uv = a + (z - a) * l;
                    let x = surface.point_at(uv.x, uv.y);
                    vec![[x.x, x.y, x.z, 1.0]]
                })
                .collect();
            let free = crate::interpolate::Held::default();
            let (degree, knots, control) =
                crate::interpolate::interpolate(&shares, rows, [&free, &free])?;
            let points = control
                .iter()
                .map(|r| Point3::new(r[0][0], r[0][1], r[0][2]))
                .collect();
            let curve = Arc::new(Curve3::new(degree, knots, points, None)?);
            let mut off = 0.0_f64;
            for j in 0..=64 {
                let l = f64::from(j) / 64.0;
                let uv = a + (z - a) * l;
                off = off.max(surface.point_at(uv.x, uv.y).distance(curve.point_at(l)));
            }
            face_cuts.entry(vertex).or_default().push((
                face,
                Piece {
                    curve,
                    range: (0.0, 1.0),
                    reversed: false,
                    pcurve: Arc::new(line(a, z)?),
                    tolerance: (off * 1.5).max(size * 1e-9),
                    name: None,
                    also: Vec::new(),
                    smooth: true,
                },
                a,
                z,
            ));
        }
    }
    let mut patches: Vec<Solid> = Vec::new();
    // The patches that close the corners: G-continuous to the blends and
    // to the faces they are set back on.
    for (c, (&vertex, list)) in corners.iter().enumerate() {
        let at = solid.vertices[vertex].point;
        let mut jets: Vec<Box<dyn Fn(f64) -> Jet + '_>> = Vec::new();
        let mut sides: Vec<(Arc<Curve3>, String)> = Vec::new();
        for &b in list {
            let blend = &blends[b];
            let k = usize::from(solid.edges[blend.edge].ends[0] != vertex);
            let u = if k == 0 {
                blend.keep[0].0
            } else {
                blend.keep[0].1
            };
            let surface = blend.surface.clone();
            let step = blend.width * 0.05;
            jets.push(Box::new(move |v: f64| {
                let (x, du, dv) = surface.derivatives_at(u, v);
                let normal = du.cross(dv).normalize_or_zero();
                let mut ahead = normal.cross(dv).normalize_or_zero();
                if ahead.dot(at - x) < 0.0 {
                    ahead = -ahead;
                }
                jet_at(&surface, Point2::new(u, v), ahead, step)
                    .unwrap_or_else(|| Jet::straight(x, ahead))
            }));
            sides.push((
                cuts[b][k].clone().context("a cut at the corner")?,
                format!("{id}/corner{c}/{}", named(solid, blend.edge)),
            ));
        }
        for (face, piece, a, z) in face_cuts.get(&vertex).map(Vec::as_slice).unwrap_or(&[]) {
            let surface = &solid.faces[*face].surface;
            let (a, z) = (*a, *z);
            let step = largest * 0.05;
            jets.push(Box::new(move |l: f64| {
                let uv = a + (z - a) * l;
                let (x, du, dv) = surface.derivatives_at(uv.x, uv.y);
                let along = du * (z.x - a.x) + dv * (z.y - a.y);
                let normal = du.cross(dv).normalize_or_zero();
                let mut ahead = normal.cross(along).normalize_or_zero();
                if ahead.dot(at - x) < 0.0 {
                    ahead = -ahead;
                }
                jet_at(surface, uv, ahead, step).unwrap_or_else(|| Jet::straight(x, ahead))
            }));
            sides.push((
                piece.curve.clone(),
                format!(
                    "{id}/corner{c}/{:?}",
                    solid.faces[*face].name.as_deref().unwrap_or("face")
                ),
            ));
        }
        let ribbons: Vec<Ribbon<'_>> = sides
            .iter()
            .zip(&jets)
            .map(|((curve, name), jet)| Ribbon {
                curve: curve.clone(),
                range: (0.0, 1.0),
                across: Some((&**jet, order.order())),
                strength: 1.0,
                name: Some(name.clone()),
            })
            .collect();
        let patch = patched(&ribbons, &format!("{id}/corner{c}"))
            .with_context(|| "closing the corner among the blends")?;
        patches.push(patch);
    }
    // Where an edge not blended is cut back: of each such edge beside a
    // blend's end into a face, at that end, the parameter it stops at.
    let mut trims: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for blend in &blends {
        for k in 0..2 {
            if !blend.ends[k].across() {
                continue;
            }
            let vertex = blend.ends[k].vertex();
            let u = if k == 0 { 0.0 } else { 1.0 };
            for side in 0..2 {
                let point = blend.rails[side].point_at(u);
                // The other edge of this face at the corner.
                let (f, l, i) = blend.uses[side];
                let walk = &solid.faces[f].loops[l];
                let n = walk.len();
                let mut found = None;
                for j in [(i + 1) % n, (i + n - 1) % n] {
                    if let Walk::Edge { edge, .. } = walk[j].walk
                        && edge != blend.edge
                        && solid.edges[edge].ends.contains(&vertex)
                    {
                        found = Some(edge);
                    }
                }
                let g = found.context("a blend's end beside no edge")?;
                let end = usize::from(solid.edges[g].ends[0] != vertex);
                let (t, off) = {
                    let e = &solid.edges[g];
                    let (t0, t1) = e.range;
                    let mut best = (t0, f64::INFINITY);
                    for j in 0..=200 {
                        let t = t0 + (t1 - t0) * f64::from(j) / 200.0;
                        let d = e.curve.point_at(t).distance(point);
                        if d < best.1 {
                            best = (t, d);
                        }
                    }
                    let mut t = best.0;
                    for _ in 0..30 {
                        let (q, dq) = e.curve.derivative_at(t);
                        t = (t + (point - q).dot(dq) / dq.length_squared().max(1e-300))
                            .clamp(t0, t1);
                    }
                    (t, e.curve.point_at(t).distance(point))
                };
                ensure!(
                    off <= size * 1e-5 + blend.width * 1e-3,
                    "the blend of edge {} does not end on edge {}",
                    named(solid, blend.edge),
                    named(solid, g)
                );
                trims.insert((g, end), t);
            }
        }
    }
    // The blends' ends into faces, by the face: the curve, and its curve
    // on that face.
    let mut into: BTreeMap<usize, Vec<Piece>> = BTreeMap::new();
    for blend in &blends {
        for k in 0..2 {
            let End::Into { face, .. } = blend.ends[k] else {
                continue;
            };
            let curve = blend.end_curves[k].clone();
            let surface = &solid.faces[face].surface;
            let start = curve.point_at(0.0);
            let (seed, _) = workpiece_boolean::geometry::foot(surface, start, Default::default());
            let (pcurve, off) = workpiece_boolean::geometry::pcurve(
                surface,
                &curve,
                (0.0, 1.0),
                (0.0, seed),
                size * 1e-8,
            )
            .context("laying a blend's end on the face it runs into")?;
            into.entry(face).or_default().push(Piece {
                curve,
                range: (0.0, 1.0),
                reversed: false,
                pcurve: Arc::new(pcurve),
                tolerance: (off * 1.5).max(size * 1e-9),
                name: Some(format!("{id}/{}/end{k}", named(solid, blend.edge))),
                also: Vec::new(),
                smooth: true,
            });
        }
    }
    for list in face_cuts.values() {
        for (face, piece, _, _) in list {
            into.entry(*face).or_default().push(piece.clone());
        }
    }
    let gap = |a: Point3, b: Point3, tol: f64| a.distance(b) <= tol;
    // The faces, cut back (first: the sheet faces the way they do).
    let mut sheets: Vec<Solid> = Vec::new();
    for (f, face) in solid.faces.iter().enumerate() {
        let mut loops = Vec::new();
        for walk in &face.loops {
            let mut pieces: Vec<Piece> = Vec::new();
            for step in walk {
                let piece = match step.walk {
                    Walk::Edge { edge, reversed } => match by_edge.get(&edge) {
                        Some(&b) => {
                            let blend = &blends[b];
                            let side = usize::from(blend.faces[1] == f);
                            Piece {
                                curve: blend.rails[side].clone(),
                                range: blend.keep[side],
                                reversed,
                                pcurve: blend.pcurves[side].clone(),
                                tolerance: (blend.off[side] * 1.5).max(size * 1e-9),
                                name: Some(format!("{id}/{}/rail{side}", named(solid, edge))),
                                also: Vec::new(),
                                smooth: true,
                            }
                        }
                        None => {
                            let e = &solid.edges[edge];
                            let range = (
                                trims.get(&(edge, 0)).copied().unwrap_or(e.range.0),
                                trims.get(&(edge, 1)).copied().unwrap_or(e.range.1),
                            );
                            Piece {
                                curve: e.curve.clone(),
                                range,
                                reversed,
                                pcurve: step.pcurve.clone(),
                                tolerance: e.tolerance,
                                name: e.name.clone(),
                                also: e.also.clone(),
                                smooth: e.smooth,
                            }
                        }
                    },
                    Walk::Pole { .. } => {
                        bail!("a face with a pole beside a blend is not blended yet")
                    }
                };
                pieces.push(piece);
            }
            // Where a blend ends into this face, its end closes the gap
            // between the two edges cut back.
            let n = pieces.len();
            let mut closed = Vec::with_capacity(n + 2);
            for k in 0..n {
                let (here, next) = (&pieces[k], &pieces[(k + 1) % n]);
                closed.push(here.clone());
                let (a, z) = (here.stop(), next.start());
                let tol = size * 1e-6 + here.tolerance + next.tolerance;
                if gap(a, z, tol) {
                    continue;
                }
                let ends = into.get(&f).map(Vec::as_slice).unwrap_or(&[]);
                let fill = ends.iter().find_map(|end| {
                    let reach = tol + end.tolerance + size * 1e-6;
                    if gap(end.start(), a, reach) && gap(end.stop(), z, reach) {
                        Some(end.clone())
                    } else if gap(end.stop(), a, reach) && gap(end.start(), z, reach) {
                        Some(Piece {
                            reversed: true,
                            ..end.clone()
                        })
                    } else {
                        None
                    }
                });
                let fill = fill.with_context(|| {
                    format!(
                        "a gap is left in face {:?} at ({:.3}, {:.3}, {:.3})",
                        face.name, a.x, a.y, a.z
                    )
                })?;
                closed.push(fill);
            }
            loops.push(closed);
        }
        sheets.push(face_sheet(
            face.surface.clone(),
            face.outward,
            face.name.clone(),
            face.also.clone(),
            loops,
        ));
    }
    // The blends' own faces.
    for (b, blend) in blends.iter().enumerate() {
        let name = named(solid, blend.edge);
        let iso =
            |a: Point2, z: Point2| -> anyhow::Result<Arc<Curve2>> { Ok(Arc::new(line(a, z)?)) };
        let rail = |side: usize, reversed: bool| -> anyhow::Result<Piece> {
            let v = if side == 0 { 0.0 } else { 1.0 };
            Ok(Piece {
                curve: blend.rails[side].clone(),
                range: blend.keep[side],
                reversed,
                pcurve: iso(Point2::new(0.0, v), Point2::new(1.0, v))?,
                tolerance: (blend.off[side] * 1.5).max(size * 1e-9),
                name: Some(format!("{id}/{name}/rail{side}")),
                also: Vec::new(),
                smooth: true,
            })
        };
        let end = |k: usize, reversed: bool| -> anyhow::Result<Piece> {
            match blend.ends[k] {
                End::Into { .. } | End::Open { .. } => {
                    let u = if k == 0 { 0.0 } else { 1.0 };
                    Ok(Piece {
                        curve: blend.end_curves[k].clone(),
                        range: (0.0, 1.0),
                        reversed,
                        pcurve: iso(Point2::new(u, 0.0), Point2::new(u, 1.0))?,
                        tolerance: size * 1e-9,
                        name: Some(format!("{id}/{name}/end{k}")),
                        also: Vec::new(),
                        smooth: false,
                    })
                }
                End::Corner { .. } => {
                    let u = if k == 0 {
                        blend.keep[0].0
                    } else {
                        blend.keep[0].1
                    };
                    Ok(Piece {
                        curve: cuts[b][k].clone().context("a cut at the corner")?,
                        range: (0.0, 1.0),
                        reversed,
                        pcurve: iso(Point2::new(u, 0.0), Point2::new(u, 1.0))?,
                        tolerance: size * 1e-9,
                        name: Some(format!("{id}/{name}/cut{k}")),
                        also: Vec::new(),
                        smooth: true,
                    })
                }
            }
        };
        let pieces = vec![
            rail(0, false)?,
            end(1, false)?,
            rail(1, true)?,
            end(0, true)?,
        ];
        sheets.push(face_sheet(
            blend.surface.clone(),
            true,
            Some(format!("{id}/{name}")),
            Vec::new(),
            vec![pieces],
        ));
    }
    sheets.extend(patches);
    let within = size * 1e-6;
    let (out, closed) = workpiece_boolean::stitched_splitting(&sheets, within)
        .context("sewing the blends to the faces")?;
    Ok((out, closed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block's top edges, all four rounded with their corners — the
    /// four meet two at a time — must close; and a G2 blend of one edge
    /// of a box, running into the faces at its ends.
    #[test]
    fn a_box_edge_is_blended_to_curvature_and_closes() {
        let block = workpiece_boolean::block(
            "b",
            Point3::ZERO,
            [Point3::X, Point3::Y, Point3::Z],
            [4.0, 3.0, 2.0],
        )
        .unwrap();
        // The edge along x at the top front (y = 0, z = 2).
        let edge = block
            .edges
            .iter()
            .position(|e| {
                let (a, b) = (e.point(e.range.0), e.point(e.range.1));
                (a.y.abs() + b.y.abs()) < 1e-9 && (a.z - 2.0).abs() + (b.z - 2.0).abs() < 1e-9
            })
            .unwrap();
        let size = |_: f64| 0.5;
        for order in [Order::Circular, Order::Curvature, Order::Flow] {
            for by in [By::Radius, By::Width, By::Distance] {
                let (out, closed) =
                    blended(&block, &[Picked { edge, size: &size }], by, order, "r")
                        .unwrap_or_else(|e| panic!("{order:?} {by:?}: {e:#}"));
                assert!(closed, "{order:?} {by:?}");
                let volume = workpiece_boolean::measure(&out).volume;
                assert!(volume < 24.0 && volume > 23.5, "{order:?} {by:?}: {volume}");
                if order == Order::Circular && by == By::Radius {
                    // A quarter of a circle off a square corner.
                    let cut = 0.25 * (1.0 - std::f64::consts::FRAC_PI_4) * 4.0;
                    assert!((volume - (24.0 - cut)).abs() < 1e-4, "{volume}");
                }
            }
        }
    }
}
