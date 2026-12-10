//! Assembly instructions as a film: each step's new parts come in from
//! outside along the way they go in (a screw along its axis), settle in
//! their place and stay a moment; then the next step. The camera stands
//! where the step's page looks from, and moves there from the last
//! step's place in the first frames of a step.
//!
//! What it draws is the instruction pages' picture, as pixels: the
//! parts shaded light grey, the step's new ones blue, their outlines and
//! the edges where faces meet at a kink drawn dark — by a depth buffer
//! the size of the frame, so that a film of a whole large assembly draws a
//! frame in a fraction of a second.

use std::ops::Range;

use workpiece_core::Pose;
use workpiece_core::math::Point3;
use workpiece_core::world::World;

use crate::sheet::Side;

/// A step of a film: the assembly as it leaves the step, the bodies it
/// puts in (by their numbers, as [`crate::quick::shape`] meets them),
/// from where its page looks, and its caption.
pub struct FilmStep {
    /// What its page says: its number and the parts it puts in.
    pub caption: String,
    /// The assembly as the step leaves it.
    pub world: World,
    /// The bodies the step puts in.
    pub new: Vec<Range<usize>>,
    /// From where it is looked at.
    pub side: Side,
}

/// How a film is made.
#[derive(Debug, Clone, Copy)]
pub struct Film {
    /// Its frames' width, in pixels.
    pub width: usize,
    /// And height.
    pub height: usize,
    /// Frames a second.
    pub fps: u32,
    /// How long a step's parts take to come in, in seconds.
    pub coming: f64,
    /// How long they then stay before the next step, in seconds.
    pub staying: f64,
    /// How long the camera takes to move to a step's place, in seconds.
    pub turning: f64,
    /// The band at the top kept free for the captions, in pixels.
    pub band: usize,
}

impl Default for Film {
    fn default() -> Self {
        Film {
            width: 1280,
            height: 720,
            fps: 30,
            coming: 0.8,
            staying: 0.5,
            turning: 0.5,
            band: 64,
        }
    }
}

/// What a step's caption is shown for: from which frame, to which.
pub struct Said {
    /// What it says.
    pub text: String,
    /// Its first frame.
    pub from: usize,
    /// The frame after its last.
    pub to: usize,
}

/// The camera: the directions across, up and towards who looks; where
/// it looks at, and how many pixels a millimetre is.
#[derive(Clone, Copy)]
struct Eye {
    basis: [Point3; 3],
    at: Point3,
    per_mm: f64,
}

impl Eye {
    fn between(a: &Eye, b: &Eye, t: f64) -> Eye {
        let mix = |p: Point3, q: Point3| p * (1.0 - t) + q * t;
        let towards = mix(a.basis[2], b.basis[2]).normalize_or_zero();
        let up = mix(a.basis[1], b.basis[1]);
        let up = (up - towards * up.dot(towards)).normalize_or_zero();
        Eye {
            basis: [up.cross(towards), up, towards],
            at: mix(a.at, b.at),
            per_mm: a.per_mm * (1.0 - t) + b.per_mm * t,
        }
    }
}

/// The triangles of a step's assembly, each with its body, and the way
/// each of the step's new parts comes in.
struct Scene {
    triangles: Vec<([Point3; 3], [Point3; 3])>,
    owners: Vec<usize>,
    /// Of each body, the way and the distance it comes in from (zero:
    /// it was there before).
    coming: Vec<Point3>,
}

/// The film of `steps`: each frame given to `frame` as its pixels (red,
/// green, blue, row by row from the top); what each step's caption is,
/// and when, returned.
pub fn film(steps: &[FilmStep], how: &Film, frame: &mut dyn FnMut(&[u8])) -> Vec<Said> {
    let mut said = Vec::new();
    let mut count = 0;
    let mut last: Option<Eye> = None;
    let fps = f64::from(how.fps);
    let (n_turn, n_come, n_stay) = (
        (how.turning * fps).round() as usize,
        (how.coming * fps).round().max(1.0) as usize,
        (how.staying * fps).round() as usize,
    );
    for step in steps {
        let scene = scene_of(step);
        let eye = framing(&scene, step.side, how);
        let from = count;
        // (The camera moves to its place while the parts are still out.)
        let turning = match last {
            Some(_) if n_turn > 0 => n_turn,
            _ => 0,
        };
        for k in 0..turning {
            let t = ease((k + 1) as f64 / turning as f64);
            let e = Eye::between(&last.unwrap_or(eye), &eye, t);
            frame(&draw(&scene, &e, 1.0, how));
            count += 1;
        }
        for k in 0..n_come {
            let t = ease((k + 1) as f64 / n_come as f64);
            frame(&draw(&scene, &eye, 1.0 - t, how));
            count += 1;
        }
        let still = draw(&scene, &eye, 0.0, how);
        for _ in 0..n_stay {
            frame(&still);
            count += 1;
        }
        said.push(Said {
            text: step.caption.clone(),
            from,
            to: count,
        });
        last = Some(eye);
    }
    said
}

fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The triangles of `step`'s assembly, and how far and which way each
/// of its new parts comes in from: along the one of its own six
/// directions (its axes, both ways) in which least of the assembly
/// stands in its way — out of a hole the way a screw goes in.
fn scene_of(step: &FilmStep) -> Scene {
    let mut shape = crate::quick::Shape::default();
    crate::quick::shape(&step.world, Pose::IDENTITY, &mut shape);
    let mut coming = vec![Point3::ZERO; shape.solids.max(1)];
    // (Each placed part's bodies by number, and its pose.)
    let mut at = step
        .world
        .topo
        .bodies()
        .iter()
        .filter(|(_, b)| b.kind == workpiece_core::world::topo::BodyKind::Solid)
        .count();
    let mut parts: Vec<(Range<usize>, Pose)> = Vec::new();
    for instance in step.world.instances.values() {
        let n = crate::instructions::solids(&instance.world);
        parts.push((at..at + n, instance.pose));
        at += n;
    }
    let is_new = |b: usize| step.new.iter().any(|r| r.contains(&b));
    // (What is there already: the middles of its triangles.)
    let before: Vec<Point3> = shape
        .triangles
        .iter()
        .zip(&shape.owners)
        .filter(|(_, o)| !is_new(**o))
        .map(|((t, _), _)| (t[0] + t[1] + t[2]) / 3.0)
        .collect();
    let (lo, hi) = bounds(shape.triangles.iter().flat_map(|(t, _)| t.iter().copied()));
    let reach = (hi - lo).length().max(1.0);
    for (range, pose) in &parts {
        if range.is_empty() || !is_new(range.start) {
            continue;
        }
        let (plo, phi) = bounds(
            shape
                .triangles
                .iter()
                .zip(&shape.owners)
                .filter(|(_, o)| range.contains(o))
                .flat_map(|((t, _), _)| t.iter().copied()),
        );
        let middle = (plo + phi) / 2.0;
        let size = (phi - plo).length().max(1.0);
        let far = (size * 1.5).max(reach * 0.12);
        let ways = [
            Point3::Z,
            -Point3::Z,
            Point3::X,
            -Point3::X,
            Point3::Y,
            -Point3::Y,
        ]
        .map(|d| pose.transform_vector(d).normalize_or_zero());
        // (How much stands in the way: of the assembly's triangles, those
        // within the part's size of the line it would come along.)
        let blocked = |d: Point3| {
            before
                .iter()
                .filter(|p| {
                    let v = **p - middle;
                    let along = v.dot(d);
                    along > size * 0.25
                        && along < far + size
                        && (v - d * along).length() < size * 0.6
                })
                .count()
        };
        // (Its own z first: the axis of a screw, a bearing, a turned
        // part; a side only where much less is in the way.)
        let best = ways
            .iter()
            .enumerate()
            .min_by_key(|(k, d)| (blocked(**d) * if *k < 2 { 1 } else { 3 }, *k))
            .map_or(Point3::Z, |(_, d)| *d);
        for b in range.clone() {
            coming[b] = best * far;
        }
    }
    Scene {
        triangles: shape.triangles,
        owners: shape.owners,
        coming,
    }
}

fn bounds(points: impl Iterator<Item = Point3>) -> (Point3, Point3) {
    let mut lo = Point3::splat(f64::INFINITY);
    let mut hi = Point3::splat(f64::NEG_INFINITY);
    for p in points {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    if lo.x > hi.x {
        (Point3::ZERO, Point3::ZERO)
    } else {
        (lo, hi)
    }
}

/// Where the camera stands for a step: looking from its side at all of
/// the assembly as the step leaves it, the parts out where they start
/// too, filling most of the frame.
fn framing(scene: &Scene, side: Side, how: &Film) -> Eye {
    let basis = side.basis();
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    let mut mid = Point3::ZERO;
    let mut n = 0.0;
    for ((t, _), o) in scene.triangles.iter().zip(&scene.owners) {
        for p in t {
            for q in [*p, *p + scene.coming[*o]] {
                for k in 0..2 {
                    let c = q.dot(basis[k]);
                    lo[k] = lo[k].min(c);
                    hi[k] = hi[k].max(c);
                }
            }
            mid += *p;
            n += 1.0;
        }
    }
    if n == 0.0 {
        return Eye {
            basis,
            at: Point3::ZERO,
            per_mm: 1.0,
        };
    }
    let mid = mid / n;
    let centre = basis[0] * ((lo[0] + hi[0]) / 2.0) + basis[1] * ((lo[1] + hi[1]) / 2.0);
    let at = centre + basis[2] * mid.dot(basis[2]);
    let per_mm = (how.width as f64 * 0.88 / (hi[0] - lo[0]).max(1e-6))
        .min(how.height.saturating_sub(how.band) as f64 * 0.88 / (hi[1] - lo[1]).max(1e-6));
    Eye { basis, at, per_mm }
}

const PAPER: [f64; 3] = [1.0, 1.0, 1.0];
const PART: [f64; 3] = [0.86, 0.87, 0.89];
const NEW: [f64; 3] = [0.25, 0.55, 0.92];
const INK: [f64; 3] = [0.12, 0.13, 0.15];

/// A frame: the scene with the new parts `out` of the way out (1: where
/// they start, 0: in their place), seen by `eye`.
fn draw(scene: &Scene, eye: &Eye, out: f64, how: &Film) -> Vec<u8> {
    let (w, h) = (how.width, how.height);
    let mut depth = vec![f64::NEG_INFINITY; w * h];
    let mut owner = vec![usize::MAX; w * h];
    let mut normal = vec![Point3::ZERO; w * h];
    // (The new parts' own nearest depth, so that where the assembly hides
    // them they still show through, faintly.)
    let mut fresh = vec![f64::NEG_INFINITY; w * h];
    let [x, y, z] = eye.basis;
    let (cx, cy) = (w as f64 / 2.0, (h + how.band.min(h)) as f64 / 2.0);
    let flat = |p: Point3| {
        let d = p - eye.at;
        (
            cx + d.dot(x) * eye.per_mm,
            cy - d.dot(y) * eye.per_mm,
            d.dot(z),
        )
    };
    for ((t, ns), o) in scene.triangles.iter().zip(&scene.owners) {
        let coming = scene.coming.get(*o).copied().unwrap_or(Point3::ZERO);
        let moving = coming != Point3::ZERO;
        let shift = coming * out;
        let p = [flat(t[0] + shift), flat(t[1] + shift), flat(t[2] + shift)];
        let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
        if area.abs() < 1e-12 {
            continue;
        }
        let n = (ns[0] + ns[1] + ns[2]).normalize_or_zero();
        let x0 = p
            .iter()
            .map(|q| q.0)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as usize;
        let x1 = p
            .iter()
            .map(|q| q.0)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .min(w as f64 - 1.0);
        let y0 = p
            .iter()
            .map(|q| q.1)
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as usize;
        let y1 = p
            .iter()
            .map(|q| q.1)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil()
            .min(h as f64 - 1.0);
        if x1 < 0.0 || y1 < 0.0 {
            continue;
        }
        for py in y0..=(y1 as usize) {
            for px in x0..=(x1 as usize) {
                let (qx, qy) = (px as f64 + 0.5, py as f64 + 0.5);
                let w0 = ((p[1].0 - qx) * (p[2].1 - qy) - (p[2].0 - qx) * (p[1].1 - qy)) / area;
                let w1 = ((p[2].0 - qx) * (p[0].1 - qy) - (p[0].0 - qx) * (p[2].1 - qy)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let d = w0 * p[0].2 + w1 * p[1].2 + w2 * p[2].2;
                let c = py * w + px;
                if moving && d > fresh[c] {
                    fresh[c] = d;
                }
                if d > depth[c] {
                    depth[c] = d;
                    owner[c] = *o;
                    normal[c] = n;
                }
            }
        }
    }
    // Shaded, then the outlines: where a pixel's body differs from its
    // neighbour's, where the depth jumps, where the faces kink.
    let light = (x * -0.35 + y * 0.6 + z * 0.72).normalize();
    let new = |o: usize| scene.coming.get(o).is_some_and(|c| *c != Point3::ZERO);
    let mut rgb = vec![0u8; w * h * 3];
    let jump = 2.0 / eye.per_mm.max(1e-9);
    for py in 0..h {
        for px in 0..w {
            let c = py * w + px;
            let colour = if owner[c] == usize::MAX {
                PAPER
            } else {
                let n = normal[c];
                let lit = 0.55 + 0.45 * n.dot(light).abs();
                let base = if new(owner[c]) { NEW } else { PART };
                let mut edge = false;
                for (dx, dy) in [(1i64, 0i64), (0, 1)] {
                    let (nx, ny) = (px as i64 + dx, py as i64 + dy);
                    if nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let k = ny as usize * w + nx as usize;
                    if owner[k] != owner[c]
                        || (depth[k] - depth[c]).abs() > jump * 3.0
                        || normal[k].dot(n) < 0.85
                    {
                        edge = true;
                    }
                }
                if edge {
                    INK
                } else {
                    [base[0] * lit, base[1] * lit, base[2] * lit]
                }
            };
            // (A new part behind others: seen through them.)
            let colour = if fresh[c] > f64::NEG_INFINITY && !new(owner[c]) {
                let k = 0.35;
                [
                    colour[0] * (1.0 - k) + NEW[0] * k,
                    colour[1] * (1.0 - k) + NEW[1] * k,
                    colour[2] * (1.0 - k) + NEW[2] * k,
                ]
            } else {
                colour
            };
            // (Where nothing is drawn but a body's edge is beside it.)
            let colour = if owner[c] == usize::MAX
                && [(1i64, 0i64), (0, 1)].iter().any(|(dx, dy)| {
                    let (nx, ny) = (px as i64 + dx, py as i64 + dy);
                    nx < w as i64
                        && ny < h as i64
                        && owner[ny as usize * w + nx as usize] != usize::MAX
                }) {
                INK
            } else {
                colour
            };
            for k in 0..3 {
                rgb[c * 3 + k] = (colour[k].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
    rgb
}
