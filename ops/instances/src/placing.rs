//! What every step that places something has in common: where the
//! placed thing is (in the part's cache), whether it is fixed, the mates
//! that hold it — each a pair of references and the constraint between
//! them — and the fields that say so.

use std::sync::Arc;
use workpiece_core::math::rotation_x;

use std::collections::BTreeMap;
use workpiece_core::handles::{AngularHandle, Gizmo, Handle, LinearHandle};
use workpiece_core::hotkey::Hotkey;
use workpiece_core::widgets::{
    Button, Check, Choice, ConnectorInput, HBox, Label, Mood, NumericInput, Picked, Pointed,
    PoseInput, Scope, Table, ToolButton,
};
use workpiece_core::world::{
    Approach, Assembling, Connector, Instance, Joint, JointKind, Limits, ShownFrom,
};
use workpiece_core::{Axis, Builder, Edit, EditContext, Made, Pose, Widget, World};

use crate::connector::Snap;
use crate::{Anchor, MateArgs};

/// What a reference of a mate stands for: what the mate can hold on
/// to there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stands {
    /// A point: a vertex.
    Point,
    /// An axis: an edge, the centre of an arc, the axis of a face that
    /// goes around one.
    Axis,
    /// A plane: a face, by its normal.
    Plane,
    /// An axis and a plane: the centre of a round edge of a face (the
    /// rim of a hole), z the face's normal.
    Round,
    /// A whole frame: a datum.
    Frame,
}

impl Stands {
    fn of(anchor: &Anchor) -> Stands {
        match anchor.snap {
            Snap::Vertex => Stands::Point,
            Snap::EdgeMiddle | Snap::EdgeEnd { .. } | Snap::ArcCentre | Snap::FaceAxis => {
                Stands::Axis
            }
            Snap::FaceEdge {
                at: crate::connector::EdgeAt::Centre,
                ..
            } => Stands::Round,
            Snap::FaceCentre | Snap::FaceEdge { .. } | Snap::FaceVertex { .. } => Stands::Plane,
            Snap::Datum => Stands::Frame,
        }
    }

    /// Whether a mate of `kind` can hold on to it.
    fn takes(self, kind: JointKind) -> bool {
        use JointKind::{Angular, Ball, Cylindrical, Fastened, Planar, Revolute, Slider};
        match self {
            Stands::Frame => true,
            Stands::Point => matches!(kind, Fastened | Ball),
            Stands::Axis => matches!(kind, Fastened | Revolute | Slider | Cylindrical | Angular),
            Stands::Plane => matches!(kind, Fastened | Revolute | Slider | Planar | Angular),
            Stands::Round => !matches!(kind, Ball),
        }
    }
}

/// The constraint a mate of `kind` is, as the mate's drop-down offers
/// it: the joint, and what it holds the two references to.
pub fn constraint_label(kind: JointKind) -> &'static str {
    match kind {
        JointKind::Fastened => "Fastened: one frame",
        JointKind::Revolute => "Revolute: concentric, coincident",
        JointKind::Slider => "Slider: along the axis",
        JointKind::Cylindrical => "Cylindrical: concentric",
        JointKind::Planar => "Planar: on the plane",
        JointKind::Ball => "Ball: coincident points",
        JointKind::Angular => "Angular: at an angle about the other mate's axis",
    }
}

/// One mate of something placed: a reference on what is in the assembly
/// already, one on what is placed, which way each looks, and the
/// constraint between them (a joint of a kind). It holds once both
/// references are picked.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mating {
    /// The reference on what is in the assembly already.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onto: Option<Anchor>,
    /// The reference on what is placed, told from inside it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub with: Option<Anchor>,
    /// The constraint between the two: how what is placed may move.
    pub kind: JointKind,
    /// Whether the reference on what is there is turned over: its z the
    /// other way.
    #[serde(skip_serializing_if = "is_false")]
    pub flip_onto: bool,
    /// Whether the reference on what is placed is turned over: its z
    /// the other way (two faces that lie against each other have one of
    /// them turned over).
    #[serde(skip_serializing_if = "is_false")]
    pub flip_with: bool,
    /// How far off the reference on what is there it is held: along
    /// that reference's own x and y (in its plane, for a face) and z
    /// (its normal), after the mate lines the two up.
    #[serde(skip_serializing_if = "is_zero")]
    pub offset: [f64; 3],
    /// How it is turned from there, in degrees: fastened, about that
    /// reference's own x, y and z (as a pose's angles); of an angular
    /// mate the last, about the axis it turns by.
    #[serde(skip_serializing_if = "is_zero")]
    pub turn: [f64; 3],
    /// The least and greatest angle around the mate's axis, in degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<[f64; 2]>,
    /// The least and greatest distance along the mate's axis.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance: Option<[f64; 2]>,
}

/// Half a turn about x: a frame turned over, its z the other way.
fn turned_over(frame: Pose) -> Pose {
    frame * Pose::from_rotation(rotation_x(std::f64::consts::PI))
}

impl Mating {
    /// A mate of `kind`, `onto` a reference of what is there `with` one
    /// of what is placed.
    pub fn new(kind: JointKind, onto: Anchor, with: Anchor) -> Mating {
        Mating {
            onto: Some(onto),
            with: Some(with),
            kind,
            ..Mating::default()
        }
    }

    /// Its two references, once both are picked.
    pub fn pair(&self) -> Option<(&Anchor, &Anchor)> {
        self.onto.as_ref().zip(self.with.as_ref())
    }

    /// Where it holds what is placed, off the reference on what is there
    /// (in that one's frame): the offset and, fastened, how it is turned.
    pub fn off(&self) -> Pose {
        let moved = Pose::from_translation(glam::DVec3::from_array(self.offset));
        match self.kind {
            JointKind::Fastened => moved.with_euler_degrees(self.turn),
            _ => moved,
        }
    }

    /// Where it holds the reference of what is placed, given the frame
    /// `frame` of the one on what is there: that frame moved by the
    /// offset, and turned over if that is asked for.
    pub fn onto_frame(&self, frame: Pose) -> Pose {
        let moved = frame * self.off();
        if self.flip_onto {
            turned_over(moved)
        } else {
            moved
        }
    }

    /// The frame `frame` of the reference on what is placed, turned
    /// over if that is asked for.
    pub fn with_frame(&self, frame: Pose) -> Pose {
        if self.flip_with {
            turned_over(frame)
        } else {
            frame
        }
    }

    /// The limits, as a joint has them.
    pub fn limits(&self) -> Limits {
        self.joint_args().limits()
    }

    /// The same as the arguments of a joint (for the fields of what it
    /// lets go).
    fn joint_args(&self) -> MateArgs {
        MateArgs {
            kind: self.kind,
            a: self.onto.clone(),
            b: self.with.clone(),
            flip: self.flip_with,
            angle: self.angle,
            distance: self.distance,
        }
    }

    /// Its references' kinds, once both are picked.
    fn stands(&self) -> Option<(Stands, Stands)> {
        let (onto, with) = self.pair()?;
        Some((Stands::of(onto), Stands::of(with)))
    }

    /// The constraints that fit its two references, in the order they
    /// are offered: none until both are picked. (An angle is about
    /// another mate's axis: it is offered beside one.)
    pub fn fitting(&self) -> Vec<JointKind> {
        let Some((onto, with)) = self.stands() else {
            return Vec::new();
        };
        // (A point is held as a ball whatever it meets.)
        let point = onto == Stands::Point || with == Stands::Point;
        JointKind::ALL
            .into_iter()
            .filter(|kind| {
                (onto.takes(*kind) && with.takes(*kind)) || (point && *kind == JointKind::Ball)
            })
            .collect()
    }

    /// The constraint its two references are most likely picked for:
    /// two axes (or rims) turn in each other, anything else is fastened.
    fn likely(&self) -> JointKind {
        let axis = |a: &Option<Anchor>| {
            matches!(
                a.as_ref().map(Stands::of),
                Some(Stands::Axis | Stands::Round)
            )
        };
        if axis(&self.onto) && axis(&self.with) {
            JointKind::Revolute
        } else {
            JointKind::Fastened
        }
    }

    /// The same after a reference was picked (both were there `before`,
    /// or not): a pair that is just complete gets its constraint — that
    /// of `seat`, if it is the seat it started from, or the likely one —
    /// and a constraint that no longer fits the pair becomes one that
    /// does.
    fn settled(mut self, before: bool, seat: Option<&Mating>) -> Mating {
        let mut fitting = self.fitting();
        if fitting.is_empty() {
            return self;
        }
        // (An angle set stays one, on whatever has a direction.)
        if self.kind == JointKind::Angular
            && self
                .stands()
                .is_some_and(|(a, b)| a.takes(self.kind) && b.takes(self.kind))
        {
            fitting.push(self.kind);
        }
        let seated = seat.filter(|s| s.with.is_some() && s.with == self.with);
        let mut prefer = None;
        if !before {
            if let Some(seat) = seated {
                // A seat says how it sits.
                self.flip_with = seat.flip_with;
                prefer = Some(seat.kind);
            } else {
                // Two faces just paired lie against each other, as parts
                // that are put together do: each looks at the other.
                let plane = |a: &Option<Anchor>| {
                    matches!(
                        a.as_ref().map(Stands::of),
                        Some(Stands::Plane | Stands::Round)
                    )
                };
                if plane(&self.onto) && plane(&self.with) {
                    self.flip_with = true;
                }
            }
        }
        if !before || !fitting.contains(&self.kind) {
            let likely = prefer.unwrap_or_else(|| self.likely());
            self.kind = if fitting.contains(&likely) {
                likely
            } else {
                fitting[0]
            };
        }
        self
    }
}

/// How what a step places is held: fixed where it is put or not, and
/// by its mates; and how it goes in.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hold {
    /// Whether it stays where it is put (its pose, in the part's
    /// cache): drags move what is joined to it, never it, and its own
    /// mates are kept but hold nothing while it is.
    #[serde(skip_serializing_if = "is_false")]
    pub fixed: bool,
    /// Its mates, each a pair of references and the constraint between
    /// them; one that lacks a reference holds nothing yet.
    pub mates: Vec<Mating>,
    /// How it goes in: along its first mate's axis, a direction or a
    /// path.
    #[serde(skip_serializing_if = "GoesIn::is_auto")]
    pub goes_in: GoesIn,
    /// What it goes in along: the reference whose z is the direction
    /// (from where it points), or the edge or the sketch's curve that is
    /// the path (followed to its end nearest the part). Picked on what
    /// is there already.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub along: Option<Anchor>,
    /// Whether it comes from the other side: of `along`'s direction, or
    /// of its first mate's axis.
    #[serde(skip_serializing_if = "is_false")]
    pub flip_along: bool,
    /// Whether it gives way as it goes in: an O-ring stretched over a
    /// rim, a spring ring squeezed into a bore (see
    /// [`workpiece_core::world::Assembling::stretch`]).
    #[serde(skip_serializing_if = "is_false")]
    pub stretch: bool,
    /// The way it goes in, typed: points in its own frame, each how far
    /// from its place it is there, from the first to the last before its
    /// place. The first is taken on out the way it points until the part
    /// is clear of the assembly: one point is a direction (`[0, 0, 1]`:
    /// in along its own z, from its +z side). Said, it is the way, unless
    /// a direction or a path is picked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub approach: Vec<workpiece_core::math::Point3>,
    /// From where its step is shown in assembly instructions.
    #[serde(skip_serializing_if = "ShownFrom::is_auto")]
    pub view: ShownFrom,
    /// What is said of how it is put in, under its step's caption in
    /// assembly instructions (a note a line).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// How what a step places goes in, as assembly instructions show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum GoesIn {
    /// Along the z of its first mate's references, from the side that
    /// goes through less; found, where it has no mate (along its own
    /// axes, then the assembly's).
    #[default]
    Auto,
    /// Along a direction that is picked.
    Direction,
    /// Along a path that is picked: an edge, or a sketch's curve.
    Path,
}

impl GoesIn {
    fn is_auto(&self) -> bool {
        *self == GoesIn::Auto
    }
}

impl workpiece_core::Choices for GoesIn {
    const ALL: &'static [Self] = &[GoesIn::Auto, GoesIn::Direction, GoesIn::Path];

    fn label(self) -> &'static str {
        match self {
            GoesIn::Auto => "Auto",
            GoesIn::Direction => "Direction",
            GoesIn::Path => "Path",
        }
    }

    fn icon(self) -> Option<&'static str> {
        Some(match self {
            GoesIn::Auto => "goes-in-auto",
            GoesIn::Direction => "goes-in-direction",
            GoesIn::Path => "goes-in-path",
        })
    }
}

impl Hold {
    /// Something that stays where it is put.
    pub fn fixed() -> Hold {
        Hold {
            fixed: true,
            mates: Vec::new(),
            ..Hold::default()
        }
    }

    /// Something that is dragged anywhere, with one mate to pick: what a
    /// step that places something starts as.
    pub fn to_pick() -> Hold {
        Hold {
            fixed: false,
            mates: vec![Mating::default()],
            ..Hold::default()
        }
    }

    /// Something one mate of `kind` holds, `onto` a reference of what is
    /// there `with` one of its own.
    pub fn joint(kind: JointKind, onto: Anchor, with: Anchor) -> Hold {
        Hold {
            fixed: false,
            mates: vec![Mating::new(kind, onto, with)],
            ..Hold::default()
        }
    }

    /// Whether a mate with both its references holds it (it is not
    /// fixed).
    pub fn mated(&self) -> bool {
        !self.fixed && self.mates.iter().any(|m| m.pair().is_some())
    }

    /// What a step that places something says of how it is held, after
    /// its name.
    pub fn said(&self) -> String {
        if self.fixed {
            return ", fixed".to_owned();
        }
        let made: Vec<&Mating> = self.mates.iter().filter(|m| m.pair().is_some()).collect();
        match made[..] {
            [] => String::new(),
            [one] => format!(", {} joint", one.kind.label().to_lowercase()),
            _ => format!(", {} mates", made.len()),
        }
    }
}

/// The name of the joint the mate `k` (from 0) of what the step `id`
/// places makes: the step's own for the first, then `id/2`, `id/3`.
pub fn joint_name(id: &str, k: usize) -> String {
    match k {
        0 => id.to_owned(),
        _ => format!("{id}/{}", k + 1),
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Whether an offset is none.
fn is_zero(offset: &[f64; 3]) -> bool {
    offset.iter().all(|x| *x == 0.0)
}

/// Puts `world` into `made` as the instance `id` — where the part's
/// cache has it — held as `hold` says: fixed, or with a joint for each
/// of its mates that has both its references (the first on
/// what is there already, the second on what is placed, told from
/// inside it).
pub fn place(
    made: &mut Made<'_>,
    builder: &dyn Builder,
    id: &str,
    world: Arc<World>,
    hold: &Hold,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        !builder.peek().instances.contains_key(id),
        "instance {id:?} exists"
    );
    let pose = crate::assembly::placed(builder.cache(), id);
    made.joints
        .extend(joints(id, &world, hold, &|name| builder.with_placed(name))?);
    let way = goes_in(builder, &world, hold)?;
    // Where the part's cache has it; its joints may still move it,
    // after the last step.
    made.instances.push((
        id.to_owned(),
        Some(Instance {
            pose,
            world,
            fixed: hold.fixed,
            assembling: Assembling {
                way,
                stretch: hold.stretch,
                view: hold.view.clone(),
                text: hold.text.clone(),
            },
        }),
    ));
    Ok(())
}

/// The joints that hold what the step `id` places (`placed`, the part
/// itself) as `hold` says: one for each of its mates that has both its
/// references. `there` is the assembly, to look up the placed part of a
/// name in. Fixed, it stays where it is put: its mates hold nothing.
pub fn joints<'w>(
    id: &str,
    placed: &World,
    hold: &Hold,
    there: &dyn Fn(Option<&str>) -> &'w World,
) -> anyhow::Result<Vec<Joint>> {
    let mates = if hold.fixed { &[][..] } else { &hold.mates[..] };
    let mut out = Vec::new();
    for (k, mate) in mates.iter().enumerate() {
        let Some((onto, own)) = mate.pair() else {
            continue;
        };
        anyhow::ensure!(
            onto.instance.first().map(String::as_str) != Some(id),
            "mate {} of {id} connects it to itself",
            k + 1
        );
        let mut a = onto.connector(there(onto.instance.first().map(String::as_str)))?;
        a.frame = mate.onto_frame(a.frame);
        let kind = match mate.kind {
            // (Where along the axis it sits is another mate's to say.)
            JointKind::Revolute if hold.seated_by(k, placed).is_some() => JointKind::Cylindrical,
            kind => kind,
        };
        let frame = match kind {
            JointKind::Angular => hold.angled(k, placed)?,
            _ => mate.with_frame(own.frame_in(placed)?),
        };
        out.push(Joint {
            name: joint_name(id, k),
            kind,
            a,
            b: Connector {
                instance: Some(id.to_owned()),
                frame,
            },
            limits: mate.limits(),
        });
    }
    Ok(out)
}

/// Where the part of the step `id` would lie in `world`, where it is
/// placed already, held as `hold` says instead; `None` where that cannot
/// hold.
pub fn tried(id: &str, hold: &Hold, world: &World) -> Option<Pose> {
    let placed = world.instances.get(id)?;
    let mut try_in = World {
        instances: world.instances.clone(),
        couplings: world.couplings.clone(),
        ..World::new()
    };
    let own: Vec<String> = (0..ENOUGH.max(hold.mates.len()))
        .map(|k| joint_name(id, k))
        .collect();
    try_in.joints.extend(
        world
            .joints
            .iter()
            .filter(|j| !own.contains(&j.name))
            .cloned(),
    );
    try_in
        .joints
        .extend(joints(id, &placed.world, hold, &|_| world).ok()?);
    let solved = crate::assembly::solve(&try_in, None);
    if !solved.converged {
        return None;
    }
    Some(solved.poses.get(id).copied().unwrap_or(placed.pose))
}

/// How far off along each other two directions still count as one.
const ALONG: f64 = 1.0 - 1e-6;

/// How many mates hold a part wholly: more are not asked for.
const ENOUGH: usize = 3;

impl Hold {
    /// The other mates than `k` that have both their references.
    fn others(&self, k: usize) -> impl Iterator<Item = (usize, &Mating)> {
        self.mates
            .iter()
            .enumerate()
            .filter(move |(i, m)| *i != k && m.pair().is_some())
    }

    /// The mate whose axis the mate `k` sets an angle about: one that
    /// lets the part turn, before one that lies on a plane.
    fn axis_mate(&self, k: usize) -> Option<(usize, &Mating)> {
        use JointKind::{Angular, Ball, Cylindrical, Revolute};
        self.others(k)
            .filter(|(_, m)| !matches!(m.kind, Angular | Ball))
            .min_by_key(|(i, m)| (!matches!(m.kind, Revolute | Cylindrical), *i))
    }

    /// The planar mate that says where along the axis of the revolute
    /// mate `k` the part (`placed`) sits, if one does: the two together
    /// are one revolute mate, and the offset is the planar one's.
    fn seated_by(&self, k: usize, placed: &World) -> Option<usize> {
        let z = |m: &Mating| Some(m.with.as_ref()?.frame_in(placed).ok()?.axis(Axis::Z));
        let axis = z(self.mates.get(k)?)?;
        self.others(k)
            .filter(|(_, m)| m.kind == JointKind::Planar)
            .find(|(_, m)| z(m).is_some_and(|z| z.dot(axis).abs() >= ALONG))
            .map(|(i, _)| i)
    }

    /// Whether a planar mate says how far along its axis the mate `k` is.
    fn beside_plane(&self, k: usize) -> bool {
        self.others(k).any(|(_, m)| m.kind == JointKind::Planar)
    }

    /// The frame on what is placed (`placed`) that the angular mate `k`
    /// holds: on the axis of the mate it turns about, z along it, x where
    /// what the mate is on there is to look — its own direction, less the
    /// angle.
    fn angled(&self, k: usize, placed: &World) -> anyhow::Result<Pose> {
        use anyhow::Context;
        let mate = &self.mates[k];
        let own = mate.with.as_ref().context("no reference")?;
        let (_, about) = self.axis_mate(k).with_context(|| {
            format!(
                "mate {} sets an angle about the axis of another mate, and there is none: \
                 add one that lets the part turn",
                k + 1
            )
        })?;
        let with = about.with.as_ref().context("no reference")?;
        let axis = about.with_frame(with.frame_in(placed)?);
        let z = axis.axis(Axis::Z);
        let looks = mate.with_frame(own.frame_in(placed)?).axis(Axis::Z);
        let across = looks.reject_from_normalized(z);
        anyhow::ensure!(
            across.length() > 1e-3,
            "mate {} sets an angle, but what it is on looks along the axis it turns about: \
             pick a face or an edge that looks across it",
            k + 1
        );
        let x = workpiece_core::math::rotation(z, -mate.turn[2].to_radians()) * across.normalize();
        Ok(Pose::from_axes(axis.translation(), x, z.cross(x)))
    }

    /// The same after `picked` was picked for the mate `k` (one more, if
    /// there is none yet) of what the step `step` places: for its
    /// reference on what is there (`onto`) or on what is placed. The
    /// mates arrange themselves as the pair is completed: see
    /// [`arranged`](Self::arranged). `seat` is the mate a standard part
    /// starts with.
    #[must_use]
    pub fn with_pick(
        &self,
        k: usize,
        onto: bool,
        picked: &Picked,
        step: &str,
        seat: Option<&Mating>,
    ) -> Hold {
        let mut hold = self.clone();
        let Some(anchor) = Anchor::picked(picked) else {
            return hold;
        };
        if hold.mates.len() <= k {
            hold.mates.push(Mating::default());
        }
        let k = k.min(hold.mates.len() - 1);
        let mate = &mut hold.mates[k];
        let before = mate.pair().is_some();
        if onto {
            mate.onto = Some(anchor);
        } else {
            mate.with = Some(anchor.inside());
        }
        *mate = std::mem::take(mate).settled(before, seat);
        if !before && mate.pair().is_some() && hold.others(k).next().is_some() {
            hold.arranged(k, &picked.root, step);
        }
        hold
    }

    /// The mates once the pair of `k` is complete beside others, each
    /// holding what the ones before leave free, as `step`'s part lies in
    /// `root`:
    ///
    /// - A first mate that fastened the part by two faces lies on their
    ///   plane from now on (planar), its offset off that plane kept. So
    ///   does each after it: three of them hold the part.
    /// - A first mate on an axis stays as it is, turning about it. A face
    ///   across the axis then says where along it the part sits (planar);
    ///   one along it how the part is turned (angular).
    /// - Another axis is concentric (cylindrical), a point a ball.
    ///
    /// The part's side is turned over or not as it lies nearest.
    fn arranged(&mut self, k: usize, root: &World, step: &str) {
        use JointKind::{Angular, Ball, Cylindrical, Fastened, Planar, Revolute, Slider};
        let Some(placed) = root.instances.get(step) else {
            return;
        };
        for (i, mate) in self.mates.iter_mut().enumerate() {
            if i != k && mate.kind == Fastened && mate.pair().is_some() {
                let fits = mate.fitting();
                mate.kind = [Planar, Ball, Revolute]
                    .into_iter()
                    .find(|kind| fits.contains(kind))
                    .unwrap_or(Fastened);
            }
        }
        let Some((onto, with)) = self.mates[k].stands() else {
            return;
        };
        let own = |m: &Mating| Some(m.with.as_ref()?.frame_in(&placed.world).ok()?.axis(Axis::Z));
        let turning = self
            .others(k)
            .find(|(_, m)| matches!(m.kind, Revolute | Cylindrical));
        let along = match (own(&self.mates[k]), turning.and_then(|(_, m)| own(m))) {
            (Some(a), Some(b)) => a.dot(b).abs() >= ALONG,
            _ => false,
        };
        let round = |s: Stands| matches!(s, Stands::Axis | Stands::Round);
        let flat = |s: Stands| !matches!(s, Stands::Axis | Stands::Point);
        let kind = if onto == Stands::Point || with == Stands::Point {
            Ball
        } else if round(onto) && round(with) {
            Cylindrical
        } else if flat(onto) && flat(with) && (turning.is_none() || along) {
            Planar
        } else {
            Angular
        };
        // (Two axes that cross hold it along each other: neither says
        // more than its axis.)
        if let (Cylindrical, false, Some((i, _))) = (kind, along, turning)
            && self.mates[i].kind == Revolute
        {
            self.mates[i].kind = Cylindrical;
        }
        let mate = &mut self.mates[k];
        if mate.kind != Slider {
            mate.kind = kind;
        }
        if let (Some(onto), Some(with)) = (&mate.onto, &mate.with)
            && let (Ok(onto), Ok(with)) = (onto.frame_in(root), with.frame_in(&placed.world))
        {
            let to = onto.axis(Axis::Z) * if mate.flip_onto { -1.0 } else { 1.0 };
            let now = to.dot((placed.pose * with).axis(Axis::Z));
            mate.flip_with = if now.abs() > 0.05 {
                now < 0.0
            } else {
                kind == Planar
            };
        }
    }

    /// The same with a reference of the mate `k` turned over: the one on
    /// what is there (`onto`, in `world`) or the one on what is placed.
    ///
    /// The part turns over with it, and what else it is held by has to go
    /// along: a face across an axis with the axis, and of three planes
    /// that hold it another (turning over just one would mirror it). The
    /// fewest that will do are turned over too, the last first.
    #[must_use]
    pub fn turned_over(&self, k: usize, onto: bool, world: &World) -> Hold {
        let mut hold = self.clone();
        let mate = &mut hold.mates[k];
        if onto {
            mate.flip_onto = !mate.flip_onto;
        } else {
            mate.flip_with = !mate.flip_with;
        }
        // The mates that say which way the part faces, each with the way
        // it does. (They agree now: so what is on the part lies to each
        // other as these do.)
        let facing: Vec<(usize, glam::DVec3)> = self
            .mates
            .iter()
            .enumerate()
            .filter(|(_, m)| !matches!(m.kind, JointKind::Ball | JointKind::Angular))
            .filter(|(_, m)| m.with.is_some())
            .filter_map(|(i, m)| {
                let frame = m.onto.as_ref()?.frame_in(world).ok()?;
                Some((i, frame.axis(Axis::Z)))
            })
            .collect();
        let Some(this) = facing.iter().position(|(i, _)| *i == k) else {
            return hold;
        };
        // (More than hold it by hand are not tried.)
        if facing.len() > 8 {
            return hold;
        }
        let over = |set: u32, i: usize| set >> i & 1 == 1;
        let agrees = |set: u32| {
            let n = facing.len();
            (0..n).all(|i| {
                (0..i).all(|j| {
                    let (a, b) = (facing[i].1, facing[j].1);
                    (a.dot(b).abs() < 1e-6 || over(set, i) == over(set, j))
                        && (0..j).all(|l| {
                            a.cross(b).dot(facing[l].1).abs() < 1e-6
                                || !(over(set, i) ^ over(set, j) ^ over(set, l))
                        })
                })
            })
        };
        let along = (0..1u32 << facing.len())
            .filter(|&set| over(set, this) && agrees(set))
            .min_by_key(|&set| (set.count_ones(), std::cmp::Reverse(set)));
        for (at, (i, _)) in facing.iter().enumerate() {
            if at != this && along.is_some_and(|set| over(set, at)) {
                let mate = &mut hold.mates[*i];
                mate.flip_with = !mate.flip_with;
            }
        }
        hold
    }

    /// The same without the mate `k`: what it held is free again; and one
    /// left alone holds as it did before there was another (fastened, of
    /// one that lies on a plane).
    #[must_use]
    pub fn without(&self, k: usize) -> Hold {
        let mut hold = self.clone();
        hold.mates.remove(k);
        let mut left = hold.mates.iter_mut().filter(|m| m.pair().is_some());
        if let (Some(one), None) = (left.next(), left.next()) {
            match one.kind {
                JointKind::Planar => one.kind = JointKind::Fastened,
                JointKind::Angular => one.kind = one.likely(),
                _ => {}
            }
        }
        hold
    }

    /// Whether another mate is asked for: a click in the view starts it.
    fn wants_more(&self) -> bool {
        !self.fixed
            && self.mates.len() < ENOUGH
            && !self.mates.is_empty()
            && self.mates.iter().all(|m| m.pair().is_some())
    }
}

/// What the mates of `hold` are set by in the view, each where it holds
/// the part to what is in `world`: fastened by a gizmo, that moves and
/// turns the part off its reference; on a plane, or turning about an axis,
/// by an arrow along it; at an angle by a ring about the axis.
fn mate_handles(hold: &Hold, world: &World) -> BTreeMap<String, Handle<Hold>> {
    let mut out = BTreeMap::new();
    if hold.fixed {
        return out;
    }
    for (k, mate) in hold.mates.iter().enumerate() {
        let Some((onto, _)) = mate.pair() else {
            continue;
        };
        let Ok(frame) = onto.frame_in(world) else {
            continue;
        };
        let set = {
            let hold = hold.clone();
            move |change: &dyn Fn(&mut Mating)| {
                let mut hold = hold.clone();
                change(&mut hold.mates[k]);
                hold
            }
        };
        let along = |set: &dyn Fn() -> Box<dyn Fn(f64) -> Hold>| {
            let [x, y, z] = mate.offset;
            let from = frame.transform_point(glam::DVec3::new(x, y, 0.0));
            LinearHandle::new(from, frame.axis(Axis::Z), z, set()).map(Handle::from)
        };
        let arrow = || -> Box<dyn Fn(f64) -> Hold> {
            let set = set.clone();
            Box::new(move |z| set(&|mate| mate.offset[2] = z))
        };
        let handle = match mate.kind {
            JointKind::Fastened => {
                let set = set.clone();
                let back = frame.inverse();
                Some(Handle::from(Gizmo::new(
                    frame * mate.off(),
                    GIZMO_SIZE,
                    move |to| {
                        let off = back * to;
                        set(&|mate| {
                            mate.offset = off.translation().to_array().map(tidy);
                            mate.turn = off.euler_degrees().map(tidy);
                        })
                    },
                )))
            }
            JointKind::Planar => along(&arrow),
            JointKind::Revolute if !hold.beside_plane(k) => along(&arrow),
            JointKind::Angular => hold.axis_mate(k).and_then(|(_, about)| {
                let axis = about.onto_frame(about.onto.as_ref()?.frame_in(world).ok()?);
                let looks = frame.axis(Axis::Z) * if mate.flip_onto { -1.0 } else { 1.0 };
                let set = set.clone();
                let turn = move |a: f64| set(&|mate| mate.turn = [0.0, 0.0, tidy(a)]);
                AngularHandle::new(
                    axis.translation(),
                    axis.axis(Axis::Z),
                    looks,
                    mate.turn[2],
                    turn,
                )
                .map(Handle::from)
            }),
            _ => None,
        };
        if let Some(handle) = handle {
            out.insert(format!("mate{}", k + 1), handle);
        }
    }
    out
}

/// A dragged number without what rounding left on it.
fn tidy(x: f64) -> f64 {
    let y = (x * 1e9).round() / 1e9;
    if y == 0.0 { 0.0 } else { y }
}

/// The way what is placed (`world`, the part itself) goes in, as `hold`
/// says, in `builder`'s world: along a picked direction or path; else
/// the way typed; else along the z of its first mate's reference on it
/// (from either side, the side it is turned to first); else found.
pub fn goes_in(builder: &dyn Builder, world: &World, hold: &Hold) -> anyhow::Result<Approach> {
    use anyhow::Context;
    let there = builder.peek();
    let sign = if hold.flip_along { -1.0 } else { 1.0 };
    match (hold.goes_in, &hold.along) {
        (GoesIn::Direction, Some(along)) => {
            let frame = along
                .frame_in(there)
                .context("the direction it goes in along")?;
            let z = frame.transform_vector(workpiece_core::math::Point3::Z);
            return Ok(Approach::Toward(z * sign));
        }
        (GoesIn::Path, Some(along)) => {
            // (Followed to its end nearest the part: see `Approach::Path`.)
            let points = path_of(there, along).context("the path it goes in along")?;
            anyhow::ensure!(points.len() >= 2, "the path it goes in along has no length");
            return Ok(Approach::Path(points));
        }
        _ => {}
    }
    if !hold.approach.is_empty() {
        return Ok(Approach::Own {
            points: hold.approach.clone(),
            either: false,
        });
    }
    let first = hold
        .mates
        .iter()
        .filter(|_| !hold.fixed)
        .find(|m| m.pair().is_some());
    Ok(match first.and_then(|m| Some((m, m.pair()?.1))) {
        Some((mate, own)) => {
            let frame = mate.with_frame(own.frame_in(world)?);
            let z = frame.transform_vector(workpiece_core::math::Point3::Z);
            Approach::Own {
                points: vec![z * sign],
                either: true,
            }
        }
        None => Approach::Found,
    })
}

/// The points along what `along` is on in `world` (in its frame): an
/// edge, or a sketch's curve; its pieces end to end.
fn path_of(world: &World, along: &Anchor) -> anyhow::Result<Vec<workpiece_core::math::Point3>> {
    use workpiece_core::math::Point3;
    use workpiece_core::world::topo::EdgeId;
    let mut within = world;
    let mut pose = Pose::IDENTITY;
    for name in &along.instance {
        let placed = within
            .instances
            .get(name)
            .ok_or_else(|| anyhow::anyhow!("no placed part {name}"))?;
        pose = pose * placed.pose;
        within = &placed.world;
    }
    let pieces: Vec<Vec<Point3>> = match &along.source {
        workpiece_core::Source::Profile(name) => {
            workpiece_shape::outline::curve_pieces(within, &[name.as_str()])?
                .iter()
                .map(|(curve, t0, t1)| curve.polyline(*t0, *t1))
                .collect()
        }
        source => {
            let topo = &within.topo;
            let edge = topo
                .resolve::<EdgeId>(source.name())
                .and_then(|e| topo.edge(e))
                .ok_or_else(|| anyhow::anyhow!("{} is no edge or curve", source.name()))?;
            let curve = topo
                .curve(edge.curve)
                .ok_or_else(|| anyhow::anyhow!("{} has no curve", source.name()))?;
            vec![curve.polyline(edge.t0, edge.t1)]
        }
    };
    // (Pieces joined end to end, each turned to follow the last.)
    let mut points: Vec<Point3> = Vec::new();
    for mut piece in pieces {
        if let (Some(last), Some(first), Some(end)) = (points.last(), piece.first(), piece.last())
            && last.distance(*end) < last.distance(*first)
        {
            piece.reverse();
        }
        points.extend(piece);
    }
    points.dedup_by(|a, b| a.distance(*b) < 1e-9);
    Ok(points
        .into_iter()
        .map(|p| pose.transform_point(p))
        .collect())
}

/// The fields that say how what the step `step` places is held: the
/// choice of the two ways — by its mates, or fixed where it is put —
/// and, held by its mates, those as a table: a row for each, its
/// reference on what is there already and its reference on what is
/// placed (each with the button that turns it over), the constraint
/// between the two (of those that fit the pair) and the button that
/// takes it away; what it lets go and how far off it is held under the
/// row, opened. While the mates leave something free, the next is asked
/// for: a click in the view starts it. Fixed, where it is is
/// [`placement`]'s (the mates stay, holding nothing, to come back when
/// it is held by them again). `seat` is the mate a standard part starts
/// with: its constraint and which way it looks once what it goes onto
/// is picked.
pub fn hold_fields(
    hold: &Hold,
    step: &str,
    seat: Option<&Mating>,
    world: &World,
) -> Vec<Widget<Hold>> {
    let mut fields: Vec<Widget<Hold>> = vec![
        // (Its group says what it is: the choice says no more.)
        Choice::new(
            "",
            vec!["By its mates".to_owned(), "Fixed".to_owned()],
            usize::from(hold.fixed),
            {
                let hold = hold.clone();
                move |i| Hold {
                    fixed: i == 1,
                    ..hold.clone()
                }
            },
        )
        .with_icons(vec![Some("constraint-free"), Some("constraint-fixed")])
        .into(),
    ];
    if hold.fixed {
        return fields;
    }
    let columns = ["Onto", "With", "Joint", ""].map(str::to_owned).to_vec();
    let mut table = Table::new(columns).showing(4);
    for (k, mate) in hold.mates.iter().enumerate() {
        let with_mate = {
            let hold = hold.clone();
            move |mate: Mating| {
                let mut hold = hold.clone();
                hold.mates[k] = mate;
                hold
            }
        };
        let mut cells = pair_fields(hold, k, step, seat.filter(|_| k == 0), world);
        let others = hold.others(k).next().is_some();
        cells.extend(
            mate_fields(mate, others, hold.beside_plane(k))
                .into_iter()
                .map(|field| field.map(with_mate.clone())),
        );
        // (The last mate goes too: what is placed is then dragged
        // anywhere.)
        let remove = {
            let hold = hold.clone();
            move || hold.without(k)
        };
        cells.insert(
            3,
            ToolButton::new(
                "mate-remove",
                "Remove this mate",
                Hotkey::shift('X'),
                remove,
            )
            .with_hint("Take this mate away: what it held is free again")
            .into(),
        );
        table = table.row(cells, None);
    }
    fields.push(table.into());
    // The first of the next pair, on either part: which of the two it is
    // says what was picked.
    if hold.wants_more() || hold.mates.is_empty() {
        let k = hold.mates.len();
        let (now, of, seat) = (
            hold.clone(),
            step.to_owned(),
            seat.filter(|_| k == 0).cloned(),
        );
        let label = if k == 0 { "Mate" } else { "Next mate" };
        fields.push(
            ConnectorInput::new(label, None, move |picked: Picked| {
                let onto = picked.instance.first() != Some(&of);
                now.with_pick(k, onto, &picked, &of, seat.as_ref())
            })
            .of_pair(k)
            .into(),
        );
        if k > 0 {
            fields.push(Label::new("", free_said(hold), Mood::Plain).into());
        }
    }
    if !hold.mated() {
        fields.push(
            Label::new(
                "",
                "Drag it where it goes, or join it: point at a vertex, an edge or a face, \
                 first of what it goes onto, then of the part itself.",
                Mood::Plain,
            )
            .into(),
        );
    }
    fields
}

/// The dialog of a step that places a part, after what part it is: how
/// it is held (`pose`: where it is, fixed), how it goes in, and how its
/// step is shown in assembly instructions — each a group of its own, as
/// in every step that places a part. `with` makes a message of the hold
/// changed; `preview` plays its going in.
pub fn placing_groups<M: 'static>(
    hold: &Hold,
    context: &workpiece_core::EditContext<'_>,
    seat: Option<&Mating>,
    pose: Option<Widget<M>>,
    with: impl Fn(Hold) -> M + Clone + 'static,
    preview: impl Fn() -> M + 'static,
) -> Vec<Widget<M>> {
    use workpiece_core::widgets::Group;
    let mapped = |fields: Vec<Widget<Hold>>| -> Vec<Widget<M>> {
        fields
            .into_iter()
            .map(|field| field.map(with.clone()))
            .collect()
    };
    let mut held = mapped(hold_fields(hold, context.step, seat, context.world));
    held.extend(pose);
    let mut shown = mapped(shown_fields(hold, context));
    shown.push(
        ToolButton::new(
            "preview-assembly",
            "Preview assembly",
            Hotkey::shift('P'),
            preview,
        )
        .with_hint("Play how it goes in: along its way, stretched where it gives way, then let go")
        .into(),
    );
    vec![
        Group::new("Held", held).into(),
        Group::new("Goes in", mapped(goes_in_fields(hold, context.step))).into(),
        Group::new("Instructions", shown).into(),
    ]
}

/// The fields that say how the step is shown in assembly instructions:
/// from where (the step before's view, where it shows best, a named view
/// of the part, or the 3D view taken as it was), and what is said of how
/// it is done.
pub fn shown_fields(hold: &Hold, context: &workpiece_core::EditContext<'_>) -> Vec<Widget<Hold>> {
    use workpiece_core::widgets::TextInput;
    let named: Vec<String> = context.world.views.keys().cloned().collect();
    let mut options = vec!["Previous".to_owned(), "Auto".to_owned()];
    options.extend(named.iter().cloned());
    // (A view named once and gone since still shows.)
    if let ShownFrom::Named(name) = &hold.view
        && !named.contains(name)
    {
        options.push(name.clone());
    }
    options.push("Taken".to_owned());
    let taken = options.len() - 1;
    let selected = match &hold.view {
        ShownFrom::Previous => 0,
        ShownFrom::Auto => 1,
        ShownFrom::Named(name) => options.iter().position(|o| o == name).unwrap_or(1),
        ShownFrom::Taken(_) => taken,
    };
    let camera = context.parts.camera();
    let take = {
        let (hold, camera) = (hold.clone(), camera.clone());
        // The 3D view as it is now; else as it was taken before.
        move || {
            let now = camera.as_ref().and_then(|c| c());
            let was = match &hold.view {
                ShownFrom::Taken(view) => Some(*view),
                _ => None,
            };
            now.or(was).map_or(ShownFrom::Auto, ShownFrom::Taken)
        }
    };
    let choose = {
        let (hold, options, take) = (hold.clone(), options.clone(), take.clone());
        move |i: usize| Hold {
            view: match i {
                0 => ShownFrom::Previous,
                1 => ShownFrom::Auto,
                i if i == taken => match &hold.view {
                    ShownFrom::Taken(view) => ShownFrom::Taken(*view),
                    _ => take(),
                },
                i => ShownFrom::Named(options[i].clone()),
            },
            ..hold.clone()
        }
    };
    let view = Choice::new("View", options, selected, choose)
        .drop_down()
        .into();
    let mut fields: Vec<Widget<Hold>> = vec![match hold.view {
        ShownFrom::Taken(_) => {
            let again = {
                let hold = hold.clone();
                move || Hold {
                    view: take(),
                    ..hold.clone()
                }
            };
            HBox::new(vec![
                view,
                ToolButton::new(
                    "view-take",
                    "Take the view again",
                    Hotkey::shift('V'),
                    again,
                )
                .with_hint("Show the step as the 3D view is now")
                .disabled(camera.is_none().then(|| "There is no 3D view".to_owned()))
                .into(),
            ])
            .into()
        }
        _ => view,
    }];
    let text = {
        let hold = hold.clone();
        move |text: String| Hold {
            text: text.trim_end().to_owned(),
            ..hold.clone()
        }
    };
    fields.push(
        TextInput::new("Text", hold.text.clone(), text)
            .multiline()
            .into(),
    );
    fields
}

/// The fields that say how what the step `step` places goes in: along
/// its first mate's axis, a direction or a path (each picked on what is
/// there, with the button that turns it round), and whether it gives
/// way on it.
pub fn goes_in_fields(hold: &Hold, step: &str) -> Vec<Widget<Hold>> {
    use workpiece_core::Choices;
    let chosen = GoesIn::ALL
        .iter()
        .position(|g| *g == hold.goes_in)
        .unwrap_or(0);
    let with_way = {
        let hold = hold.clone();
        move |i: usize| Hold {
            goes_in: GoesIn::ALL[i],
            // (What a direction was picked on is no path, nor the other
            // way round.)
            along: None,
            flip_along: false,
            ..hold.clone()
        }
    };
    let mut fields: Vec<Widget<Hold>> = vec![
        Choice::new(
            "",
            GoesIn::ALL.iter().map(|g| g.label().to_owned()).collect(),
            chosen,
            with_way,
        )
        .with_icons(GoesIn::ALL.iter().map(|g| g.icon()).collect())
        .into(),
    ];
    let flip = {
        let hold = hold.clone();
        move || Hold {
            flip_along: !hold.flip_along,
            ..hold.clone()
        }
    };
    match hold.goes_in {
        GoesIn::Auto if !hold.approach.is_empty() => {
            let n = hold.approach.len();
            let clear = {
                let hold = hold.clone();
                move || Hold {
                    approach: Vec::new(),
                    ..hold.clone()
                }
            };
            fields.push(
                HBox::new(vec![
                    Label::new(
                        "",
                        match n {
                            1 => "Along a direction typed".to_owned(),
                            n => format!("Along a way of {n} points typed"),
                        },
                        Mood::Plain,
                    )
                    .into(),
                    Button::new("Clear", clear).into(),
                ])
                .into(),
            );
        }
        // (Not mated, its way is looked for: nothing to turn round.)
        GoesIn::Auto if hold.fixed || !hold.mates.iter().any(|m| m.pair().is_some()) => fields
            .push(
                Label::new(
                    "",
                    "Along its own axes, then the assembly's: the first that is clear",
                    Mood::Plain,
                )
                .into(),
            ),
        GoesIn::Auto => fields.push(
            HBox::new(vec![
                Label::new(
                    "",
                    "Along its first mate's axis, from the side that is clear",
                    Mood::Plain,
                )
                .into(),
                ToolButton::new("mate-flip", "Flip", Hotkey::shift('G'), flip)
                    .with_hint("The other side first")
                    .active(hold.flip_along)
                    .into(),
            ])
            .into(),
        ),
        GoesIn::Direction | GoesIn::Path => {
            let path = hold.goes_in == GoesIn::Path;
            let pick = {
                let hold = hold.clone();
                move |picked: Picked| Hold {
                    along: Anchor::picked(&picked).or_else(|| hold.along.clone()),
                    ..hold.clone()
                }
            };
            let said = hold.along.as_ref().map(Anchor::describe);
            let input = ConnectorInput::new("Along", said, pick)
                .within(Scope::Outside(step.to_owned()))
                .into();
            // (A path is followed to its end nearest the part: there is
            // no other way round.)
            fields.push(match path {
                true => input,
                false => HBox::new(vec![
                    input,
                    ToolButton::new("mate-flip", "Flip", Hotkey::shift('G'), flip)
                        .with_hint("From the other side")
                        .active(hold.flip_along)
                        .into(),
                ])
                .into(),
            });
        }
    }
    let stretch = {
        let hold = hold.clone();
        move |on: bool| Hold {
            stretch: on,
            ..hold.clone()
        }
    };
    fields.push(
        Check::new("Stretched on its way", hold.stretch, stretch)
            .with_hint(
                "It gives way as it goes in: an O-ring stretched over a rim, a ring \
                 squeezed into a bore. Shown so, and nothing it goes past is a collision",
            )
            .into(),
    );
    fields
}

/// The fields that say which of the bodies `all` of what the step
/// `step` places come along, `taken` (none named: all of them; `with`
/// makes the step's arguments of that): how many, a button that brings
/// them all again, and a table of them, each with its tick and a
/// button that brings it alone ("solo"; again, and they all come
/// again). A row under the pointer shows its body in the view. The
/// last body that comes along cannot be left out.
pub fn bodies_fields<A: 'static>(
    step: &str,
    all: &[String],
    taken: &[String],
    with: impl Fn(Vec<String>) -> A + Clone + 'static,
) -> Vec<Widget<A>> {
    let now: Vec<String> = match taken.is_empty() {
        true => all.to_vec(),
        false => taken.to_vec(),
    };
    // All of them is none named.
    let named = {
        let all = all.to_vec();
        move |mut these: Vec<String>| {
            these.sort_by_key(|b| all.iter().position(|a| a == b));
            if these.len() == all.len() {
                Vec::new()
            } else {
                these
            }
        }
    };
    let said = match now.len() == all.len() {
        true => format!("all {}", all.len()),
        false => format!("{} of {}", now.len(), all.len()),
    };
    let every = {
        let with = with.clone();
        move || with(Vec::new())
    };
    let mut fields: Vec<Widget<A>> = vec![
        HBox::new(vec![
            Label::new("Bodies", said, Mood::Plain).into(),
            ToolButton::new("body-all", "Show all", Hotkey::shift('A'), every)
                .with_hint("Bring all the part's bodies along")
                .disabled((now.len() == all.len()).then(|| "All of them come along".to_owned()))
                .into(),
        ])
        .into(),
    ];
    let mut table = Table::new(vec!["Body".to_owned(), String::new()]).showing(6);
    for body in all {
        let on = now.contains(body);
        let alone = on && now.len() == 1 && all.len() > 1;
        let tick = {
            let (with, named, now, body) = (with.clone(), named.clone(), now.clone(), body.clone());
            move |tick: bool| {
                let mut these: Vec<String> = now.iter().filter(|b| **b != body).cloned().collect();
                if tick {
                    these.push(body.clone());
                }
                with(named(these))
            }
        };
        let solo = {
            let (with, body) = (with.clone(), body.clone());
            move || match alone {
                true => with(Vec::new()),
                false => with(vec![body.clone()]),
            }
        };
        let check = Check::new(body.clone(), on, tick)
            .with_hint("Whether this body comes along")
            .disabled((on && now.len() == 1).then(|| "One body at least comes along".to_owned()));
        let hint = match alone {
            true => "Bring all the bodies along again",
            false => "Bring this body alone: every other is left out",
        };
        let solo = ToolButton::new("body-solo", "Solo", Hotkey::shift('O'), solo)
            .with_hint(hint)
            .active(alone);
        let pointed = Pointed {
            instance: vec![step.to_owned()],
            source: workpiece_core::Source::Topology(body.clone()),
        };
        table = table.row(vec![check.into(), solo.into()], Some(pointed));
    }
    fields.push(table.into());
    fields
}

/// What another pair would hold of what the mates of `hold` leave free,
/// in words.
fn free_said(hold: &Hold) -> &'static str {
    use JointKind::{Cylindrical, Planar, Revolute};
    let has = |kinds: &[JointKind]| hold.mates.iter().any(|m| kinds.contains(&m.kind));
    if has(&[Revolute, Cylindrical]) {
        if has(&[Planar]) {
            "Drag the arrow for the offset. Click a flat side, on either part, to set how it is \
             turned."
        } else {
            "Drag the arrow to move it along its axis. Click a face, on either part: one across \
             the axis sets the offset, one along it the angle."
        }
    } else if hold.mates.len() == 1 {
        "Drag the gizmo for the offset. Click another face, on either part, to line up two sides: \
         each is then held by its plane."
    } else {
        "Drag the arrows for the offsets. Click a third face, on either part, to hold what is \
         left."
    }
}

/// The two references of the mate `k`, each with the button that turns
/// it over.
fn pair_fields(
    hold: &Hold,
    k: usize,
    step: &str,
    seat: Option<&Mating>,
    world: &World,
) -> Vec<Widget<Hold>> {
    let mate = &hold.mates[k];
    let pick = |onto: bool| {
        let (hold, seat, step) = (hold.clone(), seat.cloned(), step.to_owned());
        move |picked: Picked| hold.with_pick(k, onto, &picked, &step, seat.as_ref())
    };
    let flip = |onto: bool| {
        let turned = hold.turned_over(k, onto, world);
        move || turned.clone()
    };
    let said = |anchor: &Option<Anchor>| anchor.as_ref().map(Anchor::describe);
    vec![
        HBox::new(vec![
            ConnectorInput::new("Onto", said(&mate.onto), pick(true))
                .within(Scope::Outside(step.to_owned()))
                .of_pair(k)
                .into(),
            ToolButton::new("mate-flip", "Flip", Hotkey::shift('F'), flip(true))
                .with_hint("Turn this reference over: its z the other way")
                .active(mate.flip_onto)
                .into(),
        ])
        .into(),
        HBox::new(vec![
            ConnectorInput::new("With", said(&mate.with), pick(false))
                .within(Scope::Inside(step.to_owned()))
                .of_pair(k)
                .into(),
            ToolButton::new("mate-flip", "Flip", Hotkey::key('F'), flip(false))
                .with_hint("Turn the part's reference over: the part the other way round")
                .active(mate.flip_with)
                .into(),
        ])
        .into(),
    ]
}

/// The fields of a mate after its references: the constraint between
/// them; then how far off the first it is, and what the constraint lets
/// go. With `others` beside it, it can set an angle about their axis;
/// `seated` on the plane of one, how far along its axis is that one's.
fn mate_fields(mate: &Mating, others: bool, seated: bool) -> Vec<Widget<Mating>> {
    let mut fields: Vec<Widget<Mating>> = Vec::new();
    // The constraints that fit the pair (every one, while it is not
    // complete; one that is kept and does not fit still shows).
    let mut kinds = mate.fitting();
    if kinds.is_empty() {
        kinds = JointKind::ALL.to_vec();
    }
    if others
        && mate
            .stands()
            .is_some_and(|(a, b)| a.takes(JointKind::Angular) && b.takes(JointKind::Angular))
    {
        kinds.push(JointKind::Angular);
    }
    if !kinds.contains(&mate.kind) {
        kinds.push(mate.kind);
    }
    let chosen = kinds.iter().position(|c| *c == mate.kind).unwrap_or(0);
    let labels = kinds
        .iter()
        .map(|kind| constraint_label(*kind).to_owned())
        .collect();
    let icons = kinds
        .iter()
        .map(|kind| workpiece_core::Choices::icon(*kind))
        .collect();
    let with_kind = {
        let mate = mate.clone();
        move |i: usize| Mating {
            kind: kinds[i],
            ..mate.clone()
        }
    };
    fields.push(
        Choice::new("Constraint", labels, chosen, with_kind)
            .with_icon("joint")
            .with_icons(icons)
            .drop_down()
            .into(),
    );
    // How far off the first reference it is held, in that reference's
    // own frame.
    if mate.onto.is_some() {
        let [u, v, w] = mate.offset;
        let number = |label: &str, value: f64, set: fn(&mut Mating, f64)| -> Widget<Mating> {
            let mate = mate.clone();
            NumericInput::new(label, value, move |x: f64| {
                let mut mate = mate.clone();
                set(&mut mate, x);
                mate
            })
            .into()
        };
        match mate.kind {
            // (Anywhere on the plane is as good.)
            JointKind::Planar => fields.push(number("Offset", w, |m, x| m.offset[2] = x)),
            JointKind::Angular => {
                fields.push(number("Angle (°)", mate.turn[2], |m, x| {
                    m.turn = [0.0, 0.0, x];
                }));
            }
            JointKind::Revolute if seated => fields.push(
                HBox::new(vec![
                    number("Offset x", u, |m, x| m.offset[0] = x),
                    number("y", v, |m, x| m.offset[1] = x),
                ])
                .into(),
            ),
            _ => fields.push(
                HBox::new(vec![
                    number("Offset x", u, |m, x| m.offset[0] = x),
                    number("y", v, |m, x| m.offset[1] = x),
                    number("z (normal)", w, |m, x| m.offset[2] = x),
                ])
                .into(),
            ),
        }
        if mate.kind == JointKind::Fastened {
            let [a, b, c] = mate.turn;
            fields.push(
                HBox::new(vec![
                    number("Turned x (°)", a, |m, x| m.turn[0] = x),
                    number("y (°)", b, |m, x| m.turn[1] = x),
                    number("z (°)", c, |m, x| m.turn[2] = x),
                ])
                .into(),
            );
        }
    }
    // What the constraint lets go (which way the pair faces is the
    // flip buttons').
    for field in crate::mate::motion_fields(&mate.joint_args())
        .into_iter()
        .skip(1)
    {
        let mate = mate.clone();
        fields.push(field.map(move |joint: MateArgs| Mating {
            angle: joint.angle,
            distance: joint.distance,
            ..mate.clone()
        }));
    }
    fields
}

/// How large the gizmo of something placed is, in pixels.
const GIZMO_SIZE: f64 = 90.0;

/// The field of where something placed is, and its gizmo by name.
pub type Placement<M> = (Option<Widget<M>>, BTreeMap<String, Handle<M>>);

/// Where something placed is, while it is fixed: the field of its pose
/// and a gizmo at it in the view, each setting it. Where it is belongs
/// to the part's cache, not to the step's arguments. Held by its mates,
/// what sets how far off and how turned they hold it: a handle in the view
/// for each (`with` makes the step's change of the hold's); as far as they
/// leave it free it is dragged.
pub fn placement<A: 'static, S: 'static>(
    id: &str,
    context: &EditContext<'_>,
    hold: &Hold,
    with: impl Fn(Hold) -> Edit<A, S> + Clone + 'static,
) -> Placement<Edit<A, S>> {
    let mut handles = BTreeMap::new();
    if !hold.fixed {
        handles.extend(
            mate_handles(hold, context.world)
                .into_iter()
                .map(|(name, handle)| (name, handle.map(with.clone()))),
        );
        return (None, handles);
    }
    let with_pose = |pose: Pose| Edit::kept(crate::assembly::kept(&pose));
    // Where it is now: where it was put or dragged.
    let now = crate::assembly::placed(context.cache, id);
    let field = PoseInput::new("Pose", now, with_pose).into();
    handles.insert(
        "pose".to_owned(),
        Gizmo::new(now, GIZMO_SIZE, with_pose).into(),
    );
    (Some(field), handles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use workpiece_core::Source;

    fn anchor(snap: Snap) -> Anchor {
        Anchor {
            instance: Vec::new(),
            source: Source::Datum("d".into()),
            snap,
        }
    }

    #[test]
    fn an_angle_needs_the_axis_of_another_mate() {
        let datum = |instance: &[&str]| {
            Some(Anchor {
                instance: instance.iter().map(|&i| i.to_owned()).collect(),
                source: workpiece_core::Source::Datum(workpiece_core::world::ORIGIN.into()),
                snap: crate::connector::Snap::Datum,
            })
        };
        let hold = Hold {
            mates: vec![Mating {
                onto: datum(&["base"]),
                with: datum(&[]),
                kind: JointKind::Angular,
                ..Mating::default()
            }],
            ..Hold::default()
        };
        let part = std::sync::Arc::new(World::new());
        let mut world = World::new();
        world.instances.insert(
            "base".into(),
            workpiece_core::world::Instance {
                pose: Pose::IDENTITY,
                world: part.clone(),
                fixed: true,
                assembling: Default::default(),
            },
        );
        let said = joints("lid", &part, &hold, &|_| &world).expect_err("no axis");
        assert!(said.to_string().contains("there is none"), "{said}");
        // Beside one it is along: neither says how it is turned.
        let mut two = hold.clone();
        two.mates.insert(
            0,
            Mating {
                kind: JointKind::Revolute,
                ..hold.mates[0].clone()
            },
        );
        let said = joints("lid", &part, &two, &|_| &world).expect_err("along it");
        assert!(said.to_string().contains("along the axis"), "{said}");
    }

    #[test]
    fn the_constraints_that_fit_a_pair_are_offered_and_one_is_chosen() {
        use JointKind::{Ball, Cylindrical, Fastened, Planar, Revolute, Slider};
        // Nothing fits until both references are there.
        let mut mate = Mating {
            onto: Some(anchor(Snap::FaceAxis)),
            ..Mating::default()
        };
        assert!(mate.fitting().is_empty());
        assert_eq!(mate.clone().settled(false, None), mate);
        // Two axes: what turns and slides about one, and it turns.
        mate.with = Some(anchor(Snap::ArcCentre));
        assert_eq!(mate.fitting(), [Fastened, Revolute, Slider, Cylindrical]);
        let mate = mate.settled(false, None);
        assert_eq!(mate.kind, Revolute);
        // A face against an axis: a planar mate no longer fits, and
        // becomes the likely one.
        let faces = Mating {
            with: Some(anchor(Snap::FaceCentre)),
            kind: Planar,
            ..mate.clone()
        };
        assert_eq!(faces.fitting(), [Fastened, Revolute, Slider]);
        assert_eq!(faces.settled(true, None).kind, Fastened);
        // Two faces just paired face each other; picked again later,
        // they stay as they were set. A seat says itself how it sits.
        let pair = Mating {
            onto: Some(anchor(Snap::FaceCentre)),
            with: Some(anchor(Snap::FaceCentre)),
            ..Mating::default()
        };
        assert!(pair.clone().settled(false, None).flip_with);
        assert!(!pair.clone().settled(true, None).flip_with);
        let seat = Mating {
            with: pair.with.clone(),
            kind: Revolute,
            ..Mating::default()
        };
        let seated = pair.settled(false, Some(&seat));
        assert_eq!((seated.kind, seated.flip_with), (Revolute, false));
        // A vertex is held fastened or as a ball.
        let point = Mating {
            with: Some(anchor(Snap::Vertex)),
            ..mate
        };
        assert_eq!(point.fitting(), [Fastened, Ball]);
        let hold = Hold {
            fixed: false,
            mates: vec![point],
            ..Hold::default()
        };
        let fields = hold_fields(&hold, "part", None, &World::new());
        let Some(Widget::Table(table)) = fields.get(1) else {
            panic!("expected the table of the mates");
        };
        let Some(row) = table.rows.first() else {
            panic!("expected the first mate");
        };
        let Some(Widget::Choice(choice)) = row.children().get(2) else {
            panic!("expected the constraint's choice");
        };
        // (The revolute mate it was still shows, though it fits no more.)
        assert_eq!(choice.options.len(), 3);
        let chosen = choice.set(1).expect("a ball");
        assert_eq!(chosen.mates[0].kind, Ball);
        // The next is asked for by a click; one is taken away.
        let Some(Widget::ConnectorInput(next)) = fields.get(2) else {
            panic!("expected the field that starts the next mate");
        };
        assert!(next.value.is_none() && next.pair == 1);
        let Some(Widget::ToolButton(remove)) = row.children().get(3) else {
            panic!("expected the button that takes it away");
        };
        assert_eq!(remove.click().map(|h| h.mates.len()), Some(0));
        // Fixed, the mates do not show (they are kept, to come back).
        let fixed = Hold {
            fixed: true,
            ..hold
        };
        let fields = hold_fields(&fixed, "part", None, &World::new());
        assert!(
            !fields.iter().any(|f| matches!(f, Widget::Table(_))),
            "only how it is held, and how it goes in"
        );
        let Some(Widget::Choice(held)) = fields.first() else {
            panic!("expected how it is held");
        };
        let back = held.set(0).expect("by its mates");
        assert_eq!(back.mates.len(), 1);
    }

    #[test]
    fn a_part_goes_in_along_its_first_mate_a_direction_picked_or_a_way_typed() -> anyhow::Result<()>
    {
        use workpiece_core::math::Point3;
        use workpiece_core::world::Approach;
        let mut b = workpiece_core::Standalone::new();
        let tilted = workpiece_ops_testing::frame_at(&mut b, "aside", [5.0, 0.0, 0.0]);
        let part = workpiece_core::World::new();
        let origin = |instance: Vec<String>| Anchor {
            instance,
            source: Source::Datum(workpiece_ops_testing::ORIGIN.into()),
            snap: Snap::Datum,
        };
        // Neither mated nor said: found.
        let hold = Hold::to_pick();
        assert_eq!(goes_in(&b, &part, &hold)?, Approach::Found);
        // Mated: along the z of its own reference, either way, the side
        // it is turned to first.
        let mut hold = Hold::joint(JointKind::Fastened, origin(Vec::new()), origin(Vec::new()));
        let z = |a: Approach| match a {
            Approach::Own {
                points,
                either: true,
            } if points.len() == 1 => points[0],
            other => panic!("expected a way along the mate's axis: {other:?}"),
        };
        assert!((z(goes_in(&b, &part, &hold)?) - Point3::Z).length() < 1e-9);
        hold.flip_along = true;
        assert!((z(goes_in(&b, &part, &hold)?) + Point3::Z).length() < 1e-9);
        // A direction picked on what is there: from where its z points.
        hold.flip_along = false;
        hold.goes_in = GoesIn::Direction;
        hold.along = Some(Anchor {
            source: Source::Datum(tilted),
            ..origin(Vec::new())
        });
        match goes_in(&b, &part, &hold)? {
            Approach::Toward(d) => assert!((d - Point3::Z).length() < 1e-9),
            other => panic!("expected a direction: {other:?}"),
        }
        // Typed, the way typed (nothing picked).
        hold.along = None;
        hold.approach = vec![Point3::new(0.0, 4.0, 0.0)];
        assert_eq!(
            goes_in(&b, &part, &hold)?,
            Approach::Own {
                points: vec![Point3::new(0.0, 4.0, 0.0)],
                either: false
            }
        );
        Ok(())
    }

    #[test]
    fn bodies_are_ticked_or_brought_alone() {
        let all: Vec<String> = ["a", "b", "c"].map(str::to_owned).to_vec();
        let fields = bodies_fields("part", &all, &[], |taken| taken);
        let Some(Widget::Table(table)) = fields.get(1) else {
            panic!("expected the table of the bodies");
        };
        assert_eq!(table.rows.len(), 3);
        // A row shows its body in the view.
        let pointed = table.pointed[1].as_ref().expect("the body");
        assert_eq!(pointed.instance, ["part"]);
        assert_eq!(pointed.source, Source::Topology("b".into()));
        let cell = |table: &Table<Vec<String>>, row: usize, k: usize| -> Option<Vec<String>> {
            match table.rows[row].children().get(k)? {
                Widget::Check(check) => check.toggle(),
                Widget::ToolButton(tool) => tool.click(),
                _ => None,
            }
        };
        // Ticked off, it is left out: the others are named.
        assert_eq!(cell(table, 1, 0), Some(vec!["a".into(), "c".into()]));
        // Solo: it alone; solo again (or Show all): all of them.
        let alone = cell(table, 1, 1).expect("solo");
        assert_eq!(alone, ["b"]);
        let fields = bodies_fields("part", &all, &alone, |taken| taken);
        let Some(Widget::Table(table)) = fields.get(1) else {
            panic!("expected the table of the bodies");
        };
        assert!(matches!(&table.rows[1].children()[1], Widget::ToolButton(t) if t.active));
        assert_eq!(cell(table, 1, 1), Some(Vec::new()));
        // The last that comes along cannot be left out.
        assert_eq!(cell(table, 1, 0), None);
        let Some(Widget::HBox(head)) = fields.first() else {
            panic!("expected how many come along");
        };
        let Some(Widget::ToolButton(every)) = head.children.get(1) else {
            panic!("expected Show all");
        };
        assert_eq!(every.click(), Some(Vec::new()));
    }
}
