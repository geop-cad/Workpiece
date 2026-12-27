//! Solving an assembly: where its joints leave its instances.
//!
//! Every instance that is not fixed has seven numbers, where it is and
//! how it is turned (a quaternion, kept of length one by an equation of
//! its own). A joint is a few equations between the frames of its two
//! connectors, told in the first's frame: which of the second's
//! directions must stay across it, and which of its offsets must stay
//! nothing. The solver (`workpiece-solver`) moves everything as little as it
//! can from where it is, so parts stay on the side they are on; a drag
//! pulls one part towards the pointer, and the joints have the last say.
//!
//! Limits are held by solving again with the joint at its limit, where a
//! solve without it went past.

use std::collections::BTreeMap;
use workpiece_core::math::{angle_between, rotation};

use crate::flexible;

use glam::DQuat;
use workpiece_core::math::Point3;
use workpiece_core::world::{Holds, Joint, JointKind, World};
use workpiece_core::{Axis, Pose};
use workpiece_solver::{Pull, Scalar, System};

/// A part pulled by the pointer: the point `local` of `instance` (in
/// the instance's own coordinates) should come to `target`.
#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    /// The instance.
    pub instance: String,
    /// The point held, in its coordinates.
    pub local: Point3,
    /// Where it should go, in the assembly's.
    pub target: Point3,
}

/// How a solve went.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Solved {
    /// Where every instance that moves is.
    pub poses: BTreeMap<String, Pose>,
    /// Whether every joint holds.
    pub converged: bool,
    /// The joints at a limit.
    pub at_limit: Vec<String>,
    /// The mechanisms that could not be held: between joints of more
    /// than two parts that move.
    pub unsolved: Vec<String>,
}

/// Three numbers of whatever the equations are written over.
#[derive(Clone, Copy)]
struct V<S>([S; 3]);

impl<S: Scalar> V<S> {
    fn constant(p: Point3) -> Self {
        V([S::constant(p.x), S::constant(p.y), S::constant(p.z)])
    }

    fn add(self, o: Self) -> Self {
        V(std::array::from_fn(|k| self.0[k] + o.0[k]))
    }

    fn sub(self, o: Self) -> Self {
        V(std::array::from_fn(|k| self.0[k] - o.0[k]))
    }

    fn scale(self, s: S) -> Self {
        V(self.0.map(|x| x * s))
    }

    fn dot(self, o: Self) -> S {
        self.0[0] * o.0[0] + self.0[1] * o.0[1] + self.0[2] * o.0[2]
    }

    fn cross(self, o: Self) -> Self {
        let (a, b) = (self.0, o.0);
        V([
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ])
    }
}

/// Where a body is: seven of the solver's numbers, or a pose that does
/// not move.
#[derive(Clone, Copy)]
enum Body {
    Free(usize),
    Held(Pose),
}

/// A frame on a body, as the equations see it: its origin and axes.
struct Frame<S> {
    o: V<S>,
    x: V<S>,
    y: V<S>,
    z: V<S>,
}

/// The frame `local` of a body whose seven numbers are `x` (or which is
/// held at a pose).
fn frame<S: Scalar>(body: Body, x: &[S], local: &Pose) -> Frame<S> {
    let (o, ax, ay, az) = (
        local.translation(),
        local.axis(Axis::X),
        local.axis(Axis::Y),
        local.axis(Axis::Z),
    );
    match body {
        Body::Held(pose) => Frame {
            o: V::constant(pose.transform_point(o)),
            x: V::constant(pose.transform_vector(ax)),
            y: V::constant(pose.transform_vector(ay)),
            z: V::constant(pose.transform_vector(az)),
        },
        Body::Free(_) => {
            let t = V([x[0], x[1], x[2]]);
            let u = V([x[3], x[4], x[5]]);
            let w = x[6];
            let two = S::constant(2.0);
            let norm = u.dot(u) + w * w;
            // Turned by the quaternion, whatever its length.
            let turn = |p: Point3| {
                let v = V::<S>::constant(p);
                let turned = v
                    .scale(w * w - u.dot(u))
                    .add(u.scale(two * u.dot(v)))
                    .add(u.cross(v).scale(two * w));
                V(turned.0.map(|c| c / norm))
            };
            Frame {
                o: t.add(turn(o)),
                x: turn(ax),
                y: turn(ay),
                z: turn(az),
            }
        }
    }
}

/// A joint held at a limit.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Angle(f64),
    Distance(f64),
}

enum Equation {
    /// A body's quaternion has length one.
    Unit(usize),
    /// A point of a body is where the three numbers after the bodies'
    /// are: what a drag pulls.
    Grab { body: usize, local: Point3 },
    Joint {
        joint: usize,
        a: Body,
        b: Body,
        held: Vec<Held>,
    },
    /// Two joints' travels go together: since the solve started, the
    /// second has gone `rate` times as far as the first.
    Couple {
        /// The two joints, each with its two bodies and how far it had
        /// turned and slid when the solve started.
        joints: [(usize, Body, Body, (f64, f64)); 2],
        /// Whether each one's turning counts (else its sliding).
        turns: (bool, bool),
        rate: f64,
        /// The free bodies among the four, in the order their numbers
        /// are given.
        bodies: Vec<usize>,
    },
}

/// How far a joint has turned since it was at the angle `from`, between
/// minus and plus half a turn.
fn turned<S: Scalar>(a: &Frame<S>, b: &Frame<S>, from: f64) -> S {
    let (s0, c0) = libm::sincos(from);
    let (c, s) = (b.x.dot(a.x), b.x.dot(a.y));
    (s * S::constant(c0) - c * S::constant(s0)).atan2(c * S::constant(c0) + s * S::constant(s0))
}

/// How far apart a joint that holds only that holds its two sides.
fn distance_of(joint: &Joint) -> f64 {
    let d = joint.limits.distance.map_or(0.0, |d| d.0);
    if d.abs() < 1e-12 { 0.0 } else { d }
}

/// The cosine of the angle a joint that holds only that holds its two
/// sides at: exactly one (or minus one) where they are parallel.
fn cos_of(joint: &Joint) -> f64 {
    let cos = libm::cos(joint.limits.angle.map_or(0.0, |a| a.0));
    if 1.0 - cos.abs() < 1e-12 {
        cos.signum()
    } else {
        cos
    }
}

/// The equations that hold what `a` and `b` stand for `d` apart (see
/// [`JointKind::Apart`]).
fn apart_by<S: Scalar>(out: &mut Vec<S>, a: (Holds, &Frame<S>), b: (Holds, &Frame<S>), d: f64) {
    use Holds::{Line, Plane, Point};
    // Across a length that has to be `d`: each of its parts is nothing,
    // or (written so that it is about a length still) their square is.
    let long = |out: &mut Vec<S>, parts: &[S]| {
        if d == 0.0 {
            out.extend(parts);
        } else {
            let square = parts.iter().fold(S::constant(0.0), |sum, p| sum + *p * *p);
            out.push(square * S::constant(0.5 / d) - S::constant(0.5 * d));
        }
    };
    let ((on_a, fa), (on_b, fb)) = (a, b);
    match (on_a, on_b) {
        (Point, Point) => long(out, &fb.o.sub(fa.o).0),
        (Line, Point | Line) => {
            let v = fb.o.sub(fa.o);
            long(out, &[v.dot(fa.x), v.dot(fa.y)]);
            if on_b == Line {
                out.extend([fb.z.dot(fa.x), fb.z.dot(fa.y)]);
            }
        }
        (Plane, _) => {
            out.push(fb.o.sub(fa.o).dot(fa.z) - S::constant(d));
            match on_b {
                Point => {}
                Line => out.push(fb.z.dot(fa.z)),
                Plane => out.extend([fb.z.dot(fa.x), fb.z.dot(fa.y)]),
            }
        }
        (Point, _) | (Line, Plane) => apart_by(out, b, a, d),
    }
}

/// The cosine of the angle the z axes of a joint's two sides are at where
/// it holds, if it says that: what a part is turned to before it is
/// solved for.
fn leaning(joint: &Joint) -> Option<f64> {
    match joint.kind {
        JointKind::Angled => Some(cos_of(joint)),
        JointKind::Apart(Holds::Line, Holds::Line)
        | JointKind::Apart(Holds::Plane, Holds::Plane) => Some(1.0),
        JointKind::Apart(Holds::Line, Holds::Plane)
        | JointKind::Apart(Holds::Plane, Holds::Line) => Some(0.0),
        _ => None,
    }
}

/// How far the direction `from` has to turn about `axis`, the short way,
/// for the cosine of its angle to `to` to be `cos`; `None` where turning
/// about it does not get it there.
fn turn_to(axis: Point3, from: Point3, to: Point3, cos: f64) -> Option<f64> {
    // (The cosine, over the angle turned: `level + reach·cos(turned − best)`.)
    let level = from.dot(axis) * to.dot(axis);
    let (c, s) = (from.dot(to) - level, axis.cross(from).dot(to));
    let reach = libm::hypot(c, s);
    if reach < 1e-6 {
        return None;
    }
    let want = (cos - level) / reach;
    if want.abs() > 1.0 + 1e-6 {
        return None;
    }
    let best = libm::atan2(s, c);
    let off = libm::acos(want.clamp(-1.0, 1.0));
    let tau = std::f64::consts::TAU;
    let short = |a: f64| (a + tau / 2.0).rem_euclid(tau) - tau / 2.0;
    let (one, other) = (short(best + off), short(best - off));
    Some(if one.abs() <= other.abs() { one } else { other })
}

struct Assembly<'a> {
    joints: &'a [Joint],
    bodies: usize,
    /// Whether three more numbers follow the bodies': a point held by
    /// the pointer.
    grabbed: bool,
    equations: Vec<Equation>,
}

/// The angle and the distance of a joint: of the second frame against
/// the first, around and along the first's z.
fn travel<S: Scalar>(a: &Frame<S>, b: &Frame<S>) -> (S, S) {
    (b.x.dot(a.y).atan2(b.x.dot(a.x)), b.o.sub(a.o).dot(a.z))
}

impl System for Assembly<'_> {
    fn variables(&self) -> usize {
        self.bodies * 7 + if self.grabbed { 3 } else { 0 }
    }

    fn constraints(&self) -> usize {
        self.equations.len()
    }

    fn uses(&self, k: usize) -> Vec<usize> {
        let of = |body: &Body| match body {
            Body::Free(i) => (i * 7..i * 7 + 7).collect(),
            Body::Held(_) => Vec::new(),
        };
        match &self.equations[k] {
            Equation::Unit(i) => (i * 7..i * 7 + 7).collect(),
            Equation::Grab { body, .. } => {
                let mut vars: Vec<usize> = (body * 7..body * 7 + 7).collect();
                vars.extend(self.bodies * 7..self.bodies * 7 + 3);
                vars
            }
            Equation::Joint { a, b, .. } => {
                let mut vars: Vec<usize> = of(a);
                vars.extend(of(b));
                vars
            }
            Equation::Couple { bodies, .. } => {
                bodies.iter().flat_map(|i| i * 7..i * 7 + 7).collect()
            }
        }
    }

    fn residuals<S: Scalar>(&self, k: usize, x: &[S], out: &mut Vec<S>) {
        match &self.equations[k] {
            Equation::Unit(_) => {
                let q = &x[3..7];
                out.push(q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3] - S::constant(1.0));
            }
            Equation::Grab { body, local } => {
                let held = frame(Body::Free(*body), &x[..7], &Pose::from_translation(*local));
                out.extend(held.o.sub(V([x[7], x[8], x[9]])).0);
            }
            Equation::Couple {
                joints,
                turns,
                rate,
                bodies,
            } => {
                let of = |body: Body| match body {
                    Body::Free(i) => {
                        let at = bodies.iter().position(|b| *b == i).unwrap_or(0) * 7;
                        &x[at..at + 7]
                    }
                    Body::Held(_) => &x[..0],
                };
                let gone = |k: usize, turning: bool| {
                    let (joint, a, b, (angle, distance)) = joints[k];
                    let joint = &self.joints[joint];
                    let fa = frame(a, of(a), &joint.a.frame);
                    let fb = frame(b, of(b), &joint.b.frame);
                    if turning {
                        turned(&fa, &fb, angle)
                    } else {
                        fb.o.sub(fa.o).dot(fa.z) - S::constant(distance)
                    }
                };
                out.push(gone(1, turns.1) - gone(0, turns.0) * S::constant(*rate));
            }
            Equation::Joint { joint, a, b, held } => {
                let joint = &self.joints[*joint];
                let split = if matches!(a, Body::Free(_)) { 7 } else { 0 };
                let fa = frame(*a, &x[..split], &joint.a.frame);
                let fb = frame(*b, &x[split..], &joint.b.frame);
                let apart = fb.o.sub(fa.o);
                let together = |out: &mut Vec<S>| out.extend(apart.0);
                let along = |out: &mut Vec<S>| out.extend([fb.z.dot(fa.x), fb.z.dot(fa.y)]);
                let on_axis = |out: &mut Vec<S>| out.extend([apart.dot(fa.x), apart.dot(fa.y)]);
                let unturned = |out: &mut Vec<S>| out.push(fb.x.dot(fa.y));
                match joint.kind {
                    JointKind::Fastened => {
                        together(out);
                        along(out);
                        unturned(out);
                    }
                    JointKind::Revolute => {
                        together(out);
                        along(out);
                    }
                    JointKind::Slider => {
                        along(out);
                        unturned(out);
                        on_axis(out);
                    }
                    JointKind::Cylindrical => {
                        along(out);
                        on_axis(out);
                    }
                    JointKind::Planar => {
                        along(out);
                        out.push(apart.dot(fa.z));
                    }
                    JointKind::Ball => together(out),
                    JointKind::Apart(on_a, on_b) => {
                        apart_by(out, (on_a, &fa), (on_b, &fb), distance_of(joint));
                    }
                    JointKind::Angled => {
                        let cos = cos_of(joint);
                        if cos.abs() == 1.0 {
                            along(out);
                        } else {
                            out.push(fb.z.dot(fa.z) - S::constant(cos));
                        }
                    }
                }
                for held in held {
                    match *held {
                        // The second's x at that angle from the first's.
                        Held::Angle(angle) => {
                            let (s, c) = libm::sincos(angle);
                            out.push(
                                fb.x.dot(fa.y) * S::constant(c) - fb.x.dot(fa.x) * S::constant(s),
                            );
                        }
                        Held::Distance(d) => out.push(apart.dot(fa.z) - S::constant(d)),
                    }
                }
            }
        }
    }
}

fn numbers(pose: &Pose) -> [f64; 7] {
    let (t, q) = (pose.translation(), pose.rotation());
    [t.x, t.y, t.z, q.x, q.y, q.z, q.w]
}

fn pose_of(x: &[f64]) -> Pose {
    Pose::from_rotation_translation(
        DQuat::from_xyzw(x[3], x[4], x[5], x[6]).normalize(),
        Point3::new(x[0], x[1], x[2]),
    )
}

/// Where `body` is, by the solver's numbers `x`.
fn pose(x: &[f64], body: Body) -> Pose {
    match body {
        Body::Held(pose) => pose,
        Body::Free(i) => pose_of(&x[i * 7..i * 7 + 7]),
    }
}

/// Turns the body `i` (its numbers in `x`) by `by` about `axis` through
/// `through`.
fn turn_body(x: &mut [f64], i: usize, axis: Point3, by: f64, through: Point3) {
    let turn = Pose::from_translation(through)
        * Pose::from_rotation(rotation(axis, by))
        * Pose::from_translation(-through);
    let now = turn * pose(x, Body::Free(i));
    x[i * 7..i * 7 + 7].copy_from_slice(&numbers(&now));
}

/// Turns the body `i`, a side of `joint` between `a` and `b` (the
/// `second`, or the first), so that its two sides lean to each other as it
/// holds them, and off what they are apart from where they lie in one
/// another: the equations say nothing of which way to go from there.
/// `about` is what it may still turn about, `held` whether nothing.
fn lean(
    x: &mut [f64],
    joint: &Joint,
    (a, b): (Body, Body),
    (i, second): (usize, bool),
    about: &mut Option<(String, Vec<Point3>)>,
    held: &mut bool,
) {
    let step = joint.name.split('/').next().unwrap_or_default();
    let frames = |x: &[f64]| (pose(x, a) * joint.a.frame, pose(x, b) * joint.b.frame);
    let (fa, fb) = frames(x);
    let (own, other) = if second { (fb, fa) } else { (fa, fb) };
    let (from, to) = (own.axis(Axis::Z), other.axis(Axis::Z));
    let first = about.is_none();
    if let Some(cos) = leaning(joint)
        && about.as_ref().is_none_or(|(of, _)| of == step)
    {
        let axes = match about {
            Some((_, axes)) => axes.clone(),
            None => {
                let across = from.cross(to);
                vec![if across.length() > 1e-9 {
                    across.normalize()
                } else {
                    other.axis(Axis::X)
                }]
            }
        };
        let way = axes
            .into_iter()
            .find_map(|axis| Some((axis, turn_to(axis, from, to, cos)?)));
        if let Some((axis, by)) = way {
            turn_body(x, i, axis, by, own.translation());
        }
        if first {
            // (Turned about either direction, they lean as they do.)
            let now = frames(x);
            let now = if second { now.1 } else { now.0 }.axis(Axis::Z);
            let mut axes = vec![to];
            if cos.abs() < 1.0 {
                axes.push(now);
            }
            *about = Some((step.to_owned(), axes));
        } else if way.is_some() {
            *held = true;
        }
    }
    let JointKind::Apart(on_a, on_b) = joint.kind else {
        return;
    };
    let d = distance_of(joint);
    if d == 0.0 || on_a == Holds::Plane || on_b == Holds::Plane {
        return;
    }
    let (fa, fb) = frames(x);
    let line = match (on_a, on_b) {
        (Holds::Line, _) => Some(fa),
        (_, Holds::Line) => Some(fb),
        _ => None,
    };
    let apart = fb.translation() - fa.translation();
    let apart = line.map_or(apart, |l| apart.reject_from_normalized(l.axis(Axis::Z)));
    if apart.length() > 1e-6 * d.abs() {
        return;
    }
    let way = line.unwrap_or(fa).axis(Axis::X) * d.abs();
    let off = Pose::from_translation(if second { way } else { -way });
    let now = off * pose(x, Body::Free(i));
    x[i * 7..i * 7 + 7].copy_from_slice(&numbers(&now));
}

/// The pose that brings the frame `b` of a part onto the frame `a` of
/// another, placed at `at`: where a joint's second part snaps to when
/// the joint is made.
pub fn snapped(at: &Pose, a: &Pose, b: &Pose) -> Pose {
    *at * *a * b.inverse()
}

/// Whether the two sides of `joint`, at `a` and `b`, lie as it holds them
/// already, about: as near as a number typed for a place is.
fn holds(joint: &Joint, a: &Pose, b: &Pose) -> bool {
    const NEAR: f64 = 1e-3;
    const ALONG: f64 = 1e-6;
    let apart = b.translation() - a.translation();
    let (z, x) = (a.axis(Axis::Z), a.axis(Axis::X));
    let one_z = z.distance(b.axis(Axis::Z)) <= ALONG;
    let one_x = x.distance(b.axis(Axis::X)) <= ALONG;
    let on_axis = apart.reject_from_normalized(z).length() <= NEAR;
    let one_point = apart.length() <= NEAR;
    match joint.kind {
        JointKind::Fastened => one_z && one_x && one_point,
        JointKind::Revolute => one_z && one_point,
        JointKind::Slider => one_z && one_x && on_axis,
        JointKind::Cylindrical => one_z && on_axis,
        JointKind::Planar => one_z && apart.dot(z).abs() <= NEAR,
        JointKind::Ball => one_point,
        JointKind::Apart(..) | JointKind::Angled => false,
    }
}

/// The name a step's entry of the cache has.
fn entry(owner: &str, name: &str) -> String {
    format!("{owner}/{name}")
}

/// The numbers a pose is kept as in a part's cache: where, and how
/// turned.
pub fn kept(pose: &Pose) -> workpiece_core::Kept {
    vec![("pose".to_owned(), numbers(pose).to_vec())]
}

/// Where the instance `name` is according to the part's `cache`: where
/// it was put, dragged or left by its joints; where its part's own
/// origin is, if it never was.
pub fn placed(cache: &workpiece_core::Cache, name: &str) -> Pose {
    match cache.get(&entry(name, "pose")) {
        Some(pose) if pose.len() == 7 && pose.iter().all(|x| x.is_finite()) => pose_of(pose),
        _ => Pose::IDENTITY,
    }
}

/// Puts the instances of `world` where the part's `cache` has them and
/// its joints leave them, and writes that to the cache: what runs after
/// a part's last step.
///
/// A joint the cache does not know yet brings its second part to its
/// first before anything is solved, so that a joint just made closes the
/// way it was made, not the nearest way from wherever the part lay. (Not
/// one that lies as the joint holds it already: that stays as it is, a
/// hinge at the angle it stands at.)
///
/// What moves inside a placed assembly (see [`flexible`]) is solved with
/// the rest, and then put where it is in that one.
pub fn settle(world: &mut World, cache: &mut workpiece_core::Cache) {
    if world.instances.is_empty() {
        return;
    }
    for (name, instance) in &mut world.instances {
        instance.pose = placed(cache, name);
    }
    let inside: BTreeMap<String, Pose> = flexible::inside(world)
        .into_iter()
        .filter_map(|name| {
            let kept = cache.get(&entry(&name, "pose")).filter(|x| x.len() == 7)?;
            let outer = outermost(world, &name)?;
            Some((name, outer * pose_of(kept)))
        })
        .collect();
    if !inside.is_empty() {
        flexible::put(world, &inside);
    }
    if let Some(mut whole) = flexible::unfolded(world) {
        settle_parts(&mut whole, cache);
        flexible::put(world, &poses(&whole));
    } else {
        settle_parts(world, cache);
    }
    keep(cache, world, &BTreeMap::new());
    cut_cables(world, cache);
}

/// Where every part of `world` is.
fn poses(world: &World) -> BTreeMap<String, Pose> {
    let all = world.instances.iter();
    all.map(|(name, i)| (name.clone(), i.pose)).collect()
}

/// Where the assembly placed in `world` is that the part `name` is
/// inside.
fn outermost(world: &World, name: &str) -> Option<Pose> {
    name.match_indices('/').find_map(|(at, _)| {
        let outer = world.instances.get(&name[..at])?;
        flexible::standing(&outer.world, &name[at + 1..])?;
        Some(outer.pose)
    })
}

/// [`settle`], from where the parts of `world` are.
fn settle_parts(world: &mut World, cache: &workpiece_core::Cache) {
    // The parts a joint that was made before holds already: another
    // joint just made (a second mate) does not snap them to itself but
    // is solved from where they are.
    let mut held: std::collections::BTreeSet<String> = world
        .joints
        .iter()
        .filter(|j| cache.get(&entry(&j.name, "made")).is_some())
        .flat_map(|j| [j.a.instance.clone(), j.b.instance.clone()])
        .flatten()
        .collect();
    for joint in &world.joints {
        // (What only lies some way to another is brought there the
        // nearest way: by the solve.)
        if cache.get(&entry(&joint.name, "made")).is_some() || !joint.kind.alone() {
            continue;
        }
        let at = |c: &workpiece_core::world::Connector| match &c.instance {
            Some(name) => world.instances.get(name).map(|i| (i.pose, i.fixed)),
            None => Some((Pose::IDENTITY, true)),
        };
        let (Some((pose_a, fixed_a)), Some((pose_b, fixed_b))) = (at(&joint.a), at(&joint.b))
        else {
            continue;
        };
        // The second comes to the first; the first, if the second is
        // held.
        let free = |c: &workpiece_core::world::Connector| {
            c.instance.as_ref().is_some_and(|n| !held.contains(n))
        };
        if holds(joint, &(pose_a * joint.a.frame), &(pose_b * joint.b.frame)) {
            held.extend(joint.b.instance.clone());
            continue;
        }
        // (A ball lets it turn every way: it is brought there as it is
        // turned.)
        let snapped = |at: &Pose, onto: &Pose, own: &Pose, now: &Pose| match joint.kind {
            JointKind::Ball => {
                let to = at.transform_point(onto.translation());
                let from = now.transform_point(own.translation());
                Pose::from_translation(to - from) * *now
            }
            _ => snapped(at, onto, own),
        };
        let (moved, pose) = if !fixed_b && free(&joint.b) {
            (
                &joint.b.instance,
                snapped(&pose_a, &joint.a.frame, &joint.b.frame, &pose_b),
            )
        } else if !fixed_a && free(&joint.a) {
            (
                &joint.a.instance,
                snapped(&pose_b, &joint.b.frame, &joint.a.frame, &pose_a),
            )
        } else {
            continue;
        };
        if let Some(instance) = moved.as_ref().and_then(|n| world.instances.get_mut(n)) {
            instance.pose = pose;
        }
        held.extend(moved.clone());
    }
    brought(world);
    led(world);
    let solved = solve(world, None);
    for (name, pose) in solved.poses {
        if let Some(instance) = world.instances.get_mut(&name) {
            instance.pose = pose;
        }
    }
}

/// Brings each part of `world` whose mates do not hold (they were just
/// made, or changed) to where they hold it, all else left where it
/// stands: a clevis mated to an arm comes to the arm, and a screw turned in
/// its hole does not turn what the hole is in. Where that cannot be (the
/// last mate of a linkage), what it is mated to gives way too, in the solve
/// of the whole.
fn brought(world: &mut World) {
    let step = |joint: &Joint| {
        let step = joint.name.split('/').next().unwrap_or_default();
        step.to_owned()
    };
    let mut off: Vec<String> = Vec::new();
    for joint in &world.joints {
        let id = step(joint);
        // (What is driven takes along what hangs on it: see [`led`].)
        if joint.kind.alone() && (joint.limits.angle.is_some() || joint.limits.distance.is_some()) {
            continue;
        }
        if world.instances.contains_key(&id) && !off.contains(&id) {
            off.push(id);
        }
    }
    for id in off {
        let stands = |c: &workpiece_core::world::Connector| match &c.instance {
            Some(name) => world.instances.get(name).map(|i| i.pose * c.frame),
            None => Some(c.frame),
        };
        let lying: Option<Vec<Joint>> = world
            .joints
            .iter()
            .filter(|j| step(j) == id)
            .map(|joint| {
                let mut joint = joint.clone();
                (joint.a.frame, joint.b.frame) = (stands(&joint.a)?, stands(&joint.b)?);
                Some(joint)
            })
            .collect();
        if lying.is_none_or(|lying| self::off(&lying) < 1e-6) {
            continue;
        }
        let own = |name: &str| {
            name.strip_prefix(&*id)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        if world.instances[&id].fixed {
            continue;
        }
        // (By itself with its mates, and what they are on.)
        let mut alone = World {
            joints: world
                .joints
                .iter()
                .filter(|j| {
                    let on = |c: &workpiece_core::world::Connector| {
                        c.instance.as_deref().is_some_and(own)
                    };
                    step(j) == id || on(&j.a) && on(&j.b)
                })
                .cloned()
                .collect(),
            ..World::default()
        };
        let on = alone.joints.iter().flat_map(|j| [&j.a, &j.b]);
        let on: std::collections::BTreeSet<&String> =
            on.filter_map(|c| c.instance.as_ref()).collect();
        for name in on {
            if let Some(instance) = world.instances.get(name) {
                let mut instance = instance.clone();
                instance.fixed |= !own(name);
                alone.instances.insert(name.clone(), instance);
            }
        }
        let solved = solve(&alone, None);
        if solved.converged {
            for (name, pose) in solved.poses {
                if let Some(instance) = world.instances.get_mut(&name) {
                    instance.pose = pose;
                }
            }
        }
    }
}

/// Brings the instances of `world` near where its driven joints (those
/// held at one angle) put them, a few degrees at a time from where they
/// stand: a crank driven half a turn on takes its rod and its slide
/// along the way they go, where solving for the end at once may close
/// the loop the other way round (the rod folded back, a slide turned
/// end for end).
fn led(world: &mut World) {
    use glam::DVec3 as Vec3;
    const STEP: f64 = 0.14;
    let angle_of = |world: &World, joint: &Joint| -> Option<f64> {
        let at = |c: &workpiece_core::world::Connector| match &c.instance {
            Some(name) => world.instances.get(name).map(|i| i.pose * c.frame),
            None => Some(c.frame),
        };
        let (a, b) = (at(&joint.a)?, at(&joint.b)?);
        let (ax, ay) = (a.rotation() * Vec3::X, a.rotation() * Vec3::Y);
        let bx = b.rotation() * Vec3::X;
        Some(libm::atan2(bx.dot(ay), bx.dot(ax)))
    };
    // Each driven joint: where it stands, and how far it has to go (the
    // short way round).
    let going: Vec<(usize, f64, f64)> = world
        .joints
        .iter()
        .enumerate()
        .filter_map(|(k, joint)| {
            let (lo, hi) = joint.limits.angle.filter(|_| joint.kind.turns())?;
            if (hi - lo).abs() > 1e-12 {
                return None;
            }
            let now = angle_of(world, joint)?;
            let tau = std::f64::consts::TAU;
            let by = (lo - now + tau / 2.0).rem_euclid(tau) - tau / 2.0;
            (by.abs() > STEP).then_some((k, now, by))
        })
        .collect();
    let steps = going
        .iter()
        .map(|g| (g.2.abs() / STEP).ceil() as usize)
        .max()
        .unwrap_or(0);
    if steps < 2 {
        return;
    }
    let ends: Vec<Option<(f64, f64)>> = going
        .iter()
        .map(|g| world.joints[g.0].limits.angle)
        .collect();
    for step in 1..steps {
        for (k, now, by) in &going {
            let at = now + by * step as f64 / steps as f64;
            world.joints[*k].limits.angle = Some((at, at));
        }
        let solved = solve(world, None);
        for (name, pose) in solved.poses {
            if let Some(instance) = world.instances.get_mut(&name) {
                instance.pose = pose;
            }
        }
    }
    for ((k, _, _), end) in going.iter().zip(ends) {
        world.joints[*k].limits.angle = end;
    }
}

/// What a cable is cut for, as a number: another once its points, its
/// slack or how tight it may bend change. (With how its lengths are
/// worked out: cut again when that changes.)
fn cut_mark(cable: &workpiece_core::world::Cable) -> f64 {
    use std::hash::{Hash, Hasher};
    // (Files say the mark: a point is written as it was before it could
    // say its pins.)
    #[derive(Debug)]
    #[allow(dead_code)]
    struct CablePoint<'a> {
        instance: &'a [String],
        at: workpiece_core::math::Point3,
        through: &'a workpiece_core::world::Through,
    }
    let points: Vec<CablePoint<'_>> = cable
        .points
        .iter()
        .map(|p| CablePoint {
            instance: &p.instance,
            at: p.at,
            through: &p.through,
        })
        .collect();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut said = format!("3 {points:?} {} {}", cable.slack, cable.bend_radius);
    if cable.wired.is_some() {
        let pins: Vec<&[usize]> = cable.points.iter().map(|p| &p.pins[..]).collect();
        said.push_str(&format!(" wired {} {pins:?}", cable.diameter));
    }
    said.hash(&mut h);
    // (Kept among numbers: a number that a float holds whole.)
    f64::from(h.finish() as u32)
}

/// How long the cable `cable`, called `name`, was cut, span by span, if
/// the `cache` says so and it is still the cable that was cut.
pub fn cut_lengths(
    name: &str,
    cable: &workpiece_core::world::Cable,
    cache: &workpiece_core::Cache,
) -> Option<Vec<f64>> {
    let kept = cache.get(&entry(name, "lengths"))?;
    (kept.first() == Some(&cut_mark(cable)) && kept.len() == cable.points.len())
        .then(|| kept[1..].to_vec())
}

/// Each cable of `world` cut to length: as long as the part's `cache`
/// says it was cut, where it was cut for the cable as it is now (its
/// points, its slack, how tight it may bend); else cut now, as the parts
/// stand, and kept so. A cable keeps its length as the parts move.
fn cut_cables(world: &mut World, cache: &mut workpiece_core::Cache) {
    let mut cut = Vec::new();
    for (name, cable) in &world.cables {
        let lengths = match cut_lengths(name, cable, cache) {
            Some(lengths) => lengths,
            None => {
                let Some(points) = cable.points_in(world) else {
                    continue;
                };
                let lengths = cable.lengths_for(&points, cable.slack);
                let mut kept = vec![cut_mark(cable)];
                kept.extend(&lengths);
                cache.set(&entry(name, "lengths"), Some(kept));
                lengths
            }
        };
        cut.push((name.clone(), lengths));
    }
    for (name, lengths) in cut {
        if let Some(cable) = world.cables.get_mut(&name) {
            cable.lengths = lengths;
        }
    }
}

/// Writes to the part's `cache` where the instances of its `world` are
/// — those in `moved` where that has them (what a drag leaves), the
/// others where they are — and that its joints are made, as [`settle`]
/// leaves them: the part's next build starts from all of it. (A part
/// placed in the one that is open is built from its own cache, which
/// no build writes: a drag of something in it writes everything, or
/// the next build would snap what it never knew made.)
pub fn keep(cache: &mut workpiece_core::Cache, world: &World, moved: &BTreeMap<String, Pose>) {
    // Each entry by itself: the first mate of a placed part makes a
    // joint named as the step that places it, so that the joint's mark
    // and where the part is are entries of the same step.
    let mut all: Vec<(String, Pose, bool)> = world
        .instances
        .iter()
        .map(|(name, instance)| (name.clone(), instance.pose, false))
        .collect();
    // (One inside a placed assembly: where it is in that, so that it goes
    // where that goes.)
    all.extend(flexible::inside(world).into_iter().filter_map(|name| {
        let (pose, _) = flexible::standing(world, &name)?;
        Some((name, pose, true))
    }));
    for (name, pose, inside) in &all {
        let mut pose = *moved.get(name).unwrap_or(pose);
        if *inside && let Some(outer) = outermost(world, name) {
            let now = name.match_indices('/').find_map(|(at, _)| {
                let outer = &name[..at];
                world.instances.get(outer)?;
                moved.get(outer)
            });
            pose = now.unwrap_or(&outer).inverse() * pose;
        }
        let pose = &pose;
        // (A part at its own origin has nothing to remember.)
        let numbers = (*inside || *pose != Pose::IDENTITY).then(|| numbers(pose).to_vec());
        // (Where it was kept already, to rounding, it stays as kept: a part
        // settled again from the same cache leaves it as it was, so that
        // what places the part is not built anew for a last digit.)
        let key = entry(name, "pose");
        let same = match (cache.get(&key), &numbers) {
            (Some(kept), Some(new)) => {
                kept.len() == new.len() && kept.iter().zip(new).all(|(a, b)| (a - b).abs() <= 1e-9)
            }
            _ => false,
        };
        if !same {
            cache.set(&key, numbers);
        }
    }
    for joint in &world.joints {
        cache.set(&entry(&joint.name, "made"), Some(vec![1.0]));
    }
}

/// `world` with the joints named in `at` held at those places (an angle
/// in degrees for one that turns, a distance for one that slides), and
/// every instance where its joints then leave it: a pose of an assembly
/// to look at, or to check (its cables lie as they would there). Joints
/// not named keep their limits; a joint that `at` names and the world has
/// not is passed by. The poses are solved from where the instances are.
pub fn posed(world: &World, at: &BTreeMap<String, f64>) -> (World, Solved) {
    let mut out = world.clone();
    for joint in &mut out.joints {
        if let Some(&v) = at.get(&joint.name) {
            if joint.kind.turns() {
                let r = v.to_radians();
                joint.limits.angle = Some((r, r));
            } else if joint.kind.slides() {
                joint.limits.distance = Some((v, v));
            }
        }
    }
    let solved = solve(&out, None);
    flexible::put(&mut out, &solved.poses);
    (out, solved)
}

/// Solves the joints of `world` from where its instances are, pulling
/// `drag` if there is one.
/// (Those inside what is placed that move are among the poses, by the way
/// to them: see [`flexible`].)
pub fn solve(world: &World, drag: Option<&Drag>) -> Solved {
    let whole = flexible::unfolded(world);
    let world = whole.as_ref().unwrap_or(world);
    match rigid(world) {
        Some(groups) => solve_rigid(world, drag, &groups),
        None => solve_each(world, drag),
    }
}

/// The parts that are fastened to each other where they are, by one joint
/// or by several mates that together leave no way to move — a link with
/// its screws, its pins and the drive unit bolted to it — by the part each
/// moves with: one of them stands for all (a fixed one, if
/// one is fixed). `None` where no two parts are so fastened.
fn rigid(world: &World) -> Option<BTreeMap<String, String>> {
    let names: Vec<&String> = world.instances.keys().collect();
    let at: BTreeMap<&str, usize> = names
        .iter()
        .enumerate()
        .map(|(k, n)| (n.as_str(), k))
        .collect();
    let mut parent: Vec<usize> = (0..names.len()).collect();
    fn root(parent: &mut [usize], mut k: usize) -> usize {
        while parent[k] != k {
            parent[k] = parent[parent[k]];
            k = parent[k];
        }
        k
    }
    let scale = world.instances.values().fold(1.0_f64, |m, i| {
        m.max(i.pose.translation().abs().max_element())
    });
    let mut joined = false;
    for joint in &world.joints {
        if joint.kind != JointKind::Fastened {
            continue;
        }
        let (Some(a), Some(b)) = (joint.a.instance.as_deref(), joint.b.instance.as_deref()) else {
            continue;
        };
        let (Some(&ka), Some(&kb)) = (at.get(a), at.get(b)) else {
            continue;
        };
        // (Only where they hold already, to a micrometre at a metre: a
        // part not yet where its mates put it is solved for.)
        let fa = world.instances[a].pose * joint.a.frame;
        let fb = world.instances[b].pose * joint.b.frame;
        let apart = fa.translation().distance(fb.translation());
        let turned = fa
            .rotation()
            .normalize()
            .dot(fb.rotation().normalize())
            .abs();
        if apart > 1e-6 * scale || turned < 1.0 - 1e-12 {
            continue;
        }
        let (ra, rb) = (root(&mut parent, ka), root(&mut parent, kb));
        if ra != rb {
            // (A fixed part stands for its group.)
            let fixed = |k: usize| world.instances[names[k]].fixed;
            if fixed(rb) && !fixed(ra) {
                parent[ra] = rb;
            } else {
                parent[rb] = ra;
            }
            joined = true;
        }
    }
    // Two such groups that the joints between them leave no way to move —
    // a plate on a face, two of its holes on two there — are one too. What
    // is one with them now may be held by what it is on together: again,
    // until nothing more is.
    loop {
        let mut between: BTreeMap<(usize, usize), Vec<(bool, &Joint)>> = BTreeMap::new();
        for joint in &world.joints {
            let (Some(a), Some(b)) = (joint.a.instance.as_deref(), joint.b.instance.as_deref())
            else {
                continue;
            };
            let (Some(&ka), Some(&kb)) = (at.get(a), at.get(b)) else {
                continue;
            };
            let (ra, rb) = (root(&mut parent, ka), root(&mut parent, kb));
            if ra != rb {
                let pair = (ra.min(rb), ra.max(rb));
                between.entry(pair).or_default().push((ra < rb, joint));
            }
        }
        let mut more = false;
        for ((a, b), joints) in between {
            // (A joint by itself that holds all is fastened: above.)
            if joints.len() < 2 || !holds_fast(world, &joints, scale) {
                continue;
            }
            let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
            if ra != rb {
                let fixed = |k: usize| world.instances[names[k]].fixed;
                if fixed(rb) && !fixed(ra) {
                    parent[ra] = rb;
                } else {
                    parent[rb] = ra;
                }
                (joined, more) = (true, true);
            }
        }
        if !more {
            break;
        }
    }
    if !joined {
        return None;
    }
    // (A part in a group with a fixed one stands for the group.)
    let mut by: BTreeMap<String, String> = BTreeMap::new();
    let mut fixed_of: BTreeMap<usize, usize> = BTreeMap::new();
    for (k, name) in names.iter().enumerate() {
        if world.instances[*name].fixed {
            let r = root(&mut parent, k);
            fixed_of.entry(r).or_insert(k);
        }
    }
    for (k, name) in names.iter().enumerate() {
        let r = root(&mut parent, k);
        let stands = fixed_of.get(&r).copied().unwrap_or(r);
        by.insert((*name).clone(), names[stands].clone());
    }
    Some(by)
}

/// Whether the joints `joints` hold already, and leave what is on one end
/// of them no way to move against what is on the other: all of the first
/// (each says whether its own first side is there) as one part, all of the
/// second as another.
fn holds_fast(world: &World, joints: &[(bool, &Joint)], scale: f64) -> bool {
    let mut lying = Vec::new();
    for (straight, joint) in joints {
        // (One held at an angle or a distance may be on its way there.)
        if joint.kind.alone() && (joint.limits.angle.is_some() || joint.limits.distance.is_some()) {
            continue;
        }
        let end = |c: &workpiece_core::world::Connector| {
            let pose = c.instance.as_ref().and_then(|n| world.instances.get(n));
            pose.map(|i| i.pose * c.frame)
        };
        let (Some(a), Some(b)) = (end(&joint.a), end(&joint.b)) else {
            return false;
        };
        // (The equations hold as well with one side the other way around,
        // which it is still to be turned from.)
        let along = |axis: Axis| a.axis(axis).dot(b.axis(axis));
        let faces = match joint.kind {
            JointKind::Ball => true,
            JointKind::Fastened | JointKind::Slider => along(Axis::Z) > 0.9 && along(Axis::X) > 0.9,
            kind if kind.alone() => along(Axis::Z) > 0.9,
            _ => leaning(joint).is_none_or(|cos| (along(Axis::Z) - cos).abs() < 0.1),
        };
        if !faces {
            return false;
        }
        let mut lies = (*joint).clone();
        (lies.a.frame, lies.b.frame) = (a, b);
        lying.push((*straight, lies));
    }
    // The second about the middle of what holds it, so that a turn is told
    // as well far from the assembly's origin.
    let middle = lying
        .iter()
        .map(|(_, j)| j.a.frame.translation())
        .sum::<Point3>()
        / lying.len().max(1) as f64;
    let back = Pose::from_translation(-middle);
    for (_, j) in &mut lying {
        (j.a.frame, j.b.frame) = (back * j.a.frame, back * j.b.frame);
    }
    let (still, moves) = (Body::Held(Pose::IDENTITY), Body::Free(0));
    let equations = std::iter::once(Equation::Unit(0))
        .chain(lying.iter().enumerate().map(|(k, (straight, _))| {
            let (a, b) = if *straight {
                (still, moves)
            } else {
                (moves, still)
            };
            Equation::Joint {
                joint: k,
                a,
                b,
                held: Vec::new(),
            }
        }))
        .collect();
    let joints: Vec<Joint> = lying.into_iter().map(|(_, joint)| joint).collect();
    let system = Assembly {
        joints: &joints,
        bodies: 1,
        grabbed: false,
        equations,
    };
    let x = numbers(&Pose::IDENTITY);
    furthest(&system, &x) <= 1e-8 * scale
        && workpiece_solver::diagnose(&system, &x, 1e-8 * scale).dof == 0
}

/// How far the equation of `system` that is furthest off is off at `x`.
fn furthest(system: &Assembly<'_>, x: &[f64]) -> f64 {
    (0..system.constraints())
        .flat_map(|k| {
            let mut out = Vec::new();
            system.residuals(k, x, &mut out);
            out
        })
        .fold(0.0, |m: f64, r: f64| m.max(r.abs()))
}

/// How far the joints `joints` are from holding, their connectors where
/// they say in one space.
pub(crate) fn off(joints: &[Joint]) -> f64 {
    let equations = (0..joints.len())
        .map(|joint| Equation::Joint {
            joint,
            a: Body::Held(Pose::IDENTITY),
            b: Body::Free(0),
            held: Vec::new(),
        })
        .collect();
    let system = Assembly {
        joints,
        bodies: 1,
        grabbed: false,
        equations,
    };
    furthest(&system, &numbers(&Pose::IDENTITY))
}

/// [`solve_each`] of the assembly with each group of parts fastened to
/// each other (`groups`, see [`rigid`]) as one part: far fewer numbers
/// to solve for, where a large assembly's links each carry tens of screws.
fn solve_rigid(world: &World, drag: Option<&Drag>, groups: &BTreeMap<String, String>) -> Solved {
    fn stands<'a>(groups: &'a BTreeMap<String, String>, name: &'a str) -> &'a str {
        groups.get(name).map_or(name, String::as_str)
    }
    let stands = |name: &'_ str| -> String { stands(groups, name).to_owned() };
    let pose = |name: &str| world.instances[name].pose;
    // A member's connector as one on the part that stands for it.
    let carried = |c: &workpiece_core::world::Connector| match c.instance.as_deref() {
        Some(name) if world.instances.contains_key(name) => {
            let to = stands(name);
            workpiece_core::world::Connector {
                frame: pose(&to).inverse() * pose(name) * c.frame,
                instance: Some(to),
            }
        }
        _ => c.clone(),
    };
    let mut fewer = World {
        instances: BTreeMap::new(),
        joints: Vec::new(),
        couplings: world.couplings.clone(),
        ..World::new()
    };
    for (name, inst) in &world.instances {
        if stands(name) == *name {
            let mut inst = inst.clone();
            // (A group with a fixed part is fixed.)
            inst.fixed = groups
                .iter()
                .any(|(member, to)| to == name && world.instances[member].fixed);
            fewer.instances.insert(name.clone(), inst);
        }
    }
    for joint in &world.joints {
        let (a, b) = (carried(&joint.a), carried(&joint.b));
        // (Within a group, nothing to solve.)
        if a.instance.is_some() && a.instance == b.instance {
            continue;
        }
        fewer.joints.push(Joint {
            a,
            b,
            ..joint.clone()
        });
    }
    let drag = drag
        .filter(|d| world.instances.contains_key(&d.instance))
        .map(|d| {
            let to = stands(&d.instance);
            Drag {
                local: (pose(&to).inverse() * pose(&d.instance)).transform_point(d.local),
                instance: to,
                target: d.target,
            }
        });
    let mut solved = solve_each(&fewer, drag.as_ref());
    // Each member where the part standing for it took it.
    let mut poses = BTreeMap::new();
    for (member, to) in groups {
        if let Some(now) = solved.poses.get(to) {
            let moved = *now * pose(to).inverse() * pose(member);
            // (Kept a turn, not a turn and a stretch, move after move.)
            let moved =
                Pose::from_rotation_translation(moved.rotation().normalize(), moved.translation());
            poses.insert(member.clone(), moved);
        }
    }
    for (name, now) in std::mem::take(&mut solved.poses) {
        poses.entry(name).or_insert(now);
    }
    // (And, as [`solve_each`] has it, every part that may move and that
    // a joint holds, where it is if its group stays.)
    for joint in &world.joints {
        for name in [&joint.a.instance, &joint.b.instance].into_iter().flatten() {
            if let Some(inst) = world.instances.get(name)
                && !inst.fixed
            {
                poses.entry(name.clone()).or_insert(inst.pose);
            }
        }
    }
    solved.poses = poses;
    solved
}

/// Solves the assembly with every part that may move as a body of its
/// own (see [`solve`]).
fn solve_each(world: &World, drag: Option<&Drag>) -> Solved {
    let solved = solve_pulled(world, drag, 1e9);
    if solved.converged || drag.is_none() {
        return solved;
    }
    // Where the pointer cannot be followed as it is — a stretched arm
    // pulled along itself, where its joints move it nowhere at first —
    // pulled softer: as near as the joints let it, which a few moves on
    // takes out of where it was stuck.
    for weight in [1e4, 1e1] {
        let softer = solve_pulled(world, drag, weight);
        if softer.converged {
            return softer;
        }
    }
    solved
}

/// [`solve_each`], the point held pulled to the pointer by `weight`
/// (against where the parts are, by one).
fn solve_pulled(world: &World, drag: Option<&Drag>, weight: f64) -> Solved {
    // The bodies: the instances that may move and that something acts on.
    let mut index: BTreeMap<&str, usize> = BTreeMap::new();
    for joint in &world.joints {
        for name in [&joint.a.instance, &joint.b.instance] {
            if let Some(name) = name.as_deref()
                && world.instances.get(name).is_some_and(|i| !i.fixed)
            {
                let next = index.len();
                index.entry(name).or_insert(next);
            }
        }
    }
    if let Some(drag) = drag
        && world
            .instances
            .get(&drag.instance)
            .is_some_and(|i| !i.fixed)
    {
        let next = index.len();
        index.entry(drag.instance.as_str()).or_insert(next);
    }
    let mut solved = Solved {
        converged: true,
        ..Solved::default()
    };
    if index.is_empty() {
        return solved;
    }
    // A part that nothing holds follows the pointer as it is: moved,
    // never turned.
    let held = |name: &str| {
        world.joints.iter().any(|j| {
            [&j.a.instance, &j.b.instance]
                .into_iter()
                .any(|i| i.as_deref() == Some(name))
        })
    };
    if let Some(drag) = drag
        && index.len() == 1
        && index.contains_key(drag.instance.as_str())
        && !held(&drag.instance)
    {
        let pose = world.instances[&drag.instance].pose;
        let shift = drag.target - pose.transform_point(drag.local);
        solved
            .poses
            .insert(drag.instance.clone(), Pose::from_translation(shift) * pose);
        return solved;
    }
    let body = |name: &Option<String>| -> Option<Body> {
        Some(match name.as_deref() {
            None => Body::Held(Pose::IDENTITY),
            Some(name) => match index.get(name) {
                Some(&i) => Body::Free(i),
                None => Body::Held(world.instances.get(name)?.pose),
            },
        })
    };
    // The point a drag holds, after the bodies.
    let grab = drag.and_then(|d| Some((*index.get(d.instance.as_str())?, d)));
    let mut x = vec![0.0; index.len() * 7 + if grab.is_some() { 3 } else { 0 }];
    for (name, &i) in &index {
        x[i * 7..i * 7 + 7].copy_from_slice(&numbers(&world.instances[*name].pose));
    }
    if let Some((_, drag)) = grab {
        let at = world.instances[&drag.instance]
            .pose
            .transform_point(drag.local);
        x[index.len() * 7..].copy_from_slice(&at.to_array());
    }
    // A joint's two frames look the same way along its axis (and, where
    // it does not turn, across it). The equations hold as well with one
    // of them the other way around, and the solve ends on the side it
    // starts nearer to: a part that starts far from looking the right
    // way — its joint just turned to face the other way, or put onto
    // another face — is turned to look that way first. (Once for each
    // part, by the first joint that holds it.)
    let mut turned_over = vec![false; index.len()];
    // The axes a part may turn about without leaving what the joints
    // before lined up, by the step whose they are: the next of that step
    // lines it up by turning about one of them.
    let mut about: Vec<Option<(String, Vec<Point3>)>> = vec![None; index.len()];
    for joint in &world.joints {
        if joint.kind == JointKind::Ball {
            continue;
        }
        let (Some(a), Some(b)) = (body(&joint.a.instance), body(&joint.b.instance)) else {
            continue;
        };
        // The part that is turned: the second if it may move, else the first.
        let (moved, i, second) = match (a, b) {
            (_, Body::Free(i)) => (b, i, true),
            (Body::Free(i), _) => (a, i, false),
            _ => continue,
        };
        if !joint.kind.alone() {
            if !turned_over[i] {
                lean(
                    &mut x,
                    joint,
                    (a, b),
                    (i, second),
                    &mut about[i],
                    &mut turned_over[i],
                );
            }
            continue;
        }
        if turned_over[i] {
            continue;
        }
        for across in [false, true] {
            if across && !matches!(joint.kind, JointKind::Fastened | JointKind::Slider) {
                continue;
            }
            let (fa, fb) = (pose(&x, a) * joint.a.frame, pose(&x, b) * joint.b.frame);
            let (ra, rb) = (fa.rotation(), fb.rotation());
            let (ours, theirs, about) = match across {
                false => (rb * Point3::Z, ra * Point3::Z, ra * Point3::X),
                true => (rb * Point3::X, ra * Point3::X, ra * Point3::Z),
            };
            // (Near enough already: the solve finds the rest.)
            if ours.dot(theirs) >= 0.9 {
                continue;
            }
            // The shortest turn that brings it to look the same way,
            // through where the part's own frame is; half a turn about
            // the joint, if it looks just the other way.
            let through = if second {
                fb.translation()
            } else {
                fa.translation()
            };
            let (from, to) = if second {
                (ours, theirs)
            } else {
                (theirs, ours)
            };
            let around = from.cross(to);
            let rotation = if around.length() < 1e-9 {
                rotation(about, std::f64::consts::PI)
            } else {
                rotation(around.normalize(), angle_between(from, to))
            };
            let turn = Pose::from_translation(through)
                * Pose::from_rotation(rotation)
                * Pose::from_translation(-through);
            let now = turn * pose(&x, moved);
            x[i * 7..i * 7 + 7].copy_from_slice(&numbers(&now));
            turned_over[i] = true;
        }
    }
    let start = x.clone();
    let scale = x[..index.len() * 7]
        .chunks(7)
        .flat_map(|c| &c[..3])
        .fold(1.0_f64, |m, v| m.max(v.abs()));
    let tolerance = 1e-9 * scale;

    let mut held: Vec<Vec<Held>> = vec![Vec::new(); world.joints.len()];
    // Without limits first; then with every joint that went past one
    // held at it, until none does.
    for _ in 0..4 {
        let mut equations: Vec<Equation> = (0..index.len()).map(Equation::Unit).collect();
        for (k, joint) in world.joints.iter().enumerate() {
            let (Some(a), Some(b)) = (body(&joint.a.instance), body(&joint.b.instance)) else {
                continue;
            };
            if matches!((a, b), (Body::Held(_), Body::Held(_))) {
                continue;
            }
            equations.push(Equation::Joint {
                joint: k,
                a,
                b,
                held: held[k].clone(),
            });
        }
        for coupling in &world.couplings {
            let find = |name: &str| {
                let k = world.joints.iter().position(|j| j.name == name)?;
                let joint = &world.joints[k];
                let (a, b) = (body(&joint.a.instance)?, body(&joint.b.instance)?);
                // Where the joint is as the solve starts.
                let of = |body: Body| match body {
                    Body::Free(i) => &start[i * 7..i * 7 + 7],
                    Body::Held(_) => &start[..0],
                };
                let at = travel(
                    &frame::<f64>(a, of(a), &joint.a.frame),
                    &frame::<f64>(b, of(b), &joint.b.frame),
                );
                Some((k, a, b, at))
            };
            let (Some(first), Some(second)) = (find(&coupling.a), find(&coupling.b)) else {
                continue;
            };
            let mut bodies: Vec<usize> = Vec::new();
            for body in [first.1, first.2, second.1, second.2] {
                if let Body::Free(i) = body
                    && !bodies.contains(&i)
                {
                    bodies.push(i);
                }
            }
            // (An equation is over two parts' numbers at most: the
            // joints of a mechanism share a part, or stand on fixed
            // ones.)
            if bodies.is_empty() || bodies.len() > 2 {
                solved.unsolved.push(coupling.name.clone());
                continue;
            }
            equations.push(Equation::Couple {
                joints: [first, second],
                turns: coupling.kind.turns(),
                rate: coupling.kind.rate(),
                bodies,
            });
        }
        if let Some((body, drag)) = grab {
            equations.push(Equation::Grab {
                body,
                local: drag.local,
            });
        }
        let system = Assembly {
            joints: &world.joints,
            bodies: index.len(),
            grabbed: grab.is_some(),
            equations,
        };
        x.copy_from_slice(&start);
        // A joint held at a place along its travel starts there: turned
        // (or slid) to it, which the solve, going only a little way,
        // would not find from far off. What is joined to the part it
        // moves starts moved with it, and a joint a mechanism ties to it
        // starts where the mechanism takes it: else the solve starts far
        // from them too, and leaves them behind.
        let pose = |x: &[f64], body: Body| match body {
            Body::Held(pose) => pose,
            Body::Free(i) => {
                let n = &x[i * 7..i * 7 + 7];
                let q = glam::DQuat::from_xyzw(n[3], n[4], n[5], n[6]).normalize();
                Pose::from_rotation_translation(q, Point3::new(n[0], n[1], n[2]))
            }
        };
        // Of each part, how it was moved; of each joint, how far it was turned or slid.
        let mut moved: Vec<Option<Pose>> = vec![None; index.len()];
        let mut gone: Vec<(f64, f64)> = vec![(0.0, 0.0); world.joints.len()];
        // Turns (and slides) joint `k` by `turn` (`shift`), moving the part of it that may move.
        let move_joint =
            |x: &mut Vec<f64>, moved: &mut Vec<Option<Pose>>, k: usize, turn: f64, shift: f64| {
                let joint = &world.joints[k];
                let (Some(a), Some(b)) = (body(&joint.a.instance), body(&joint.b.instance)) else {
                    return false;
                };
                let fa = pose(x, a) * joint.a.frame;
                let az = fa.rotation() * Point3::Z;
                let through = fa.translation();
                let by = Pose::from_translation(az * shift + through)
                    * Pose::from_rotation(rotation(az, turn))
                    * Pose::from_translation(-through);
                match (a, b) {
                    (_, Body::Free(i)) if moved[i].is_none() => {
                        let now = by * pose(x, b);
                        x[i * 7..i * 7 + 7].copy_from_slice(&numbers(&now));
                        moved[i] = Some(by);
                        true
                    }
                    (Body::Free(i), _) if moved[i].is_none() => {
                        let now = by.inverse() * pose(x, a);
                        x[i * 7..i * 7 + 7].copy_from_slice(&numbers(&now));
                        moved[i] = Some(by.inverse());
                        true
                    }
                    _ => false,
                }
            };
        for (k, joint) in world.joints.iter().enumerate() {
            let (Some(a), Some(b)) = (body(&joint.a.instance), body(&joint.b.instance)) else {
                continue;
            };
            for held in &held[k] {
                let (fa, fb) = (pose(&x, a) * joint.a.frame, pose(&x, b) * joint.b.frame);
                let (ra, bx) = (fa.rotation(), fb.rotation() * Point3::X);
                let (ax, ay, az) = (ra * Point3::X, ra * Point3::Y, ra * Point3::Z);
                let (turn, shift) = match *held {
                    Held::Angle(to) => (to - libm::atan2(bx.dot(ay), bx.dot(ax)), 0.0),
                    Held::Distance(to) => (0.0, to - (fb.translation() - fa.translation()).dot(az)),
                };
                // (Two held at once on one part: the first moves it, the solve the rest.)
                if move_joint(&mut x, &mut moved, k, turn, shift) {
                    gone[k].0 += turn;
                    gone[k].1 += shift;
                }
            }
        }
        for _ in 0..4 {
            // What is joined to a part that moved, moved with it.
            loop {
                let mut more = false;
                for (joint, gone) in world.joints.iter().zip(&gone) {
                    // (The joint that went is what lets the one side move
                    // without the other: a wheel turns, not its fork.)
                    if *gone != (0.0, 0.0) {
                        continue;
                    }
                    let (Some(Body::Free(i)), Some(Body::Free(j))) =
                        (body(&joint.a.instance), body(&joint.b.instance))
                    else {
                        continue;
                    };
                    let (from, to) = match (moved[i], moved[j]) {
                        (Some(_), None) => (i, j),
                        (None, Some(_)) => (j, i),
                        _ => continue,
                    };
                    let by = moved[from].unwrap_or(Pose::IDENTITY);
                    let now = by * pose(&x, Body::Free(to));
                    x[to * 7..to * 7 + 7].copy_from_slice(&numbers(&now));
                    moved[to] = Some(by);
                    more = true;
                }
                if !more {
                    break;
                }
            }
            // A joint a mechanism ties to one that went, gone as far as it takes it.
            let mut more = false;
            for coupling in &world.couplings {
                let find = |name: &str| world.joints.iter().position(|j| j.name == name);
                let (Some(first), Some(second)) = (find(&coupling.a), find(&coupling.b)) else {
                    continue;
                };
                let (turns, rate) = (coupling.kind.turns(), coupling.kind.rate());
                let from = if turns.0 {
                    gone[first].0
                } else {
                    gone[first].1
                };
                let already = if turns.1 {
                    gone[second].0
                } else {
                    gone[second].1
                };
                if from.abs() < 1e-12 || already.abs() > 1e-12 || !held[second].is_empty() {
                    continue;
                }
                let to = from * rate;
                let (turn, shift) = if turns.1 { (to, 0.0) } else { (0.0, to) };
                if move_joint(&mut x, &mut moved, second, turn, shift) {
                    gone[second] = (turn, shift);
                    more = true;
                }
            }
            if !more {
                break;
            }
        }
        let mut pull = Pull::none(&x);
        if let Some((body, drag)) = grab {
            // A part rather shifts than turns: one that nothing holds
            // follows the pointer as it is, one on a hinge turns
            // because it has to.
            for k in 3..7 {
                pull.weight[body * 7 + k] = 1e6;
            }
            // The held point is pulled to the pointer, much harder than
            // anything is held where it is; the part comes with it as
            // far as the joints let it.
            for (k, v) in drag.target.to_array().into_iter().enumerate() {
                pull.target[index.len() * 7 + k] = v;
                pull.weight[index.len() * 7 + k] = weight;
            }
        }
        let report = workpiece_solver::solve(&system, &mut x, &pull, tolerance);
        solved.converged = report.converged;
        // Which joints went past a limit.
        let mut more = false;
        for (k, joint) in world.joints.iter().enumerate() {
            let (Some(a), Some(b)) = (body(&joint.a.instance), body(&joint.b.instance)) else {
                continue;
            };
            let of = |body: Body| match body {
                Body::Free(i) => &x[i * 7..i * 7 + 7],
                Body::Held(_) => &x[..0],
            };
            let (fa, fb) = (
                frame::<f64>(a, of(a), &joint.a.frame),
                frame::<f64>(b, of(b), &joint.b.frame),
            );
            let (angle, distance) = travel(&fa, &fb);
            if let Some((lo, hi)) = joint.limits.angle
                && joint.kind.turns()
                && !held[k].iter().any(|h| matches!(h, Held::Angle(_)))
                && (angle < lo - 1e-9 || angle > hi + 1e-9)
            {
                held[k].push(Held::Angle(angle.clamp(lo, hi)));
                more = true;
            }
            if let Some((lo, hi)) = joint.limits.distance
                && joint.kind.slides()
                && !held[k].iter().any(|h| matches!(h, Held::Distance(_)))
                && (distance < lo - tolerance || distance > hi + tolerance)
            {
                held[k].push(Held::Distance(distance.clamp(lo, hi)));
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    solved.unsolved.sort();
    solved.unsolved.dedup();
    solved.at_limit = world
        .joints
        .iter()
        .zip(&held)
        .filter(|(_, h)| !h.is_empty())
        .map(|(j, _)| j.name.clone())
        .collect();
    for (name, &i) in &index {
        solved
            .poses
            .insert((*name).to_owned(), pose_of(&x[i * 7..i * 7 + 7]));
    }
    solved
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use workpiece_core::math::{rotation_x, rotation_y, rotation_z};
    use workpiece_core::world::{Connector, Instance, Limits};

    fn world(parts: &[(&str, Pose, bool)]) -> World {
        let mut world = World::new();
        let part = Arc::new(World::new());
        for (name, pose, fixed) in parts {
            world.instances.insert(
                (*name).into(),
                Instance {
                    pose: *pose,
                    world: part.clone(),
                    fixed: *fixed,
                    assembling: Default::default(),
                },
            );
        }
        world
    }

    fn joint(kind: JointKind, a: (&str, Pose), b: (&str, Pose)) -> Joint {
        Joint {
            name: "joint".into(),
            kind,
            a: Connector {
                instance: Some(a.0.into()),
                frame: a.1,
            },
            b: Connector {
                instance: Some(b.0.into()),
                frame: b.1,
            },
            limits: Limits::default(),
        }
    }

    fn at(x: f64, y: f64, z: f64) -> Pose {
        Pose::from_translation(Point3::new(x, y, z))
    }

    #[test]
    fn a_part_several_mates_hold_fast_passes_no_motion_on() {
        // On a fixed base a plate, held by its face and two axes; a crank
        // hinged on the plate, and a screw that is free to turn in it. The
        // crank is driven: neither the plate nor the screw turn with it.
        let mut w = world(&[
            ("base", at(0.0, 0.0, 0.0), true),
            ("plate", at(100.0, 0.0, 5.0), false),
            ("crank", at(110.0, 0.0, 5.0), false),
            ("screw", at(130.0, 0.0, 5.0), false),
        ]);
        let mut add = |name: &str, joint: Joint| {
            w.joints.push(Joint {
                name: name.into(),
                ..joint
            });
        };
        let (flat, line) = (
            JointKind::Apart(Holds::Plane, Holds::Plane),
            JointKind::Apart(Holds::Line, Holds::Line),
        );
        add(
            "face",
            joint(flat, ("base", at(0.0, 0.0, 5.0)), ("plate", Pose::IDENTITY)),
        );
        add(
            "hole",
            joint(
                line,
                ("base", at(110.0, 0.0, 0.0)),
                ("plate", at(10.0, 0.0, 0.0)),
            ),
        );
        add(
            "other",
            joint(
                line,
                ("base", at(150.0, 0.0, 0.0)),
                ("plate", at(50.0, 0.0, 0.0)),
            ),
        );
        let hinge = JointKind::Revolute;
        add(
            "crank",
            joint(
                hinge,
                ("plate", at(10.0, 0.0, 0.0)),
                ("crank", Pose::IDENTITY),
            ),
        );
        add(
            "screw",
            joint(
                hinge,
                ("plate", at(30.0, 0.0, 0.0)),
                ("screw", Pose::IDENTITY),
            ),
        );
        let by = rigid(&w).expect("the plate is one with the base");
        assert_eq!(by["plate"], "base");
        assert_eq!(
            (by["crank"].as_str(), by["screw"].as_str()),
            ("crank", "screw")
        );

        let (out, solved) = posed(&w, &BTreeMap::from([("crank".to_owned(), 40.0)]));
        assert!(solved.converged);
        let turned = |name: &str| {
            let x = out.instances[name].pose.rotation() * Point3::X;
            libm::atan2(x.y, x.x).to_degrees()
        };
        assert!((turned("crank") - 40.0).abs() < 1e-6);
        assert!(turned("plate").abs() < 1e-9 && turned("screw").abs() < 1e-9);

        // Held by its face and one axis only, it can turn.
        w.joints.remove(2);
        assert!(rigid(&w).is_none());
    }

    #[test]
    fn a_part_that_is_mated_comes_to_what_stands() {
        // An arm that turns on a base, and a clevis mated to a hole of it by
        // a face and an axis: the arm stays as it stands.
        let mut w = world(&[
            ("base", at(0.0, 0.0, 0.0), true),
            ("arm", at(0.0, 0.0, 5.0), false),
            ("clevis", at(60.0, 30.0, 40.0), false),
        ]);
        let (flat, line) = (
            JointKind::Apart(Holds::Plane, Holds::Plane),
            JointKind::Apart(Holds::Line, Holds::Line),
        );
        let named = |name: &str, joint: Joint| Joint {
            name: name.into(),
            ..joint
        };
        let on = ("arm", at(20.0, 0.0, 0.0));
        w.joints = vec![
            named(
                "arm",
                joint(
                    JointKind::Revolute,
                    ("base", at(0.0, 0.0, 5.0)),
                    ("arm", Pose::IDENTITY),
                ),
            ),
            named("clevis", joint(flat, on, ("clevis", Pose::IDENTITY))),
            named("clevis/2", joint(line, on, ("clevis", at(-7.0, 0.0, 0.0)))),
        ];
        let mut cache = workpiece_core::Cache::default();
        keep(&mut cache, &w, &BTreeMap::new());
        for joint in ["clevis", "clevis/2"] {
            cache.set(&entry(joint, "made"), None);
        }
        settle(&mut w, &mut cache);
        let arm = w.instances["arm"].pose;
        assert!((arm.rotation() * Point3::X).x > 1.0 - 1e-12);
        let pin = w.instances["clevis"]
            .pose
            .transform_point(Point3::new(-7.0, 0.0, 0.0));
        assert!((pin - Point3::new(20.0, 0.0, 5.0)).length() < 1e-6, "{pin}");
    }

    #[test]
    fn mates_bring_a_part_from_however_it_is_turned() {
        // A horn upside down on a panel, on its face and by one screw, turned
        // about that; and then the second screw is mated too, from any side.
        let (flat, line) = (
            JointKind::Apart(Holds::Plane, Holds::Plane),
            JointKind::Apart(Holds::Line, Holds::Line),
        );
        let over = Pose::from_rotation(workpiece_core::math::rotation_x(std::f64::consts::PI));
        let hole = at(-98.0, 369.0, 0.0);
        for turned in (-160..=160).step_by(5) {
            let turn = f64::from(turned).to_radians();
            let turn = Pose::from_rotation(workpiece_core::math::rotation_z(turn));
            let mut w = world(&[
                ("panel", Pose::IDENTITY, true),
                ("horn", hole * turn * over * at(0.0, -5.0, 0.0), false),
            ]);
            for (name, kind, a, b) in [
                ("face", flat, Pose::IDENTITY, over),
                ("front", line, hole, at(0.0, 5.0, 0.0) * over),
                (
                    "back",
                    line,
                    hole * at(6.0, 9.0, 0.0),
                    at(6.0, -4.0, 0.0) * over,
                ),
            ] {
                w.joints.push(Joint {
                    name: name.into(),
                    ..joint(kind, ("panel", a), ("horn", b))
                });
            }
            let solved = solve(&w, None);
            assert!(solved.converged, "from {turned}°");
            let x = solved.poses["horn"].rotation() * Point3::X;
            assert!(x.x > 1.0 - 1e-9, "from {turned}°: {x}");
        }
    }

    #[test]
    fn a_joint_made_where_its_parts_lie_right_leaves_them_as_they_are() {
        // A hinge at 30 degrees already: made, it stays so.
        let turned = at(4.0, 0.0, 0.0) * Pose::from_rotation(rotation_z(0.5));
        let mut w = world(&[("base", at(0.0, 0.0, 0.0), true), ("lid", turned, false)]);
        w.joints.push(joint(
            JointKind::Revolute,
            ("base", at(4.0, 0.0, 0.0)),
            ("lid", Pose::IDENTITY),
        ));
        let mut cache = workpiece_core::Cache::default();
        keep(&mut cache, &w, &BTreeMap::new());
        cache.replace("joint", []);
        settle(&mut w, &mut cache);
        let x = w.instances["lid"].pose.rotation() * Point3::X;
        assert!((libm::atan2(x.y, x.x) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn parts_fastened_where_they_are_move_as_one_with_what_they_are_on() {
        // An arm hinged on a fixed base about z, with a screw fastened to
        // it where it is (2 along it) and a second screw on the first:
        // dragged round a tenth of a right angle, all three turn
        // together, and the screws stay where they are on the arm.
        let mut w = world(&[
            ("base", at(0.0, 0.0, 0.0), true),
            ("arm", at(0.0, 0.0, 0.0), false),
            ("screw", at(2.0, 0.0, 0.0), false),
            ("nut", at(2.0, 0.0, 1.0), false),
        ]);
        w.joints.push(joint(
            JointKind::Revolute,
            ("base", Pose::IDENTITY),
            ("arm", Pose::IDENTITY),
        ));
        w.joints.push(joint(
            JointKind::Fastened,
            ("arm", at(2.0, 0.0, 0.0)),
            ("screw", Pose::IDENTITY),
        ));
        w.joints.push(joint(
            JointKind::Fastened,
            ("screw", at(0.0, 0.0, 1.0)),
            ("nut", Pose::IDENTITY),
        ));
        assert_eq!(
            rigid(&w).map(|g| g.values().collect::<std::collections::BTreeSet<_>>().len()),
            Some(2)
        );
        let turn = 9.0_f64.to_radians();
        let there = Point3::new(2.0 * libm::cos(turn), 2.0 * libm::sin(turn), 0.0);
        let drag = Drag {
            instance: "screw".into(),
            local: Point3::ZERO,
            target: there,
        };
        let solved = solve(&w, Some(&drag));
        assert!(solved.converged);
        // (The pointer followed nearly: the screw's mate holds it on
        // the arm, which turns on its hinge.)
        let arm = solved.poses["arm"].transform_point(Point3::new(2.0, 0.0, 0.0));
        assert!(arm.distance(there) < 0.01, "{arm:?}");
        for (name, to) in [("screw", arm), ("nut", arm + Point3::Z)] {
            let at = solved.poses[name].transform_point(Point3::ZERO);
            assert!(at.abs_diff_eq(to, 1e-9), "{name}: {at:?}");
        }
        // A screw that is not where its mate puts it yet is no part of
        // the arm: it is solved onto it.
        w.instances.get_mut("screw").expect("the screw").pose = at(5.0, 5.0, 0.0);
        let solved = solve(&w, None);
        assert!(solved.converged);
        let screw = solved.poses["screw"].transform_point(Point3::ZERO);
        let on = solved.poses["arm"].transform_point(Point3::new(2.0, 0.0, 0.0));
        assert!(screw.abs_diff_eq(on, 1e-6), "{screw:?}");
    }

    #[test]
    fn a_joint_turned_to_face_the_other_way_turns_its_part_over() {
        // A peg whose top (z up, 3 above its foot) is joined to the top
        // of a base: looking the same way it hangs below; turned to face
        // it, it stands on it upside down, wherever it started.
        for kind in [JointKind::Revolute, JointKind::Fastened, JointKind::Planar] {
            let mut w = world(&[
                ("base", at(0.0, 0.0, 0.0), true),
                ("peg", at(0.0, 0.0, 0.0), false),
            ]);
            let over = Pose::from_rotation(rotation_x(std::f64::consts::PI));
            w.joints.push(joint(
                kind,
                ("base", at(0.0, 0.0, 1.0)),
                ("peg", at(0.0, 0.0, 3.0) * over),
            ));
            let solved = solve(&w, None);
            assert!(solved.converged, "{kind:?}");
            let peg = solved.poses["peg"];
            // The peg's own up looks down, and its foot is 3 above the base's top.
            assert!((peg.rotation() * Point3::Z).z < -0.999, "{kind:?}");
            assert!(
                (peg.transform_point(Point3::ZERO).z - 4.0).abs() < 1e-6,
                "{kind:?}"
            );
            // Put onto the base's side instead (its normal along x, at
            // x = 2), from where that left it: it sticks out of it.
            w.instances.get_mut("peg").expect("the peg").pose = peg;
            w.joints[0].a.frame = Pose::from_rotation_translation(
                rotation_y(std::f64::consts::FRAC_PI_2),
                Point3::new(2.0, 0.0, 0.0),
            );
            let solved = solve(&w, None);
            assert!(solved.converged, "{kind:?}");
            let foot = solved.poses["peg"].transform_point(Point3::ZERO);
            assert!((foot.x - 5.0).abs() < 1e-6, "{kind:?}: {foot:?}");
        }
    }

    #[test]
    fn a_fastened_part_follows_the_fixed_one() {
        let mut w = world(&[
            ("base", at(1.0, 2.0, 3.0), true),
            ("lid", at(9.0, 0.0, 0.0), false),
        ]);
        w.joints.push(joint(
            JointKind::Fastened,
            ("base", at(0.0, 0.0, 5.0)),
            ("lid", at(0.0, 0.0, -1.0)),
        ));
        let solved = solve(&w, None);
        assert!(solved.converged);
        let lid = solved.poses["lid"];
        assert!(
            lid.translation()
                .abs_diff_eq(Point3::new(1.0, 2.0, 9.0), 1e-7),
            "{lid:?}"
        );
        assert!(!solved.poses.contains_key("base"));
    }

    #[test]
    fn a_revolute_part_turns_when_dragged_and_stops_at_its_limit() {
        // An arm hinged at the origin around z, its tip at (10, 0, 0).
        let mut w = world(&[
            ("base", Pose::IDENTITY, true),
            ("arm", Pose::IDENTITY, false),
        ]);
        w.joints.push(joint(
            JointKind::Revolute,
            ("base", Pose::IDENTITY),
            ("arm", Pose::IDENTITY),
        ));
        let tip = Point3::new(10.0, 0.0, 0.0);
        let drag = |w: &World, target: Point3| {
            solve(
                w,
                Some(&Drag {
                    instance: "arm".into(),
                    local: tip,
                    target,
                }),
            )
        };
        // Pulled up along y, a few times as a pointer would.
        for _ in 0..40 {
            let solved = drag(&w, Point3::new(0.0, 10.0, 0.0));
            assert!(solved.converged);
            w.instances.get_mut("arm").expect("arm").pose = solved.poses["arm"];
        }
        let arm = w.instances["arm"].pose;
        // The hinge stays, and the tip is where it was pulled to.
        assert!(arm.translation().length() < 1e-6, "{arm:?}");
        let reached = arm.transform_point(tip);
        assert!(
            reached.abs_diff_eq(Point3::new(0.0, 10.0, 0.0), 1e-3),
            "{reached}"
        );

        // With a limit of 30 degrees it stops there.
        let limit = 30.0_f64.to_radians();
        w.instances.get_mut("arm").expect("arm").pose = Pose::IDENTITY;
        w.joints[0].limits.angle = Some((-limit, limit));
        for _ in 0..40 {
            let solved = drag(&w, Point3::new(0.0, 10.0, 0.0));
            w.instances.get_mut("arm").expect("arm").pose = solved.poses["arm"];
        }
        let reached = w.instances["arm"].pose.transform_point(tip);
        let angle = libm::atan2(reached.y, reached.x);
        assert!((angle - limit).abs() < 1e-6, "{}", angle.to_degrees());
    }

    #[test]
    fn a_joint_held_at_an_angle_turns_there_without_a_drag() {
        // A hinge driven to 90 degrees, from where it was put (0) or half
        // a turn round: settled, it is at 90.
        for start in [0.0_f64, 180.0] {
            let mut w = world(&[
                ("base", Pose::IDENTITY, true),
                (
                    "arm",
                    Pose::from_rotation(rotation_z(start.to_radians())),
                    false,
                ),
            ]);
            w.joints.push(joint(
                JointKind::Revolute,
                ("base", Pose::IDENTITY),
                ("arm", Pose::IDENTITY),
            ));
            let at = 90.0_f64.to_radians();
            w.joints[0].limits.angle = Some((at, at));
            let solved = solve(&w, None);
            let tip = solved.poses["arm"].transform_point(Point3::X);
            assert!(solved.converged, "{start}");
            assert!(tip.abs_diff_eq(Point3::Y, 1e-6), "{start}: {tip}");
        }
    }

    #[test]
    fn a_driven_joint_takes_what_is_fastened_to_it_and_what_it_gears_along() {
        use workpiece_core::world::{Coupling, CouplingKind};
        // An input on a hinge, a pin fastened to it, an output on its own hinge geared to it 1 : 51
        // (as a reduction gear's): the input driven a quarter turn, at once.
        let mut w = world(&[
            ("base", Pose::IDENTITY, true),
            ("input", Pose::IDENTITY, false),
            ("pin", Pose::IDENTITY, false),
            ("output", Pose::IDENTITY, false),
        ]);
        for (name, onto, kind) in [
            ("input", "base", JointKind::Revolute),
            ("pin", "input", JointKind::Fastened),
            ("output", "base", JointKind::Revolute),
        ] {
            let mut j = joint(kind, (onto, Pose::IDENTITY), (name, Pose::IDENTITY));
            j.name = name.into();
            w.joints.push(j);
        }
        let at = 90.0_f64.to_radians();
        w.joints[0].limits.angle = Some((at, at));
        w.couplings.push(Coupling {
            name: "gear".into(),
            kind: CouplingKind::Gear { ratio: 1.0 / 51.0 },
            a: "input".into(),
            b: "output".into(),
        });
        let solved = solve(&w, None);
        assert!(solved.converged && solved.unsolved.is_empty());
        let angle = |name: &str| {
            let x = solved.poses[name].axis(Axis::X);
            libm::atan2(x.y, x.x).to_degrees()
        };
        assert!((angle("input") - 90.0).abs() < 1e-6, "{}", angle("input"));
        assert!((angle("pin") - 90.0).abs() < 1e-6, "{}", angle("pin"));
        assert!(
            (angle("output") - 90.0 / 51.0).abs() < 1e-6,
            "{}",
            angle("output")
        );
    }

    #[test]
    fn a_slider_keeps_its_direction_and_its_limits() {
        let mut w = world(&[
            ("rail", Pose::IDENTITY, true),
            ("cart", at(0.0, 0.0, 1.0), false),
        ]);
        let mut slider = joint(
            JointKind::Slider,
            ("rail", Pose::IDENTITY),
            ("cart", Pose::IDENTITY),
        );
        slider.limits.distance = Some((0.0, 5.0));
        w.joints.push(slider);
        let mut pose = w.instances["cart"].pose;
        for _ in 0..40 {
            let solved = solve(
                &w,
                Some(&Drag {
                    instance: "cart".into(),
                    local: Point3::ZERO,
                    target: Point3::new(3.0, 4.0, 20.0),
                }),
            );
            pose = solved.poses["cart"];
            w.instances.get_mut("cart").expect("cart").pose = pose;
        }
        // On the axis, at the far limit, not turned.
        assert!(
            pose.translation()
                .abs_diff_eq(Point3::new(0.0, 0.0, 5.0), 1e-6),
            "{pose:?}"
        );
        assert!(pose.axis(Axis::X).abs_diff_eq(Point3::X, 1e-6));
    }

    #[test]
    fn gears_turn_together_at_their_ratio() {
        use workpiece_core::world::{Coupling, CouplingKind};
        // Two wheels on a fixed base, each on its own axis along z.
        let mut w = world(&[
            ("base", Pose::IDENTITY, true),
            ("big", Pose::IDENTITY, false),
            ("small", at(3.0, 0.0, 0.0), false),
        ]);
        let mut on = |name: &str, x: f64| {
            let mut j = joint(
                JointKind::Revolute,
                ("base", at(x, 0.0, 0.0)),
                (name, Pose::IDENTITY),
            );
            j.name = name.into();
            w.joints.push(j);
        };
        on("big", 0.0);
        on("small", 3.0);
        w.couplings.push(Coupling {
            name: "mesh".into(),
            kind: CouplingKind::Gear { ratio: -2.0 },
            a: "big".into(),
            b: "small".into(),
        });
        // The big wheel is pulled round by a point on its rim.
        let rim = Point3::new(2.0, 0.0, 0.0);
        let mut target = 0.0_f64;
        for _ in 0..60 {
            target += 0.02;
            let solved = solve(
                &w,
                Some(&Drag {
                    instance: "big".into(),
                    local: rim,
                    target: Point3::new(2.0 * libm::cos(target), 2.0 * libm::sin(target), 0.0),
                }),
            );
            assert!(solved.converged && solved.unsolved.is_empty());
            for (name, pose) in solved.poses {
                w.instances.get_mut(&name).expect("a wheel").pose = pose;
            }
        }
        let angle = |name: &str| {
            let x = w.instances[name].pose.axis(Axis::X);
            libm::atan2(x.y, x.x)
        };
        assert!((angle("big") - 1.2).abs() < 1e-3, "{}", angle("big"));
        // Twice as far, the other way: 2.4 radians back.
        assert!((angle("small") + 2.4).abs() < 2e-3, "{}", angle("small"));
        // Both stayed on their axes.
        assert!(
            w.instances["small"]
                .pose
                .translation()
                .abs_diff_eq(Point3::new(3.0, 0.0, 0.0), 1e-6)
        );
    }

    #[test]
    fn a_screw_slides_as_it_turns() {
        use workpiece_core::world::{Coupling, CouplingKind};
        let mut w = world(&[
            ("nut", Pose::IDENTITY, true),
            ("bolt", Pose::IDENTITY, false),
        ]);
        let mut thread = joint(
            JointKind::Cylindrical,
            ("nut", Pose::IDENTITY),
            ("bolt", Pose::IDENTITY),
        );
        thread.name = "thread".into();
        w.joints.push(thread);
        w.couplings.push(Coupling {
            name: "screw".into(),
            kind: CouplingKind::Screw { lead: 2.0 },
            a: "thread".into(),
            b: "thread".into(),
        });
        // Pulled up along its axis by a point off the axis: it has to
        // turn to rise.
        let mut height = 0.0;
        for _ in 0..50 {
            height += 0.01;
            let solved = solve(
                &w,
                Some(&Drag {
                    instance: "bolt".into(),
                    local: Point3::ZERO,
                    target: Point3::new(0.0, 0.0, height),
                }),
            );
            assert!(solved.converged, "at {height}");
            w.instances.get_mut("bolt").expect("bolt").pose = solved.poses["bolt"];
        }
        let pose = w.instances["bolt"].pose;
        let x = pose.axis(Axis::X);
        let turned = libm::atan2(x.y, x.x);
        // A quarter of the lead up, a quarter turn round.
        assert!((pose.translation().z - 0.5).abs() < 1e-3, "{pose:?}");
        assert!(
            (turned - std::f64::consts::FRAC_PI_2).abs() < 5e-3,
            "{turned}"
        );
    }

    #[test]
    fn a_free_part_is_shifted_not_turned() {
        let w = world(&[("loose", at(1.0, 1.0, 1.0), false)]);
        let solved = solve(
            &w,
            Some(&Drag {
                instance: "loose".into(),
                local: Point3::new(3.0, 0.0, 0.0),
                target: Point3::new(4.0, 6.0, 1.0),
            }),
        );
        let pose = solved.poses["loose"];
        assert!(pose.axis(Axis::X).abs_diff_eq(Point3::X, 1e-3), "{pose:?}");
        assert!(
            pose.translation()
                .abs_diff_eq(Point3::new(1.0, 6.0, 1.0), 1e-2),
            "{pose:?}"
        );
    }

    #[test]
    fn a_free_part_goes_where_it_is_dragged() {
        let w = world(&[("loose", at(1.0, 1.0, 1.0), false)]);
        let solved = solve(
            &w,
            Some(&Drag {
                instance: "loose".into(),
                local: Point3::ZERO,
                target: Point3::new(4.0, 5.0, 6.0),
            }),
        );
        assert!(
            solved.poses["loose"]
                .translation()
                .abs_diff_eq(Point3::new(4.0, 5.0, 6.0), 1e-3)
        );
    }
}
