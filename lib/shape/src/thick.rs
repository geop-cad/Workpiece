//! What growing, shrinking, shelling and thickening are made of: the
//! surface a fixed way off another, and the slab between a face and
//! that.
//!
//! A body grown by `d` is every point within `d` of it, shrunk every
//! point at least `d` inside it, and a shell's wall every point of the
//! body within `d` of its faces: all of them are the body with, or
//! without, the points within `d` of its faces, edges and corners. Those
//! are built here — a face's *slab* (between it and the surface `d` off
//! it), an edge's *tube*, a corner's ball — and combined as bodies are.
//!
//! The surface off another is fitted in that surface's own splines (its
//! degrees, knots and weights), with more knots wherever that is not
//! close enough: the surface off a plane, a cylinder, a ball, a cone or
//! a torus is one of the same kind and is met exactly, and any other as
//! closely as asked.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use anyhow::{Context, ensure};
use workpiece_boolean::Solid;
use workpiece_boolean::model::{Edge, Face, Use, Vertex, Walk};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface};

/// The surface that is `surface` moved `off` along its normal ∂u × ∂v
/// everywhere, to within `within`.
///
/// Where that is not one of the same kind (the surface off a spheroid,
/// say), its splines of the surface's own degree would take many more
/// knots to come that close, and everything made of it is the slower
/// for them: it is fitted of splines of a higher degree instead, which
/// come as close with far fewer.
pub fn offset_surface(
    surface: &NurbsSurface,
    off: &dyn Fn(Point3) -> f64,
    within: f64,
) -> anyhow::Result<NurbsSurface> {
    let moved = |u: f64, v: f64| {
        let at = surface.point_at(u, v);
        at + surface.normal_at(Point2::new(u, v)) * off(at)
    };
    moved_surface(surface, &moved, within)
}

/// The surface that is at `moved(u, v)` over the (u, v) of `surface`, about
/// as far from it everywhere: see [`offset_surface`].
pub(crate) fn moved_surface(
    surface: &NurbsSurface,
    moved: &dyn Fn(f64, f64) -> Point3,
    within: f64,
) -> anyhow::Result<NurbsSurface> {
    let (p, q) = surface.degrees();
    let (ku, kv) = surface.knots();
    let weight = weight_of(surface)?;
    let few = 2 * (ku.len() + kv.len()) + 64;
    let plain = crate::fit::surface(
        (p, q),
        (ku.to_vec(), kv.to_vec()),
        &weight,
        moved,
        within,
        few,
    )?;
    if plain.stopped == crate::fit::Stopped::Within {
        return Ok(plain.surface);
    }
    // (Each knot inside as many times more as the degree is raised: the
    // surface's own splines are among these, as smooth as they were.)
    const HIGHER: usize = 5;
    let raised = |degree: usize, knots: &[f64]| -> Vec<f64> {
        let more = HIGHER.saturating_sub(degree);
        let mut out = Vec::new();
        let mut k = 0;
        while k < knots.len() {
            let same = knots[k..].iter().take_while(|x| **x == knots[k]).count();
            out.extend(std::iter::repeat_n(knots[k], same + more));
            k += same;
        }
        out
    };
    let degrees = (p.max(HIGHER), q.max(HIGHER));
    let knots = (raised(p, ku), raised(q, kv));
    close_enough(
        crate::fit::surface(degrees, knots, &weight, moved, within, 600)?,
        within,
    )
}

/// `surface`'s own weight as a function of (u, v): what its weighted
/// coordinates are scaled by.
fn weight_of(surface: &NurbsSurface) -> anyhow::Result<impl Fn(f64, f64) -> f64> {
    let (p, q) = surface.degrees();
    let (ku, kv) = surface.knots();
    let (nu, nv) = surface.counts();
    let weigh = NurbsSurface::new(
        p,
        q,
        ku.to_vec(),
        kv.to_vec(),
        nu,
        nv,
        surface
            .weights()
            .iter()
            .map(|w| Point3::new(*w, 0.0, 0.0))
            .collect(),
        None,
    )?;
    Ok(move |u: f64, v: f64| weigh.point_at(u, v).x)
}

/// The surface that is at `moved(u, v)` over the (u, v) of `surface`,
/// to within `within`: over `surface`'s own knots, and more where it
/// takes them.
pub fn refit(
    surface: &NurbsSurface,
    moved: &dyn Fn(f64, f64) -> Point3,
    within: f64,
) -> anyhow::Result<NurbsSurface> {
    let (ku, kv) = surface.knots();
    let weight = weight_of(surface)?;
    let knots = (ku.to_vec(), kv.to_vec());
    let fitted = crate::fit::surface(surface.degrees(), knots, &weight, moved, within, 600)?;
    close_enough(fitted, within)
}

/// The surface of `fitted`, if it is what was asked for: within
/// `within`, or with as many knots as it may have and no farther off
/// than sixteen times that (as a curve fitted to what is itself known
/// only so closely is taken, see [`crate::fit::How::settles`]).
fn close_enough(fitted: crate::fit::Surfaced, within: f64) -> anyhow::Result<NurbsSurface> {
    use crate::fit::Stopped;
    let near = match fitted.stopped {
        Stopped::Within => true,
        Stopped::Most => fitted.off <= within * 16.0,
        Stopped::Settled | Stopped::Passes => false,
    };
    ensure!(
        near,
        "a surface could not be moved off itself closely enough (it is {:.3e} off, {:.3e} asked)",
        fitted.off,
        within
    );
    Ok(fitted.surface)
}

/// The edge's own curve from `range.0` to `range.1` and the curve
/// `other` beside it, as two curves over the same knots (the edge's,
/// and more where `other` asks for them): what a ruled face between the
/// two is laid on.
fn pair(
    curve: &Curve3,
    range: (f64, f64),
    other: &dyn Fn(f64) -> Point3,
    within: f64,
) -> anyhow::Result<(Curve3, Curve3)> {
    let degree = curve.degree();
    let slack = (range.1 - range.0) * 1e-9;
    let mut knots = vec![range.0; degree + 1];
    let theirs = curve.knots();
    let mut k = 0;
    while k < theirs.len() {
        let same = theirs[k..].iter().take_while(|v| **v == theirs[k]).count();
        if theirs[k] > range.0 + slack && theirs[k] < range.1 - slack {
            knots.extend(std::iter::repeat_n(theirs[k], same.min(degree)));
        }
        k += same;
    }
    knots.extend(std::iter::repeat_n(range.1, degree + 1));
    let weigh = Curve3::new(
        degree,
        theirs.to_vec(),
        curve
            .weights()
            .iter()
            .map(|w| Point3::new(*w, 0.0, 0.0))
            .collect(),
        None,
    )?;
    let weight = |t: f64| weigh.point_at(t).x;
    // Both over the same knots: a section is the edge's point and the
    // other curve's, and it is the other curve the fit is looked at by.
    let how = crate::fit::How {
        degree,
        range,
        looked: &[0.29, 0.71],
        apart: &|_, truth, fitted| {
            crate::fit::point(&fitted[1]).distance(crate::fit::point(&truth[1]))
        },
        within,
        passes: 14,
        most: 800,
        // (Off on both sides of a knot, what it is moved to has a kink
        // there — where the foot of a surface goes from one of its
        // pieces to the next: the curve is let to have one too.)
        kinks: true,
        // (What it is moved to is itself known only so closely — the
        // foot of a surface fitted to as much.)
        settles: true,
    };
    let mut section = |t: f64| -> anyhow::Result<Vec<crate::fit::H>> {
        let w = weight(t);
        let weighed = |x: Point3| [x.x * w, x.y * w, x.z * w, w];
        Ok(vec![weighed(curve.point_at(t)), weighed(other(t))])
    };
    let made =
        crate::fit::sections(&how, knots, &mut section).context("an edge could not be moved")?;
    // (As many knots as it may have, or as near as it gets: that is it.
    // Put through as often as it may be and still off: not close
    // enough.)
    ensure!(
        made.stopped != crate::fit::Stopped::Passes,
        "an edge could not be moved off itself closely enough"
    );
    let curve_of = |k: usize| -> anyhow::Result<Curve3> {
        let (points, weights): (Vec<Point3>, Vec<f64>) = made
            .control
            .iter()
            .map(|section| (crate::fit::point(&section[k]), section[k][3]))
            .unzip();
        Ok(Curve3::new(
            degree,
            made.knots.clone(),
            points,
            Some(weights),
        )?)
    };
    Ok((curve_of(0)?, curve_of(1)?))
}

/// The slab of face `face` of `solid`: the solid between the face and
/// the surface `distance` off it — out of the body for a distance more
/// than nothing, into it for less. Its faces are called `{id}/near`
/// (the face itself), `{id}/far` and `{id}/side{k}`.
pub fn slab(solid: &Solid, face: usize, distance: f64, id: &str) -> anyhow::Result<Solid> {
    ensure!(distance != 0.0, "a slab is of some thickness");
    slab_by(solid, face, &|_| distance, id)
}

/// As [`slab`], between the face and the surface that is off it by
/// what `by` says at each point of it — all out of the body or all into
/// it; where that is nothing (along an edge the face turns about), the
/// slab comes to an edge.
pub fn slab_by(
    solid: &Solid,
    face: usize,
    by: &dyn Fn(Point3) -> f64,
    id: &str,
) -> anyhow::Result<Solid> {
    let f = &solid.faces[face];
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let within = size * 1e-9;
    // Nothing, as near as matters.
    let none = within * 16.0;
    // Which way: the same all over the face.
    let ways: Vec<f64> = f
        .loops
        .iter()
        .flatten()
        .flat_map(|step| {
            let (a, b) = solid.span(step);
            (0..=4).map(move |k| {
                let uv = step.pcurve.point_at(a + (b - a) * f64::from(k) / 4.0);
                by(f.surface.point_at(uv.x, uv.y))
            })
        })
        .collect();
    let first = ways.iter().find(|d| d.abs() > none);
    let out_of = *first.context("a slab is of some thickness")? > 0.0;
    ensure!(
        ways.iter().all(|d| d.abs() <= none || (*d > 0.0) == out_of),
        "the face would be moved out of the body here and into it there"
    );
    // Along the surface's own normal.
    let flip = if f.outward { 1.0 } else { -1.0 };
    let off = if out_of == f.outward { 1.0 } else { -1.0 };
    let far = Arc::new(offset_surface(&f.surface, &|p| by(p) * flip, within)?);
    // As far off as the face is round, all of it comes to one point (a
    // ball's face to its centre): the slab is what is between the face
    // and that point.
    {
        let ((u0, u1), (v0, v1)) = far.domain();
        let at = |i: usize, j: usize| {
            far.point_at(
                u0 + (u1 - u0) * i as f64 / 6.0,
                v0 + (v1 - v0) * j as f64 / 6.0,
            )
        };
        let centre = at(3, 3);
        if (0..=6).all(|i| (0..=6).all(|j| at(i, j).distance(centre) <= none)) {
            return fan_to(solid, face, centre, off, id);
        }
    }
    // That far off, the face has to be a face still: not turned inside
    // out (further off than it bends).
    let mut inside_out = false;
    for step in f.loops.iter().flatten() {
        let (a, b) = solid.span(step);
        for k in 0..=8 {
            let uv = step
                .pcurve
                .point_at(a + (b - a) * (f64::from(k) + 0.5) / 9.0);
            // (Where the face comes to a point, a little way in from
            // it: the surface fitted off it comes to its point only as
            // nearly as it is fitted, and has no normal to tell by
            // there. So too where only the moved face comes to a point
            // — a torus grown until its hole closes to one — but not
            // a little way in: it has turned there, not folded over.)
            let ((u0, u1), (v0, v1)) = f.surface.domain();
            let pointed = |s: &NurbsSurface, uv: Point2| {
                let (_, du, dv) = s.derivatives_at(uv.x, uv.y);
                let large = (du * (u1 - u0)).length().max((dv * (v1 - v0)).length());
                du.cross(dv).length() * (u1 - u0) * (v1 - v0) <= 1e-6 * large * large
            };
            let aside = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].map(|(x, y)| {
                Point2::new(
                    (uv.x + x * (u1 - u0) * 1e-2).clamp(u0, u1),
                    (uv.y + y * (v1 - v0) * 1e-2).clamp(v0, v1),
                )
            });
            let uv = if pointed(&f.surface, uv) {
                uv + (Point2::new(u0 + u1, v0 + v1) / 2.0 - uv) * 1e-3
            } else if pointed(&far, uv)
                && let Some(near) = aside.into_iter().find(|near| !pointed(&far, *near))
            {
                near
            } else {
                uv
            };
            inside_out |= by(f.surface.point_at(uv.x, uv.y)).abs() > none
                && far.normal_at(uv).dot(f.surface.normal_at(uv)) <= 0.0;
        }
    }
    if inside_out {
        // A round as far off as its axis, or further: what is between
        // it and its axis. (What is past the axis is [`past_axis`].)
        if let Ok(round) = crate::thread::cylinder(solid, face) {
            let foot = |p: Point3| round.origin + round.axis * (p - round.origin).dot(round.axis);
            let to_axis = f.loops.iter().flatten().all(|step| {
                let (a, _) = solid.span(step);
                let uv = step.pcurve.point_at(a);
                let p = f.surface.point_at(uv.x, uv.y);
                let moved = far.point_at(uv.x, uv.y);
                (moved - p).dot(foot(p) - p) > 0.0 && moved.distance(p) >= round.radius - none
            });
            if to_axis {
                return wedge_to(solid, face, &foot, id);
            }
        }
        // A round of any other run (about a rim, in a root): what is
        // between it and the curve it is round about.
        if let Some((radius, to)) = spine(solid, face, off) {
            let reaches = f.loops.iter().flatten().all(|step| {
                let (a, _) = solid.span(step);
                let uv = step.pcurve.point_at(a);
                let p = f.surface.point_at(uv.x, uv.y);
                far.point_at(uv.x, uv.y).distance(p) >= radius - none
            });
            if reaches {
                return wedge_to(solid, face, &to, id);
            }
        }
        // A cone moved in past its tip: the moved cone comes to a tip
        // of its own, lower on the axis, and what would be beyond it —
        // the cone crossing itself — is no part of it.
        if let Some((tipped, normals_meet)) = to_own_tip(&f.surface, &far, none) {
            let tipped = Arc::new(tipped);
            let sound = f.loops.iter().flatten().all(|step| {
                let (a, b) = solid.span(step);
                (0..=8).all(|k| {
                    let uv = step
                        .pcurve
                        .point_at(a + (b - a) * (f64::from(k) + 0.5) / 9.0);
                    tipped.normal_at(uv).dot(f.surface.normal_at(uv)) > 0.0
                })
            });
            if sound {
                let slab = slab_between(solid, face, tipped, off, id)?;
                let Some(centre) = normals_meet else {
                    return Ok(slab);
                };
                // A frustum's: its side from the small rim goes to the
                // moved cone's tip, short of where the rim's normals
                // meet; what those pass through past it is between that
                // side and the point they meet at.
                return fanned_on(slab, centre, id);
            }
        }
        // A prism's side moved further in than it bends in places: the
        // moved side, its swallowtails cut off.
        if let Some(made) = swallowtailed(solid, face, by, id) {
            return made;
        }
        anyhow::bail!("the face bends more tightly than it is thickened: that is not made yet");
    }
    slab_between(solid, face, far, off, id)
}

/// The slab of a prism's side moved further off than it bends in
/// places: of face `face` of `solid`, straight one way — each line
/// across it straight, the same way, and its normal the same all along
/// it — and bounded by two of those lines and two sections square to
/// them (or closed around on itself), moved off by what `by` says, the
/// same all over it.
///
/// Its section moved that far turns back on itself wherever the face
/// bends more tightly than that, in a swallowtail: two cusps and a loop
/// between them, the moved curve crossing itself before and after. What
/// the face's normals pass through on their way that far is bounded by
/// the moved curve only up to where it crosses itself, from both sides:
/// past that crossing, everything between the face and the line across
/// it there. So the slab is made of the face's pieces between the
/// crossings, each moved off as it is (it does not turn back), and of
/// the pieces each swallowtail comes from, each with what is between it
/// and the line through its crossing; the moved face meets itself in a
/// sharp edge along that line.
///
/// `None` for a face that is no such side, or that turns back on itself
/// otherwise: at its own edge, where no crossing is (its normals pass
/// through more there), or in loops within loops.
fn swallowtailed(
    solid: &Solid,
    face: usize,
    by: &dyn Fn(Point3) -> f64,
    id: &str,
) -> Option<anyhow::Result<Solid>> {
    use workpiece_boolean::{Op, combine};
    let f = &solid.faces[face];
    let surface = &f.surface;
    let ((u0, u1), (v0, v1)) = surface.domain();
    let (p, q) = surface.degrees();
    let (nu, nv) = surface.counts();
    let (lo, hi) = solid.extent();
    let size = (hi - lo).length();
    let none = size * 1e-9 * 16.0;
    // Straight along u (or else along v): the section is a row of its
    // control points, the other row that one moved by `w`.
    let along_u = p == 1 && nu == 2;
    if !along_u && !(q == 1 && nv == 2) {
        return None;
    }
    let (ku, kv) = surface.knots();
    let points = surface.control_points();
    let weights = surface.weights();
    let (degree, knots, count) = if along_u {
        (q, kv.to_vec(), nv)
    } else {
        (p, ku.to_vec(), nu)
    };
    let index = |row: usize, k: usize| if along_u { row * nv + k } else { k * nv + row };
    let row = |r: usize| -> (Vec<Point3>, Vec<f64>) {
        (0..count)
            .map(|k| (points[index(r, k)], weights[index(r, k)]))
            .unzip()
    };
    let (first, w0) = row(0);
    let (second, w1) = row(1);
    let w = second[0] - first[0];
    let way = w.try_normalize()?;
    let same_row = (0..count).all(|k| {
        (second[k] - first[k] - w).length() <= none
            && (w1[k] - w0[k]).abs() <= 1e-12 * w0[k].abs()
            && (first[k] - first[0]).dot(way).abs() <= none
    });
    if !same_row {
        return None;
    }
    // (Its edges on the rim of its domain: the lines and sections that
    // bound it, not trimmed otherwise.)
    let on_rim = |uv: Point2| {
        let ends = 1e-9;
        (uv.x - u0).abs() <= ends * (u1 - u0)
            || (uv.x - u1).abs() <= ends * (u1 - u0)
            || (uv.y - v0).abs() <= ends * (v1 - v0)
            || (uv.y - v1).abs() <= ends * (v1 - v0)
    };
    let mut distances = Vec::new();
    for step in f.loops.iter().flatten() {
        let (a, b) = solid.span(step);
        for k in 0..=8 {
            let uv = step.pcurve.point_at(a + (b - a) * f64::from(k) / 8.0);
            if !on_rim(uv) {
                return None;
            }
            distances.push(by(surface.point_at(uv.x, uv.y)));
        }
    }
    let flip = if f.outward { 1.0 } else { -1.0 };
    let off = distances.first()? * flip;
    if distances.iter().any(|d| (d * flip - off).abs() > none) {
        return None;
    }
    // The section, along t, and where it is moved to.
    let (t0, t1) = if along_u { (v0, v1) } else { (u0, u1) };
    let uv = |t: f64| {
        if along_u {
            Point2::new(u0, t)
        } else {
            Point2::new(t, v0)
        }
    };
    let at = |t: f64| {
        let uv = uv(t);
        surface.point_at(uv.x, uv.y)
    };
    let moved = |t: f64| at(t) + surface.normal_at(uv(t)) * off;
    let closed = at(t0).distance(at(t1)) <= none;
    // (In the plane square to the lines.)
    let (e1, e2) = way.any_orthonormal_pair();
    let flat = |x: Point3| Point2::new(x.dot(e1), x.dot(e2));
    let spans = knots.windows(2).filter(|k| k[1] > k[0]).count();
    let n = (64 * spans).max(512);
    let t_of = |k: usize| t0 + (t1 - t0) * k as f64 / n as f64;
    let section: Vec<Point2> = (0..=n).map(|k| flat(at(t_of(k)))).collect();
    let offset: Vec<Point2> = (0..=n).map(|k| flat(moved(t_of(k)))).collect();
    // Where the moved section runs back against the section.
    let back: Vec<bool> = (0..n)
        .map(|k| (offset[k + 1] - offset[k]).dot(section[k + 1] - section[k]) < 0.0)
        .collect();
    // Each run of those (around the seam too, of a closed face).
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut k = 0;
    while k < n {
        if back[k] {
            let start = k;
            while k < n && back[k] {
                k += 1;
            }
            runs.push((start, k));
        } else {
            k += 1;
        }
    }
    if closed && runs.len() > 1 && runs[0].0 == 0 && runs[runs.len() - 1].1 == n {
        let last = runs.pop()?;
        runs[0].0 = last.0;
    }
    if runs.is_empty() {
        return None;
    }
    // How far along the section from k to l, the way it runs (around
    // the seam, for a closed face).
    let ahead = |k: usize, l: usize| if l >= k { l - k } else { l + n - k };
    if !closed && runs.iter().any(|r| r.0 > r.1) {
        return None;
    }
    // Where the moved section crosses itself.
    let crossing = |i: usize, j: usize| -> Option<(f64, f64)> {
        let (a, b) = (offset[i], offset[i + 1]);
        let (c, d) = (offset[j], offset[j + 1]);
        let (r, s) = (b - a, d - c);
        let den = r.perp_dot(s);
        if den.abs() <= f64::MIN_POSITIVE {
            return None;
        }
        let x = (c - a).perp_dot(s) / den;
        let y = (c - a).perp_dot(r) / den;
        ((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)).then_some((x, y))
    };
    let mut loops: Vec<(f64, f64)> = Vec::new();
    for &(start, end) in &runs {
        // The nearest crossing before the run with one after it.
        let mut best: Option<(usize, f64, f64)> = None;
        for back in 1..n {
            let i = (start + n - back) % n;
            if !closed && i >= start {
                break;
            }
            if best.is_some_and(|b| back > b.0) {
                break;
            }
            for on in 0..n - back {
                let j = (end + on) % n;
                if !closed && j < end {
                    break;
                }
                let length = back + ahead(start, j);
                if best.is_some_and(|b| length >= b.0) || length >= n - 1 {
                    break;
                }
                if let Some((x, y)) = crossing(i, j) {
                    let (a, b) = (
                        t_of(i) + (t_of(i + 1) - t_of(i)) * x,
                        t_of(j) + (t_of(j + 1) - t_of(j)) * y,
                    );
                    best = Some((length, a, b));
                }
            }
        }
        let (_, a, b) = best?;
        loops.push((a, b));
    }
    // Each crossing as nearly as it is: the moved section at a and at b
    // the same point.
    let span = t1 - t0;
    let wrap = |t: f64| {
        if closed {
            t0 + (t - t0).rem_euclid(span)
        } else {
            t.clamp(t0, t1)
        }
    };
    let on = |t: f64| flat(moved(wrap(t)));
    let h = span * 1e-7;
    let pace = |t: f64| (on(t + h) - on(t - h)) / (2.0 * h);
    for (a, b) in &mut loops {
        for _ in 0..50 {
            let miss = on(*a) - on(*b);
            if miss.length() <= size * 1e-15 {
                break;
            }
            let (da, db) = (pace(*a), -pace(*b));
            let det = da.perp_dot(db);
            if det.abs() <= f64::MIN_POSITIVE {
                return None;
            }
            // (Solving da·x + db·y = −miss.)
            *a = wrap(*a - miss.perp_dot(db) / det);
            *b = wrap(*b + miss.perp_dot(da) / det);
        }
        if on(*a).distance(on(*b)) > none {
            return None;
        }
    }
    // The loops apart, one after the other around the section.
    let place = |t: f64| (t - t0) / span;
    loops.sort_by(|x, y| place(x.0).total_cmp(&place(y.0)));
    let length = |(a, b): (f64, f64)| (place(b) - place(a)).rem_euclid(1.0);
    for k in 0..loops.len() {
        let next = loops[(k + 1) % loops.len()];
        if loops.len() > 1 && length((loops[k].0, next.0)) < length(loops[k]) {
            return None;
        }
    }
    // Each piece of the face the loop comes from has to be seen from
    // the crossing's line all of it, each point once.
    for &(a, b) in &loops {
        let cross = on(a);
        let sides: Vec<f64> = (0..=64)
            .map(|k| {
                let t = a + length((a, b)) * span * f64::from(k) / 64.0;
                let (_, du, dv) = surface.derivatives_at(uv(wrap(t)).x, uv(wrap(t)).y);
                let tangent = flat(if along_u { dv } else { du });
                (flat(at(wrap(t))) - cross).perp_dot(tangent)
            })
            .collect();
        if !(sides.iter().all(|s| *s > 0.0) || sides.iter().all(|s| *s < 0.0)) {
            return None;
        }
    }
    // The pieces, from one crossing to the next: moved, or to the line.
    let mut pieces: Vec<(f64, f64, Option<Point3>)> = Vec::new();
    for k in 0..loops.len() {
        let (a, b) = loops[k];
        let line = moved(a) * 0.5 + moved(b) * 0.5;
        pieces.push((a, b, Some(line)));
        if closed {
            pieces.push((b, loops[(k + 1) % loops.len()].0, None));
        }
    }
    if !closed {
        pieces.push((t0, loops[0].0, None));
        for k in 0..loops.len() {
            let to = loops.get(k + 1).map_or(t1, |next| next.0);
            pieces.push((loops[k].1, to, None));
        }
    }
    let made = (|| -> anyhow::Result<Solid> {
        let rows = [
            Curve3::new(degree, knots.clone(), first, Some(w0))?,
            Curve3::new(degree, knots.clone(), second, Some(w1))?,
        ];
        let mut all = Solid::default();
        let mut k = 0;
        for (a, b, line) in pieces {
            // (Around the seam, in two.)
            let parts = if b > a {
                vec![(a, b)]
            } else {
                vec![(a, t1), (t0, b)]
            };
            for (a, b) in parts {
                if b - a <= span * 1e-12 {
                    continue;
                }
                let [r0, r1] = [rows[0].trimmed(a, b)?, rows[1].trimmed(a, b)?];
                let m = r0.control_points().len();
                let (mut points, mut weights) = (vec![Point3::ZERO; 2 * m], vec![0.0; 2 * m]);
                for (r, curve) in [&r0, &r1].into_iter().enumerate() {
                    for j in 0..m {
                        let i = if along_u { r * m + j } else { j * 2 + r };
                        points[i] = curve.control_points()[j];
                        weights[i] = curve.weights()[j];
                    }
                }
                let straight = if along_u { (u0, u1) } else { (v0, v1) };
                let straight = vec![straight.0, straight.0, straight.1, straight.1];
                let piece = if along_u {
                    NurbsSurface::new(
                        1,
                        degree,
                        straight,
                        r0.knots().to_vec(),
                        2,
                        m,
                        points,
                        Some(weights),
                    )?
                } else {
                    NurbsSurface::new(
                        degree,
                        1,
                        r0.knots().to_vec(),
                        straight,
                        m,
                        2,
                        points,
                        Some(weights),
                    )?
                };
                let pid = format!("{id}/p{k}");
                k += 1;
                let mut sheet = crate::surface::whole(&Arc::new(piece), &pid)?;
                sheet.faces[0].outward = f.outward;
                let slab = match line {
                    None => slab_by(&sheet, 0, by, &pid)?,
                    Some(line) => {
                        let foot = |x: Point3| line + way * (x - line).dot(way);
                        wedge_to(&sheet, 0, &foot, &pid)?
                    }
                };
                all = if all.is_empty() {
                    slab
                } else {
                    combine(Op::Union, &all, &slab)
                        .context("putting the pieces of a slab together")?
                        .solid
                };
            }
        }
        Ok(all)
    })();
    Some(made)
}

/// The solid `face` of `solid` sweeps as it is moved by `by` without
/// turning: between the face and itself that far on, its sides along
/// the move. All of the face has to move out of the body, or all into
/// it (along its edges it may slide in itself). Its faces are called as
/// a [`slab`]'s; the second value says whether it is out of the body.
pub fn slab_along(
    solid: &Solid,
    face: usize,
    by: Point3,
    id: &str,
) -> anyhow::Result<(Solid, bool)> {
    let f = &solid.faces[face];
    ensure!(by.length() > 0.0 && by.is_finite(), "moved by some way");
    let flip = if f.outward { 1.0 } else { -1.0 };
    let mut ways = Vec::new();
    for step in f.loops.iter().flatten() {
        let (a, b) = solid.span(step);
        for k in 0..=8 {
            let uv = step.pcurve.point_at(a + (b - a) * f64::from(k) / 8.0);
            ways.push(f.surface.normal_at(uv).dot(by) * flip);
        }
    }
    let none = by.length() * 1e-9;
    let first = ways.iter().find(|d| d.abs() > none);
    let out_of = *first.context("the face would only slide in itself")? > 0.0;
    ensure!(
        ways.iter().all(|d| d.abs() <= none || (*d > 0.0) == out_of),
        "the face would be moved out of the body here and into it there"
    );
    let surface = &f.surface;
    let (p, q) = surface.degrees();
    let (ku, kv) = surface.knots();
    let (nu, nv) = surface.counts();
    let far = NurbsSurface::new(
        p,
        q,
        ku.to_vec(),
        kv.to_vec(),
        nu,
        nv,
        surface.control_points().iter().map(|c| *c + by).collect(),
        Some(surface.weights().to_vec()),
    )?;
    let off = if out_of == f.outward { 1.0 } else { -1.0 };
    Ok((slab_between(solid, face, Arc::new(far), off, id)?, out_of))
}

/// The stretch of `surface` from `range.0` to `range.1` of its v (or,
/// not `along_v`, its u), laid out over all of that parameter's domain:
/// the surface itself there, with the control points of that stretch
/// alone. A stretch that runs on past the end of the domain goes on
/// from its start, where the surface closes on itself (to within
/// `within`). `None` where that cannot be had.
pub(crate) fn stretch(
    surface: &NurbsSurface,
    along_v: bool,
    range: (f64, f64),
    within: f64,
) -> Option<NurbsSurface> {
    let (degrees, knots, counts) = (surface.degrees(), surface.knots(), surface.counts());
    let (degree, knots, rows, across) = if along_v {
        (degrees.1, knots.1, counts.0, counts.1)
    } else {
        (degrees.0, knots.0, counts.1, counts.0)
    };
    let (lo, hi) = (knots[degree], knots[across]);
    let (from, to) = range;
    if !(from >= lo && from < hi && to > from && to - from <= hi - lo) {
        return None;
    }
    let at = |row: usize, k: usize| {
        if along_v {
            row * counts.1 + k
        } else {
            k * counts.1 + row
        }
    };
    // Each row as a curve in weighted coordinates (x·w, y·w, z·w) and
    // the weights as a curve beside it: both are cut alike.
    let mut pieces: Vec<(Vec<Point3>, Vec<f64>)> = Vec::with_capacity(rows);
    let mut cut_knots: Option<Vec<f64>> = None;
    for row in 0..rows {
        let weighted: Vec<Point3> = (0..across)
            .map(|k| surface.control_points()[at(row, k)] * surface.weights()[at(row, k)])
            .collect();
        let weights: Vec<Point3> = (0..across)
            .map(|k| Point3::new(surface.weights()[at(row, k)], 0.0, 0.0))
            .collect();
        let whole = Curve3::new(degree, knots.to_vec(), weighted, None).ok()?;
        let beside = Curve3::new(degree, knots.to_vec(), weights, None).ok()?;
        let cut = |curve: &Curve3| -> Option<(Vec<Point3>, Vec<f64>)> {
            if to <= hi {
                let piece = curve.trimmed(from, to).ok()?;
                return Some((piece.control_points().to_vec(), piece.knots().to_vec()));
            }
            // To the end, and on from the start: one curve, where the
            // two meet in one point.
            let first = curve.trimmed(from, hi).ok()?;
            let second = curve.trimmed(lo, to - (hi - lo)).ok()?;
            let (a, b) = (first.control_points(), second.control_points());
            if a[a.len() - 1].distance(b[0]) > within {
                return None;
            }
            let mut points = a.to_vec();
            points.extend_from_slice(&b[1..]);
            let mut all = first.knots()[..first.knots().len() - 1].to_vec();
            all.extend(second.knots()[degree + 1..].iter().map(|k| k + (hi - lo)));
            Some((points, all))
        };
        let (points, cut_at) = cut(&whole)?;
        let (beside, _) = cut(&beside)?;
        let weights: Vec<f64> = beside.iter().map(|w| w.x).collect();
        if weights.iter().any(|w| *w <= 0.0) {
            return None;
        }
        let points = points.iter().zip(&weights).map(|(p, w)| *p / *w).collect();
        cut_knots.get_or_insert(cut_at);
        pieces.push((points, weights));
    }
    // Over the whole domain: the knots moved and stretched to it.
    let cut_knots = cut_knots?;
    let laid: Vec<f64> = cut_knots
        .iter()
        .map(|k| lo + (k - from) * (hi - lo) / (to - from))
        .collect();
    let n = pieces.first()?.0.len();
    let (count_u, count_v) = if along_v { (rows, n) } else { (n, rows) };
    let mut points = vec![Point3::ZERO; count_u * count_v];
    let mut weights = vec![1.0; count_u * count_v];
    for (row, (ps, ws)) in pieces.iter().enumerate() {
        for k in 0..n {
            let i = if along_v {
                row * count_v + k
            } else {
                k * count_v + row
            };
            (points[i], weights[i]) = (ps[k], ws[k]);
        }
    }
    let (ku, kv) = if along_v {
        (surface.knots().0.to_vec(), laid)
    } else {
        (laid, surface.knots().1.to_vec())
    };
    NurbsSurface::new(
        degrees.0,
        degrees.1,
        ku,
        kv,
        count_u,
        count_v,
        points,
        Some(weights),
    )
    .ok()
}

/// A body of one face that closes on itself both ways (a torus), grown
/// by `distance` past where its hole closes: the grown face would pass
/// through itself there, and what is left of it — the part that still
/// faces out — comes to a point at either end, as an apple does. `None`
/// for bodies that are not such, or do not grow that far.
fn closed_over(solid: &Solid, distance: f64, id: &str) -> Option<Solid> {
    let [f] = &solid.faces[..] else {
        return None;
    };
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let within = size * 1e-9;
    let none = within * 16.0;
    let surface = &f.surface;
    let flip = if f.outward { 1.0 } else { -1.0 };
    let far = offset_surface(surface, &|_| distance * flip, within).ok()?;
    let ((u0, u1), (v0, v1)) = surface.domain();
    // Whether the grown face still faces as the face does.
    let faces = |u: f64, v: f64| {
        let uv = Point2::new(u, v);
        far.normal_at(uv).dot(surface.normal_at(uv)) > 0.0
    };
    // Across which way it turns over: v (then `swap` is false) or u.
    for swap in [false, true] {
        let (a0, a1, b0, b1) = if swap {
            (v0, v1, u0, u1)
        } else {
            (u0, u1, v0, v1)
        };
        let at = |a: f64, b: f64| if swap { (b, a) } else { (a, b) };
        let ok = |a: f64, b: f64| {
            let (u, v) = at(a, b);
            faces(u, v)
        };
        // Along b at the middle of a: where it stops facing out, and
        // where it starts again.
        let middle = (a0 + a1) / 2.0;
        let steps = 256;
        let b_at = |k: usize| b0 + (b1 - b0) * (k as f64 + 0.5) / steps as f64;
        let flags: Vec<bool> = (0..steps).map(|k| ok(middle, b_at(k))).collect();
        let turns: Vec<usize> = (0..steps)
            .filter(|&k| flags[k] != flags[(k + 1) % steps])
            .collect();
        let [first, second] = turns[..] else {
            continue;
        };
        let root = |k: usize| {
            let (mut lo, mut hi) = (b_at(k), b_at(k) + (b1 - b0) / steps as f64);
            let was = flags[k];
            for _ in 0..60 {
                let mid = (lo + hi) / 2.0;
                let b = b0 + (mid - b0).rem_euclid(b1 - b0);
                if ok(middle, b) == was {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            (lo + hi) / 2.0
        };
        // From where it starts facing out, around to where it stops.
        let (start, end) = if flags[(first + 1) % steps] {
            (root(first), root(second))
        } else {
            (root(second), root(first) + (b1 - b0))
        };
        let wrapped = |b: f64| b0 + (b - b0).rem_euclid(b1 - b0);
        // There the grown face comes to a point, all the way around.
        let pointed = |b: f64| {
            let (u, v) = at(a0, wrapped(b));
            let tip = far.point_at(u, v);
            (1..8).all(|k| {
                let (u, v) = at(a0 + (a1 - a0) * f64::from(k) / 8.0, wrapped(b));
                far.point_at(u, v).distance(tip) <= none
            })
        };
        if !pointed(start) || !pointed(end) {
            continue;
        }
        // That part of it, laid out over all of the face's (u, v).
        let part = |u: f64, v: f64| {
            let (a, b) = if swap { (v, u) } else { (u, v) };
            let b = start + (end - start) * (b - b0) / (b1 - b0);
            let (u, v) = at(a, wrapped(b));
            far.point_at(u, v)
        };
        // (As the surface itself where that can be had: its own control
        // points over that stretch. A new surface fitted to it as
        // closely has many thousands of them, where an arc turned
        // about an axis has a handful.)
        let stretched = stretch(&far, !swap, (start, end), within);
        // (Its side where the other parameter starts is then its first
        // row of control points, as it is.)
        let side = stretched.as_ref().and_then(|skin| {
            let (counts, knots, degrees) = (skin.counts(), skin.knots(), skin.degrees());
            let (n, knots, degree) = if swap {
                (counts.0, knots.0, degrees.0)
            } else {
                (counts.1, knots.1, degrees.1)
            };
            let at = |k: usize| if swap { k * counts.1 } else { k };
            Curve3::new(
                degree,
                knots.to_vec(),
                (0..n).map(|k| skin.control_points()[at(k)]).collect(),
                Some((0..n).map(|k| skin.weights()[at(k)]).collect()),
            )
            .ok()
        });
        let skin = match stretched {
            Some(skin) => Arc::new(skin),
            None => Arc::new(refit(&far, &part, within).ok()?),
        };
        // One face of it: around from a seam, to the point at either end.
        let on = |a: f64, b: f64| {
            let (u, v) = at(a, b);
            skin.point_at(u, v)
        };
        let like = Curve3::new(
            3,
            vec![b0, b0, b0, b0, b1, b1, b1, b1],
            (0..4)
                .map(|k| on(a0, b0 + (b1 - b0) * f64::from(k) / 3.0))
                .collect(),
            None,
        )
        .ok()?;
        let seam = match side {
            Some(side) => side,
            None => pair(&like, (b0, b1), &|b| on(a0, b), within).ok()?.1,
        };
        let mut out = Solid::default();
        for b in [b0, b1] {
            out.vertices.push(Vertex {
                point: on(a0, b),
                tolerance: within * 4.0,
                name: None,
            });
        }
        out.edges.push(Edge {
            curve: Arc::new(seam),
            range: (b0, b1),
            ends: [0, 1],
            tolerance: within * 4.0,
            name: Some(format!("{id}/seam")),
            also: Vec::new(),
            smooth: false,
        });
        let line = |from: (f64, f64), to: (f64, f64), range: (f64, f64)| {
            let uv = |x: (f64, f64)| {
                let (u, v) = at(x.0, x.1);
                Point2::new(u, v)
            };
            Curve2::new(
                1,
                vec![range.0, range.0, range.1, range.1],
                vec![uv(from), uv(to)],
                None,
            )
            .map(Arc::new)
        };
        // Around the (a, b) rectangle: counter-clockwise in (u, v), or
        // (with a and b swapped) the other way.
        let mut walk = vec![
            Use {
                walk: Walk::Pole {
                    vertex: 0,
                    range: (0.0, 1.0),
                },
                pcurve: line((a0, b0), (a1, b0), (0.0, 1.0)).ok()?,
            },
            Use {
                walk: Walk::Edge {
                    edge: 0,
                    reversed: false,
                },
                pcurve: line((a1, b0), (a1, b1), (b0, b1)).ok()?,
            },
            Use {
                walk: Walk::Pole {
                    vertex: 1,
                    range: (0.0, 1.0),
                },
                pcurve: line((a1, b1), (a0, b1), (0.0, 1.0)).ok()?,
            },
            Use {
                walk: Walk::Edge {
                    edge: 0,
                    reversed: true,
                },
                pcurve: line((a0, b0), (a0, b1), (b0, b1)).ok()?,
            },
        ];
        if swap {
            // (The same rectangle walked the other way: each step turned
            // around, the poles' curves with them.)
            walk.reverse();
            for step in &mut walk {
                match &mut step.walk {
                    Walk::Edge { reversed, .. } => *reversed = !*reversed,
                    Walk::Pole { .. } => {
                        let (from, to) = (step.pcurve.point_at(0.0), step.pcurve.point_at(1.0));
                        step.pcurve = Arc::new(Curve2::line(to, from).ok()?);
                    }
                }
            }
        }
        out.faces.push(Face {
            surface: skin,
            outward: true,
            loops: vec![walk],
            tolerance: f.tolerance.max(within),
            name: f.name.clone(),
            also: Vec::new(),
            smooth: Vec::new(),
        });
        if workpiece_boolean::measure(&out).volume < 0.0 {
            out.faces[0].outward = false;
        }
        return Some(out);
    }
    None
}

/// `far` — `surface`, which narrows towards one side (or comes to a
/// point there) and runs straight from there to the other, moved off
/// itself — ending in a point of its own where its straight lines meet:
/// what a cone moved inwards is, short of where it would cross itself.
/// With it, where the surface narrows to a rim rather than a point, the
/// point the rim's normals meet at short of the moved rim (a frustum's
/// on its axis). `None` for surfaces that are not such.
fn to_own_tip(
    surface: &NurbsSurface,
    far: &NurbsSurface,
    none: f64,
) -> Option<(NurbsSurface, Option<Point3>)> {
    let (p, q) = far.degrees();
    let (nu, nv) = far.counts();
    if surface.counts() != (nu, nv) || surface.degrees() != (p, q) {
        return None;
    }
    let (ku, kv) = far.knots();
    let at = |s: &NurbsSurface, i: usize, j: usize| s.control_points()[i * nv + j];
    // Which side is the point, if it is straight across from there.
    let sides: [(bool, usize); 4] = [(true, 0), (true, nv - 1), (false, 0), (false, nu - 1)];
    for (along_u, side) in sides {
        let (straight, count) = if along_u {
            (q == 1 && nv == 2, nu)
        } else {
            (p == 1 && nu == 2, nv)
        };
        if !straight {
            continue;
        }
        let pick = |s: &NurbsSurface, k: usize, pole: bool| {
            let other = 1 - side.min(1);
            let which = if pole { side.min(1) } else { other };
            if along_u {
                at(s, k, which)
            } else {
                at(s, which, k)
            }
        };
        // (The narrow side: a cone's tip, or a frustum's small rim.)
        let spread = |pole: bool| {
            let first = pick(surface, 0, pole);
            (0..count).fold(0.0_f64, |m, k| {
                m.max(pick(surface, k, pole).distance(first))
            })
        };
        if spread(true) > none && spread(true) >= spread(false) {
            continue;
        }
        // Where the lines from `from(k)` to `to(k)` meet, all of them,
        // and how far along from the first.
        let meeting = |from: &dyn Fn(usize) -> Point3, to: &dyn Fn(usize) -> Point3| {
            let (a0, b0) = (from(0), to(0));
            let k1 = (1..count).max_by(|x, y| {
                let turn = |k: usize| (to(k) - from(k)).cross(b0 - a0).length();
                turn(*x).total_cmp(&turn(*y))
            })?;
            let (a1, b1) = (from(k1), to(k1));
            let (d0, d1) = (b0 - a0, b1 - a1);
            let across = d0.cross(d1);
            if across.length_squared() <= 1e-24 * d0.length_squared() * d1.length_squared() {
                return None;
            }
            let s0 = (a1 - a0).cross(d1).dot(across) / across.length_squared();
            let meet = a0 + d0 * s0;
            let all_meet = (0..count).all(|k| {
                let (a, b) = (from(k), to(k));
                (meet - a).cross(b - a).length() <= none * (b - a).length().max(1.0)
            });
            all_meet.then_some((meet, s0))
        };
        // Where the moved surface's lines meet.
        let Some((meet, s0)) = meeting(&|k| pick(far, k, true), &|k| pick(far, k, false)) else {
            continue;
        };
        if !(0.0..1.0).contains(&s0) {
            continue;
        }
        // (Where the narrow rim's normals meet: they are the lines from
        // it to where it is moved.)
        let normals_meet = if spread(true) > none {
            match meeting(&|k| pick(surface, k, true), &|k| pick(far, k, true)) {
                Some((centre, s)) if (0.0..=1.0).contains(&s) => Some(centre),
                _ => continue,
            }
        } else {
            None
        };
        let mut points = far.control_points().to_vec();
        for k in 0..count {
            let index = if along_u {
                k * nv + side.min(1)
            } else {
                side.min(1) * nv + k
            };
            points[index] = meet;
        }
        let tipped = NurbsSurface::new(
            p,
            q,
            ku.to_vec(),
            kv.to_vec(),
            nu,
            nv,
            points,
            Some(far.weights().to_vec()),
        )
        .ok()?;
        return Some((tipped, normals_meet));
    }
    None
}

/// `slab` (a [`slab_between`] called `id`) with, beside each of its
/// sides that runs from an edge to a point, what is between that side
/// and `centre`: where a cone's moved surface has a tip of its own,
/// the normals of the rim its side runs from go on past that tip, to
/// meet at `centre`.
fn fanned_on(slab: Solid, centre: Point3, id: &str) -> anyhow::Result<Solid> {
    use workpiece_boolean::{Op, combine};
    let size = {
        let (lo, hi) = slab.extent();
        (hi - lo).length()
    };
    let none = size * 1e-9 * 16.0;
    let side = format!("{id}/side");
    let pointed: Vec<usize> = (0..slab.faces.len())
        .filter(|&k| {
            let face = &slab.faces[k];
            let ((u0, u1), (v0, v1)) = face.surface.domain();
            let at = |i: usize, v: f64| face.surface.point_at(u0 + (u1 - u0) * i as f64 / 6.0, v);
            face.name.as_deref().is_some_and(|n| n.starts_with(&side))
                && (0..=6).all(|i| at(i, v1).distance(at(0, v1)) <= none)
                && (0..=6).any(|i| at(i, v0).distance(at(0, v0)) > none)
        })
        .collect();
    let mut out = slab;
    for (n, k) in pointed.into_iter().enumerate() {
        let sheet = crate::surface::faces_of(&out, &[k]);
        let face = &sheet.faces[0];
        let ((u0, u1), (v0, v1)) = face.surface.domain();
        let uv = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let at = face.surface.point_at(uv.x, uv.y);
        let off = face.surface.normal_at(uv).dot(centre - at).signum();
        let fan = fan_to(&sheet, 0, centre, off, &format!("{id}/past{n}"))?;
        out = combine(Op::Union, &out, &fan)
            .context("putting what is past a moved cone's tip to it")?
            .solid;
    }
    Ok(out)
}

/// Of a round face (part of a cylinder) moved `distance` off itself
/// through its axis and on: what it passes through past the axis —
/// between the axis and the round, inside out, it ends as. `None` for a
/// face that is no such round, or does not go that far.
pub fn past_axis(solid: &Solid, face: usize, distance: f64, id: &str) -> Option<Solid> {
    let f = &solid.faces[face];
    let round = crate::thread::cylinder(solid, face).ok()?;
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let within = size * 1e-9;
    if distance.abs() <= round.radius + within * 64.0 {
        return None;
    }
    // (Towards the axis: into the body for a rod's side, out of it for a
    // hole's wall.)
    if (distance > 0.0) != round.hole {
        return None;
    }
    let flip = if f.outward { 1.0 } else { -1.0 };
    let far = Arc::new(offset_surface(&f.surface, &|_| distance * flip, within).ok()?);
    let off = if (distance > 0.0) == f.outward {
        1.0
    } else {
        -1.0
    };
    let crossed = slab_between(solid, face, far, off, id).ok()?;
    let name = format!("{id}/far");
    let k = crossed
        .faces
        .iter()
        .position(|x| x.name.as_deref() == Some(&name))?;
    let sheet = crate::surface::faces_of(&crossed, &[k]);
    let foot = |p: Point3| round.origin + round.axis * (p - round.origin).dot(round.axis);
    wedge_to(&sheet, 0, &foot, &format!("{id}/past")).ok()
}

/// The two ways a surface bends most and least at (u, v): for each, how
/// much (towards its normal ∂u × ∂v, if more than nothing) and the way
/// in (u, v).
fn bends(surface: &NurbsSurface, uv: Point2) -> Option<[(f64, Point2); 2]> {
    let ((u0, u1), (v0, v1)) = surface.domain();
    let (hu, hv) = ((u1 - u0) * 1e-5, (v1 - v0) * 1e-5);
    // (A step in from the surface's rim, where it is taken there.)
    let at = Point2::new(uv.x.clamp(u0 + hu, u1 - hu), uv.y.clamp(v0 + hv, v1 - hv));
    let d = |x: f64, y: f64| {
        let (_, du, dv) = surface.derivatives_at(x, y);
        (du, dv)
    };
    let (du, dv) = d(at.x, at.y);
    let n = du.cross(dv).try_normalize()?;
    let ((ua, va), (ub, vb)) = (d(at.x + hu, at.y), d(at.x - hu, at.y));
    let ((uc, vc), (ud, vd)) = (d(at.x, at.y + hv), d(at.x, at.y - hv));
    let duu = (ua - ub) / (2.0 * hu);
    let dvv = (vc - vd) / (2.0 * hv);
    let duv = ((va - vb) / (2.0 * hu) + (uc - ud) / (2.0 * hv)) / 2.0;
    let (e, f, g) = (du.dot(du), du.dot(dv), dv.dot(dv));
    let (l, m, k) = (duu.dot(n), duv.dot(n), dvv.dot(n));
    let det = e * g - f * f;
    if det <= 0.0 {
        return None;
    }
    // The shape operator, in (u, v): its own values and ways.
    let (a, b, c, dd) = (
        (l * g - m * f) / det,
        (m * g - k * f) / det,
        (m * e - l * f) / det,
        (k * e - m * f) / det,
    );
    let (mean, gauss) = ((a + dd) / 2.0, a * dd - b * c);
    let spread = (mean * mean - gauss).max(0.0).sqrt();
    let way = |bend: f64| {
        let w = if (a - bend).abs() > (dd - bend).abs() {
            Point2::new(b, bend - a)
        } else {
            Point2::new(bend - dd, c)
        };
        if w.length() > 0.0 {
            w
        } else if (a - bend).abs() <= (dd - bend).abs() {
            Point2::X
        } else {
            Point2::Y
        }
    };
    let (most, least) = (mean + spread, mean - spread);
    Some([(most, way(most)), (least, way(least))])
}

/// The curve face `face` of `solid` is round about on the side `off` of
/// its surface's normal (1 or −1), if it is round about one: a pipe of
/// one radius along it — a cylinder's wall, a round about a rim or in a
/// root. The radius, and where on that curve each point of the face is
/// round about.
fn spine(solid: &Solid, face: usize, off: f64) -> Option<(f64, impl Fn(Point3) -> Point3)> {
    let f = &solid.faces[face];
    let surface = f.surface.clone();
    let mut radius: Option<f64> = None;
    let mut seeds: Vec<(Point3, Point2)> = Vec::new();
    for step in f.loops.iter().flatten() {
        let (a, b) = solid.span(step);
        for k in 0..=4 {
            let uv = step
                .pcurve
                .point_at(a + (b - a) * (f64::from(k) + 0.5) / 5.0);
            let both = bends(&surface, uv)?;
            let (bend, way) = if off > 0.0 { both[0] } else { both[1] };
            let here = 1.0 / (bend * off);
            if !(here > 0.0 && here.is_finite()) {
                return None;
            }
            let r = *radius.get_or_insert(here);
            // (As nearly as a bend is told by differences: less nearly
            // at a knot, where a circle's pieces meet.)
            if (here - r).abs() > r * 1e-4 {
                return None;
            }
            // (Round about one place, the way it bends most.)
            let p = surface.point_at(uv.x, uv.y);
            let centre = p + surface.normal_at(uv) * (off * r);
            let (_, du, dv) = surface.derivatives_at(uv.x, uv.y);
            let along = (du * way.x + dv * way.y).length();
            if along > 0.0 {
                let next = uv + way * (r * 1e-2 / along);
                let ((u0, u1), (v0, v1)) = surface.domain();
                let next = Point2::new(next.x.clamp(u0, u1), next.y.clamp(v0, v1));
                let q = surface.point_at(next.x, next.y) + surface.normal_at(next) * (off * r);
                if q.distance(centre) > r * 1e-5 {
                    return None;
                }
            }
            seeds.push((p, uv));
        }
    }
    let radius = radius?;
    let to = move |p: Point3| {
        let seed = seeds
            .iter()
            .min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
            .map_or(Point2::ZERO, |s| s.1);
        let (uv, _) = workpiece_boolean::geometry::foot(&surface, p, seed);
        surface.point_at(uv.x, uv.y) + surface.normal_at(uv) * (off * radius)
    };
    Some((radius, to))
}

/// The solid between face `face` of `solid` and where `to` puts each of
/// its points — all of them onto one curve (a round's axis): the face,
/// and from each of its edges a face to that curve.
fn wedge_to(
    solid: &Solid,
    face: usize,
    to: &dyn Fn(Point3) -> Point3,
    id: &str,
) -> anyhow::Result<Solid> {
    let f = &solid.faces[face];
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let within = size * 1e-9;
    let none = within * 16.0;
    let tolerance = f.tolerance.max(within);
    // Which side of the face's surface the curve is on.
    let first = f
        .loops
        .iter()
        .flatten()
        .next()
        .context("a face has edges")?;
    let uv = first.pcurve.point_at(solid.span(first).0);
    let at = f.surface.point_at(uv.x, uv.y);
    let off = f.surface.normal_at(uv).dot(to(at) - at).signum();
    let mut out = Solid::default();
    let mut near: BTreeMap<usize, usize> = BTreeMap::new();
    let mut twin: BTreeMap<usize, usize> = BTreeMap::new();
    let mut ups: BTreeMap<usize, usize> = BTreeMap::new();
    let mut edges: BTreeMap<usize, usize> = BTreeMap::new();
    // The edges on the curve, by the vertices they run between.
    let mut on_curve: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let walked = |edge: usize| {
        let steps = f.loops.iter().flatten();
        steps
            .filter(|s| matches!(s.walk, Walk::Edge { edge: other, .. } if other == edge))
            .count()
    };
    let line = |from: Point2, to: Point2, range: (f64, f64)| -> anyhow::Result<Arc<Curve2>> {
        Ok(Arc::new(Curve2::new(
            1,
            vec![range.0, range.0, range.1, range.1],
            vec![from, to],
            None,
        )?))
    };
    let uv = Point2::new;
    let mut loops = Vec::new();
    let mut sides: Vec<Face> = Vec::new();
    for walk in &f.loops {
        let mut steps = Vec::new();
        for step in walk {
            let mut vertex = |out: &mut Solid, v: usize| -> usize {
                if let Some(&k) = near.get(&v) {
                    return k;
                }
                out.vertices.push(solid.vertices[v].clone());
                let lower = out.vertices.len() - 1;
                near.insert(v, lower);
                // Its twin on the curve: one with any that is there.
                let point = to(solid.vertices[v].point);
                let there = (0..out.vertices.len()).find(|k| {
                    twin.values().any(|t| t == k) && out.vertices[*k].point.distance(point) <= none
                });
                let upper = there.unwrap_or_else(|| {
                    out.vertices.push(Vertex {
                        point,
                        tolerance: within * 4.0,
                        name: None,
                    });
                    out.vertices.len() - 1
                });
                twin.insert(v, upper);
                lower
            };
            let Walk::Edge { edge, reversed } = step.walk else {
                let Walk::Pole { vertex: v, range } = step.walk else {
                    unreachable!()
                };
                steps.push(Use {
                    walk: Walk::Pole {
                        vertex: vertex(&mut out, v),
                        range,
                    },
                    pcurve: step.pcurve.clone(),
                });
                continue;
            };
            let e = &solid.edges[edge];
            let ends = [vertex(&mut out, e.ends[0]), vertex(&mut out, e.ends[1])];
            let fresh = !edges.contains_key(&edge);
            let own = *edges.entry(edge).or_insert_with(|| {
                out.edges.push(Edge { ends, ..e.clone() });
                out.edges.len() - 1
            });
            steps.push(Use {
                walk: Walk::Edge {
                    edge: own,
                    reversed,
                },
                pcurve: step.pcurve.clone(),
            });
            if !fresh || walked(edge) > 1 {
                continue;
            }
            let mut up = |out: &mut Solid, v: usize| -> anyhow::Result<usize> {
                if let Some(&up) = ups.get(&v) {
                    return Ok(up);
                }
                let (lower, upper) = (near[&v], twin[&v]);
                let (from, to) = (out.vertices[lower].point, out.vertices[upper].point);
                out.edges.push(Edge {
                    curve: Arc::new(Curve3::line(from, to)?),
                    range: (0.0, 1.0),
                    ends: [lower, upper],
                    tolerance,
                    name: Some(format!("{id}/up{}", out.edges.len())),
                    also: Vec::new(),
                    smooth: false,
                });
                ups.insert(v, out.edges.len() - 1);
                Ok(out.edges.len() - 1)
            };
            let (first, last) = (up(&mut out, e.ends[0])?, up(&mut out, e.ends[1])?);
            let (t0, t1) = e.range;
            let along = |t: f64| to(e.curve.point_at(t));
            let (own_curve, beside) = pair(&e.curve, e.range, &along, within)?;
            let (mut points, mut weights) = (Vec::new(), Vec::new());
            for k in 0..own_curve.control_points().len() {
                for curve in [&own_curve, &beside] {
                    points.push(curve.control_points()[k]);
                    weights.push(curve.weights()[k]);
                }
            }
            let ruled = NurbsSurface::new(
                own_curve.degree(),
                1,
                own_curve.knots().to_vec(),
                vec![0.0, 0.0, 1.0, 1.0],
                own_curve.control_points().len(),
                2,
                points,
                Some(weights),
            )?;
            let (a, b) = (twin[&e.ends[0]], twin[&e.ends[1]]);
            // All of the edge to one point of the curve (an arc about
            // the axis): the face closes in it. Else along the curve:
            // on the edge another of the face's edges may have put
            // there already.
            let top = if a == b && along((t0 + t1) / 2.0).distance(along(t0)) <= none {
                Use {
                    walk: Walk::Pole {
                        vertex: a,
                        range: e.range,
                    },
                    pcurve: line(uv(t1, 1.0), uv(t0, 1.0), e.range)?,
                }
            } else {
                let key = (a.min(b), a.max(b));
                match on_curve.get(&key) {
                    None => {
                        out.edges.push(Edge {
                            curve: Arc::new(beside),
                            range: e.range,
                            ends: [a, b],
                            tolerance: e.tolerance.max(within * 2.0),
                            name: Some(format!("{id}/axis{}", on_curve.len())),
                            also: Vec::new(),
                            smooth: false,
                        });
                        on_curve.insert(key, out.edges.len() - 1);
                        Use {
                            walk: Walk::Edge {
                                edge: out.edges.len() - 1,
                                reversed: true,
                            },
                            pcurve: line(uv(t0, 1.0), uv(t1, 1.0), e.range)?,
                        }
                    }
                    Some(&there) => {
                        // As that edge runs: the same way as this one,
                        // or against it.
                        let other = &out.edges[there];
                        let (s0, s1) = other.range;
                        let same = other.ends[0] == a;
                        let (from, until) = if same { (t0, t1) } else { (t1, t0) };
                        let middle = other.curve.point_at((s0 + s1) / 2.0);
                        ensure!(
                            middle.distance(beside.point_at((t0 + t1) / 2.0)) <= within * 1e3,
                            "two edges of a round come to its axis at different paces"
                        );
                        Use {
                            walk: Walk::Edge {
                                edge: there,
                                reversed: same,
                            },
                            pcurve: line(uv(from, 1.0), uv(until, 1.0), other.range)?,
                        }
                    }
                }
            };
            let around = vec![
                Use {
                    walk: Walk::Edge {
                        edge: own,
                        reversed: false,
                    },
                    pcurve: line(uv(t0, 0.0), uv(t1, 0.0), e.range)?,
                },
                Use {
                    walk: Walk::Edge {
                        edge: last,
                        reversed: false,
                    },
                    pcurve: line(uv(t1, 0.0), uv(t1, 1.0), (0.0, 1.0))?,
                },
                top,
                Use {
                    walk: Walk::Edge {
                        edge: first,
                        reversed: true,
                    },
                    pcurve: line(uv(t0, 0.0), uv(t0, 1.0), (0.0, 1.0))?,
                },
            ];
            sides.push(Face {
                surface: Arc::new(ruled),
                outward: (off > 0.0) == !reversed,
                loops: vec![around],
                tolerance,
                name: Some(format!("{id}/side{}", sides.len())),
                also: Vec::new(),
                smooth: Vec::new(),
            });
        }
        loops.push(steps);
    }
    out.faces.push(Face {
        surface: f.surface.clone(),
        outward: off < 0.0,
        loops,
        tolerance,
        name: Some(format!("{id}/near")),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    out.faces.extend(sides);
    Ok(out)
}

/// The solid between face `face` of `solid` and the point `tip`: the
/// face, and from each of its edges a face to the point. `off` says
/// which side of the face's surface the point is on, as for
/// [`slab_between`].
fn fan_to(solid: &Solid, face: usize, tip: Point3, off: f64, id: &str) -> anyhow::Result<Solid> {
    let f = &solid.faces[face];
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let within = size * 1e-9;
    let tolerance = f.tolerance.max(within);
    let mut out = Solid::default();
    let mut near: BTreeMap<usize, usize> = BTreeMap::new();
    let mut edges: BTreeMap<usize, usize> = BTreeMap::new();
    let mut ups: BTreeMap<usize, usize> = BTreeMap::new();
    out.vertices.push(Vertex {
        point: tip,
        tolerance: within * 4.0,
        name: None,
    });
    let walked = |edge: usize| {
        let steps = f.loops.iter().flatten();
        steps
            .filter(|s| matches!(s.walk, Walk::Edge { edge: other, .. } if other == edge))
            .count()
    };
    let mut loops = Vec::new();
    let mut sides = Vec::new();
    for walk in &f.loops {
        let mut steps = Vec::new();
        for step in walk {
            let mut vertex = |out: &mut Solid, v: usize| {
                *near.entry(v).or_insert_with(|| {
                    out.vertices.push(solid.vertices[v].clone());
                    out.vertices.len() - 1
                })
            };
            let Walk::Edge { edge, reversed } = step.walk else {
                let Walk::Pole { vertex: v, range } = step.walk else {
                    unreachable!()
                };
                steps.push(Use {
                    walk: Walk::Pole {
                        vertex: vertex(&mut out, v),
                        range,
                    },
                    pcurve: step.pcurve.clone(),
                });
                continue;
            };
            let e = &solid.edges[edge];
            let ends = [vertex(&mut out, e.ends[0]), vertex(&mut out, e.ends[1])];
            let fresh = !edges.contains_key(&edge);
            let own = *edges.entry(edge).or_insert_with(|| {
                out.edges.push(Edge { ends, ..e.clone() });
                out.edges.len() - 1
            });
            steps.push(Use {
                walk: Walk::Edge {
                    edge: own,
                    reversed,
                },
                pcurve: step.pcurve.clone(),
            });
            // (An edge the face walks twice is where its surface closes
            // on itself: nothing is between it and the point but the
            // slab.)
            if !fresh || walked(edge) > 1 {
                continue;
            }
            // The edges from its ends to the point.
            let mut up = |out: &mut Solid, v: usize| -> anyhow::Result<usize> {
                if let Some(&up) = ups.get(&v) {
                    return Ok(up);
                }
                let from = out.vertices[v].point;
                out.edges.push(Edge {
                    curve: Arc::new(Curve3::line(from, tip)?),
                    range: (0.0, 1.0),
                    ends: [v, 0],
                    tolerance,
                    name: Some(format!("{id}/up{}", out.edges.len())),
                    also: Vec::new(),
                    smooth: false,
                });
                ups.insert(v, out.edges.len() - 1);
                Ok(out.edges.len() - 1)
            };
            let (first, last) = (up(&mut out, ends[0])?, up(&mut out, ends[1])?);
            let piece = e.curve.trimmed(e.range.0, e.range.1)?;
            let (mut points, mut weights) = (Vec::new(), Vec::new());
            for (p, w) in piece.control_points().iter().zip(piece.weights()) {
                points.extend([*p, tip]);
                weights.extend([*w, *w]);
            }
            let fan = NurbsSurface::new(
                piece.degree(),
                1,
                piece.knots().to_vec(),
                vec![0.0, 0.0, 1.0, 1.0],
                piece.control_points().len(),
                2,
                points,
                Some(weights),
            )?;
            let line =
                |from: Point2, to: Point2, range: (f64, f64)| -> anyhow::Result<Arc<Curve2>> {
                    Ok(Arc::new(Curve2::new(
                        1,
                        vec![range.0, range.0, range.1, range.1],
                        vec![from, to],
                        None,
                    )?))
                };
            let uv = Point2::new;
            let (t0, t1) = e.range;
            let around = vec![
                Use {
                    walk: Walk::Edge {
                        edge: own,
                        reversed: false,
                    },
                    pcurve: line(uv(t0, 0.0), uv(t1, 0.0), e.range)?,
                },
                Use {
                    walk: Walk::Edge {
                        edge: last,
                        reversed: false,
                    },
                    pcurve: line(uv(t1, 0.0), uv(t1, 1.0), (0.0, 1.0))?,
                },
                Use {
                    walk: Walk::Pole {
                        vertex: 0,
                        range: e.range,
                    },
                    pcurve: line(uv(t1, 1.0), uv(t0, 1.0), e.range)?,
                },
                Use {
                    walk: Walk::Edge {
                        edge: first,
                        reversed: true,
                    },
                    pcurve: line(uv(t0, 0.0), uv(t0, 1.0), (0.0, 1.0))?,
                },
            ];
            sides.push(Face {
                surface: Arc::new(fan),
                outward: (off > 0.0) == !reversed,
                loops: vec![around],
                tolerance,
                name: Some(format!("{id}/side{}", sides.len())),
                also: Vec::new(),
                smooth: Vec::new(),
            });
        }
        loops.push(steps);
    }
    out.faces.push(Face {
        surface: f.surface.clone(),
        outward: off < 0.0,
        loops,
        tolerance,
        name: Some(format!("{id}/near")),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    out.faces.extend(sides);
    Ok(out)
}

/// The solid between face `face` of `solid` and `far`, a surface laid
/// out as the face's own is: its sides run from each point of the
/// face's edges to the point of `far` at the same (u, v). `off` says
/// which side of the face's surface `far` is on: that of its normal
/// ∂u × ∂v (more than nothing) or the other.
fn slab_between(
    solid: &Solid,
    face: usize,
    far: Arc<NurbsSurface>,
    off: f64,
    id: &str,
) -> anyhow::Result<Solid> {
    let f = &solid.faces[face];
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let within = size * 1e-9;
    let none = within * 16.0;
    let mut out = Solid::default();
    // The face's vertices, and each one's twin on the far surface with
    // the edge between the two.
    let mut near: BTreeMap<usize, usize> = BTreeMap::new();
    let mut twin: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    let tolerance = f.tolerance.max(within);
    for step in f.loops.iter().flatten() {
        let (a, b) = solid.ends(step);
        let (ta, tb) = solid.span(step);
        for (v, t) in [(a, ta), (b, tb)] {
            if near.contains_key(&v) {
                continue;
            }
            let uv = step.pcurve.point_at(t);
            let from = solid.vertices[v].point;
            let to = far.point_at(uv.x, uv.y);
            let lower = out.vertices.len();
            out.vertices.push(Vertex {
                point: from,
                tolerance: solid.vertices[v].tolerance,
                name: None,
            });
            near.insert(v, lower);
            // (Where the two come together, the vertex is its own twin.)
            if from.distance(to) <= none.max(tolerance) {
                twin.insert(v, (lower, usize::MAX));
                continue;
            }
            out.vertices.push(Vertex {
                point: to,
                tolerance: solid.vertices[v].tolerance.max(within * 4.0),
                name: None,
            });
            twin.insert(v, (lower + 1, usize::MAX));
        }
    }
    // The edge from a vertex to its twin, where a face between an edge
    // and its twin ends there.
    let walked = |edge: usize| {
        let steps = f.loops.iter().flatten();
        steps
            .filter(|s| matches!(s.walk, Walk::Edge { edge: other, .. } if other == edge))
            .count()
    };
    for step in f.loops.iter().flatten() {
        let Walk::Edge { edge, .. } = step.walk else {
            continue;
        };
        if walked(edge) > 1 {
            continue;
        }
        for v in solid.edges[edge].ends {
            if twin[&v].1 != usize::MAX || twin[&v].0 == near[&v] {
                continue;
            }
            let (lower, upper) = (near[&v], twin[&v].0);
            let (from, to) = (out.vertices[lower].point, out.vertices[upper].point);
            out.edges.push(Edge {
                curve: Arc::new(Curve3::line(from, to)?),
                range: (0.0, 1.0),
                ends: [lower, upper],
                tolerance,
                name: Some(format!("{id}/up{}", out.edges.len())),
                also: Vec::new(),
                smooth: false,
            });
            twin.insert(v, (upper, out.edges.len() - 1));
        }
    }
    // Its edges, each with its twin and the face between them.
    let mut made: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    let mut sides: Vec<Face> = Vec::new();
    for step in f.loops.iter().flatten() {
        let Walk::Edge { edge, reversed } = step.walk else {
            continue;
        };
        if made.contains_key(&edge) {
            continue;
        }
        let e = &solid.edges[edge];
        let along = |t: f64| {
            let uv = step.pcurve.point_at(t);
            far.point_at(uv.x, uv.y)
        };
        let (own, beside) = pair(&e.curve, e.range, &along, within)?;
        let (own, beside) = (Arc::new(own), Arc::new(beside));
        let lower = out.edges.len();
        // (An edge the face is not moved off at all is its own twin.)
        let still = (0..=8).all(|k| {
            let t = e.range.0 + (e.range.1 - e.range.0) * f64::from(k) / 8.0;
            own.point_at(t).distance(beside.point_at(t)) <= none
        });
        if still {
            out.edges.push(Edge {
                curve: own.clone(),
                range: e.range,
                ends: [near[&e.ends[0]], near[&e.ends[1]]],
                tolerance: e.tolerance.max(within),
                name: e.name.clone(),
                also: Vec::new(),
                smooth: false,
            });
            made.insert(edge, (lower, lower));
            continue;
        }
        out.edges.push(Edge {
            curve: own.clone(),
            range: e.range,
            ends: [near[&e.ends[0]], near[&e.ends[1]]],
            tolerance: e.tolerance.max(within),
            name: e.name.clone(),
            also: Vec::new(),
            smooth: false,
        });
        // (A rim moved all onto one point — a frustum's small rim onto
        // the tip of the cone it is moved to — has a point for its
        // twin: the far surface's pole.)
        let first = beside.control_points()[0];
        let pointed = e.ends[0] == e.ends[1]
            && beside
                .control_points()
                .iter()
                .all(|p| p.distance(first) <= none);
        if pointed {
            made.insert(edge, (lower, usize::MAX));
        } else {
            out.edges.push(Edge {
                curve: beside.clone(),
                range: e.range,
                ends: [twin[&e.ends[0]].0, twin[&e.ends[1]].0],
                tolerance: e.tolerance.max(within * 2.0),
                name: Some(format!("{id}/far{}", made.len())),
                also: Vec::new(),
                smooth: false,
            });
            made.insert(edge, (lower, lower + 1));
        }
        // An edge the face walks twice is where its surface closes on
        // itself: nothing is between it and its twin but the slab.
        if walked(edge) > 1 {
            continue;
        }
        // The face between the two: from the edge (0) to its twin (1).
        let (t0, t1) = e.range;
        let (mut points, mut weights) = (Vec::new(), Vec::new());
        for k in 0..own.control_points().len() {
            for curve in [&own, &beside] {
                points.push(curve.control_points()[k]);
                weights.push(curve.weights()[k]);
            }
        }
        let ruled = NurbsSurface::new(
            own.degree(),
            1,
            own.knots().to_vec(),
            vec![0.0, 0.0, 1.0, 1.0],
            own.control_points().len(),
            2,
            points,
            Some(weights),
        )?;
        let line = |from: Point2, to: Point2, range: (f64, f64)| -> anyhow::Result<Arc<Curve2>> {
            Ok(Arc::new(Curve2::new(
                1,
                vec![range.0, range.0, range.1, range.1],
                vec![from, to],
                None,
            )?))
        };
        let uv = Point2::new;
        // Up at one end and down at the other: along the edge between
        // a vertex and its twin, or — where the two are one — on the
        // spot.
        let up = |v: usize, t: f64, upwards: bool| -> anyhow::Result<Use> {
            let (from, to) = if upwards { (0.0, 1.0) } else { (1.0, 0.0) };
            if twin[&v].0 == near[&v] {
                return Ok(Use {
                    walk: Walk::Pole {
                        vertex: near[&v],
                        range: (0.0, 1.0),
                    },
                    pcurve: line(uv(t, from), uv(t, to), (0.0, 1.0))?,
                });
            }
            Ok(Use {
                walk: Walk::Edge {
                    edge: twin[&v].1,
                    reversed: !upwards,
                },
                pcurve: line(uv(t, 0.0), uv(t, 1.0), (0.0, 1.0))?,
            })
        };
        let walk = vec![
            Use {
                walk: Walk::Edge {
                    edge: lower,
                    reversed: false,
                },
                pcurve: line(uv(t0, 0.0), uv(t1, 0.0), e.range)?,
            },
            up(e.ends[1], t1, true)?,
            if pointed {
                Use {
                    walk: Walk::Pole {
                        vertex: twin[&e.ends[0]].0,
                        range: e.range,
                    },
                    pcurve: line(uv(t1, 1.0), uv(t0, 1.0), e.range)?,
                }
            } else {
                Use {
                    walk: Walk::Edge {
                        edge: lower + 1,
                        reversed: true,
                    },
                    pcurve: line(uv(t0, 1.0), uv(t1, 1.0), e.range)?,
                }
            },
            up(e.ends[0], t0, false)?,
        ];
        sides.push(Face {
            surface: Arc::new(ruled),
            outward: (off > 0.0) == !reversed,
            loops: vec![walk],
            tolerance,
            name: Some(format!("{id}/side{}", sides.len())),
            also: Vec::new(),
            smooth: Vec::new(),
        });
    }
    // Where the face comes to a point its sides leave at an angle (a
    // cone's tip), the far surface does not: the normals there fan out,
    // and it ends in a ring around the point's twin. Between the point
    // and that ring is a face of its own.
    let mut rings: BTreeMap<usize, usize> = BTreeMap::new();
    for step in f.loops.iter().flatten() {
        let Walk::Pole { vertex, range } = step.walk else {
            continue;
        };
        let (a, b) = range;
        let over = |t: f64| {
            let uv = step.pcurve.point_at(t);
            far.point_at(uv.x, uv.y)
        };
        if over(a).distance(over((a + b) / 2.0)) <= none.max(tolerance) {
            continue;
        }
        let (lower, upper) = (near[&vertex], twin[&vertex].0);
        ensure!(
            upper != lower && !rings.contains_key(&vertex),
            "the face comes to a point in a way that is not thickened yet"
        );
        let tip = out.vertices[lower].point;
        // The ring: a cubic through the far surface along the point's
        // side, as close as anything here.
        let like = Curve3::new(
            3,
            vec![a, a, a, a, b, b, b, b],
            (0..4)
                .map(|k| over(a + (b - a) * f64::from(k) / 3.0))
                .collect(),
            None,
        )?;
        let (_, ring) = pair(&like, range, &over, within)?;
        let ring = Arc::new(ring);
        out.edges.push(Edge {
            curve: ring.clone(),
            range,
            ends: [upper, upper],
            tolerance: tolerance.max(within * 2.0),
            name: Some(format!("{id}/apex{}", rings.len())),
            also: Vec::new(),
            smooth: false,
        });
        let around = out.edges.len() - 1;
        rings.insert(vertex, around);
        if twin[&vertex].1 == usize::MAX {
            out.edges.push(Edge {
                curve: Arc::new(Curve3::line(tip, out.vertices[upper].point)?),
                range: (0.0, 1.0),
                ends: [lower, upper],
                tolerance,
                name: Some(format!("{id}/up{}", out.edges.len())),
                also: Vec::new(),
                smooth: false,
            });
            twin.insert(vertex, (upper, out.edges.len() - 1));
        }
        let up = twin[&vertex].1;
        let (mut points, mut weights) = (Vec::new(), Vec::new());
        for (p, w) in ring.control_points().iter().zip(ring.weights()) {
            points.extend([tip, *p]);
            weights.extend([*w, *w]);
        }
        let fan = NurbsSurface::new(
            ring.degree(),
            1,
            ring.knots().to_vec(),
            vec![0.0, 0.0, 1.0, 1.0],
            ring.control_points().len(),
            2,
            points,
            Some(weights),
        )?;
        let line = |from: Point2, to: Point2, range: (f64, f64)| -> anyhow::Result<Arc<Curve2>> {
            Ok(Arc::new(Curve2::new(
                1,
                vec![range.0, range.0, range.1, range.1],
                vec![from, to],
                None,
            )?))
        };
        let uv = Point2::new;
        let walk = vec![
            Use {
                walk: Walk::Pole {
                    vertex: lower,
                    range,
                },
                pcurve: line(uv(a, 0.0), uv(b, 0.0), range)?,
            },
            Use {
                walk: Walk::Edge {
                    edge: up,
                    reversed: false,
                },
                pcurve: line(uv(b, 0.0), uv(b, 1.0), (0.0, 1.0))?,
            },
            Use {
                walk: Walk::Edge {
                    edge: around,
                    reversed: true,
                },
                pcurve: line(uv(a, 1.0), uv(b, 1.0), range)?,
            },
            Use {
                walk: Walk::Edge {
                    edge: up,
                    reversed: true,
                },
                pcurve: line(uv(a, 0.0), uv(a, 1.0), (0.0, 1.0))?,
            },
        ];
        // Which way is out of the slab there: away from what is between
        // the face and the far surface, a little way in from the point.
        let middle = (a + b) / 2.0;
        let at_pole = step.pcurve.point_at(middle);
        let ((u0, u1), (v0, v1)) = f.surface.domain();
        let centre = Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let inside_uv = at_pole.lerp(centre, 0.05);
        let inside = (f.surface.point_at(inside_uv.x, inside_uv.y)
            + far.point_at(inside_uv.x, inside_uv.y))
            / 2.0;
        let on_fan = fan.point_at(middle, 0.5);
        let outward = fan.normal_at(uv(middle, 0.5)).dot(on_fan - inside) > 0.0;
        sides.push(Face {
            surface: Arc::new(fan),
            outward,
            loops: vec![walk],
            tolerance,
            name: Some(format!("{id}/tip{}", sides.len())),
            also: Vec::new(),
            smooth: Vec::new(),
        });
    }
    // The face itself and its twin, walked as the face is.
    let copy = |which: usize| -> Vec<Vec<Use>> {
        f.loops
            .iter()
            .map(|walk| {
                walk.iter()
                    .map(|step| Use {
                        walk: match step.walk {
                            Walk::Edge { edge, .. }
                                if which == 1 && made[&edge].1 == usize::MAX =>
                            {
                                Walk::Pole {
                                    vertex: twin[&solid.edges[edge].ends[0]].0,
                                    range: solid.span(step),
                                }
                            }
                            Walk::Edge { edge, reversed } => Walk::Edge {
                                edge: if which == 0 {
                                    made[&edge].0
                                } else {
                                    made[&edge].1
                                },
                                reversed,
                            },
                            // (On the far surface, around the ring
                            // the point's twin is on, if there is one.)
                            Walk::Pole { vertex, .. }
                                if which == 1 && rings.contains_key(&vertex) =>
                            {
                                Walk::Edge {
                                    edge: rings[&vertex],
                                    reversed: false,
                                }
                            }
                            Walk::Pole { vertex, range } => Walk::Pole {
                                vertex: if which == 0 {
                                    near[&vertex]
                                } else {
                                    twin[&vertex].0
                                },
                                range,
                            },
                        },
                        pcurve: step.pcurve.clone(),
                    })
                    .collect()
            })
            .collect()
    };
    out.faces.push(Face {
        surface: f.surface.clone(),
        outward: off < 0.0,
        loops: copy(0),
        tolerance,
        name: Some(format!("{id}/near")),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    out.faces.push(Face {
        surface: far,
        outward: off > 0.0,
        loops: copy(1),
        tolerance,
        name: Some(format!("{id}/far")),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    out.faces.extend(sides);
    Ok(out)
}

/// A face's slab run on past its creases, cut back where it runs past
/// the plane the face across each crease is moved to (by `side`): its
/// end is square to the face itself, which is that plane only where the
/// crease is square. Only flat faces across a crease are cut so.
fn mitred(
    mut piece: Solid,
    solid: &Solid,
    face: usize,
    creases: &[usize],
    faces_of: &[Vec<usize>],
    side: f64,
) -> anyhow::Result<Solid> {
    for &e in creases {
        let Some(&other) = faces_of[e].iter().find(|&&g| g != face) else {
            continue;
        };
        let Some((at, out)) = flat_out(solid, other, e) else {
            continue;
        };
        let moved = at + out * side;
        let [beyond, kept] = crate::halves(&piece, moved, out * side.signum())?;
        if !beyond.is_empty() && !kept.is_empty() {
            piece = kept;
        }
    }
    Ok(piece)
}

/// Where face `face` of `solid` meets its edge `edge` halfway along it,
/// and the face's outward normal, if the face is flat.
fn flat_out(solid: &Solid, face: usize, edge: usize) -> Option<(Point3, Point3)> {
    let f = &solid.faces[face];
    let ((u0, u1), (v0, v1)) = f.surface.domain();
    let n0 = f.surface.normal_at(Point2::new(u0, v0));
    let flat = [
        (u1, v0),
        (u0, v1),
        (u1, v1),
        ((u0 + u1) / 2.0, (v0 + v1) / 2.0),
    ]
    .iter()
    .all(|&(u, v)| f.surface.normal_at(Point2::new(u, v)).distance(n0) < 1e-9);
    if !flat {
        return None;
    }
    let e = &solid.edges[edge];
    let at = e.point(e.middle());
    Some((at, if f.outward { n0 } else { -n0 }))
}

/// How the two faces along edge `edge` of `solid` meet, halfway along
/// it: the angle the body fills between them (less than a half turn at
/// an outside edge, more at an inside one), or `None` where the edge is
/// not between two faces or they run on smoothly into each other.
pub fn opening(solid: &Solid, edge: usize) -> Option<f64> {
    let e = &solid.edges[edge];
    let t = e.middle();
    let along = e.curve.derivative_at(t).1.try_normalize()?;
    let mut sides: Vec<(Point3, Point3)> = Vec::new();
    for face in &solid.faces {
        for step in face.loops.iter().flatten() {
            let Walk::Edge {
                edge: walked,
                reversed,
            } = step.walk
            else {
                continue;
            };
            if walked != edge {
                continue;
            }
            let own = face.surface.normal_at(step.pcurve.point_at(t));
            let walk = if reversed { -along } else { along };
            let out = if face.outward { own } else { -own };
            sides.push((own.cross(walk).normalize_or_zero(), out));
        }
    }
    let &[(into_a, _), (into_b, out_b)] = &sides[..] else {
        return None;
    };
    let lean = out_b.dot(into_a);
    let between = libm::acos(into_a.dot(into_b).clamp(-1.0, 1.0));
    if lean.abs() < 1e-6 && between > std::f64::consts::PI - 1e-6 {
        return None;
    }
    Some(if lean < 0.0 {
        between
    } else {
        std::f64::consts::TAU - between
    })
}

/// The tube of radius `radius` around edge `edge` of `solid`: every
/// point within `radius` of the edge, between the planes square to it at
/// its ends. Its faces are called `{id}/side/e0` to `e3`.
pub fn tube(solid: &Solid, edge: usize, radius: f64, id: &str) -> anyhow::Result<Solid> {
    use crate::sweep::{self, Loft};
    let e = &solid.edges[edge];
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    // Around a circle smaller than the tube is wide, it closes over the
    // circle's middle.
    if e.ends[0] == e.ends[1] {
        let (t0, t1) = e.range;
        let at = |k: usize| e.curve.point_at(t0 + (t1 - t0) * k as f64 / 12.0);
        let centre = (0..12).map(at).sum::<Point3>() / 12.0;
        let ring = at(0).distance(centre);
        let axis = (at(0) - centre).cross(at(3) - centre);
        let round = axis.length() > 0.0
            && (0..12).all(|k| {
                let r = at(k) - centre;
                (r.length() - ring).abs() <= size * 1e-9
                    && r.dot(axis).abs() <= size * 1e-9 * axis.length()
            });
        if round && ring < radius * (1.0 - 1e-9) {
            return crate::blend::apple(id, centre, axis, ring, radius);
        }
    }
    // So too around an arc: what is within the tube's width of it and
    // nearest it of all its circle, as far round as it goes (beyond
    // its ends, what is within that of it is in the balls about them).
    if e.ends[0] != e.ends[1] {
        let (t0, t1) = e.range;
        let at = |k: usize| e.curve.point_at(t0 + (t1 - t0) * k as f64 / 12.0);
        let (a, m, b) = (at(0), at(6), at(12));
        let (x, y) = (a - m, b - m);
        let axis = x.cross(y);
        if axis.length() > size * size * 1e-12 {
            // (The centre of the circle through the three points.)
            let centre = m
                + (y * x.length_squared() - x * y.length_squared()).cross(axis)
                    / (2.0 * axis.length_squared());
            let ring = a.distance(centre);
            let normal = (a - centre).cross(m - centre);
            let round = normal.length() > 0.0
                && (0..=12).all(|k| {
                    let r = at(k) - centre;
                    (r.length() - ring).abs() <= size * 1e-9
                        && r.dot(normal).abs() <= size * 1e-9 * normal.length()
                });
            if round && ring < radius * (1.0 - 1e-9) {
                let normal = normal.normalize();
                let start = (a - centre) / ring;
                let end = (b - centre) / ring;
                let mut angle = libm::atan2(start.cross(end).dot(normal), start.dot(end));
                if angle <= 0.0 {
                    angle += std::f64::consts::TAU;
                }
                return crate::blend::apple_part(id, centre, normal, start, ring, radius, angle);
            }
        }
    }
    // Turned as a face beside the edge is: the tube around a circle on
    // a cylinder then turns with the circle, and is a torus exactly.
    let beside = solid
        .faces
        .iter()
        .flat_map(|face| face.loops.iter().flatten().map(move |step| (face, step)))
        .find(|(_, step)| matches!(step.walk, Walk::Edge { edge: walked, .. } if walked == edge))
        .context("the edge is of no face")?;
    let w = std::f64::consts::FRAC_1_SQRT_2;
    let mut flat = |t: f64| -> anyhow::Result<Vec<[f64; 4]>> {
        let (at, d) = e.curve.derivative_at(t);
        let along = d.try_normalize().context("the edge has no direction")?;
        let (face, step) = beside;
        let x = face
            .surface
            .normal_at(step.pcurve.point_at(t))
            .reject_from_normalized(along)
            .try_normalize()
            .context("the edge runs into its face")?;
        let y = along.cross(x);
        let corner = |k: usize| match k % 4 {
            0 => x,
            1 => y,
            2 => -x,
            _ => -y,
        };
        let mut ring = Vec::new();
        for k in 0..4 {
            let (a, b) = (corner(k), corner(k + 1));
            let (p, m, q) = (at + a * radius, at + (a + b) * radius, at + b * radius);
            ring.extend([
                [p.x, p.y, p.z, 1.0],
                [m.x, m.y, m.z, w],
                [q.x, q.y, q.z, 1.0],
            ]);
        }
        Ok(ring)
    };
    let (t0, t1) = e.range;
    let (degree, knots, mut rings) =
        sweep::along(&e.curve, (t0, t1), size * 1e-9, size, &mut flat)?;
    let closed = e.ends[0] == e.ends[1] && {
        let (d0, d1) = (e.curve.derivative_at(t0).1, e.curve.derivative_at(t1).1);
        d0.normalize_or_zero().dot(d1.normalize_or_zero()) > 1.0 - 1e-8
    };
    if closed {
        let first = rings[0].clone();
        *rings.last_mut().context("no sections")? = first;
    }
    let arc = || (2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
    let loft = Loft {
        sides: vec![arc(), arc(), arc(), arc()],
        counts: vec![3; 4],
        degree,
        knots,
        rings,
        closed,
        flat_ends: true,
        tolerance: (size * 1e-9).max(1e-9),
        joints: Vec::new(),
    };
    let mut scratch = workpiece_core::world::topo::Topo::new();
    let body = sweep::loft(&mut scratch, id, &loft)?;
    let mut tube = workpiece_boolean::read(&scratch, body)?;
    // Its ends lie in the balls about the edge's ends, which it runs on
    // into smoothly.
    let rims: Vec<usize> = (0..tube.edges.len())
        .filter(|&k| {
            tube.edges[k].name.as_deref().is_some_and(|name| {
                name.starts_with(&format!("{id}/start/e"))
                    || name.starts_with(&format!("{id}/end/e"))
            })
        })
        .collect();
    for face in &mut tube.faces {
        if face
            .name
            .as_deref()
            .is_some_and(|n| n.starts_with(&format!("{id}/side/")))
        {
            face.smooth = rims.clone();
        }
    }
    Ok(tube)
}

/// `solid` grown by `distance` (every point within it of the solid) or,
/// for a distance less than nothing, shrunk by it (every point of the
/// solid at least that far inside it) — or, with faces `open` (none of
/// them, for a closed hollow), its shell: the wall of every point of
/// the solid within the distance of its other faces.
pub fn thickened(
    solid: &Solid,
    distance: f64,
    open: Option<&[usize]>,
    sharp: bool,
) -> anyhow::Result<Solid> {
    // (A smooth network of patches as one: see [`shelled`].)
    let walls: Vec<usize> = (0..solid.faces.len())
        .filter(|f| open.is_none_or(|o| !o.contains(f)))
        .collect();
    let layers = match open {
        None => vec![distance],
        Some(_) if distance < 0.0 => vec![distance, 0.0],
        Some(_) => vec![0.0, distance],
    };
    if distance != 0.0
        && let Some(made) = smooth_walls(solid, &walls, &layers, open.is_some(), "thick")
    {
        return made;
    }
    thickened_once(solid, distance, open, sharp, false)
}

/// The shell of `solid` with walls `thickness` thick inside it, open
/// through its faces `open`, as a part is hollowed: every other face
/// moved in by the thickness, and the moved faces run on or cut back to
/// meet each other — sharply too inside an inside edge of the solid,
/// where [`thickened`] leaves the round that keeps every point of the
/// wall within the thickness of the faces. Walls so thick that they
/// leave no hollow leave the body as it was: all of it is wall.
pub fn shelled(solid: &Solid, thickness: f64, open: &[usize]) -> anyhow::Result<Solid> {
    // A smooth network of patches (a subdivision surface), opened where
    // it runs on smoothly into the opening: its inside moved in as one,
    // the wall ending square to itself at the opening.
    let walls: Vec<usize> = (0..solid.faces.len())
        .filter(|f| !open.contains(f))
        .collect();
    // (Where that one would fold over itself, or come through the body's
    // other side, it is trimmed there: see [`crate::inset`]. And so are
    // walls no slab can be made of, or none that can be taken off one by
    // one: those that bend more tightly than they are to be thick.)
    if let Some(made) = smooth_walls(solid, &walls, &[-thickness, 0.0], true, "thick") {
        // (Beside a crease the walls go sideways too, and may come out
        // thinner by some: trimmed they do not.)
        if let Ok(whole) = made {
            let net = Network::of(solid, &walls, true, thickness);
            if net.is_some_and(|net| net.creased && net.thins(-thickness))
                && let Ok(trimmed) = crate::inset::hollowed(solid, thickness, open)
            {
                return Ok(trimmed);
            }
            return Ok(whole);
        }
        return made.or_else(|folds| {
            let trimmed = crate::inset::hollowed(solid, thickness, open);
            trimmed.map_err(|why| {
                if why.is::<crate::inset::Shut>() {
                    why
                } else {
                    folds
                }
            })
        });
    }
    let sharp = match thickened_once(solid, -thickness, Some(open), false, true) {
        Ok(made) => return Ok(made),
        Err(sharp) => sharp,
    };
    // (Ribs with no room for a hollow in them, and then as above.)
    let rest = |rest: &Solid, open: &[usize]| shelled(rest, thickness, open);
    if let Some(Ok(made)) = crate::ribs::shelled_without(solid, thickness, open, &rest) {
        return Ok(made);
    }
    match crate::inset::hollowed(solid, thickness, open) {
        Ok(made) => return Ok(made),
        Err(why) if why.is::<crate::inset::Shut>() => return Err(why),
        Err(_) => {}
    }
    let beside = |e: usize| {
        let mut beside: Vec<usize> = Vec::new();
        for (f, face) in solid.faces.iter().enumerate() {
            for step in face.loops.iter().flatten() {
                if matches!(step.walk, Walk::Edge { edge, .. } if edge == e) && !beside.contains(&f)
                {
                    beside.push(f);
                }
            }
        }
        beside
    };
    // Where a wall runs on smoothly into an opening (a round of the
    // opening's own edge), it has no edge there to end at.
    let smooth = (0..solid.edges.len()).find(|&e| {
        let faces = beside(e);
        faces.len() == 2
            && faces.iter().filter(|f| open.contains(f)).count() == 1
            && opening(solid, e).is_none()
    });
    let sharp = match smooth {
        Some(e) => sharp.context(format!(
            "the walls run on smoothly into the opening at the edge {:?}, with no edge to end \
             at: open the face beside it too, or round that edge after the shell",
            solid.edges[e].name.as_deref().unwrap_or("of the body")
        )),
        None => sharp,
    };
    // Where no two walls meet at an inside edge, the walls kept sharp
    // are those of the shell with the rounds: that one is the same.
    // Elsewhere it is not, and it is not made instead.
    let half = std::f64::consts::PI;
    let inside = (0..solid.edges.len()).find(|&e| {
        let faces = beside(e);
        faces.len() == 2
            && faces.iter().all(|f| !open.contains(f))
            && opening(solid, e).is_some_and(|angle| angle > half + 1e-9)
    });
    if let Some(e) = inside {
        if smooth.is_some() {
            return Err(sharp);
        }
        return Err(sharp.context(format!(
            "the walls cannot be brought to meet sharply inside the inside edge {:?}",
            solid.edges[e].name.as_deref().unwrap_or("of the body")
        )));
    }
    thickened(solid, -thickness, Some(open), false).map_err(|_| sharp)
}

/// [`thickened`].
fn thickened_once(
    solid: &Solid,
    distance: f64,
    open: Option<&[usize]>,
    sharp: bool,
    meet: bool,
) -> anyhow::Result<Solid> {
    // A wall is run on past an opening as far as the body goes; where
    // that takes it through something else of the body (past a step
    // the next wall leans over), only as far as its inside reaches.
    if distance < 0.0 {
        let size = {
            let (lo, hi) = solid.extent();
            (hi - lo).length()
        };
        if let Some(made) = crate::tweak::shrunk_same(solid, -distance, open, size) {
            return Ok(made);
        }
    }
    let first = match thickened_reaching(solid, distance, open, sharp, meet, false) {
        Ok(made) => return Ok(made),
        Err(first) => first,
    };
    // (Without an opening, no wall runs on past one, short or not: that
    // would be the same again.)
    if open.is_none_or(<[usize]>::is_empty) || distance > 0.0 {
        return Err(first);
    }
    thickened_reaching(solid, distance, open, sharp, meet, true).map_err(|_| first)
}

/// [`thickened_once`]; `short` says whether a wall runs on past an
/// opening only as far as its inside reaches past the edge between
/// them (not at all, where they meet at a right angle or less).
fn thickened_reaching(
    solid: &Solid,
    distance: f64,
    open: Option<&[usize]>,
    sharp: bool,
    meet: bool,
    short: bool,
) -> anyhow::Result<Solid> {
    let shell = open.is_some();
    let open = open.unwrap_or(&[]);
    use workpiece_boolean::{Op, combine};
    ensure!(distance != 0.0 && distance.is_finite(), "by some distance");
    let d = distance.abs();
    let grows = distance > 0.0;
    let wall = |f: usize| !open.contains(&f);
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let mut faces_of: Vec<Vec<usize>> = vec![Vec::new(); solid.edges.len()];
    for (f, face) in solid.faces.iter().enumerate() {
        for step in face.loops.iter().flatten() {
            if let Walk::Edge { edge, .. } = step.walk
                && !faces_of[edge].contains(&f)
            {
                faces_of[edge].push(f);
            }
        }
    }
    let half = std::f64::consts::PI;
    // The edges between two walls at which their slabs part (an outside
    // edge of what grows, an inside one of what shrinks), each with how
    // far a face has to run on past it to meet the other; and, for a
    // shell into the body, those between a wall and an opening where
    // the body opens wider than a right angle (but not about an inside
    // edge: the wall there ends flush with the opening's surface).
    // (Hollowed as a part is, the walls of a shell into the body meet
    // sharply inside an inside edge of the body: each runs on to the
    // other — no round is left there, as there is in a body shrunk to
    // what is a distance inside it.)
    let meet = sharp || (meet && shell && !grows);
    let mut parting: Vec<(usize, f64)> = Vec::new();
    let mut tubed: Vec<usize> = Vec::new();
    for (e, beside) in faces_of.iter().enumerate() {
        let walls = beside.iter().filter(|f| wall(**f)).count();
        let Some(angle) = opening(solid, e) else {
            continue;
        };
        let gap = if grows { half - angle } else { angle - half };
        if walls == 2 && gap > 1e-9 {
            parting.push((e, d * libm::tan(gap / 2.0)));
            if !meet {
                tubed.push(e);
            }
        } else if walls == 1 && !grows && angle > half / 2.0 + 1e-9 && angle < half {
            tubed.push(e);
        }
    }
    if sharp {
        tubed.clear();
    }
    // A wall that meets an opening at an inside edge ends flush with the
    // opening's surface: it is run on a little past the edge, and cut
    // off by what is under that surface there — under the opening, and
    // beyond it past that edge.
    let mut under: BTreeMap<usize, Solid> = BTreeMap::new();
    for (e, beside) in faces_of.iter().enumerate() {
        let inside = opening(solid, e).is_some_and(|angle| angle > half + 1e-9);
        let (&[a, b], true) = (&beside[..], inside && !grows) else {
            continue;
        };
        let f = match (wall(a), wall(b)) {
            (true, false) => b,
            (false, true) => a,
            _ => continue,
        };
        let deep = -5.0 * d;
        let id = format!("thick/under{e}");
        let made = run_on(solid, f, &[(e, 5.0 * d)]).and_then(|wider| slab(&wider, 0, deep, &id));
        // (Where that is not made, the wall ends at the edge.)
        if let Ok(strip) = made
            && !strip.is_empty()
        {
            under.insert(e, strip);
        }
    }
    let mut pieces: Vec<(String, Solid)> = Vec::new();
    let mut tips: Vec<usize> = Vec::new();
    for f in (0..solid.faces.len()).filter(|f| wall(*f)) {
        let id = format!("thick/f{f}");
        // A wall runs on past the edges it shares with an opening, as
        // far as its surface goes (its inside ends where it meets the
        // opening's surface, not at the opening's edge); and, kept
        // sharp, past the edges it parts from its neighbours at.
        let mut far: Vec<(usize, f64)> = (0..solid.edges.len())
            .filter(|&e| faces_of[e].contains(&f) && faces_of[e].iter().any(|g| !wall(*g)))
            .filter(|_| !grows)
            // (Past an inside edge only a little: it is cut off there
            // at the opening's surface, below.)
            .filter_map(|e| {
                if under.contains_key(&e) {
                    return Some((e, 3.0 * d));
                }
                if !short {
                    return Some((e, size));
                }
                // (As far as what is within the wall's thickness of
                // it lies past the edge, and half as much again.)
                let past = opening(solid, e)? - half / 2.0;
                (past > 1e-9).then(|| (e, size.min(1.5 * d * libm::tan(past))))
            })
            .collect();
        if meet {
            far.extend(parting.iter().filter(|p| faces_of[p.0].contains(&f)));
        }
        let made = if far.is_empty() {
            slab(solid, f, distance, &id)
        } else {
            run_on(solid, f, &far).and_then(|wider| slab(&wider, 0, distance, &id))
        };
        // (A body of one face grown until it closes over its own hole
        // is what is left of its grown face.)
        if made.is_err()
            && grows
            && !shell
            && let Some(closed) = closed_over(solid, distance, &id)
        {
            return Ok(closed);
        }
        let mut piece =
            made.with_context(|| format!("thickening face {:?}", solid.faces[f].name))?;
        for (e, strip) in &under {
            if faces_of[*e].contains(&f) {
                piece = combine(Op::Cut, &piece, strip)
                    .with_context(|| format!("ending the wall {:?}", solid.faces[f].name))?
                    .solid;
            }
        }
        // (A round moved through its axis: what it passes past it too.)
        if let Some(past) = past_axis(solid, f, distance, &format!("{id}/x")) {
            pieces.push((format!("{id}/x"), past));
        }
        // Its far face runs on smoothly into the tubes around its edges.
        let rims: Vec<usize> = (0..piece.edges.len())
            .filter(|&k| {
                let name = piece.edges[k].name.as_deref();
                name.is_some_and(|n| n.starts_with(&format!("{id}/far")))
            })
            .collect();
        for face in &mut piece.faces {
            if face.name.as_deref() == Some(&format!("{id}/far")) {
                face.smooth = rims.clone();
            }
        }
        // Around a point the face comes to (a cone's tip), what has
        // grown is round: a ball about the point.
        if grows && !sharp {
            let apex = format!("{id}/apex");
            if piece
                .edges
                .iter()
                .any(|e| e.name.as_deref().is_some_and(|n| n.starts_with(&apex)))
            {
                for step in solid.faces[f].loops.iter().flatten() {
                    if let Walk::Pole { vertex, .. } = step.walk {
                        tips.push(vertex);
                    }
                }
            }
        }
        pieces.push((id, piece));
    }
    for &e in &tubed {
        let id = format!("thick/e{e}");
        pieces.push((id.clone(), tube(solid, e, d, &id)?));
    }
    // (A tube all the way around an edge that closes on itself has no
    // end to round off.)
    let mut corners: Vec<usize> = tubed
        .iter()
        .filter(|&&e| solid.edges[e].ends[0] != solid.edges[e].ends[1])
        .flat_map(|&e| solid.edges[e].ends)
        .chain(tips)
        .collect();
    corners.sort_unstable();
    corners.dedup();
    for v in corners {
        let id = format!("thick/v{v}");
        // (Turned to no plane of the body: its seam and its poles then
        // lie in none of the body's faces. Turned from the way the
        // body's own edges leave the corner, so that it is the same
        // ball however the body lies.)
        let centre = solid.vertices[v].point;
        let mut ways: Vec<Point3> = Vec::new();
        for edge in solid.edges.iter().filter(|e| e.ends.contains(&v)) {
            let (t0, t1) = edge.range;
            let at = if edge.ends[0] == v { t0 } else { t1 };
            let towards =
                edge.point(at + (if edge.ends[0] == v { t1 - t0 } else { t0 - t1 }) * 1e-3);
            if let Some(way) = (towards - centre).try_normalize()
                && ways.iter().all(|w: &Point3| w.cross(way).length() > 1e-3)
            {
                ways.push(way);
            }
        }
        let [x, y, z] = match ways[..] {
            [a, b, ..] => {
                let z = a.cross(b).normalize();
                [a, z.cross(a), z]
            }
            _ => [Point3::X, Point3::Y, Point3::Z],
        };
        let axis = Point3::new(1.0, 2.0, 3.0).normalize();
        let turned = |p: Point3| {
            let r = p - centre;
            let (sin, cos) = libm::sincos(1.0_f64);
            let r = r * cos + axis.cross(r) * sin + axis * (axis.dot(r) * (1.0 - cos));
            centre + x * r.x + y * r.y + z * r.z
        };
        let ball = crate::blend::ball(&id, centre, d)?.moved(&turned)?;
        pieces.push((id.clone(), ball));
    }
    // Grown, the body with all of them; shrunk, without. One after the
    // other — and, where one cannot be told apart from what the ones
    // before it left (a wedge whose every face lies in theirs), the
    // other way around: what comes of it is the same.
    let taken = |backwards: bool| -> anyhow::Result<Solid> {
        let mut result = solid.clone();
        let mut order: Vec<&(String, Solid)> = pieces.iter().collect();
        if backwards {
            order.reverse();
        }
        // (One that cannot be taken in yet is taken in after the others,
        // as long as some other is taken in meanwhile.)
        let mut waiting: std::collections::VecDeque<&(String, Solid)> = order.into_iter().collect();
        let mut since = 0;
        while let Some(next) = waiting.pop_front() {
            let (id, piece) = next;
            let op = if grows { Op::Union } else { Op::Cut };
            match combine(op, &result, piece) {
                Ok(made) => {
                    result = made.solid;
                    since = 0;
                }
                Err(e) if since >= waiting.len() => {
                    return Err(e).with_context(|| format!("taking {id} in"));
                }
                Err(_) => {
                    waiting.push_back(next);
                    since += 1;
                }
            }
        }
        Ok(result)
    };
    // (Or all of them put together first, and taken as one.)
    let together = || -> anyhow::Result<Solid> {
        let mut all = Solid::default();
        for (id, piece) in &pieces {
            all = combine(Op::Union, &all, piece)
                .with_context(|| format!("putting {id} to the others"))?
                .solid;
        }
        let op = if grows { Op::Union } else { Op::Cut };
        Ok(combine(op, solid, &all)?.solid)
    };
    let mut result = match taken(false) {
        Ok(result) => result,
        Err(first) => taken(true).or_else(|_| together()).map_err(|_| first)?,
    };
    if !shell {
        return Ok(result);
    }
    if !grows {
        if result.is_empty() {
            // Walls that meet, or would pass each other, leave no
            // hollow: every point of the body is within the thickness
            // of a wall, and the shell is the body as it was, its
            // openings not opened.
            return Ok(solid.clone());
        }
        // A shell into the body: what of the body the shrunk one
        // leaves.
        return Ok(combine(Op::Cut, solid, &result)
            .context("hollowing the body")?
            .solid);
    }
    // A shell out of the body: what has grown around it, cut off at
    // each opening's surface, less the body itself.
    for &f in open {
        let all: Vec<(usize, f64)> = (0..solid.edges.len())
            .filter(|&e| faces_of[e].contains(&f))
            .map(|e| (e, 4.0 * d))
            .collect();
        let id = format!("thick/open{f}");
        let beyond = run_on(solid, f, &all)
            .and_then(|wider| slab(&wider, 0, 4.0 * d, &id))
            .with_context(|| format!("closing the opening {:?}", solid.faces[f].name))?;
        result = combine(Op::Cut, &result, &beyond)
            .context("cutting the wall off at an opening")?
            .solid;
    }
    Ok(combine(Op::Cut, &result, solid)
        .context("hollowing the wall")?
        .solid)
}

/// How far past its low (or high) end in u (or, with `v`, in v) a
/// surface that is straight that way comes to a point, if it does.
fn to_a_point(surface: &NurbsSurface, v: bool, low: bool) -> Option<f64> {
    let (p, q) = surface.degrees();
    let (nu, nv) = surface.counts();
    let (degree, along, rows) = if v { (q, nv, nu) } else { (p, nu, nv) };
    if degree != 1 || along != 2 || rows < 2 {
        return None;
    }
    let ((u0, u1), (v0, v1)) = surface.domain();
    let length = if v { v1 - v0 } else { u1 - u0 };
    let at = |row: usize, end: usize| {
        let (i, j) = if v { (row, end) } else { (end, row) };
        (surface.control_point(i, j), surface.weights()[i * nv + j])
    };
    let (end, other) = if low { (0, 1) } else { (1, 0) };
    let ((e0, w0), (o0, x0)) = (at(0, end), at(0, other));
    let d0 = (e0 - o0) / length;
    let size = (0..rows).fold(0.0_f64, |m, r| m.max(at(r, other).0.distance(o0)));
    let mut found: Option<f64> = None;
    for row in 0..rows {
        let ((e, w), (o, x)) = (at(row, end), at(row, other));
        if (w * x0 - x * w0).abs() > 1e-12 * w0 * x0 {
            return None;
        }
        let (apart, d) = (e - e0, (e - o) / length - d0);
        if d.length() * length <= size * 1e-12 {
            if apart.length() > size * 1e-12 {
                return None;
            }
            continue;
        }
        let here = -apart.dot(d) / d.length_squared();
        if (apart + d * here).length() > size * 1e-10 {
            return None;
        }
        match found {
            Some(x) if (x - here).abs() > 1e-9 * length => return None,
            _ => found = Some(here),
        }
    }
    found.filter(|x| *x > 1e-9 * length)
}

/// Face `face` of `solid` run on across those of its edges that are in
/// `far` (each with how far), or as far as its surface goes: a solid of that
/// one face (not closed), for a slab that reaches past the face's own
/// edges — what a wall's inside is where it runs on to an opening.
pub fn run_on(solid: &Solid, face: usize, far: &[(usize, f64)]) -> anyhow::Result<Solid> {
    // (A face on a surface that closes, clear of its seam, is run on
    // with the seam moved off the way it runs on: as far from the face
    // as it can be.)
    if let Some(turned) = off_seam(solid, face) {
        return run_on_here(&turned, face, far);
    }
    run_on_here(solid, face, far)
}

/// `solid` with the surface of its face `face` started anew (its seam
/// moved), where the surface closes on itself one way and the face
/// keeps clear of the seam that way: the seam put halfway across what
/// the face leaves of the surface, the face's (u, v) curves moved along.
/// Nothing, where there is no such seam to move.
fn off_seam(solid: &Solid, face: usize) -> Option<Solid> {
    let f = &solid.faces[face];
    let surface = &f.surface;
    let ((u0, u1), (v0, v1)) = surface.domain();
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    for v in [false, true] {
        let (lo, hi) = if v { (v0, v1) } else { (u0, u1) };
        let period = hi - lo;
        let closes = [0.2, 0.5, 0.7].into_iter().all(|k| {
            let (a, b) = if v {
                let u = u0 + (u1 - u0) * k;
                (surface.point_at(u, v0), surface.point_at(u, v1))
            } else {
                let w = v0 + (v1 - v0) * k;
                (surface.point_at(u0, w), surface.point_at(u1, w))
            };
            a.distance(b) <= size * 1e-9
        });
        if !closes {
            continue;
        }
        // How far the face goes that way.
        let (mut least, mut most) = (f64::INFINITY, f64::NEG_INFINITY);
        for step in f.loops.iter().flatten() {
            let (a, b) = solid.span(step);
            for k in 0..=32 {
                let uv = step.pcurve.point_at(a + (b - a) * f64::from(k) / 32.0);
                let at = if v { uv.y } else { uv.x };
                (least, most) = (least.min(at), most.max(at));
            }
        }
        // (Only a face well clear of the seam both ways.)
        if least <= lo + period * 1e-3 || most >= hi - period * 1e-3 {
            continue;
        }
        let seam = most + (period - (most - least)) / 2.0;
        // (The face then on after it, a period on; or before it, where
        // it is.)
        let (seam, shift) = if seam < hi {
            (seam, period)
        } else {
            (seam - period, 0.0)
        };
        let Some(moved) = seam_moved(surface, v, seam) else {
            continue;
        };
        let mut out = solid.clone();
        let at = &mut out.faces[face];
        at.surface = Arc::new(moved);
        for step in at.loops.iter_mut().flatten() {
            let c = &step.pcurve;
            let by = if v {
                Point2::new(0.0, shift)
            } else {
                Point2::new(shift, 0.0)
            };
            let points = c.control_points().iter().map(|p| *p + by).collect();
            let curve = Curve2::new(
                c.degree(),
                c.knots().to_vec(),
                points,
                Some(c.weights().to_vec()),
            )
            .ok()?;
            step.pcurve = Arc::new(curve);
        }
        // (One way only: a face clear of the seams both ways is on
        // a surface that closes both ways, a torus, and is run on
        // the one way it is clear of first.)
        return Some(out);
    }
    None
}

/// `surface`, which closes on itself in u (or, with `v`, in v), started
/// at `at` instead: the same points, its parameters that way running
/// from `at` around to `at` and one period more.
fn seam_moved(surface: &NurbsSurface, v: bool, at: f64) -> Option<NurbsSurface> {
    let (p, q) = surface.degrees();
    let (nu, nv) = surface.counts();
    let (ku, kv) = surface.knots();
    let ((u0, u1), (v0, v1)) = surface.domain();
    let (lo, hi) = if v { (v0, v1) } else { (u0, u1) };
    if at <= lo || at >= hi {
        return None;
    }
    let (degree, knots, rows, along) = if v { (q, kv, nu, nv) } else { (p, ku, nv, nu) };
    let mut made: Vec<Curve3> = Vec::new();
    for r in 0..rows {
        let (points, weights): (Vec<Point3>, Vec<f64>) = (0..along)
            .map(|k| {
                let (i, j) = if v { (r, k) } else { (k, r) };
                (surface.control_point(i, j), surface.weights()[i * nv + j])
            })
            .unzip();
        let row = Curve3::new(degree, knots.to_vec(), points, Some(weights)).ok()?;
        let (late, early) = (row.trimmed(at, hi).ok()?, row.trimmed(lo, at).ok()?);
        // (The two pieces meet as heavily as they did at the seam: else
        // the rows would not be one surface's.)
        let (wl, we) = (late.weights()[late.weights().len() - 1], early.weights()[0]);
        if (wl - we).abs() > 1e-12 * wl.abs().max(we.abs()) {
            return None;
        }
        made.push(late.joined(&early, 1.0).ok()?);
    }
    let longer = made[0].knots().to_vec();
    let count = made[0].control_points().len();
    if made.iter().any(|c| c.knots() != &longer[..]) {
        return None;
    }
    let (mu, mv) = if v { (nu, count) } else { (count, nv) };
    let (mut points, mut weights) = (Vec::new(), Vec::new());
    for i in 0..mu {
        for j in 0..mv {
            let (r, k) = if v { (i, j) } else { (j, i) };
            points.push(made[r].control_points()[k]);
            weights.push(made[r].weights()[k]);
        }
    }
    let (ku, kv) = if v {
        (ku.to_vec(), longer)
    } else {
        (longer, kv.to_vec())
    };
    NurbsSurface::new(p, q, ku, kv, mu, mv, points, Some(weights)).ok()
}

/// [`run_on`], on the surface as it is.
fn run_on_here(solid: &Solid, face: usize, far: &[(usize, f64)]) -> anyhow::Result<Solid> {
    let across: Vec<usize> = far.iter().map(|x| x.0).collect();
    let across = &across[..];
    let reach_of = |edge: usize| far.iter().find(|x| x.0 == edge).map_or(0.0, |x| x.1);
    let f = &solid.faces[face];
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let within = size * 1e-9;
    // The surface itself first, where an edge to be crossed is at its
    // rim (a cylinder's end): run on as what it is, as far as asked —
    // unless it closes on itself that way, or comes to a point.
    let mut wider: Arc<NurbsSurface> = f.surface.clone();
    {
        let surface = &f.surface;
        let ((u0, u1), (v0, v1)) = surface.domain();
        let span = Point2::new(u1 - u0, v1 - v0);
        // How much further each side has to be: low u, high u, low v,
        // high v.
        let mut need = [0.0_f64; 4];
        for step in f.loops.iter().flatten() {
            let Walk::Edge { edge, reversed } = step.walk else {
                continue;
            };
            if !across.contains(&edge) {
                continue;
            }
            let e = &solid.edges[edge];
            for k in 0..=16 {
                let t = e.range.0 + (e.range.1 - e.range.0) * f64::from(k) / 16.0;
                let uv = step.pcurve.point_at(t);
                let (_, du, dv) = surface.derivatives_at(uv.x, uv.y);
                let along = e.curve.derivative_at(t).1.normalize_or_zero();
                let walk = if reversed { -along } else { along };
                let away = -surface.normal_at(uv).cross(walk);
                let (a, b, c) = (du.dot(du), du.dot(dv), dv.dot(dv));
                let det = a * c - b * b;
                if det.abs() <= 1e-300 {
                    continue;
                }
                let (p, q) = (du.dot(away), dv.dot(away));
                let g = Point2::new((p * c - q * b) / det, (q * a - p * b) / det);
                let to = uv + g * reach_of(edge);
                need[0] = need[0].max(u0 - to.x);
                need[1] = need[1].max(to.x - u1);
                need[2] = need[2].max(v0 - to.y);
                need[3] = need[3].max(to.y - v1);
            }
        }
        let weights = surface.weights();
        let (nu, nv) = surface.counts();
        for (side, &more) in need.iter().enumerate() {
            let (v, low) = (side >= 2, side % 2 == 0);
            let room = if v { span.y } else { span.x };
            if more <= room * 1e-9 {
                continue;
            }
            // (Not around what closes, nor past a point.)
            let ends = |k: f64| {
                if v {
                    let u = u0 + span.x * k;
                    (surface.point_at(u, v0), surface.point_at(u, v1))
                } else {
                    let w = v0 + span.y * k;
                    (surface.point_at(u0, w), surface.point_at(u1, w))
                }
            };
            let closes = [0.2, 0.7].into_iter().all(|k| {
                let (a, b) = ends(k);
                a.distance(b) <= within
            });
            let side_at = |k: f64| if low { ends(k).0 } else { ends(k).1 };
            let pointed = side_at(0.1).distance(side_at(0.6)) <= within;
            if closes || pointed {
                continue;
            }
            // (A weighted direction — an arc — only half as far again:
            // run on in its parameter, it comes around and breaks.)
            let weighted = (0..nu).any(|i| {
                (0..nv).any(|j| {
                    let other = if v { i * nv } else { j };
                    (weights[i * nv + j] - weights[other]).abs() > 1e-12
                })
            });
            // (A little further than asked: what is run on to stops a
            // little short of the surface's rim.)
            let more = (more * 1.02 + room * 0.02).min(room * if weighted { 0.5 } else { 64.0 });
            // (But no further than where it comes to a point: a ring
            // run on to its middle, a cone to its tip.)
            let more = to_a_point(&wider, v, low)
                .filter(|x| *x <= more * (1.0 + 1e-9))
                .unwrap_or(more);
            let ((a0, a1), (b0, b1)) = wider.domain();
            let to = match (v, low) {
                (false, true) => a0 - more,
                (false, false) => a1 + more,
                (true, true) => b0 - more,
                (true, false) => b1 + more,
            };
            wider = Arc::new(run_on_surface(&wider, v, low, to)?);
        }
    }
    let surface = &wider;
    let ((u0, u1), (v0, v1)) = surface.domain();
    let span = Point2::new(u1 - u0, v1 - v0);
    let mut out = Solid::default();
    let mut vertex_of: BTreeMap<usize, usize> = BTreeMap::new();
    let mut edge_of: BTreeMap<usize, usize> = BTreeMap::new();
    let mut loops = Vec::new();
    let mut take_vertex = |out: &mut Solid, v: usize| {
        *vertex_of.entry(v).or_insert_with(|| {
            out.vertices.push(solid.vertices[v].clone());
            out.vertices.len() - 1
        })
    };
    // A curve through `of` over the knots of `like`.
    let fitted = |like: &Curve3, range: (f64, f64), of: &dyn Fn(f64) -> Point3| {
        pair(like, range, of, within).map(|(_, beside)| beside)
    };
    for walk in &f.loops {
        let mut steps = Vec::new();
        for step in walk {
            let Walk::Edge { edge, reversed } = step.walk else {
                let Walk::Pole { vertex, range } = step.walk else {
                    unreachable!()
                };
                steps.push(Use {
                    walk: Walk::Pole {
                        vertex: take_vertex(&mut out, vertex),
                        range,
                    },
                    pcurve: step.pcurve.clone(),
                });
                continue;
            };
            let e = &solid.edges[edge];
            let ends = [
                take_vertex(&mut out, e.ends[0]),
                take_vertex(&mut out, e.ends[1]),
            ];
            let own = *edge_of.entry(edge).or_insert_with(|| {
                out.edges.push(Edge { ends, ..e.clone() });
                out.edges.len() - 1
            });
            let twice = f
                .loops
                .iter()
                .flatten()
                .filter(|s| matches!(s.walk, Walk::Edge { edge: other, .. } if other == edge))
                .count()
                > 1;
            let kept = Use {
                walk: Walk::Edge {
                    edge: own,
                    reversed,
                },
                pcurve: step.pcurve.clone(),
            };
            if !across.contains(&edge) || twice {
                steps.push(kept);
                continue;
            }
            // Out of the face across the edge, in (u, v): what there is
            // one length of in space, square to the edge.
            let out_at = |t: f64| -> Point2 {
                let uv = step.pcurve.point_at(t);
                let (_, du, dv) = surface.derivatives_at(uv.x, uv.y);
                let along = e.curve.derivative_at(t).1.normalize_or_zero();
                let walk = if reversed { -along } else { along };
                let away = -surface.normal_at(uv).cross(walk);
                // (du, dv)·g = away, as nearly as can be.
                let (a, b, c) = (du.dot(du), du.dot(dv), dv.dot(dv));
                let (p, q) = (du.dot(away), dv.dot(away));
                let det = a * c - b * b;
                if det.abs() <= 1e-300 {
                    return Point2::ZERO;
                }
                Point2::new((p * c - q * b) / det, (q * a - p * b) / det)
            };
            // As far as the surface goes there (a little short of its
            // rim: of where it may come to a point).
            let (t0, t1) = e.range;
            let step_uv = |t: f64| step.pcurve.point_at(t);
            // (Where the surface comes to a point there — a ball's pole
            // — all the way to it; else a little short of its rim.)
            let pointed = |v: bool, low: bool| {
                let at = |k: f64| {
                    if v {
                        surface.point_at(u0 + span.x * k, if low { v0 } else { v1 })
                    } else {
                        surface.point_at(if low { u0 } else { u1 }, v0 + span.y * k)
                    }
                };
                at(0.1).distance(at(0.6)) <= within && at(0.3).distance(at(0.9)) <= within
            };
            let reach = reach_of(edge);
            let mut far = reach;
            let mut pole: Option<(bool, bool)> = None;
            for k in 0..=32 {
                let t = t0 + (t1 - t0) * f64::from(k) / 32.0;
                let (uv, g) = (step.pcurve.point_at(t), out_at(t));
                for (v, at, by, lo, hi, room) in [
                    (false, uv.x, g.x, u0, u1, span.x),
                    (true, uv.y, g.y, v0, v1, span.y),
                ] {
                    // (Not that way at all, but for the last bits of
                    // the arithmetic.)
                    if by.abs() * reach <= room * 1e-12 {
                        continue;
                    }
                    let low = by < 0.0;
                    let short = if pointed(v, low) { 0.0 } else { room * 1e-3 };
                    let edge_of_it = if low { lo + short } else { hi - short };
                    let here = ((edge_of_it - at) / by).max(0.0);
                    if here < far {
                        far = here;
                        pole = (short == 0.0).then_some((v, low));
                    }
                }
            }
            // And no further than the edge can be moved out before it
            // comes to nothing: the rim of a hole, moved into the hole.
            let mut least = f64::INFINITY;
            for k in 0..=32 {
                let t = t0 + (t1 - t0) * (f64::from(k) + 0.5) / 33.0;
                let h = (t1 - t0) * 1e-3;
                let (a, b, c) = (
                    e.curve.point_at((t - h).max(t0)),
                    e.curve.point_at(t),
                    e.curve.point_at((t + h).min(t1)),
                );
                let (ab, bc) = (b - a, c - b);
                let step = (ab.length() + bc.length()) / 2.0;
                if step <= 0.0 {
                    continue;
                }
                let bend = (bc.normalize_or_zero() - ab.normalize_or_zero()) / step;
                let uv = step_uv(t);
                let along = e.curve.derivative_at(t).1.normalize_or_zero();
                let walk = if reversed { -along } else { along };
                let towards = bend.dot(-surface.normal_at(uv).cross(walk));
                if towards > 1e-12 {
                    least = least.min(1.0 / towards);
                }
            }
            // (Short of that, unless the surface ends first.)
            // (Where the surface comes to a point just there, the edge
            // comes to nothing at it: that is closed, above.)
            if least < far * (1.0 - 1e-6) || (pole.is_none() && least < far) {
                far = 0.9 * least;
                pole = None;
            }
            if far <= reach * 1e-6 || far <= within * 1e3 {
                steps.push(kept);
                continue;
            }
            let moved = |t: f64| step.pcurve.point_at(t) + out_at(t) * far;
            // Out to a point the surface comes to: the face closes
            // there, if the whole edge comes to it together.
            let together = pole.filter(|&(v, low)| {
                let side = match (v, low) {
                    (true, true) => v0,
                    (true, false) => v1,
                    (false, true) => u0,
                    (false, false) => u1,
                };
                e.ends[0] == e.ends[1]
                    && (0..=16).all(|k| {
                        let at = moved(t0 + (t1 - t0) * f64::from(k) / 16.0);
                        let off = if v { at.y - side } else { at.x - side };
                        off.abs() <= 1e-9 * (span.x + span.y)
                    })
            });
            if together.is_some() {
                let on = |uv: Point2| surface.point_at(uv.x, uv.y);
                let (from, to) = (step.pcurve.point_at(t0), moved(t0));
                let tip = out.vertices.len();
                out.vertices.push(Vertex {
                    point: on(to),
                    tolerance: within * 4.0,
                    name: None,
                });
                let cubic = Curve3::new(
                    3,
                    vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                    (0..4)
                        .map(|i| on(from).lerp(on(to), f64::from(i) / 3.0))
                        .collect(),
                    None,
                )?;
                let line = Curve2::line(from, to)?;
                let curve = fitted(&cubic, (0.0, 1.0), &|x| on(line.point_at(x)))?;
                out.edges.push(Edge {
                    curve: Arc::new(curve),
                    range: (0.0, 1.0),
                    ends: [ends[0], tip],
                    tolerance: e.tolerance.max(within * 2.0),
                    name: None,
                    also: Vec::new(),
                    smooth: false,
                });
                let way = out.edges.len() - 1;
                let (first, last) = if reversed { (t1, t0) } else { (t0, t1) };
                let out_line =
                    |t: f64| Curve2::line(step.pcurve.point_at(t), moved(t)).map(Arc::new);
                steps.push(Use {
                    walk: Walk::Edge {
                        edge: way,
                        reversed: false,
                    },
                    pcurve: out_line(first)?,
                });
                steps.push(Use {
                    walk: Walk::Pole {
                        vertex: tip,
                        range: (0.0, 1.0),
                    },
                    pcurve: Arc::new(Curve2::line(moved(first), moved(last))?),
                });
                steps.push(Use {
                    walk: Walk::Edge {
                        edge: way,
                        reversed: true,
                    },
                    pcurve: out_line(last)?,
                });
                continue;
            }
            // The far edge, in (u, v) and in space, over the edge's own
            // parameters.
            let lift = |p: Point2| Point3::new(p.x, p.y, 0.0);
            let flat = Curve3::new(
                step.pcurve.degree(),
                step.pcurve.knots().to_vec(),
                step.pcurve
                    .control_points()
                    .iter()
                    .map(|p| lift(*p))
                    .collect(),
                Some(step.pcurve.weights().to_vec()),
            )?;
            let in_uv = pair(
                &flat,
                e.range,
                &|t| lift(moved(t)),
                1e-12 * (span.x + span.y),
            )?
            .1;
            let far_pcurve = Curve2::new(
                in_uv.degree(),
                in_uv.knots().to_vec(),
                in_uv
                    .control_points()
                    .iter()
                    .map(|p| Point2::new(p.x, p.y))
                    .collect(),
                Some(in_uv.weights().to_vec()),
            )?;
            let on = |uv: Point2| surface.point_at(uv.x, uv.y);
            let far_curve = fitted(&e.curve, e.range, &|t| on(far_pcurve.point_at(t)))?;
            // (An edge that closes on itself, where its face's surface
            // does too, has one way out and back: the seam, run on.)
            let closes = e.ends[0] == e.ends[1]
                && far_curve.point_at(t0).distance(far_curve.point_at(t1)) <= within * 4.0;
            let mut far_ends = [t0, t1].map(|t| {
                out.vertices.push(Vertex {
                    point: far_curve.point_at(t),
                    tolerance: within * 4.0,
                    name: None,
                });
                out.vertices.len() - 1
            });
            if closes {
                out.vertices.pop();
                far_ends[1] = far_ends[0];
            }
            out.edges.push(Edge {
                curve: Arc::new(far_curve),
                range: e.range,
                ends: far_ends,
                tolerance: e.tolerance.max(within * 2.0),
                name: None,
                also: Vec::new(),
                smooth: false,
            });
            let far_edge = out.edges.len() - 1;
            // (Where the face's surface does not close along it — a
            // hole's rim in a plane, closed in (u, v) too — the edge run
            // on is the loop alone: there is no seam to come out along.)
            let (start, end) = (step.pcurve.point_at(t0), step.pcurve.point_at(t1));
            if closes && start.distance(end) <= 1e-9 * (span.x + span.y) {
                steps.push(Use {
                    walk: Walk::Edge {
                        edge: far_edge,
                        reversed,
                    },
                    pcurve: Arc::new(far_pcurve),
                });
                continue;
            }
            // The two ways out to it, at the edge's ends: straight in
            // (u, v).
            let mut ways = [0, 0];
            let mut way_pcurves = Vec::new();
            for (k, t) in [t0, t1].into_iter().enumerate() {
                let (from, to) = (step.pcurve.point_at(t), far_pcurve.point_at(t));
                let line = Curve2::line(from, to)?;
                let cubic = Curve3::new(
                    3,
                    vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                    (0..4)
                        .map(|i| on(from).lerp(on(to), f64::from(i) / 3.0))
                        .collect(),
                    None,
                )?;
                let curve = fitted(&cubic, (0.0, 1.0), &|x| on(line.point_at(x)))?;
                way_pcurves.push(Arc::new(line));
                if closes && k == 1 {
                    ways[1] = ways[0];
                    continue;
                }
                out.edges.push(Edge {
                    curve: Arc::new(curve),
                    range: (0.0, 1.0),
                    ends: [ends[k], far_ends[k]],
                    tolerance: e.tolerance.max(within * 2.0),
                    name: Some("thick/way".to_owned()),
                    also: Vec::new(),
                    smooth: false,
                });
                ways[k] = out.edges.len() - 1;
            }
            // Around the edge instead of along it: out at where the
            // walk comes to it, along the far edge, back in.
            let (first, last) = if reversed { (1, 0) } else { (0, 1) };
            steps.push(Use {
                walk: Walk::Edge {
                    edge: ways[first],
                    reversed: false,
                },
                pcurve: way_pcurves[first].clone(),
            });
            steps.push(Use {
                walk: Walk::Edge {
                    edge: far_edge,
                    reversed,
                },
                pcurve: Arc::new(far_pcurve),
            });
            steps.push(Use {
                walk: Walk::Edge {
                    edge: ways[last],
                    reversed: true,
                },
                pcurve: way_pcurves[last].clone(),
            });
        }
        // Where the walk comes back in from one far edge and goes
        // straight out again to the next, it goes around the corner
        // instead: on along the one far edge and back along the other,
        // to where the two meet.
        let on = |uv: Point2| surface.point_at(uv.x, uv.y);
        let is_way = |out: &Solid, step: &Use, back: bool| match step.walk {
            Walk::Edge { edge, reversed } => {
                reversed == back && out.edges[edge].name.as_deref() == Some("thick/way")
            }
            Walk::Pole { .. } => false,
        };
        // Where a way out runs back along the edge walked before it (or
        // a way back in along the edge walked after it) — the face runs
        // on across an edge from an inside corner, along the other edge
        // there — that edge ends where the way does, and the way is no
        // part of the walk: there is no slit out and back between them.
        let mut k = 0;
        while steps.len() >= 3 && k < steps.len() {
            let n = steps.len();
            let (i, j) = (k, (k + 1) % n);
            let out_after = is_way(&out, &steps[j], false) && !is_way(&out, &steps[i], true);
            let back_before = is_way(&out, &steps[i], true) && !is_way(&out, &steps[j], false);
            let (way, other) = match (out_after, back_before) {
                (true, _) => (j, i),
                (_, true) => (i, j),
                _ => {
                    k += 1;
                    continue;
                }
            };
            let (Walk::Edge { edge: w, .. }, Walk::Edge { edge: o, reversed }) =
                (steps[way].walk, steps[other].walk)
            else {
                k += 1;
                continue;
            };
            let far_vertex = out.edges[w].ends[1];
            let (near, far) = (
                steps[way].pcurve.point_at(0.0),
                steps[way].pcurve.point_at(1.0),
            );
            let (lo, hi) = out.edges[o].range;
            let (a, b) = if reversed { (hi, lo) } else { (lo, hi) };
            // (The end of the edge at the way: its last for a way out
            // after it, its first for a way back in before it.)
            let (at_end, from_end) = if out_after { (b, a) } else { (a, b) };
            let pcurve = steps[other].pcurve.clone();
            let lie = (far - near).normalize_or_zero();
            let heading = (pcurve.point_at(from_end) - pcurve.point_at(at_end)).normalize_or_zero();
            let along = pcurve.point_at(at_end).distance(near) <= 1e-9 * (span.x + span.y)
                && lie.dot(heading) > 1.0 - 1e-9;
            // Where along the edge it passes the way's far end.
            let (mut x, mut y) = (at_end, from_end);
            let ahead = |t: f64| (pcurve.point_at(t) - far).dot(lie);
            for _ in 0..80 {
                let mid = (x + y) / 2.0;
                if ahead(mid) < 0.0 {
                    x = mid;
                } else {
                    y = mid;
                }
            }
            let t = (x + y) / 2.0;
            let reaches = ahead(from_end) > 1e-9 * (span.x + span.y)
                && pcurve.point_at(t).distance(far) <= 1e-9 * (span.x + span.y);
            if !(along && reaches) {
                k += 1;
                continue;
            }
            let edge = &mut out.edges[o];
            let last = (at_end == hi) == (lo < hi);
            if last {
                (edge.range.1, edge.ends[1]) = (t, far_vertex);
            } else {
                (edge.range.0, edge.ends[0]) = (t, far_vertex);
            }
            steps.remove(way);
            k = 0;
        }
        let mut k = 0;
        while steps.len() >= 4 && k < steps.len() {
            let n = steps.len();
            let (i, j) = (k, (k + 1) % n);
            if !(is_way(&out, &steps[i], true) && is_way(&out, &steps[j], false)) {
                k += 1;
                continue;
            }
            let (before, after) = (&steps[(i + n - 1) % n], &steps[(j + 1) % n]);
            let far_of = |step: &Use| match step.walk {
                Walk::Edge { edge, .. } => out.edges[edge].ends[1],
                Walk::Pole { vertex, .. } => vertex,
            };
            let (from_vertex, to_vertex) = (far_of(&steps[i]), far_of(&steps[j]));
            let (from, to) = (steps[i].pcurve.point_at(1.0), steps[j].pcurve.point_at(1.0));
            // The ways the two far edges run there, as they are walked.
            let heading = |step: &Use, end: bool| -> Point2 {
                let (a, b) = match step.walk {
                    Walk::Edge { edge, reversed } => {
                        let (t0, t1) = out.edges[edge].range;
                        if reversed { (t1, t0) } else { (t0, t1) }
                    }
                    Walk::Pole { range, .. } => range,
                };
                let h = (b - a) * 1e-4;
                if end {
                    step.pcurve.point_at(b) - step.pcurve.point_at(b - h)
                } else {
                    step.pcurve.point_at(a + h) - step.pcurve.point_at(a)
                }
            };
            let (ta, tb) = (heading(before, true), heading(after, false));
            let cross = ta.perp_dot(tb);
            let gap = to - from;
            let meet = (cross.abs() > 1e-9 * ta.length() * tb.length()).then(|| {
                let a = gap.perp_dot(tb) / cross;
                from + ta * a
            });
            let inside = |p: Point2| p.x >= u0 && p.x <= u1 && p.y >= v0 && p.y <= v1;
            let corner =
                meet.filter(|m| inside(*m) && (*m - from).dot(ta) > 0.0 && (to - *m).dot(tb) > 0.0);
            let mut around: Vec<Use> = Vec::new();
            let link =
                |out: &mut Solid, a: (usize, Point2), b: (usize, Point2)| -> anyhow::Result<Use> {
                    let line = Curve2::line(a.1, b.1)?;
                    let cubic = Curve3::new(
                        3,
                        vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
                        (0..4)
                            .map(|i| on(a.1).lerp(on(b.1), f64::from(i) / 3.0))
                            .collect(),
                        None,
                    )?;
                    let curve = fitted(&cubic, (0.0, 1.0), &|x| on(line.point_at(x)))?;
                    out.edges.push(Edge {
                        curve: Arc::new(curve),
                        range: (0.0, 1.0),
                        ends: [a.0, b.0],
                        tolerance: within * 4.0,
                        name: None,
                        also: Vec::new(),
                        smooth: false,
                    });
                    Ok(Use {
                        walk: Walk::Edge {
                            edge: out.edges.len() - 1,
                            reversed: false,
                        },
                        pcurve: Arc::new(line),
                    })
                };
            // Where the face turns inwards, the two far edges cross
            // instead of parting: each ends where they cross.
            let crossing =
                meet.filter(|m| inside(*m) && (*m - from).dot(ta) < 0.0 && (to - *m).dot(tb) < 0.0);
            let (bi, ai) = ((i + n - 1) % n, (j + 1) % n);
            let mut crossed = false;
            if let (
                Some(m),
                Walk::Edge {
                    edge: eb,
                    reversed: rb,
                },
                Walk::Edge {
                    edge: ea,
                    reversed: ra,
                },
            ) = (crossing, steps[bi].walk, steps[ai].walk)
                && eb != ea
            {
                // Where along an edge its (u, v) curve passes the crossing.
                let passes = |step: &Use, edge: usize, way: Point2| {
                    let (mut lo, mut hi) = out.edges[edge].range;
                    let ahead = |t: f64| (step.pcurve.point_at(t) - m).dot(way);
                    let rising = ahead(hi) > ahead(lo);
                    for _ in 0..80 {
                        let mid = (lo + hi) / 2.0;
                        if (ahead(mid) > 0.0) == rising {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                    (lo + hi) / 2.0
                };
                let (tb_at, ta_at) = (passes(&steps[bi], eb, ta), passes(&steps[ai], ea, tb));
                let near_enough = |step: &Use, t: f64| {
                    step.pcurve.point_at(t).distance(m) <= 1e-9 * (span.x + span.y)
                };
                if near_enough(&steps[bi], tb_at) && near_enough(&steps[ai], ta_at) {
                    out.vertices.push(Vertex {
                        point: on(m),
                        tolerance: within * 4.0,
                        name: None,
                    });
                    let at = out.vertices.len() - 1;
                    // (The one walked before ends there; the one after
                    // starts there.)
                    let edge = &mut out.edges[eb];
                    if rb {
                        (edge.range.0, edge.ends[0]) = (tb_at, at);
                    } else {
                        (edge.range.1, edge.ends[1]) = (tb_at, at);
                    }
                    let edge = &mut out.edges[ea];
                    if ra {
                        (edge.range.1, edge.ends[1]) = (ta_at, at);
                    } else {
                        (edge.range.0, edge.ends[0]) = (ta_at, at);
                    }
                    crossed = true;
                }
            }
            match corner {
                _ if crossed => {}
                Some(m) => {
                    out.vertices.push(Vertex {
                        point: on(m),
                        tolerance: within * 4.0,
                        name: None,
                    });
                    let at = out.vertices.len() - 1;
                    around.push(link(&mut out, (from_vertex, from), (at, m))?);
                    around.push(link(&mut out, (at, m), (to_vertex, to))?);
                }
                None if from.distance(to) > 1e-12 * (span.x + span.y) => {
                    around.push(link(&mut out, (from_vertex, from), (to_vertex, to))?);
                }
                // Where the two far edges come to one point (edges that
                // run on into each other smoothly, run on as far), they
                // meet there: the walk goes on from the one into the
                // other, with no slit out and back between them.
                None if from_vertex != to_vertex
                    && matches!(before.walk, Walk::Edge { .. })
                    && matches!(after.walk, Walk::Edge { .. }) =>
                {
                    for edge in &mut out.edges {
                        for end in &mut edge.ends {
                            if *end == to_vertex {
                                *end = from_vertex;
                            }
                        }
                    }
                }
                None => {
                    k += 1;
                    continue;
                }
            }
            // (The later of the two first: the other keeps its place.)
            let (low, high) = (i.min(j), i.max(j));
            steps.remove(high);
            steps.remove(low);
            let at = if j == 0 { steps.len() } else { low };
            for (n, step) in around.into_iter().enumerate() {
                steps.insert(at + n, step);
            }
            k = 0;
        }
        loops.push(steps);
    }
    out.faces.push(Face {
        surface: surface.clone(),
        outward: f.outward,
        loops,
        tolerance: f.tolerance,
        name: f.name.clone(),
        also: Vec::new(),
        smooth: Vec::new(),
    });
    // Only what the face walks.
    let walked: Vec<bool> = (0..out.edges.len())
        .map(|e| {
            out.faces[0]
                .loops
                .iter()
                .flatten()
                .any(|s| matches!(s.walk, Walk::Edge { edge, .. } if edge == e))
        })
        .collect();
    let renumber: Vec<usize> = walked
        .iter()
        .scan(0, |n, w| {
            *n += usize::from(*w);
            Some(n.saturating_sub(1))
        })
        .collect();
    let mut k = 0;
    out.edges.retain(|_| {
        k += 1;
        walked[k - 1]
    });
    for step in out.faces[0].loops.iter_mut().flatten() {
        if let Walk::Edge { edge, .. } = &mut step.walk {
            *edge = renumber[*edge];
        }
    }
    Ok(out)
}

/// A row of weighted control points over `knots` (of `degree`) with its
/// end moved out to `to`: the same curve on what it ran over, run on
/// beyond as the curve itself does (a line straight on, an arc around).
pub(crate) fn run_out(
    degree: usize,
    knots: &[f64],
    row: &[[f64; 4]],
    to: f64,
) -> (Vec<f64>, Vec<[f64; 4]>) {
    let n = row.len();
    // The last piece that is one.
    let mut k = n - 1;
    while k > degree && knots[k] >= knots[k + 1] {
        k -= 1;
    }
    let mut longer = knots.to_vec();
    for knot in longer.iter_mut().skip(n) {
        *knot = to;
    }
    // What the piece is at any `degree` parameters at once (its
    // blossom): at those of a control point's knots, that point.
    let at = |args: &[f64]| -> [f64; 4] {
        let mut d: Vec<[f64; 4]> = row[k - degree..=k].to_vec();
        for r in 1..=degree {
            for j in (r..=degree).rev() {
                let i = k - degree + j;
                let (a, b) = (knots[i], knots[i + degree + 1 - r]);
                let x = (args[r - 1] - a) / (b - a);
                d[j] = std::array::from_fn(|c| d[j - 1][c] * (1.0 - x) + d[j][c] * x);
            }
        }
        d[degree]
    };
    let mut out = row.to_vec();
    for (j, point) in out.iter_mut().enumerate().skip(n.saturating_sub(degree)) {
        *point = at(&longer[j + 1..=j + degree]);
    }
    (longer, out)
}

/// `surface` run on past the end of its u (or, with `v`, its v) — the
/// low end, with `low` — to the parameter `to`.
#[allow(clippy::needless_range_loop)]
pub fn run_on_surface(
    surface: &NurbsSurface,
    v: bool,
    low: bool,
    to: f64,
) -> anyhow::Result<NurbsSurface> {
    let (p, q) = surface.degrees();
    let (nu, nv) = surface.counts();
    let (ku, kv) = surface.knots();
    let at = |i: usize, j: usize| {
        let (point, w) = (surface.control_point(i, j), surface.weights()[i * nv + j]);
        [point.x * w, point.y * w, point.z * w, w]
    };
    // Rows along the direction that is run on, turned about for its low
    // end.
    let (degree, knots, rows, along) = if v { (q, kv, nu, nv) } else { (p, ku, nv, nu) };
    let (mut knots, to) = (knots.to_vec(), if low { -to } else { to });
    if low {
        knots = knots.iter().rev().map(|k| -k).collect();
    }
    let mut made: Vec<Vec<[f64; 4]>> = Vec::new();
    let mut longer = knots.clone();
    for r in 0..rows {
        let mut row: Vec<[f64; 4]> = (0..along)
            .map(|k| if v { at(r, k) } else { at(k, r) })
            .collect();
        if low {
            row.reverse();
        }
        let (k, mut out) = run_out(degree, &knots, &row, to);
        if low {
            out.reverse();
        }
        longer = k;
        made.push(out);
    }
    if low {
        longer = longer.iter().rev().map(|k| -k).collect();
    }
    let (mut points, mut weights) = (Vec::new(), Vec::new());
    for i in 0..nu {
        for j in 0..nv {
            let h = if v { made[i][j] } else { made[j][i] };
            points.push(Point3::new(h[0], h[1], h[2]) / h[3]);
            weights.push(h[3]);
        }
    }
    let (ku, kv) = if v {
        (ku.to_vec(), longer)
    } else {
        (longer, kv.to_vec())
    };
    Ok(NurbsSurface::new(
        p,
        q,
        ku,
        kv,
        nu,
        nv,
        points,
        Some(weights),
    )?)
}

/// `solid` with its faces `faces` moved by `by` without turning.
///
/// Faces that are all of a feature — a hole, a notch, a boss: what is
/// closed over when they are taken off the body ([`crate::heal`]) —
/// are moved as that feature, where it slides along the faces it is cut
/// from or stands on: the hole is filled and drilled anew.
///
/// Any others each alone: a flat face is moved to where its plane goes
/// (sliding in itself, it stays), and the faces beside it run on to
/// meet it where they stand square to it; what any other face sweeps
/// on its way is added to the solid where it moves out of it, and taken
/// from it where it moves in.
pub fn faces_moved(solid: &Solid, faces: &[usize], by: Point3) -> anyhow::Result<Solid> {
    use workpiece_boolean::{Op, combine};
    ensure!(!faces.is_empty(), "pick the faces to move");
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    if let Some(made) = flat_faces_moved(solid, faces, by, size) {
        return Ok(made);
    }
    if let Some(made) = feature_moved(solid, faces, by) {
        return Ok(made);
    }
    let mut swept = Vec::new();
    for (k, &face) in faces.iter().enumerate() {
        let id = format!("moved/f{k}");
        let f = &solid.faces[face];
        // A flat face: by how far its plane goes.
        let flat = f.loops.iter().flatten().next().and_then(|step| {
            let n = normal_out(f, step.pcurve.point_at(solid.span(step).0));
            let flat = f.loops.iter().flatten().all(|step| {
                let (a, b) = solid.span(step);
                (0..=4).all(|k| {
                    let uv = step.pcurve.point_at(a + (b - a) * f64::from(k) / 4.0);
                    (normal_out(f, uv) - n).length() < 1e-9
                })
            });
            flat.then_some(n.dot(by))
        });
        match flat {
            Some(far) if far.abs() <= size * 1e-12 => {}
            Some(far) => swept.push((slab(solid, face, far, &id)?, far > 0.0)),
            None => swept.push(slab_along(solid, face, by, &id)?),
        }
    }
    let mut made = solid.clone();
    // What is added first, then what is taken.
    for out_of in [true, false] {
        for (slab, _) in swept.iter().filter(|s| s.1 == out_of) {
            let op = if out_of { Op::Union } else { Op::Cut };
            made = combine(op, &made, slab).context("moving a face")?.solid;
        }
    }
    Ok(made)
}

/// `solid` with its flat faces `faces` moved by `by`, each by how far
/// its plane goes, made where it is ([`crate::tweak`]): if they are all
/// flat, no two of them that both move share an edge (what becomes of
/// the corner between two such is the slabs' to say), and the body
/// stays made up as it is. `None` if not.
fn flat_faces_moved(solid: &Solid, faces: &[usize], by: Point3, size: f64) -> Option<Solid> {
    let mut far = vec![0.0; solid.faces.len()];
    for &face in faces {
        let f = &solid.faces[face];
        let way = crate::tweak::flat_way(&f.surface, size * 1e-12)?;
        let out = if f.outward { way } else { -way };
        let off = out.dot(by);
        if off.abs() > size * 1e-12 {
            far[face] = off;
        }
    }
    for edge in 0..solid.edges.len() {
        let moving = solid.faces.iter().enumerate().filter(|(f, face)| {
            let mut steps = face.loops.iter().flatten();
            far[*f] != 0.0
                && steps.any(|s| matches!(s.walk, Walk::Edge { edge: e, .. } if e == edge))
        });
        if moving.count() > 1 {
            return None;
        }
    }
    crate::tweak::faces_off_same(solid, faces, &|f| far[f], size)
}

/// `solid` with the feature its faces `faces` are all of moved by `by`,
/// if they are one that slides: what closing the body over them puts
/// there (or takes away), put back (or taken away again) `by` further
/// on. `None` if they are not closed over, or if what closes them over
/// would not slide in itself that way.
fn feature_moved(solid: &Solid, faces: &[usize], by: Point3) -> Option<Solid> {
    use workpiece_boolean::{Op, combine, measure};
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let healed = crate::heal::faces_deleted(solid, faces).ok()?;
    let grew = measure(&healed).volume > measure(solid).volume;
    let plug = if grew {
        combine(Op::Cut, &healed, solid).ok()?.solid
    } else {
        combine(Op::Cut, solid, &healed).ok()?.solid
    };
    if plug.is_empty() {
        return None;
    }
    // Its faces that are not the feature's own lie in the faces it is
    // cut from: they have to slide in themselves.
    let near = solid.tolerance().max(size * 1e-9);
    for face in &plug.faces {
        let mut own = true;
        let mut slides = true;
        for step in face.loops.iter().flatten() {
            let (a, b) = plug.span(step);
            for k in 0..=4 {
                let uv = step
                    .pcurve
                    .point_at(a + (b - a) * (f64::from(k) + 0.5) / 5.0);
                let p = face.surface.point_at(uv.x, uv.y);
                own &= faces
                    .iter()
                    .any(|&g| workpiece_boolean::lies_on(solid, g, p, near));
                slides &= face.surface.normal_at(uv).dot(by).abs() <= by.length() * 1e-9;
            }
        }
        if !own && !slides {
            return None;
        }
    }
    let moved = plug.moved(&|p| p + by).ok()?;
    let op = if grew { Op::Cut } else { Op::Union };
    let made = combine(op, &healed, &moved).ok()?.solid;
    (!made.is_empty()).then_some(made)
}

/// `solid` with its faces `faces` moved by `to`, a turn and a shift
/// (which keeps lengths and angles). Without a turn that is
/// [`faces_moved`]. Turned, flat faces of one plane are moved to the
/// plane `to` takes theirs to ([`faces_to_plane`]): a side turned about
/// its lower edge leans. Faces that bend, or of several planes, are
/// not turned yet.
pub fn faces_placed(
    solid: &Solid,
    faces: &[usize],
    to: &dyn Fn(Point3) -> Point3,
) -> anyhow::Result<Solid> {
    ensure!(!faces.is_empty(), "pick the faces to move");
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let by = to(Point3::ZERO);
    let shifted = [Point3::X, Point3::Y, Point3::Z]
        .into_iter()
        .all(|axis| (to(axis) - by - axis).length() < 1e-12);
    if shifted {
        // (Moved nowhere, a face is where it was.)
        if by.length() <= size * 1e-12 {
            return Ok(solid.clone());
        }
        return faces_moved(solid, faces, by);
    }
    // The plane of the first, which all of them have to lie in.
    let mut plane: Option<(Point3, Point3)> = None;
    for &face in faces {
        let f = &solid.faces[face];
        let ((u0, u1), (v0, v1)) = f.surface.domain();
        for (i, j) in [
            (0.0, 0.0),
            (1.0, 0.0),
            (0.0, 1.0),
            (1.0, 1.0),
            (0.5, 0.5),
            (0.3, 0.8),
        ] {
            let uv = Point2::new(u0 + (u1 - u0) * i, v0 + (v1 - v0) * j);
            let (p, n) = (f.surface.point_at(uv.x, uv.y), normal_out(f, uv));
            let (origin, normal) = *plane.get_or_insert((p, n));
            ensure!(
                (n - normal).length() < 1e-9 && (p - origin).dot(normal).abs() < size * 1e-9,
                "only flat faces of one plane are turned: others are not made yet"
            );
        }
    }
    let (origin, normal) = plane.context("pick the faces to move")?;
    faces_to_plane(solid, faces, to(origin), to(origin + normal) - to(origin))
}

/// `solid` with its faces `faces` replaced by the plane through
/// `origin` across `normal`: where the plane is out of the body from a
/// face, the body runs on to it, straight off the face; where it is in
/// the body, what is between the face and the plane is taken off.
pub fn faces_to_plane(
    solid: &Solid,
    faces: &[usize],
    origin: Point3,
    normal: Point3,
) -> anyhow::Result<Solid> {
    use workpiece_boolean::{Op, combine};
    ensure!(!faces.is_empty(), "pick the faces to replace");
    let normal = normal.try_normalize().context("a plane has a normal")?;
    let reach = {
        let (lo, hi) = solid.extent();
        (hi - lo).length() * 2.0 + (lo - origin).length() + (hi - origin).length()
    };
    let mut made = solid.clone();
    let mut beyond = Vec::new();
    for (k, &face) in faces.iter().enumerate() {
        // All that is straight off the face, out of the body and into
        // it; of that, what is past the plane on the face's outside.
        let out = slab(solid, face, reach, &format!("replace/out{k}"))?;
        let into = slab(solid, face, -reach, &format!("replace/in{k}"))?;
        let f = &solid.faces[face];
        let step = f
            .loops
            .iter()
            .flatten()
            .next()
            .context("a face has edges")?;
        let uv = step.pcurve.point_at(solid.span(step).0);
        let facing = normal_out(f, uv).dot(normal);
        ensure!(
            facing.abs() > 1e-6,
            "the plane stands on edge to the face it is to replace"
        );
        let through = combine(Op::Union, &out, &into)
            .context("running a face on")?
            .solid;
        let [front, behind] = crate::split::halves(&through, origin, normal)?;
        beyond.push(if facing > 0.0 { front } else { behind });
        made = combine(Op::Union, &made, &out)
            .context("running the body on to the plane")?
            .solid;
    }
    for past in &beyond {
        made = combine(Op::Cut, &made, past)
            .context("ending the body at the plane")?
            .solid;
    }
    Ok(made)
}

/// The unit normal of `face` at (u, v), out of its body.
fn normal_out(face: &workpiece_boolean::model::Face, uv: Point2) -> Point3 {
    let n = face.surface.normal_at(uv);
    if face.outward { n } else { -n }
}

/// Whether face `face` of `solid`, moved off itself by `distance`, still
/// meets the faces beside it: each of its edges, moved with it, has to
/// be in the body or on it yet — but one the body is on the inside of
/// (an outside edge), moved out, which the face beside it runs on to. A
/// face pushed in through the far side of the body, or raised out past
/// the top of a wall that stands on it, has left what it met behind.
fn stays_within(solid: &Solid, face: usize, distance: f64) -> anyhow::Result<()> {
    let f = &solid.faces[face];
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let near = solid.tolerance().max(size * 1e-9);
    let placer = workpiece_boolean::Placer::new(solid);
    for step in f.loops.iter().flatten() {
        let Walk::Edge { edge, .. } = step.walk else {
            continue;
        };
        let inside_edge = opening(solid, edge).is_some_and(|a| a > std::f64::consts::PI);
        if distance > 0.0 && !inside_edge {
            continue;
        }
        let (a, b) = solid.edges[edge].range;
        for share in [0.25, 0.5, 0.75] {
            let t = a + (b - a) * share;
            let uv = step.pcurve.point_at(t);
            let moved = f.surface.point_at(uv.x, uv.y) + normal_out(f, uv) * distance;
            ensure!(
                placer.side(moved, near) != Some(workpiece_boolean::Side::Out),
                "the face {} is moved past the faces it meets: its edge {} would leave the body",
                f.name.as_deref().unwrap_or("picked"),
                solid.edges[edge].name.as_deref().unwrap_or("there")
            );
        }
    }
    Ok(())
}

/// Whether the faces beside face `face` of `solid` (but those of
/// `faces`, moved with it) stand square to it all along the edges
/// between them, each with a straight line of its own surface running
/// off the edge along the face's normal: then the side of the face's
/// slab is that face run on (or cut back) in itself. An error naming
/// the first that does not.
fn square_beside(solid: &Solid, faces: &[usize], face: usize, size: f64) -> anyhow::Result<()> {
    let f = &solid.faces[face];
    let tol = solid.tolerance().max(size * 1e-9);
    // (How far along the normal a face beside is asked to go straight:
    // a ball's face, square at its equator, is off the line by the
    // square of that over its diameter.)
    let reach = size * 1e-3;
    for step in f.loops.iter().flatten() {
        let Walk::Edge { edge, .. } = step.walk else {
            continue;
        };
        for (g, other) in solid.faces.iter().enumerate() {
            if g == face || faces.contains(&g) {
                continue;
            }
            let Some(there) = other
                .loops
                .iter()
                .flatten()
                .find(|s| matches!(s.walk, Walk::Edge { edge: e, .. } if e == edge))
            else {
                continue;
            };
            let flat = crate::tweak::flat_way(&other.surface, tol * 1e-3).is_some();
            let (a, b) = solid.edges[edge].range;
            let square = (0..=4).all(|k| {
                let t = a + (b - a) * f64::from(k) / 4.0;
                let n = normal_out(f, step.pcurve.point_at(t));
                let uv = there.pcurve.point_at(t);
                if other.surface.normal_at(uv).dot(n).abs() > 1e-9 {
                    return false;
                }
                if flat {
                    return true;
                }
                // (Straight across along a parameter that runs along the
                // normal there: a cylinder's side along its axis.)
                let s = &other.surface;
                let ((p, q), (nu, nv)) = (s.degrees(), s.counts());
                let (_, du, dv) = s.derivatives_at(uv.x, uv.y);
                let along = |d: Point3| d.normalize_or_zero().cross(n).length() <= 1e-9;
                if (p == 1 && nu == 2 && along(du)) || (q == 1 && nv == 2 && along(dv)) {
                    return true;
                }
                let p = other.surface.point_at(uv.x, uv.y);
                [1.0, -1.0].into_iter().any(|way: f64| {
                    [0.5, 1.0].into_iter().all(|share| {
                        let q = p + n * (way * share * reach);
                        let (at, _) = workpiece_boolean::geometry::foot(&other.surface, q, uv);
                        other.surface.point_at(at.x, at.y).distance(q) <= tol
                    })
                })
            });
            ensure!(
                square,
                "the face {} beside the offset face {} does not stand square to it, and it \
                 cannot run on (or be cut back) along its own surface to meet it with the \
                 body made up as it is: offsets that change that are not made yet",
                other.name.as_deref().unwrap_or("there"),
                f.name.as_deref().unwrap_or("picked"),
            );
        }
    }
    Ok(())
}

/// `solid` with its faces `faces` moved off themselves by `distance`
/// along their normals: out of the solid, or (less than nothing) into
/// it — a hole widened, a boss made thinner, a wall pushed out. The
/// faces beside them run on (or are cut back) along their own surfaces
/// to meet them: a frustum's side on along its cone to its moved top, a
/// ball's face on around the ball. Where one cannot — it does not reach
/// that far, or meeting there would change how the body is made up —
/// and does not stand square to the face either (then the face's slab
/// is what it runs on through), the offset is refused.
pub fn faces_offset(solid: &Solid, faces: &[usize], distance: f64) -> anyhow::Result<Solid> {
    use workpiece_boolean::{Op, combine};
    ensure!(!faces.is_empty(), "pick the faces to offset");
    ensure!(distance != 0.0 && distance.is_finite(), "by some distance");
    // All the faces of a smooth network of patches: the body that far
    // off it, moved as one.
    if (0..solid.faces.len()).all(|f| faces.contains(&f))
        && let Some(made) = smooth_walls(solid, faces, &[distance], false, "offset")
    {
        return made;
    }
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    // Made where it is: the faces beside them run on (or are cut back)
    // in their own surfaces to meet them — a cone's side on along the
    // cone to its moved top, a slanted wall on in its plane.
    let mut off = vec![0.0; solid.faces.len()];
    for &face in faces {
        off[face] = distance;
    }
    if let Some(made) = crate::tweak::offset_same(solid, &off, size, true) {
        return Ok(made);
    }
    // Otherwise each face's slab, added or taken: what the faces beside
    // it are run on to only where they stand square to it, each along
    // the straight lines it has that way.
    for &face in faces {
        stays_within(solid, face, distance)?;
        square_beside(solid, faces, face, size)?;
    }
    // Where two of them part at the edge between them as they move (an
    // outside edge, moving out), each runs on until it meets the other.
    let moved_at = |edge: usize| {
        let beside = solid.faces.iter().enumerate().filter(|(_, face)| {
            let mut steps = face.loops.iter().flatten();
            steps.any(|s| matches!(s.walk, Walk::Edge { edge: e, .. } if e == edge))
        });
        beside.filter(|(f, _)| faces.contains(f)).count() == 2
    };
    let half = std::f64::consts::PI;
    let parting = |edge: usize| -> Option<f64> {
        let angle = opening(solid, edge)?;
        let gap = if distance > 0.0 {
            half - angle
        } else {
            angle - half
        };
        (gap > 1e-9 && moved_at(edge)).then(|| distance.abs() * libm::tan(gap / 2.0))
    };
    let mut made = solid.clone();
    for (k, &face) in faces.iter().enumerate() {
        let id = format!("offset/f{k}");
        let mut far: Vec<(usize, f64)> = Vec::new();
        for step in solid.faces[face].loops.iter().flatten() {
            if let Walk::Edge { edge, .. } = step.walk
                && let Some(by) = parting(edge)
                && far.iter().all(|x| x.0 != edge)
            {
                far.push((edge, by));
            }
        }
        let slab = if far.is_empty() {
            slab(solid, face, distance, &id)?
        } else {
            let wider = run_on(solid, face, &far)?;
            slab(&wider, 0, distance, &id)?
        };
        let op = if distance > 0.0 { Op::Union } else { Op::Cut };
        made = combine(op, &made, &slab)
            .context("offsetting a face")?
            .solid;
    }
    Ok(made)
}

/// The faces `faces` of `solid`, as a sheet, thickened by `distance`
/// along their normals out of the solid (into it, for less than
/// nothing; `both` ways, with that): every face's slab, and where the
/// slabs of two faces part at the edge between them, the tube around
/// that edge — or, with `sharp`, the faces run on until they meet.
pub fn thicken(
    solid: &Solid,
    faces: &[usize],
    distance: f64,
    both: bool,
    sharp: bool,
) -> anyhow::Result<Solid> {
    use workpiece_boolean::{Op, combine};
    ensure!(distance != 0.0 && distance.is_finite(), "by some distance");
    ensure!(!faces.is_empty(), "pick the faces to thicken");
    // A smooth network of patches: moved as one, the wall ending square
    // to it along its open edges.
    let layers = if both {
        vec![-distance.abs(), distance.abs()]
    } else {
        vec![distance.min(0.0), distance.max(0.0)]
    };
    if let Some(made) = smooth_walls(solid, faces, &layers, false, "thick") {
        return made;
    }
    let d = distance.abs();
    let mut faces_of: Vec<Vec<usize>> = vec![Vec::new(); solid.edges.len()];
    for &f in faces {
        for step in solid.faces[f].loops.iter().flatten() {
            if let Walk::Edge { edge, .. } = step.walk
                && !faces_of[edge].contains(&f)
            {
                faces_of[edge].push(f);
            }
        }
    }
    let half = std::f64::consts::PI;
    let mut pieces: Vec<(String, Solid)> = Vec::new();
    let sides: Vec<f64> = if both {
        vec![distance, -distance]
    } else {
        vec![distance]
    };
    for (s, &side) in sides.iter().enumerate() {
        // The edges between two of the faces at which their slabs part
        // on this side, each with how far a face has to run on past it
        // to meet the other.
        let parting: Vec<(usize, f64)> = (0..solid.edges.len())
            .filter(|&e| faces_of[e].len() == 2)
            .filter_map(|e| {
                let angle = opening(solid, e)?;
                let gap = if side > 0.0 {
                    half - angle
                } else {
                    angle - half
                };
                (gap > 1e-9).then(|| (e, d * libm::tan(gap / 2.0)))
            })
            .collect();
        for &f in faces {
            let id = format!("thick/s{s}/f{f}");
            let across: Vec<usize> = parting
                .iter()
                .map(|p| p.0)
                .filter(|e| faces_of[*e].contains(&f))
                .collect();
            // (To both sides: one slab, from the face's far side on
            // the one to its far side on the other.)
            if both && s == 1 {
                continue;
            }
            let through = |of: &Solid, face: usize| -> anyhow::Result<Solid> {
                if !both {
                    return slab(of, face, side, &id);
                }
                let back = slab(of, face, -side, &format!("{id}/back"))?;
                let far = back
                    .faces
                    .iter()
                    .position(|x| x.name.as_deref() == Some(&format!("{id}/back/far")))
                    .context("a slab has a far face")?;
                slab(&back, far, -2.0 * side.abs(), &id)
            };
            let made = if sharp && !across.is_empty() {
                let far: Vec<(usize, f64)> = parting
                    .iter()
                    .filter(|p| across.contains(&p.0))
                    .copied()
                    .collect();
                run_on(solid, f, &far)
                    .and_then(|wider| through(&wider, 0))
                    .and_then(|piece| mitred(piece, solid, f, &across, &faces_of, side))
            } else {
                through(solid, f)
            };
            let mut piece =
                made.with_context(|| format!("thickening face {:?}", solid.faces[f].name))?;
            if !both && let Some(past) = past_axis(solid, f, side, &format!("{id}/x")) {
                pieces.push((format!("{id}/x"), past));
            }
            let far: Vec<usize> = (0..piece.edges.len())
                .filter(|&k| {
                    let name = piece.edges[k].name.as_deref();
                    name.is_some_and(|n| n.starts_with(&format!("{id}/far")))
                })
                .collect();
            for face in &mut piece.faces {
                if face.name.as_deref() == Some(&format!("{id}/far")) {
                    face.smooth = far.clone();
                }
            }
            pieces.push((id, piece));
        }
        if sharp {
            continue;
        }
        // Of a tube only what is between the two slabs: not what is
        // on the other side of the faces, where the sheet has nothing.
        let between = |mut piece: Solid, beside: &[usize], id: &str| -> anyhow::Result<Solid> {
            for &f in beside {
                let behind = slab(solid, f, -side, &format!("{id}/behind{f}"))?;
                piece = combine(Op::Cut, &piece, &behind)
                    .with_context(|| format!("cutting {id} back to the sheet's side"))?
                    .solid;
                // (Nor what the face's own slab has: the tube and the
                // slabs then lie against each other, not in each other.)
                let front = slab(solid, f, side, &format!("{id}/front{f}"))?;
                piece = combine(Op::Cut, &piece, &front)
                    .with_context(|| format!("cutting {id} back to its slabs"))?
                    .solid;
            }
            Ok(piece)
        };
        for &(e, _) in &parting {
            let id = format!("thick/s{s}/e{e}");
            let whole = tube(solid, e, d, &id)?;
            pieces.push((id.clone(), between(whole, &faces_of[e], &id)?));
        }
        // A ball where tubes end inside the sheet (not at its rim,
        // where they end as the sheet does).
        let rim = |v: usize| {
            (0..solid.edges.len())
                .any(|e| faces_of[e].len() == 1 && solid.edges[e].ends.contains(&v))
        };
        let mut corners: Vec<usize> = parting
            .iter()
            .filter(|p| solid.edges[p.0].ends[0] != solid.edges[p.0].ends[1])
            .flat_map(|p| solid.edges[p.0].ends)
            .filter(|v| !rim(*v))
            .collect();
        corners.sort_unstable();
        corners.dedup();
        for v in corners {
            let id = format!("thick/s{s}/v{v}");
            let centre = solid.vertices[v].point;
            let axis = Point3::new(1.0, 2.0, 3.0).normalize();
            let turned = |p: Point3| {
                let r = p - centre;
                let (sin, cos) = libm::sincos(1.0_f64);
                centre + r * cos + axis.cross(r) * sin + axis * (axis.dot(r) * (1.0 - cos))
            };
            let whole = crate::blend::ball(&id, centre, d)?.moved(&turned)?;
            let beside: Vec<usize> = faces
                .iter()
                .copied()
                .filter(|&f| {
                    let steps = solid.faces[f].loops.iter().flatten();
                    steps.map(|step| solid.ends(step).0).any(|w| w == v)
                })
                .collect();
            // Of the ball, only what no tube has: what is past the end
            // of each edge that ends here lies in that edge's tube.
            let mut round = between(whole, &beside, &id)?;
            for &(e, _) in &parting {
                let edge = &solid.edges[e];
                let Some(end) = edge.ends.iter().position(|w| *w == v) else {
                    continue;
                };
                let t = if end == 0 { edge.range.0 } else { edge.range.1 };
                let along = edge.curve.derivative_at(t).1;
                let into = if end == 0 { along } else { -along };
                let [_, behind] = crate::split::halves(&round, centre, into)
                    .with_context(|| format!("ending {id} where a tube starts"))?;
                round = behind;
            }
            pieces.push((id.clone(), round));
        }
    }
    // One after the other, each next to what is there already: a tube
    // right after a slab it lies against (two slabs that meet at an
    // edge only are no body to add to), a ball after its tubes.
    let touches = |id: &str, taken: &[String]| -> bool {
        let Some((side, what)) = id.strip_prefix("thick/").and_then(|x| x.split_once('/')) else {
            return true;
        };
        let has = |x: String| taken.contains(&format!("thick/{side}/{x}"));
        if let Some(e) = what.strip_prefix('e').and_then(|e| e.parse::<usize>().ok()) {
            return faces_of[e].iter().any(|f| has(format!("f{f}")));
        }
        if let Some(v) = what.strip_prefix('v').and_then(|v| v.parse::<usize>().ok()) {
            return (0..solid.edges.len())
                .any(|e| solid.edges[e].ends.contains(&v) && has(format!("e{e}")));
        }
        false
    };
    let mut left = pieces;
    let (first, mut result) = left.remove(0);
    let mut taken = vec![first];
    while !left.is_empty() {
        let next = left
            .iter()
            .position(|(id, _)| touches(id, &taken))
            .unwrap_or(0);
        let (id, piece) = left.remove(next);
        result = combine(Op::Union, &result, &piece)
            .with_context(|| format!("taking {id} in"))?
            .solid;
        taken.push(id);
    }
    Ok(result)
}

/// `solid` with its faces `faces` drafted by `angle` (radians) for a
/// pull along `pull`, about the neutral plane through `neutral` square
/// to the pull: each turns about where it meets that plane until it
/// leans by the angle from the pull, into the body on the side the pull
/// points to and out of it on the other. The faces beside them are
/// trimmed to them or grow to meet them, and drafted faces meet each
/// other where they cross. With `both`, they lean the same way on
/// either side of the neutral plane.
pub fn drafted(
    solid: &Solid,
    faces: &[usize],
    pull: Point3,
    neutral: Point3,
    angle: f64,
    both: bool,
) -> anyhow::Result<Solid> {
    use workpiece_boolean::{Op, combine};
    let pull = pull.try_normalize().context("the pull has no direction")?;
    ensure!(
        angle.abs() > 1e-9 && angle.abs() < 1.5,
        "a draft is by some angle, less than a right one"
    );
    ensure!(!faces.is_empty(), "pick the faces to draft");
    let size = {
        let (lo, hi) = solid.extent();
        (hi - lo).length()
    };
    let height = |p: Point3| (p - neutral).dot(pull);
    let lean = libm::tan(angle);
    // Out of the body by this much (into it, where it is less than
    // nothing).
    // (With `both`, the same way on either side of the neutral plane:
    // a part made in a mould of two halves, parted there.)
    let rise = |h: f64| if both { h.abs() } else { h };
    let by = |p: Point3| -lean * rise(height(p));
    let names: Vec<Option<String>> = faces.iter().map(|&f| solid.faces[f].name.clone()).collect();
    let chosen = |part: &Solid| -> Vec<usize> {
        (0..part.faces.len())
            .filter(|&f| {
                let name = part.faces[f]
                    .name
                    .as_deref()
                    .map(|n| n.split('#').next().unwrap_or(n));
                name.is_some() && names.iter().any(|n| n.as_deref() == name)
            })
            .collect()
    };
    ensure!(
        names.iter().all(Option::is_some),
        "a face to draft has no name to know it by"
    );
    // Above the neutral plane and below it the faces move opposite
    // ways: a body the plane goes through is drafted as its two halves.
    let samples = |part: &Solid, f: usize| -> Vec<f64> {
        let face = &part.faces[f];
        let steps = face.loops.iter().flatten();
        steps
            .flat_map(|step| {
                let (a, b) = part.span(step);
                (0..=4).map(move |k| {
                    let uv = step.pcurve.point_at(a + (b - a) * f64::from(k) / 4.0);
                    height(face.surface.point_at(uv.x, uv.y))
                })
            })
            .collect()
    };
    let none = size * 1e-8;
    let crossed = faces.iter().any(|&f| {
        let h = samples(solid, f);
        h.iter().any(|x| *x > none) && h.iter().any(|x| *x < -none)
    });
    let parts: Vec<Solid> = if crossed {
        let (a, b) = pull.any_orthonormal_pair();
        let above = crate::blend::cuboid(
            "draft/above",
            neutral - (a + b) * size * 2.0,
            [a, b, pull],
            [size * 4.0, size * 4.0, size * 2.0],
        )?;
        let upper = combine(Op::Intersect, solid, &above).context("parting the body")?;
        let lower = combine(Op::Cut, solid, &above).context("parting the body")?;
        vec![upper.solid, lower.solid]
    } else {
        vec![solid.clone()]
    };
    let mut whole: Option<Solid> = None;
    for part in parts {
        if part.is_empty() {
            continue;
        }
        let mine = chosen(&part);
        let mut faces_of: Vec<Vec<usize>> = vec![Vec::new(); part.edges.len()];
        for &f in &mine {
            for step in part.faces[f].loops.iter().flatten() {
                if let Walk::Edge { edge, .. } = step.walk
                    && !faces_of[edge].contains(&f)
                {
                    faces_of[edge].push(f);
                }
            }
        }
        // Which way each moves here, and how far at most.
        let moves: BTreeMap<usize, (bool, f64)> = mine
            .iter()
            .filter_map(|&f| {
                let most = samples(&part, f)
                    .into_iter()
                    .map(|h| -lean * rise(h))
                    .fold(0.0_f64, |m, d| if d.abs() > m.abs() { d } else { m });
                (most.abs() > none).then_some((f, (most > 0.0, most.abs())))
            })
            .collect();
        let mut result = part.clone();
        for &f in moves.keys() {
            shut_short_of_edges(&part, f, &by)?;
        }
        for (k, (&f, &(out_of, _))) in moves.iter().enumerate() {
            let wedge = slab_by(&part, f, &by, &format!("draft/f{k}"))
                .with_context(|| format!("drafting face {:?}", part.faces[f].name))?;
            let op = if out_of { Op::Union } else { Op::Cut };
            result = combine(op, &result, &wedge)
                .with_context(|| format!("drafting face {:?}", part.faces[f].name))?
                .solid;
        }
        // Between two drafted faces that part as they move — into the
        // body at an inside edge, out of it at an outside one — what
        // both would take or add, run on past the edge.
        let half = std::f64::consts::PI;
        for (e, beside) in faces_of.iter().enumerate() {
            let &[a, b] = &beside[..] else {
                continue;
            };
            let (Some(&(out_a, far_a)), Some(&(out_b, far_b))) = (moves.get(&a), moves.get(&b))
            else {
                continue;
            };
            let Some(angle) = opening(&part, e) else {
                continue;
            };
            if out_a != out_b || (out_a == (angle > half)) {
                continue;
            }
            let reach = 4.0 * far_a.max(far_b);
            let on = |f: usize, id: &str| -> anyhow::Result<Solid> {
                run_on(&part, f, &[(e, reach)]).and_then(|wider| slab_by(&wider, 0, &by, id))
            };
            let both = combine(Op::Intersect, &on(a, "draft/a")?, &on(b, "draft/b")?)
                .context("where two drafted faces meet")?
                .solid;
            if both.is_empty() {
                continue;
            }
            let op = if out_a { Op::Union } else { Op::Cut };
            result = combine(op, &result, &both)
                .context("where two drafted faces meet")?
                .solid;
        }
        whole = Some(match whole {
            None => result,
            Some(other) => {
                combine(Op::Union, &other, &result)
                    .context("putting the drafted halves together")?
                    .solid
            }
        });
    }
    let whole = whole.context("nothing to draft")?;
    // (And sound, as the kernel's own checker sees it: what the slabs and
    // the booleans make of a draft is not otherwise checked as a whole.)
    let mut scratch = workpiece_core::world::topo::Topo::new();
    let sound = workpiece_boolean::write(&mut scratch, &whole, "drafted")
        .map_err(|e| format!("{e:?}"))
        .and_then(|_| scratch.validate().map_err(|e| format!("{e:?}")));
    if let Err(fault) = sound {
        anyhow::bail!("the drafted body would not be sound ({fault}), so the draft is not made");
    }
    Ok(whole)
}

/// An error if face `face` of `solid`, moved off itself by what `by`
/// says at each point of it (as a draft moves it), would close to a
/// point or fold over itself short of one of its edges: past that it is
/// no face any more, and the faces beside it there are left with
/// nothing to meet. (Where the face itself comes to a point, its point
/// may move along: that is a seam's, not an edge's.)
fn shut_short_of_edges(
    solid: &Solid,
    face: usize,
    by: &dyn Fn(Point3) -> f64,
) -> anyhow::Result<()> {
    let f = &solid.faces[face];
    let ((u0, u1), (v0, v1)) = f.surface.domain();
    let (hu, hv) = ((u1 - u0) * 1e-4, (v1 - v0) * 1e-4);
    let moved = |uv: Point2| {
        let uv = Point2::new(uv.x.clamp(u0, u1), uv.y.clamp(v0, v1));
        let p = f.surface.point_at(uv.x, uv.y);
        p + normal_out(f, uv) * by(p)
    };
    for step in f.loops.iter().flatten() {
        let Walk::Edge { edge, .. } = step.walk else {
            continue;
        };
        // (Its own seam: the face is on both sides of it.)
        let seam = f
            .loops
            .iter()
            .flatten()
            .filter(|s| matches!(s.walk, Walk::Edge { edge: e, .. } if e == edge))
            .count()
            > 1;
        if seam {
            continue;
        }
        let (a, b) = solid.span(step);
        for k in 0..9 {
            let uv = step
                .pcurve
                .point_at(a + (b - a) * (f64::from(k) + 0.5) / 9.0);
            let du = moved(uv + Point2::new(hu, 0.0)) - moved(uv - Point2::new(hu, 0.0));
            let dv = moved(uv + Point2::new(0.0, hv)) - moved(uv - Point2::new(0.0, hv));
            let (_, su, sv) = f.surface.derivatives_at(uv.x, uv.y);
            ensure!(
                du.cross(dv).dot(su.cross(sv)) > 0.0,
                "the drafted face {} would close to a point (or fold over itself) short of its \
                 edge {}: past that it is no face any more, so the draft is not made",
                f.name.as_deref().unwrap_or("picked"),
                solid.edges[edge].name.as_deref().unwrap_or("there"),
            );
        }
    }
    Ok(())
}

/// How far apart the normals of two faces beside an edge may be for the
/// edge to be a seam of one smooth surface (radians): the patches of a
/// subdivision surface meet only that nearly, not exactly, about the
/// points where not four of them meet.
const SEAM: f64 = 0.1;
/// How far the normals of the faces beside a crease may part (radians): a
/// sharper one is moved farther along than its faces are wide.
const CREASE: f64 = 2.3;
/// The angles between a wall and the opening beside it (radians) from
/// which the wall starts to end in the opening's own plane, and from which
/// it does: at a smooth edge it ends square to itself.
const FLUSH: (f64, f64) = (0.5, 0.9);

/// A side of a whole patch: a stretch of the rim of its (u, v) that one
/// of its edges runs along.
pub(crate) struct Side {
    /// Where along the side it is, from and to (in u for a side of
    /// lowest or highest v, else in v).
    lo: f64,
    hi: f64,
    pub(crate) edge: usize,
    pcurve: Arc<Curve2>,
}

impl Side {
    /// The four sides of face `f` of `solid`, if it is a whole patch with
    /// one outline of edges: lowest v, highest v, lowest u, highest u.
    pub(crate) fn all(solid: &Solid, f: usize) -> Option<[Vec<Self>; 4]> {
        let face = &solid.faces[f];
        let [walk] = &face.loops[..] else {
            return None;
        };
        let ((u0, u1), (v0, v1)) = face.surface.domain();
        let near = 1e-9 * ((u1 - u0) + (v1 - v0));
        let mut four: [Vec<Self>; 4] = Default::default();
        for step in walk {
            let Walk::Edge { edge, .. } = step.walk else {
                return None;
            };
            let (a, b) = solid.edges[edge].range;
            let at = [a, (a + b) / 2.0, b].map(|t| step.pcurve.point_at(t));
            let on = |k: usize| match k {
                0 => at.iter().all(|p| (p.y - v0).abs() <= near),
                1 => at.iter().all(|p| (p.y - v1).abs() <= near),
                2 => at.iter().all(|p| (p.x - u0).abs() <= near),
                _ => at.iter().all(|p| (p.x - u1).abs() <= near),
            };
            let k = (0..4).find(|&k| on(k))?;
            let (x0, x1) = if k < 2 {
                (at[0].x, at[2].x)
            } else {
                (at[0].y, at[2].y)
            };
            four[k].push(Self {
                lo: x0.min(x1),
                hi: x0.max(x1),
                edge,
                pcurve: step.pcurve.clone(),
            });
        }
        // (All of each side: a whole patch.)
        for (k, side) in four.iter().enumerate() {
            let span = if k < 2 { u1 - u0 } else { v1 - v0 };
            let covered: f64 = side.iter().map(|s| s.hi - s.lo).sum();
            if (covered - span).abs() > 1e-6 * span {
                return None;
            }
        }
        Some(four)
    }

    /// Which of the stretches of side `k` of a face is at `x` along it, and
    /// the parameter of its edge there.
    pub(crate) fn at(all: &[Self], k: usize, x: f64, solid: &Solid) -> (usize, f64) {
        let coordinate = |p: Point2| if k < 2 { p.x } else { p.y };
        let side = all
            .iter()
            .min_by(|a, b| {
                let miss = |s: &Self| (s.lo - x).max(x - s.hi).max(0.0);
                miss(a).total_cmp(&miss(b))
            })
            .expect("a side has an edge");
        let (a, b) = solid.edges[side.edge].range;
        let pc = &side.pcurve;
        let (ca, cb) = (coordinate(pc.point_at(a)), coordinate(pc.point_at(b)));
        let t = if pc.degree() == 1 && pc.control_points().len() == 2 {
            a + (b - a) * ((x - ca) / (cb - ca)).clamp(0.0, 1.0)
        } else {
            let (mut a, mut b) = (a, b);
            for _ in 0..60 {
                let m = (a + b) / 2.0;
                if (coordinate(pc.point_at(m)) < x) == (cb > ca) {
                    a = m;
                } else {
                    b = m;
                }
            }
            (a + b) / 2.0
        };
        (side.edge, t)
    }
}

/// What is `sides` at the four sides of a patch (lowest v, highest v, lowest
/// u, highest u: there where `x` and `y`, from 0 to 1, are) and `corners` at
/// its corners (at lowest u and v, highest u, highest v, both), carried in
/// from them: each side's straight in, weighed by how near the side is (as
/// the inverse square of the way to it), so that across a side it does not
/// change; about a corner, where that would not be smooth, faded over to a
/// Coons patch.
pub(crate) fn carried_in(x: f64, y: f64, sides: [Point3; 4], corners: [Point3; 4]) -> Point3 {
    let fade = |t: f64| t * t * (3.0 - 2.0 * t);
    let coons = {
        let (fx, fy) = (fade(x), fade(y));
        let [c00, c10, c01, c11] = corners;
        sides[0] * (1.0 - fy) + sides[1] * fy + sides[2] * (1.0 - fx) + sides[3] * fx
            - (c00 * ((1.0 - fx) * (1.0 - fy))
                + c10 * (fx * (1.0 - fy))
                + c01 * ((1.0 - fx) * fy)
                + c11 * (fx * fy))
    };
    let away = [y, 1.0 - y, x, 1.0 - x].map(|a| a * a);
    let weights: [f64; 4] =
        std::array::from_fn(|k| (0..4).filter(|j| *j != k).map(|j| away[j]).product());
    let total: f64 = weights.iter().sum();
    let corner = (x.min(1.0 - x).powi(2) + y.min(1.0 - y).powi(2)).sqrt();
    // (Faded as smoothly as a fit wants it: not to bend more
    // sharply where the fade ends.)
    let smooth = |t: f64| t * t * t * (10.0 + t * (6.0 * t - 15.0));
    let near = 1.0 - smooth((corner / 0.3).min(1.0));
    if total > 0.0 && near < 1.0 {
        let carried = (0..4).map(|k| sides[k] * weights[k]).sum::<Point3>() / total;
        coons * near + carried * (1.0 - near)
    } else {
        coons
    }
}

/// Faces of a solid that are one smooth network of patches — each a
/// whole patch, bounded by the rim of its (u, v), the patches meeting
/// at seams where their normals part by less than [`SEAM`] — with the
/// way each point of them is moved off them: at a seam along the normal
/// the two faces share, at a corner along that of all the faces there,
/// and in between along the face's own normal bent over to those, so
/// that the faces moved off the patches meet at their edges again, and
/// run on into each other as smoothly as the patches do.
///
/// Moved by `d`, a point goes `d` along that way, and further at a seam
/// that is not smooth: as far as it takes to be `d` off both faces there.
/// So a body most of whose edges are seams may have creases too, wherever
/// they fade out: the faces moved off meet there in a mitre, which fades
/// with them.
struct Network<'a> {
    solid: &'a Solid,
    walls: Vec<usize>,
    /// For each edge, the walls along it: the face, whether it walks the
    /// edge against the edge's curve, and its curve in the face's (u, v).
    beside: Vec<Vec<(usize, bool, Arc<Curve2>)>>,
    /// The way each corner of the walls is moved, as long as it takes to
    /// be one off all the faces there.
    corner: BTreeMap<usize, Point3>,
    /// For each wall, its four sides: lowest v, highest v, lowest u,
    /// highest u.
    sides: BTreeMap<usize, [Vec<Side>; 4]>,
    /// For each edge along the walls, how far the ways its ends are
    /// moved are from the mean of its faces' normals there.
    ends: BTreeMap<usize, [Point3; 2]>,
    /// For each wall, how far the ways its corners are moved are from
    /// its normal there: at lowest u and v, highest u, highest v, both.
    corners: BTreeMap<usize, [Point3; 4]>,
    /// Of each edge of an opening that is a crease, the face the wall is
    /// open at and the edge's curve in its (u, v).
    opening: BTreeMap<usize, (usize, Arc<Curve2>)>,
    /// Whether some of the edges are creases.
    creased: bool,
    /// The corners at which a wall has a [`flat_corner`].
    flat: BTreeSet<usize>,
    within: f64,
}

impl<'a> Network<'a> {
    /// How sharp edge `e` may be: whether it is said to be a seam or a
    /// crease.
    fn sharpest(solid: &Solid, e: usize, creased: bool) -> f64 {
        if creased && !solid.edges[e].smooth {
            CREASE
        } else {
            SEAM
        }
    }

    /// The network of faces `walls` of `solid`, if they are one: and,
    /// with `tangent_rims`, meeting the faces of the solid that are not
    /// walls smoothly too (where the wall is to end square to itself).
    fn of(solid: &'a Solid, walls: &[usize], tangent_rims: bool, reach: f64) -> Option<Self> {
        if walls.len() < 2 {
            return None;
        }
        let size = {
            let (lo, hi) = solid.extent();
            (hi - lo).length()
        };
        let mut beside: Vec<Vec<(usize, bool, Arc<Curve2>)>> = vec![Vec::new(); solid.edges.len()];
        let mut sides = BTreeMap::new();
        for &f in walls {
            let face = &solid.faces[f];
            for step in face.loops.iter().flatten() {
                let Walk::Edge { edge, reversed } = step.walk else {
                    return None;
                };
                if beside[edge].iter().any(|(g, _, _)| *g == f) {
                    return None;
                }
                beside[edge].push((f, reversed, step.pcurve.clone()));
            }
            let four = Side::all(solid, f)?;
            sides.insert(f, four);
        }
        let mut net = Self {
            solid,
            walls: walls.to_vec(),
            beside,
            corner: BTreeMap::new(),
            sides,
            ends: BTreeMap::new(),
            corners: BTreeMap::new(),
            opening: BTreeMap::new(),
            creased: false,
            flat: BTreeSet::new(),
            within: size * 1e-7,
        };
        // (Mostly seams: a subdivision surface with creases, not a body
        // whose faces are patches each by itself.)
        let inner = net
            .beside
            .iter()
            .enumerate()
            .filter(|(_, at)| at.len() == 2);
        let (all, smooth) = inner.fold((0, 0), |(all, smooth), (e, _)| {
            (all + 1, smooth + usize::from(solid.edges[e].smooth))
        });
        let creased = smooth < all && 2 * smooth > all;
        net.creased = creased;
        // Every edge between two walls a seam, and (with
        // `tangent_rims`) every edge between a wall and the rest.
        let mut seams = 0;
        let mut openings = Vec::new();
        for (e, at) in net.beside.iter().enumerate() {
            let others: Vec<(usize, Arc<Curve2>)> = match at.len() {
                0 => continue,
                1 if !tangent_rims => continue,
                1 => solid
                    .faces
                    .iter()
                    .enumerate()
                    .filter(|(g, _)| !walls.contains(g))
                    .flat_map(|(g, face)| {
                        face.loops
                            .iter()
                            .flatten()
                            .filter(move |s| matches!(s.walk, Walk::Edge { edge, .. } if edge == e))
                            .map(move |s| (g, s.pcurve.clone()))
                    })
                    .collect(),
                2 => {
                    seams += 1;
                    vec![(at[1].0, at[1].2.clone())]
                }
                _ => return None,
            };
            let [(g, other)] = &others[..] else {
                return None;
            };
            let (a, b) = solid.edges[e].range;
            for k in 0..=6 {
                let t = a + (b - a) * f64::from(k) / 6.0;
                let mine = normal_out(&solid.faces[at[0].0], at[0].2.point_at(t));
                let theirs = normal_out(&solid.faces[*g], other.point_at(t));
                let angle = libm::acos(mine.dot(theirs).clamp(-1.0, 1.0));
                if angle > Self::sharpest(solid, e, creased) {
                    return None;
                }
            }
            if at.len() == 1 && creased && !solid.edges[e].smooth {
                openings.push((e, *g, other.clone()));
            }
        }
        if seams == 0 {
            return None;
        }
        for (e, g, pcurve) in openings {
            net.opening.insert(e, (g, pcurve));
        }
        // The corners: along the normal of all the faces there, and as
        // much less than one as those lean from it.
        let mut normals: BTreeMap<usize, Vec<Point3>> = BTreeMap::new();
        for &f in walls {
            let face = &solid.faces[f];
            for step in face.loops.iter().flatten() {
                let (v, _) = solid.ends(step);
                normals
                    .entry(v)
                    .or_default()
                    .push(normal_out(face, solid.start(step)));
            }
        }
        for (v, mut all) in normals {
            // One off each of them, and in the plane of an opening.
            let way = all.iter().copied().sum::<Point3>().try_normalize()?;
            let lean = all.iter().map(|n| n.dot(way)).sum::<f64>() / all.len() as f64;
            if !creased {
                net.corner.insert(v, way * lean);
                continue;
            }
            if lean < 0.2 {
                return None;
            }
            let mut planes: Vec<(Point3, f64, f64)> =
                all.drain(..).map(|n| (n, 1.0, 1.0)).collect();
            for (&e, (g, pcurve)) in &net.opening {
                let edge = &solid.edges[e];
                let Some(end) = edge.ends.iter().position(|w| *w == v) else {
                    continue;
                };
                let t = if end == 0 { edge.range.0 } else { edge.range.1 };
                let other = normal_out(&solid.faces[*g], pcurve.point_at(t));
                let (wall, _, own) = &net.beside[e][0];
                let mine = normal_out(&solid.faces[*wall], own.point_at(t));
                planes.push((other, 0.0, flush(mine, other)));
            }
            net.corner.insert(v, off_all(&planes, way / lean));
        }
        if creased {
            net.spread(reach);
            for &f in walls {
                let face = &solid.faces[f];
                for step in face.loops.iter().flatten() {
                    if flat_corner(&face.surface, step.pcurve.point_at(solid.span(step).0)) {
                        net.flat.insert(solid.ends(step).0);
                    }
                }
            }
        }
        for (e, at) in net.beside.iter().enumerate() {
            if at.is_empty() {
                continue;
            }
            let edge = &solid.edges[e];
            let off = |v: usize, t: f64| net.corner[&v] - net.off_edge(e, t);
            let ends = [
                off(edge.ends[0], edge.range.0),
                off(edge.ends[1], edge.range.1),
            ];
            net.ends.insert(e, ends);
        }
        for &f in walls {
            let ((u0, u1), _) = solid.faces[f].surface.domain();
            let corners = [
                net.side_off(f, 0, u0),
                net.side_off(f, 0, u1),
                net.side_off(f, 1, u0),
                net.side_off(f, 1, u1),
            ];
            net.corners.insert(f, corners);
        }
        Some(net)
    }

    /// Beside a crease the corners go along with it, the less the farther
    /// off they are: moved by `reach`, the crease goes sideways too, seen
    /// from either face, and the patches beside it may be narrower than
    /// that.
    fn spread(&mut self, reach: f64) {
        // (Over some times that way; a few rounds more than it takes to
        // get that far over patches that small.)
        const OVER: f64 = 4.0;
        const ROUNDS: usize = 200;
        let solid = self.solid;
        let mut held: BTreeSet<usize> = BTreeSet::new();
        let mut rims: BTreeMap<usize, Point3> = BTreeMap::new();
        let mut beside: BTreeMap<usize, Vec<(usize, f64)>> = BTreeMap::new();
        for (e, at) in self.beside.iter().enumerate() {
            let edge = &solid.edges[e];
            let [a, b] = edge.ends;
            if at.is_empty() || a == b {
                continue;
            }
            let along = solid.vertices[b].point - solid.vertices[a].point;
            if at.len() == 2 && !edge.smooth {
                held.extend([a, b]);
            }
            if at.len() == 1 {
                // (A rim: only along itself.)
                let way = along.normalize_or_zero();
                for v in [a, b] {
                    let rim = rims.entry(v).or_default();
                    *rim += if rim.dot(way) < 0.0 { -way } else { way };
                }
            }
            let near = 1.0 / along.length_squared().max(self.within * self.within);
            beside.entry(a).or_default().push((b, near));
            beside.entry(b).or_default().push((a, near));
        }
        if held.is_empty() || reach <= 0.0 {
            return;
        }
        let fades = 1.0 / (OVER * reach).powi(2);
        let own = self.corner.clone();
        // How far each goes sideways, more than by its own faces.
        let mut aside: BTreeMap<usize, Point3> = BTreeMap::new();
        for _ in 0..ROUNDS {
            let mut most: f64 = 0.0;
            for (&v, near) in &beside {
                if held.contains(&v) {
                    continue;
                }
                let Some(up) = own[&v].try_normalize() else {
                    continue;
                };
                let (mut sum, mut all) = (Point3::ZERO, fades);
                for &(w, by) in near {
                    let way = if held.contains(&w) {
                        own[&w]
                    } else {
                        aside.get(&w).copied().unwrap_or_default()
                    };
                    sum += (way - up * way.dot(up)) * by;
                    all += by;
                }
                let mut way = sum / all;
                if let Some(rim) = rims.get(&v) {
                    let rim = rim.normalize_or_zero();
                    way = rim * way.dot(rim);
                }
                let was = aside.insert(v, way).unwrap_or_default();
                most = most.max(was.distance(way));
            }
            if most < 1e-9 {
                break;
            }
        }
        for (v, way) in aside {
            if let Some(corner) = self.corner.get_mut(&v) {
                *corner += way;
            }
        }
    }

    /// Where a face moved by `d` would turn over itself, said in words:
    /// told from the points moved, sideways too.
    fn turns(&self, d: f64) -> Option<String> {
        let found = crate::inset::each(self.walls.len(), |k| {
            let f = self.walls[k];
            let along_face = self.along_rows(f);
            let surface = &self.solid.faces[f].surface;
            let ((u0, u1), (v0, v1)) = surface.domain();
            let (hu, hv) = ((u1 - u0) * 1e-4, (v1 - v0) * 1e-4);
            for i in 0..=8 {
                for j in 0..=8 {
                    let u = (u0 + (u1 - u0) * f64::from(i) / 8.0).clamp(u0 + hu, u1 - hu);
                    let v = (v0 + (v1 - v0) * f64::from(j) / 8.0).clamp(v0 + hv, v1 - hv);
                    let at = |u: f64, v: f64| {
                        surface.point_at(u, v) + self.by(along_face(Point2::new(u, v)), d)
                    };
                    let along = at(u + hu, v) - at(u - hu, v);
                    let across = at(u, v + hv) - at(u, v - hv);
                    let uv = Point2::new(u, v);
                    let up = along.cross(across).dot(surface.normal_at(uv));
                    if up <= 0.0 && !flat_corner(surface, uv) {
                        let at = surface.point_at(u, v);
                        return Some(format!(
                            "the face {:?} is bent more tightly than the wall is thick, or \
                             narrower beside a crease: moved {:.3} it would turn over itself at \
                             ({:.3}, {:.3}, {:.3})",
                            self.solid.faces[f].name.as_deref().unwrap_or("of the body"),
                            d.abs(),
                            at.x,
                            at.y,
                            at.z,
                        ));
                    }
                }
            }
            None
        });
        found.into_iter().flatten().next()
    }

    /// The way the point at `t` of edge `e` is moved by its faces alone:
    /// as far as it takes to be one off them.
    fn off_edge(&self, e: usize, t: f64) -> Point3 {
        let at = &self.beside[e];
        let mean = at
            .iter()
            .map(|(f, _, pc)| normal_out(&self.solid.faces[*f], pc.point_at(t)))
            .sum::<Point3>()
            / at.len() as f64;
        if !self.creased {
            return mean;
        }
        let square = mean / mean.length_squared();
        let Some((g, pcurve)) = self.opening.get(&e) else {
            return square;
        };
        let other = normal_out(&self.solid.faces[*g], pcurve.point_at(t));
        let within = mean - other * mean.dot(other);
        let along = within / within.dot(mean).max(1e-12);
        square.lerp(along, flush(mean, other))
    }

    /// The way the point at `t` of edge `e` is moved. (Where a crease
    /// bounds a patch with a [`flat_corner`], as the corner is for a while:
    /// moved by any less the same all along, it could bend the other way
    /// there, and the patch would turn over.)
    fn along_edge(&self, e: usize, t: f64) -> Point3 {
        let mut way = self.beside_corners(e, t);
        let edge = &self.solid.edges[e];
        if edge.smooth || self.flat.is_empty() {
            return way;
        }
        let (t0, t1) = edge.range;
        let l = (t - t0) / (t1 - t0);
        for (v, off) in [(edge.ends[0], l), (edge.ends[1], 1.0 - l)] {
            if self.flat.contains(&v) {
                let fade = off * off * off * (10.0 + off * (6.0 * off - 15.0));
                way = self.corner[&v].lerp(way, fade);
            }
        }
        way
    }

    /// The way the point at `t` of edge `e` is moved by its faces, and by
    /// how its ends are.
    fn beside_corners(&self, e: usize, t: f64) -> Point3 {
        let (t0, t1) = self.solid.edges[e].range;
        let l = (t - t0) / (t1 - t0);
        let [a, b] = self.ends[&e];
        self.off_edge(e, t) + a * (1.0 - l) + b * l
    }

    /// The way the point at `uv` of wall `f` is moved: its own normal,
    /// bent over to the ways its sides are moved by as much as they
    /// differ from it there — each side's difference carried straight in
    /// from it, weighed by how near the side is (as the inverse square
    /// of the way to it). Across a side that difference then does not
    /// change, so that the faces moved off two patches meet at the slope
    /// the patches do. (About a corner, where that would not be smooth,
    /// it is faded over to a Coons patch of the sides' differences.)
    /// (For many places of the wall: they are in rows and columns, mostly,
    /// and what is so at its sides is worked out once for each of those.)
    fn along_rows(&self, f: usize) -> impl Fn(Point2) -> Point3 {
        let known: RefCell<HashMap<(usize, u64), Point3>> = RefCell::default();
        move |uv| {
            self.along_face_by(f, uv, &|k, x| {
                let key = (k, x.to_bits());
                if let Some(off) = known.borrow().get(&key) {
                    return *off;
                }
                let off = self.side_off(f, k, x);
                known.borrow_mut().insert(key, off);
                off
            })
        }
    }

    /// The way the point at `uv` of wall `f` is moved, `side_off` saying
    /// what [`Network::side_off`] does.
    fn along_face_by(
        &self,
        f: usize,
        uv: Point2,
        side_off: &dyn Fn(usize, f64) -> Point3,
    ) -> Point3 {
        let face = &self.solid.faces[f];
        let ((u0, u1), (v0, v1)) = face.surface.domain();
        let x = ((uv.x - u0) / (u1 - u0)).clamp(0.0, 1.0);
        let y = ((uv.y - v0) / (v1 - v0)).clamp(0.0, 1.0);
        // The sides: lowest v, highest v, lowest u, highest u.
        let sides: [Point3; 4] =
            std::array::from_fn(|k| side_off(k, if k < 2 { uv.x } else { uv.y }));
        normal_out(face, uv) + carried_in(x, y, sides, self.corners[&f])
    }

    /// How far the way side `k` of wall `f` (see [`Network::sides`]) is
    /// moved at `x` along it is from the wall's own normal there.
    fn side_off(&self, f: usize, k: usize, x: f64) -> Point3 {
        let face = &self.solid.faces[f];
        let ((u0, u1), (v0, v1)) = face.surface.domain();
        let on = match k {
            0 => Point2::new(x, v0),
            1 => Point2::new(x, v1),
            2 => Point2::new(u0, x),
            _ => Point2::new(u1, x),
        };
        let (edge, t) = Side::at(&self.sides[&f][k], k, x, self.solid);
        self.along_edge(edge, t) - normal_out(face, on)
    }

    /// How far a point goes along its `way` to be moved by `d`. Among
    /// seams only, the ways are the mean of the normals of the faces there,
    /// lengthened here; where there are creases they are that long already.
    fn by(&self, way: Point3, d: f64) -> Point3 {
        if self.creased {
            way * d
        } else {
            way * (d / way.length_squared())
        }
    }

    /// Where moving the walls by `d` (out of the body, or into it for
    /// less than nothing) would turn a face's moved surface inside out
    /// — where it bends more tightly than that — said in words, with
    /// how far they can be moved.
    fn folds(&self, d: f64) -> Option<String> {
        let mut worst: Option<(f64, usize, Point3, f64)> = None;
        let mut room = f64::INFINITY;
        for &f in &self.walls {
            let face = &self.solid.faces[f];
            let ((u0, u1), (v0, v1)) = face.surface.domain();
            // (Along the surface's own normal.)
            let along = if face.outward { d } else { -d };
            for i in 0..=10 {
                for j in 0..=10 {
                    let uv = Point2::new(
                        u0 + (u1 - u0) * f64::from(i) / 10.0,
                        v0 + (v1 - v0) * f64::from(j) / 10.0,
                    );
                    let Some(bends) = bends(&face.surface, uv) else {
                        continue;
                    };
                    for (bend, _) in bends {
                        if along * bend <= 0.0 {
                            continue;
                        }
                        let radius = 1.0 / bend.abs();
                        room = room.min(radius);
                        let left = 1.0 - along * bend;
                        if left < 0.05 && worst.is_none_or(|w| left < w.0) {
                            worst = Some((left, f, face.surface.point_at(uv.x, uv.y), radius));
                        }
                    }
                }
            }
        }
        let (_, f, at, radius) = worst?;
        Some(format!(
            "the face {:?} is bent more tightly than the wall is thick: at ({:.3}, {:.3}, \
             {:.3}) it is round to a radius of {radius:.3}, and moved {:.3} its moved \
             surface folds over itself there, which could not be trimmed off it; walls up to \
             {:.3} thick fold nowhere",
            self.solid.faces[f].name.as_deref().unwrap_or("of the body"),
            at.x,
            at.y,
            at.z,
            d.abs(),
            room * 0.95,
        ))
    }

    /// Where moving the walls by `d` would take a point of them nearer
    /// than that to another part of them — through a part of the body
    /// thinner than the wall (or, out of it, across a gap narrower) —
    /// said in words. (Looked for at as many places of each as it
    /// takes to tell, not everywhere.)
    fn crowds(&self, d: f64) -> Option<String> {
        let reach = d.abs();
        let key = |p: Point3| (p / reach).floor().as_ivec3();
        let mut cells: BTreeMap<(i32, i32, i32), Vec<(Point3, usize)>> = BTreeMap::new();
        let grid = |f: usize, n: u32| {
            let ((u0, u1), (v0, v1)) = self.solid.faces[f].surface.domain();
            (0..=n).flat_map(move |i| {
                (0..=n).map(move |j| {
                    Point2::new(
                        u0 + (u1 - u0) * f64::from(i) / f64::from(n),
                        v0 + (v1 - v0) * f64::from(j) / f64::from(n),
                    )
                })
            })
        };
        for &f in &self.walls {
            let surface = &self.solid.faces[f].surface;
            for uv in grid(f, 16) {
                let p = surface.point_at(uv.x, uv.y);
                let k = key(p);
                cells.entry((k.x, k.y, k.z)).or_default().push((p, f));
            }
        }
        // (Faces that meet, or with one between them, are not each other's
        // far side: about a corner
        // of theirs a moved point may be a little nearer to them, where
        // the corner is not quite as far off each as an edge is.)
        let corners = |f: usize| -> BTreeSet<usize> {
            let steps = self.solid.faces[f].loops.iter().flatten();
            steps.map(|step| self.solid.ends(step).0).collect()
        };
        let corners: BTreeMap<usize, BTreeSet<usize>> =
            self.walls.iter().map(|&f| (f, corners(f))).collect();
        let mut at: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (&f, corners) in &corners {
            for &v in corners {
                at.entry(v).or_default().push(f);
            }
        }
        let around: BTreeMap<usize, BTreeSet<usize>> = corners
            .iter()
            .map(|(&f, own)| {
                let beside = own.iter().flat_map(|v| &at[v]);
                (f, beside.flat_map(|g| &corners[g]).copied().collect())
            })
            .collect();
        let found = crate::inset::each(self.walls.len(), |k| {
            let f = self.walls[k];
            let along_face = self.along_rows(f);
            let face = &self.solid.faces[f];
            let least: BTreeMap<usize, f64> = self
                .walls
                .iter()
                .filter(|g| !around[&f].is_disjoint(&corners[g]))
                .map(|&g| (g, reach * 0.8))
                .collect();
            for uv in grid(f, 8) {
                let moved = face.surface.point_at(uv.x, uv.y) + self.by(along_face(uv), d);
                let k = key(moved);
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            let Some(near) = cells.get(&(k.x + dx, k.y + dy, k.z + dz)) else {
                                continue;
                            };
                            let least = |g: &usize| *least.get(g).unwrap_or(&(reach * 0.95));
                            if let Some((p, g)) =
                                near.iter().find(|(p, g)| p.distance(moved) < least(g))
                            {
                                return Some(format!(
                                    "the wall {reach:.3} thick would run into the body's other \
                                     side: moved off the face {:?} it comes within {:.3} of the \
                                     face {:?} at ({:.3}, {:.3}, {:.3}), where the body is \
                                     thinner than that",
                                    face.name.as_deref().unwrap_or("of the body"),
                                    p.distance(moved),
                                    self.solid.faces[*g]
                                        .name
                                        .as_deref()
                                        .unwrap_or("of the body"),
                                    p.x,
                                    p.y,
                                    p.z,
                                ));
                            }
                        }
                    }
                }
            }
            None
        });
        found.into_iter().flatten().next()
    }

    /// Whether moving the walls by `d` takes places of them clearly nearer
    /// than that to a wall.
    fn thins(&self, d: f64) -> bool {
        let reach = d.abs();
        let key = |p: Point3| (p / reach).floor().as_ivec3();
        let share =
            |(lo, hi): (f64, f64), k: u32, n: u32| lo + (hi - lo) * f64::from(k) / f64::from(n);
        let grid = |f: usize, n: u32| {
            let (across, up) = self.solid.faces[f].surface.domain();
            (0..(n + 1) * (n + 1))
                .map(move |k| Point2::new(share(across, k / (n + 1), n), share(up, k % (n + 1), n)))
        };
        type Known = Vec<(Point3, usize, Point2)>;
        let mut cells: BTreeMap<(i32, i32, i32), Known> = BTreeMap::new();
        for &f in &self.walls {
            for uv in grid(f, 16) {
                let p = self.solid.faces[f].surface.point_at(uv.x, uv.y);
                let k = key(p);
                cells.entry((k.x, k.y, k.z)).or_default().push((p, f, uv));
            }
        }
        let thin = crate::inset::each(self.walls.len(), |k| {
            let f = self.walls[k];
            let along_face = self.along_rows(f);
            let surface = &self.solid.faces[f].surface;
            grid(f, 8).any(|uv| {
                let moved = surface.point_at(uv.x, uv.y) + self.by(along_face(uv), d);
                let k = key(moved);
                let beside = (-1..=1).flat_map(|x| {
                    (-1..=1).flat_map(move |y| (-1..=1).map(move |z| (k.x + x, k.y + y, k.z + z)))
                });
                let near = beside.filter_map(|k| cells.get(&k)).flatten();
                let far = |p: &Point3| p.distance_squared(moved);
                let near = near.min_by(|a, b| far(&a.0).total_cmp(&far(&b.0)));
                near.is_some_and(|(_, g, uv)| {
                    let (_, r) = workpiece_boolean::geometry::foot(
                        &self.solid.faces[*g].surface,
                        moved,
                        *uv,
                    );
                    r < reach * 0.995
                })
            })
        });
        thin.contains(&true)
    }

    /// The surface of wall `f` moved by `d`.
    fn face_made(&self, f: usize, d: f64) -> anyhow::Result<NurbsSurface> {
        let face = &self.solid.faces[f];
        let along_face = self.along_rows(f);
        let moved = |u: f64, v: f64| {
            face.surface.point_at(u, v) + self.by(along_face(Point2::new(u, v)), d)
        };
        let far = refit(&face.surface, &moved, self.within)
            .with_context(|| format!("moving the face {:?}", face.name))?;
        // (Not turned over anywhere: the patch bends less tightly than that
        // everywhere — see `folds`.)
        let ((u0, u1), (v0, v1)) = far.domain();
        for i in 0..=8 {
            for j in 0..=8 {
                let uv = Point2::new(
                    u0 + (u1 - u0) * f64::from(i) / 8.0,
                    v0 + (v1 - v0) * f64::from(j) / 8.0,
                );
                ensure!(
                    far.normal_at(uv).dot(face.surface.normal_at(uv)) > 0.0
                        || self.creased && flat_corner(&face.surface, uv),
                    "the face {:?} moved by {} turns over itself: it is bent more tightly than \
                     that",
                    face.name,
                    d.abs()
                );
            }
        }
        Ok(far)
    }

    /// The first of the walls around the corner `v` that go on into each
    /// other over edges there, one of them `f`.
    fn around(&self, v: usize, f: usize) -> usize {
        let mut all = vec![f];
        let mut k = 0;
        while k < all.len() {
            for (e, at) in self.beside.iter().enumerate() {
                let [a, b] = &at[..] else { continue };
                if !self.solid.edges[e].ends.contains(&v) {
                    continue;
                }
                for (a, b) in [(a.0, b.0), (b.0, a.0)] {
                    if a == all[k] && !all.contains(&b) {
                        all.push(b);
                    }
                }
            }
            k += 1;
        }
        all.into_iter().min().unwrap_or(f)
    }

    /// The walls moved by `distance` each of `layers` (nothing: the
    /// walls themselves), as one solid: one layer, the closed body that
    /// far off; two, the wall between them, closed by faces square to
    /// the walls along their open edges. Moved faces are called
    /// `{id}/f{f}/far`, those at the open edges `{id}/f{f}/side{k}`.
    fn made(&self, layers: &[f64], id: &str) -> anyhow::Result<Solid> {
        let solid = self.solid;
        let within = self.within;
        let mut out = Solid::default();
        // For each layer, the edges and vertices it has: by those of
        // the solid.
        let mut edges_of: Vec<BTreeMap<usize, usize>> = Vec::new();
        let mut vertices_of: Vec<BTreeMap<usize, usize>> = Vec::new();
        for (l, &d) in layers.iter().enumerate() {
            let mut vertices = BTreeMap::new();
            for &v in self.corner.keys() {
                let at = &solid.vertices[v];
                out.vertices.push(if d == 0.0 {
                    at.clone()
                } else {
                    Vertex {
                        point: at.point + self.by(self.corner[&v], d),
                        tolerance: at.tolerance.max(within * 4.0),
                        name: None,
                    }
                });
                vertices.insert(v, out.vertices.len() - 1);
            }
            // (Each edge and each face by itself, as many at once as the
            // machine does.)
            let curves = crate::inset::each(self.beside.len(), |e| {
                let edge = &solid.edges[e];
                let moved = |t: f64| edge.point(t) + self.by(self.along_edge(e, t), d);
                (d != 0.0 && !self.beside[e].is_empty())
                    .then(|| pair(&edge.curve, edge.range, &moved, within))
            });
            let surfaces = crate::inset::each(self.walls.len(), |k| {
                (d != 0.0).then(|| self.face_made(self.walls[k], d))
            });
            let mut edges = BTreeMap::new();
            for ((e, at), curve) in self.beside.iter().enumerate().zip(curves) {
                if at.is_empty() {
                    continue;
                }
                let edge = &solid.edges[e];
                let ends = edge.ends.map(|v| vertices[&v]);
                // (A seam between two walls stays one; where a wall ends
                // the edge is between it and something else.)
                let smooth = edge.smooth && at.len() == 2;
                out.edges.push(match curve.transpose()? {
                    None => Edge {
                        ends,
                        smooth,
                        ..edge.clone()
                    },
                    Some((_, curve)) => Edge {
                        curve: Arc::new(curve),
                        range: edge.range,
                        ends,
                        tolerance: edge.tolerance.max(within * 2.0),
                        name: Some(format!("{id}/far/e{e}")),
                        also: Vec::new(),
                        smooth,
                    },
                });
                edges.insert(e, out.edges.len() - 1);
            }
            for (&f, surface) in self.walls.iter().zip(surfaces) {
                let face = &solid.faces[f];
                let surface = match surface.transpose()? {
                    None => face.surface.clone(),
                    Some(moved) => Arc::new(moved),
                };
                let loops = face
                    .loops
                    .iter()
                    .map(|walk| {
                        walk.iter()
                            .map(|step| {
                                let Walk::Edge { edge, reversed } = step.walk else {
                                    unreachable!("a whole patch has edges all around")
                                };
                                Use {
                                    walk: Walk::Edge {
                                        edge: edges[&edge],
                                        reversed,
                                    },
                                    pcurve: step.pcurve.clone(),
                                }
                            })
                            .collect()
                    })
                    .collect();
                // Out of the body where the solid is on the far side of
                // it: the lower of two layers.
                let outward = if layers.len() == 2 && l == 0 {
                    !face.outward
                } else {
                    face.outward
                };
                let (name, also) = if d == 0.0 {
                    (face.name.clone(), face.also.clone())
                } else {
                    (Some(format!("{id}/f{f}/far")), Vec::new())
                };
                out.faces.push(Face {
                    surface,
                    outward,
                    loops,
                    tolerance: face.tolerance.max(within),
                    name,
                    also,
                    smooth: Vec::new(),
                });
            }
            edges_of.push(edges);
            vertices_of.push(vertices);
        }
        if layers.len() == 2 {
            // Along each open edge, the face square to the walls from
            // the one layer to the other.
            // (Where walls only touch at a corner, one from there for each.)
            let mut up: BTreeMap<(usize, usize), usize> = BTreeMap::new();
            let mut count: BTreeMap<usize, usize> = BTreeMap::new();
            for (e, at) in self.beside.iter().enumerate() {
                let [(f, reversed, pcurve)] = &at[..] else {
                    continue;
                };
                let edge = &solid.edges[e];
                let corners = edge.ends.map(|v| (v, self.around(v, *f)));
                for key in corners {
                    if up.contains_key(&key) {
                        continue;
                    }
                    let v = key.0;
                    let known = up.keys().filter(|k| k.0 == v).count();
                    let (lower, upper) = (vertices_of[0][&v], vertices_of[1][&v]);
                    out.edges.push(Edge {
                        curve: Arc::new(Curve3::line(
                            out.vertices[lower].point,
                            out.vertices[upper].point,
                        )?),
                        range: (0.0, 1.0),
                        ends: [lower, upper],
                        tolerance: within * 4.0,
                        name: Some(match known {
                            0 => format!("{id}/up/v{v}"),
                            k => format!("{id}/up/v{v}/{k}"),
                        }),
                        also: Vec::new(),
                        smooth: false,
                    });
                    up.insert(key, out.edges.len() - 1);
                }
                let (lower, upper) = (edges_of[0][&e], edges_of[1][&e]);
                let high = out.edges[upper].curve.clone();
                let (own, beside) = pair(
                    &out.edges[lower].curve.clone(),
                    edge.range,
                    &|t| high.point_at(t),
                    within,
                )?;
                let (mut points, mut weights) = (Vec::new(), Vec::new());
                for k in 0..own.control_points().len() {
                    for curve in [&own, &beside] {
                        points.push(curve.control_points()[k]);
                        weights.push(curve.weights()[k]);
                    }
                }
                let ruled = NurbsSurface::new(
                    own.degree(),
                    1,
                    own.knots().to_vec(),
                    vec![0.0, 0.0, 1.0, 1.0],
                    own.control_points().len(),
                    2,
                    points,
                    Some(weights),
                )?;
                let (t0, t1) = edge.range;
                let line = |from: Point2, to: Point2, range: (f64, f64)| -> anyhow::Result<_> {
                    Ok(Arc::new(Curve2::new(
                        1,
                        vec![range.0, range.0, range.1, range.1],
                        vec![from, to],
                        None,
                    )?))
                };
                let uv = Point2::new;
                let walk = vec![
                    Use {
                        walk: Walk::Edge {
                            edge: lower,
                            reversed: false,
                        },
                        pcurve: line(uv(t0, 0.0), uv(t1, 0.0), edge.range)?,
                    },
                    Use {
                        walk: Walk::Edge {
                            edge: up[&corners[1]],
                            reversed: false,
                        },
                        pcurve: line(uv(t1, 0.0), uv(t1, 1.0), (0.0, 1.0))?,
                    },
                    Use {
                        walk: Walk::Edge {
                            edge: upper,
                            reversed: true,
                        },
                        pcurve: line(uv(t0, 1.0), uv(t1, 1.0), edge.range)?,
                    },
                    Use {
                        walk: Walk::Edge {
                            edge: up[&corners[0]],
                            reversed: true,
                        },
                        pcurve: line(uv(t0, 0.0), uv(t0, 1.0), (0.0, 1.0))?,
                    },
                ];
                // Out of the wall: away from the face it ends.
                let t = edge.middle();
                let (_, dt, dw) = ruled.derivatives_at(t, 0.5);
                let face = &solid.faces[*f];
                let ahead = edge.curve.derivative_at(t).1 * if *reversed { -1.0 } else { 1.0 };
                let away = -face.surface.normal_at(pcurve.point_at(t)).cross(ahead);
                let k = count.entry(*f).or_default();
                out.faces.push(Face {
                    surface: Arc::new(ruled),
                    outward: dt.cross(dw).dot(away) > 0.0,
                    loops: vec![walk],
                    tolerance: within,
                    name: Some(format!("{id}/f{f}/side{k}")),
                    also: Vec::new(),
                    smooth: Vec::new(),
                });
                *k += 1;
            }
        }
        out.settle();
        Ok(out)
    }
}

/// Whether two sides of a patch run on into each other at `uv`, a corner
/// of it between two creases: which way up it is there cannot be told.
pub(crate) fn flat_corner(surface: &NurbsSurface, uv: Point2) -> bool {
    let (_, du, dv) = surface.derivatives_at(uv.x, uv.y);
    du.cross(dv).length() < 1e-3 * du.length() * dv.length()
}

/// How far a wall with normal `mine` ends in the plane of the opening
/// with normal `other` beside it, from 0 (square to itself) to 1 (see
/// [`FLUSH`]).
fn flush(mine: Point3, other: Point3) -> f64 {
    let angle = libm::acos(mine.dot(other).clamp(-1.0, 1.0));
    let t = ((angle - FLUSH.0) / (FLUSH.1 - FLUSH.0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The way near `from` that is as far off each of the `planes` — by unit
/// normal, with a weight — as is said with it. Where they are as good as
/// one plane it stays what it is along that: they do not say.
fn off_all(planes: &[(Point3, f64, f64)], from: Point3) -> Point3 {
    const HELD: f64 = 0.1;
    // (The least squares' matrix, symmetric, by its columns; and undone.)
    let mut sum = [Point3::X * HELD, Point3::Y * HELD, Point3::Z * HELD];
    for (n, _, weight) in planes {
        for (column, by) in sum.iter_mut().zip([n.x, n.y, n.z]) {
            *column += *n * (by * weight);
        }
    }
    let [a, b, c] = sum;
    let size = a.dot(b.cross(c));
    let undone =
        |v: Point3| Point3::new(v.dot(b.cross(c)), v.dot(c.cross(a)), v.dot(a.cross(b))) / size;
    let mut way = from;
    for _ in 0..12 {
        let left: Point3 = planes
            .iter()
            .map(|(n, far, weight)| *n * ((far - n.dot(way)) * weight))
            .sum();
        way += undone(left);
    }
    way
}

/// The walls `walls` of `solid` moved by each of `layers` (see
/// [`Network::made`]) where they are one smooth network of patches
/// (rims square to them only where they meet the rest smoothly, with
/// `tangent_rims`); `None` where they are not, and the walls are made
/// face by face.
fn smooth_walls(
    solid: &Solid,
    walls: &[usize],
    layers: &[f64],
    tangent_rims: bool,
    id: &str,
) -> Option<anyhow::Result<Solid>> {
    let reach = layers.iter().fold(0.0_f64, |most, d| most.max(d.abs()));
    let net = Network::of(solid, walls, tangent_rims, reach)?;
    let refused = layers.iter().filter(|d| **d != 0.0).find_map(|d| {
        let folds = if net.creased {
            net.turns(*d)
        } else {
            net.folds(*d)
        };
        folds.or_else(|| net.crowds(*d))
    });
    if let Some(why) = refused {
        return Some(Err(anyhow::anyhow!(why)));
    }
    Some(net.made(layers, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfaces_run_on_as_what_they_are() -> anyhow::Result<()> {
        // A quarter of a cylinder of radius 2, 3 high: run on around and
        // upwards, it is more of the same cylinder, and what it was
        // where it was.
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let mut points = Vec::new();
        let mut weights = Vec::new();
        for (x, y, weight) in [(2.0, 0.0, 1.0), (2.0, 2.0, w), (0.0, 2.0, 1.0)] {
            for z in [0.0, 3.0] {
                points.push(Point3::new(x, y, z));
                weights.push(weight);
            }
        }
        let quarter = NurbsSurface::new(
            2,
            1,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![0.0, 0.0, 1.0, 1.0],
            3,
            2,
            points,
            Some(weights),
        )?;
        let more = run_on_surface(&quarter, false, false, 1.5)?;
        let more = run_on_surface(&more, true, true, -1.0)?;
        for (u, v) in [(0.3, 0.2), (0.9, 1.0), (1.4, -0.7), (1.2, 0.5)] {
            let p = more.point_at(u, v);
            assert!((libm::hypot(p.x, p.y) - 2.0).abs() < 1e-12, "{p:?}");
            assert!((p.z - 3.0 * v).abs() < 1e-12, "{p:?}");
            if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                assert!(p.distance(quarter.point_at(u, v)) < 1e-12);
            }
        }
        Ok(())
    }
}
