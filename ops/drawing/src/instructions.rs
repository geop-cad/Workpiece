//! Assembly instructions: the step that is the assembly's instructions —
//! a picture of the assembly after each of its steps that puts parts in,
//! one, four or nine to a page, each saying what goes in. Like a drawing
//! it changes nothing of the model; edited, its pages show in place of
//! the model, and are written as one PDF.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use workpiece_core::handles::{Board, Export};
use workpiece_core::math::Point3;
use workpiece_core::operation::Facts;
use workpiece_core::widgets::{Label, Mood, VBox, Widget};
use workpiece_core::world::{Cable, Cutting, World};
use workpiece_core::{
    Builder, Choices, Edit, EditContext, EditVisualization, Made, Operation, Placement,
};

use crate::lay::{self, PictureStyle, StepPicture, StepSection};
use crate::sheet::{Format, Side};

/// How many steps a page shows.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum PerPage {
    /// One, as large as the page.
    One,
    /// Four, two by two.
    #[default]
    Four,
    /// Nine, three by three.
    Nine,
}

impl PerPage {
    fn count(self) -> usize {
        match self {
            PerPage::One => 1,
            PerPage::Four => 4,
            PerPage::Nine => 9,
        }
    }
}

impl Choices for PerPage {
    const ALL: &'static [Self] = &[PerPage::One, PerPage::Four, PerPage::Nine];

    fn label(self) -> &'static str {
        match self {
            PerPage::One => "1 a page",
            PerPage::Four => "4 a page",
            PerPage::Nine => "9 a page",
        }
    }
}

/// How the pictures are drawn.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Drawn {
    /// Shaded, with the edges in view.
    #[default]
    Shaded,
    /// The edges in view.
    Lines,
    /// Every edge, the hidden ones dashed.
    Wireframe,
}

impl Choices for Drawn {
    const ALL: &'static [Self] = &[Drawn::Shaded, Drawn::Lines, Drawn::Wireframe];

    fn label(self) -> &'static str {
        match self {
            Drawn::Shaded => "Shaded",
            Drawn::Lines => "Lines",
            Drawn::Wireframe => "Wireframe",
        }
    }
}

impl Choices for Side {
    const ALL: &'static [Self] = &[
        Side::IsometricFrontLeft,
        Side::Isometric,
        Side::IsometricBackRight,
        Side::IsometricBackLeft,
        Side::IsometricBelowFrontRight,
        Side::IsometricBelowFrontLeft,
        Side::IsometricBelowBackRight,
        Side::IsometricBelowBackLeft,
        Side::Dimetric,
        Side::Front,
        Side::Back,
        Side::Left,
        Side::Right,
        Side::Top,
        Side::Bottom,
    ];

    fn label(self) -> &'static str {
        Side::label(self)
    }
}

impl Choices for Format {
    const ALL: &'static [Self] = &Format::ALL;

    fn label(self) -> &'static str {
        Format::label(self)
    }
}

/// A step's own camera: from where the picture of the assembly after
/// the step `step` looks at it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StepCamera {
    /// The step, by its id.
    pub step: String,
    /// From where.
    pub side: Side,
}

/// What is said under a step's caption of how it is done.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StepNote {
    /// The step, by its id; a step of a subassembly by the id of the
    /// step that places it, then its own (`housing_asm/stator`).
    pub step: String,
    /// What it says.
    pub text: String,
}

fn yes() -> bool {
    true
}

fn dots() -> f64 {
    200.0
}

/// The instructions' pages: how many steps each shows, how they are
/// drawn, from where, on what paper.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct InstructionsArgs {
    /// What they are the instructions of, over every page; the part's
    /// own name where empty.
    #[serde(default)]
    #[arg(label = "Title")]
    pub title: String,
    /// How many steps a page shows.
    #[arg(choice, label = "Steps")]
    pub per_page: PerPage,
    /// How the pictures are drawn.
    #[arg(choice, label = "Drawn")]
    pub drawn: Drawn,
    /// From where the pictures look at the assembly, unless a step says
    /// otherwise.
    #[arg(choice, label = "Looking from")]
    pub camera: Side,
    /// Steps with a camera of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[arg(hidden)]
    pub cameras: Vec<StepCamera>,
    /// The paper, lying.
    #[arg(choice, label = "Paper")]
    pub format: Format,
    /// The Section step (by its id) whose cut each step is shown in as
    /// well, beside its picture: where it is in the whole. None where
    /// empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[arg(label = "Section")]
    pub section: String,
    /// Whether the steps of the subassemblies it places come first, each
    /// before the step that places it (numbered under it: 5.1, 5.2, then
    /// 5), and theirs before them.
    #[serde(default = "yes")]
    #[arg(label = "Subassemblies")]
    pub subassemblies: bool,
    /// How finely a PDF of them writes each picture, as an image of so
    /// many dots an inch; 0 writes its triangles and lines (as large as
    /// the model is detailed: hundreds of megabytes of a large one).
    #[serde(default = "dots")]
    #[arg(label = "Pictures (dpi)")]
    pub dpi: f64,
    /// What is said under the steps' captions of how they are done.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[arg(hidden)]
    pub notes: Vec<StepNote>,
    /// The order the parts are put together in, by the ids of the steps
    /// that place them, where it is another than that of the part's steps
    /// (which may follow the design: what is bought first, what holds it
    /// after). Those not named come after those named, in the order of the
    /// part's steps; a name there is no step of is passed over.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[arg(hidden)]
    pub order: Vec<String>,
}

impl Default for InstructionsArgs {
    fn default() -> Self {
        Self {
            title: String::new(),
            per_page: PerPage::Four,
            drawn: Drawn::Shaded,
            camera: Side::IsometricFrontLeft,
            cameras: Vec::new(),
            format: Format::A4,
            section: String::new(),
            subassemblies: true,
            dpi: dots(),
            notes: Vec::new(),
            order: Vec::new(),
        }
    }
}

/// The assembly's instructions (see the [module](self)).
pub type Instructions = workpiece_core::Step<InstructionsArgs>;

/// One step of the instructions: the steps of the part it stands for
/// (a part and the pattern of it, the screws of one kind), and what it
/// puts in.
#[derive(Debug, Clone, PartialEq)]
pub struct InstructionStep {
    /// The part's steps it is, by id: the first names it.
    pub steps: Vec<String>,
    /// The placed parts it puts in, by name.
    pub placed: Vec<String>,
    /// The cables it lays, by name: a step puts parts in, or lays a cable.
    pub cables: Vec<String>,
}

/// Whether the parts `cable` goes to and by are all among `placed`.
fn reaches(cable: &Cable, placed: &[String]) -> bool {
    cable.points.iter().all(|p| {
        p.instance
            .first()
            .is_none_or(|part| placed.iter().any(|name| name == part))
    })
}

/// Whether `instance` is put in by the step `id`: its own instance, or
/// one of its copies (`id/2`).
fn by(id: &str, instance: &str) -> bool {
    instance == id
        || instance
            .strip_prefix(id)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Whether the step `id` puts in more of what the step `first` did: its
/// pattern (`hd_screw` then `hd_screws`) or one more of it (`bulk_screw`
/// then `bulk_screw_1`).
fn copies(first: &str, id: &str) -> bool {
    match id.strip_prefix(first) {
        Some("s") => true,
        Some(rest) => rest
            .strip_prefix('_')
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())),
        None => false,
    }
}

/// The steps of the instructions of `world`, in the order of the part's
/// steps (`facts.steps`): each step that puts parts in, with the steps
/// that put in more of the same (`hd_screw` then its pattern `hd_screws`,
/// `bulk_screw` then `bulk_screw_1`): a part, then its screws, each a step.
/// A cable is a step of its own, once the parts it goes to are there: one
/// that is named before them comes right after the last of them.
pub fn instruction_steps(world: &World, facts: &Facts) -> Vec<InstructionStep> {
    let mut out: Vec<InstructionStep> = Vec::new();
    // (The cables whose parts are not all there yet, and the parts that are.)
    let mut waiting: Vec<(&String, &Cable)> = Vec::new();
    let mut there: Vec<String> = Vec::new();
    let all: Vec<String> = world.instances.keys().cloned().collect();
    let lays = |id: &String| InstructionStep {
        steps: vec![id.clone()],
        placed: Vec::new(),
        cables: vec![id.clone()],
    };
    for (_, id) in &facts.steps {
        // (One to a part that is not there at all lies nowhere.)
        if let Some(cable) = world.cables.get(id).filter(|c| reaches(c, &all)) {
            match reaches(cable, &there) {
                true => out.push(lays(id)),
                false => waiting.push((id, cable)),
            }
            continue;
        }
        let placed: Vec<String> = world
            .instances
            .keys()
            .filter(|name| by(id, name))
            .cloned()
            .collect();
        if placed.is_empty() {
            continue;
        }
        there.extend(placed.iter().cloned());
        match out.last_mut() {
            Some(last) if !last.placed.is_empty() && copies(&last.steps[0], id) => {
                last.steps.push(id.clone());
                last.placed.extend(placed);
            }
            _ => out.push(InstructionStep {
                steps: vec![id.clone()],
                placed,
                cables: Vec::new(),
            }),
        }
        waiting.retain(|(id, cable)| {
            let reached = reaches(cable, &there);
            if reached {
                out.push(lays(id));
            }
            !reached
        });
    }
    out
}

/// `facts` with its steps in the order instructions put them in: those
/// `order` names first, as it has them, then the others as they are.
pub fn in_order(facts: &Facts, order: &[String]) -> Facts {
    let mut facts = facts.clone();
    // (Stable: what is not named stays as it is.)
    facts.steps.sort_by_key(|(_, id)| {
        order
            .iter()
            .position(|named| named == id)
            .unwrap_or(order.len())
    });
    facts
}

/// How many solid bodies `world` has, its own and those of what it
/// places: the count a picture of it numbers its bodies by.
pub(crate) fn solids(world: &World) -> usize {
    let own = world
        .topo
        .bodies()
        .iter()
        .filter(|(_, b)| b.kind == workpiece_core::world::topo::BodyKind::Solid)
        .count();
    own + world
        .instances
        .values()
        .map(|i| solids(&i.world))
        .sum::<usize>()
}

/// Of the bodies a picture of `world` meets, those of the placed parts
/// `new` (as ranges of their numbers): its own bodies first, then each
/// placed part's in the order of their names.
/// The sides a step's picture may be taken from: the isometric ones,
/// from above and from below.
const SIDES: [Side; 12] = [
    Side::Isometric,
    Side::IsometricFrontLeft,
    Side::IsometricBackRight,
    Side::IsometricBackLeft,
    Side::IsometricBelowFrontRight,
    Side::IsometricBelowFrontLeft,
    Side::IsometricBelowBackRight,
    Side::IsometricBelowBackLeft,
    // (Straight from a side: a screw across the arm, into a cover's side,
    // shows its head there, where every corner sees past it.)
    Side::Front,
    Side::Back,
    Side::Right,
    Side::Left,
];

/// How much of the bodies `new` (by their numbers, as `quick::shape`
/// meets them) the world shows from `side`: of the cells of a coarse
/// picture they would cover alone, those where they are in front.
fn shown_from(
    shape: &crate::quick::Shape,
    new: &[std::ops::Range<usize>],
    side: Side,
) -> (f64, usize) {
    use workpiece_core::math::Point3;
    const N: usize = 160;
    let [x, y, z] = side.basis();
    let flat = |p: Point3| (p.dot(x), p.dot(y), p.dot(z));
    let (mut lo, mut hi) = (
        (f64::INFINITY, f64::INFINITY),
        (f64::NEG_INFINITY, f64::NEG_INFINITY),
    );
    // (Framed on what is new, with room round it, not on the whole: a screw
    // among a machine's parts gets as many cells as a cover does, and what
    // stands in front of it within that frame still hides it.)
    let owner_new = |k: usize| {
        let owner = shape.owners.get(k).copied().unwrap_or(usize::MAX);
        new.iter().any(|r| r.contains(&owner))
    };
    for pass in 0..2 {
        for (k, (t, _)) in shape.triangles.iter().enumerate() {
            if pass == 0 && !owner_new(k) {
                continue;
            }
            for p in t {
                let (u, v, _) = flat(*p);
                lo = (lo.0.min(u), lo.1.min(v));
                hi = (hi.0.max(u), hi.1.max(v));
            }
        }
        if lo.0.is_finite() {
            break;
        }
    }
    let middle = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
    let span = ((hi.0 - lo.0).max(hi.1 - lo.1) * 2.0).max(1e-9);
    let lo = (middle.0 - span / 2.0, middle.1 - span / 2.0);
    let at = |u: f64, v: f64| {
        (
            (u - lo.0) / span * (N - 1) as f64,
            (v - lo.1) / span * (N - 1) as f64,
        )
    };
    // (Nearest depth and whether it is of what is new, cell by cell; and
    // where what is new would show alone.)
    let mut depth = vec![f64::NEG_INFINITY; N * N];
    let mut is_new = vec![false; N * N];
    let mut alone = vec![false; N * N];
    for (k, (t, _)) in shape.triangles.iter().enumerate() {
        let owner = shape.owners.get(k).copied().unwrap_or(usize::MAX);
        let mine = new.iter().any(|r| r.contains(&owner));
        let p: Vec<(f64, f64, f64)> = t
            .iter()
            .map(|p| {
                let (u, v, d) = flat(*p);
                let (a, b) = at(u, v);
                (a, b, d)
            })
            .collect();
        let (x0, x1) = (
            p.iter().map(|q| q.0).fold(f64::INFINITY, f64::min),
            p.iter().map(|q| q.0).fold(f64::NEG_INFINITY, f64::max),
        );
        let (y0, y1) = (
            p.iter().map(|q| q.1).fold(f64::INFINITY, f64::min),
            p.iter().map(|q| q.1).fold(f64::NEG_INFINITY, f64::max),
        );
        let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
        if area.abs() < 1e-12 {
            continue;
        }
        let range = |a: f64, b: f64| {
            let (a, b) = (a.ceil().max(0.0), b.floor().min((N - 1) as f64));
            if a > b {
                0..0
            } else {
                a as usize..b as usize + 1
            }
        };
        for cy in range(y0, y1) {
            for cx in range(x0, x1) {
                let (qx, qy) = (cx as f64, cy as f64);
                let w0 = ((p[1].0 - qx) * (p[2].1 - qy) - (p[2].0 - qx) * (p[1].1 - qy)) / area;
                let w1 = ((p[2].0 - qx) * (p[0].1 - qy) - (p[0].0 - qx) * (p[2].1 - qy)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let d = w0 * p[0].2 + w1 * p[1].2 + w2 * p[2].2;
                let c = cy * N + cx;
                if mine {
                    alone[c] = true;
                }
                if d > depth[c] {
                    depth[c] = d;
                    is_new[c] = mine;
                }
            }
        }
    }
    let seen = is_new.iter().filter(|b| **b).count();
    let all = alone.iter().filter(|b| **b).count();
    (
        if all == 0 {
            0.0
        } else {
            seen as f64 / all as f64
        },
        seen,
    )
}

/// The side a step's picture is best taken from: where what it puts in
/// shows most (the share of it in front, then how much of it), the
/// instructions' own camera where that shows nearly as much. What shows
/// from nowhere (a screw sunk in its hole) is seen going in: from the side
/// it `comes` from, where that is said.
fn best_side(
    world: &World,
    new: &[std::ops::Range<usize>],
    preferred: Side,
    comes: Option<Point3>,
    key: &str,
) -> Side {
    /// The share of a thing in front, at which it does show.
    const SHOWS: f64 = 0.05;
    // (As many as the steps of a few machines' instructions.)
    static KEPT: workpiece_core::Memo<(u64, String, Side), Side> = workpiece_core::Memo::new(256);
    if new.is_empty() {
        return preferred;
    }
    let name = (world.stamp, key.to_owned(), preferred);
    if world.stamp != 0
        && let Some(side) = KEPT.get(&name)
    {
        return side;
    }
    let mut shape = crate::quick::Shape::default();
    crate::quick::shape(world, workpiece_core::Pose::IDENTITY, &mut shape);
    crate::quick::cables(world, &mut shape);
    let scored: Vec<(Side, (f64, usize))> = SIDES
        .iter()
        .chain(std::iter::once(&preferred))
        .map(|&side| (side, shown_from(&shape, new, side)))
        .collect();
    if std::env::var_os("WORKPIECE_CAMERA_DEBUG").is_some() {
        let (mut lo, mut hi) = (
            workpiece_core::math::Point3::splat(f64::INFINITY),
            workpiece_core::math::Point3::splat(f64::NEG_INFINITY),
        );
        for (k, (t, _)) in shape.triangles.iter().enumerate() {
            let owner = shape.owners.get(k).copied().unwrap_or(usize::MAX);
            if new.iter().any(|r| r.contains(&owner)) {
                for p in t {
                    lo = lo.min(*p);
                    hi = hi.max(*p);
                }
            }
        }
        eprintln!(
            "camera {key}: new {new:?} of {} solids, within {lo:?}..{hi:?}; {scored:?}",
            shape.solids
        );
    }
    let best = scored
        .iter()
        .max_by(|a, b| {
            (a.1.0, a.1.1)
                .partial_cmp(&(b.1.0, b.1.1))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map_or(preferred, |b| b.0);
    let own = scored
        .iter()
        .find(|s| s.0 == preferred)
        .map_or(0.0, |s| s.1.0);
    let top = scored.iter().find(|s| s.0 == best).map_or(0.0, |s| s.1.0);
    let side = match comes {
        Some(way) if top < SHOWS => {
            let near = |s: &Side| s.basis()[2].dot(way);
            match near(&preferred) > 0.0 {
                true => preferred,
                // (The first eight: the corners.)
                false => (SIDES.into_iter().take(8))
                    .max_by(|a, b| near(a).total_cmp(&near(b)))
                    .unwrap_or(preferred),
            }
        }
        None if top < SHOWS => preferred,
        _ if own >= 0.9 * top => preferred,
        _ => best,
    };
    if world.stamp != 0 {
        KEPT.put(name, side);
    }
    side
}

/// The side a placed part is said to come from as it goes in, last before
/// its place; none if its step does not say.
fn comes_from(instance: &workpiece_core::world::Instance) -> Option<Point3> {
    use workpiece_core::world::Approach;
    let way = match &instance.assembling.way {
        Approach::Toward(way) => *way,
        Approach::Own {
            points,
            either: false,
        } => instance.pose.transform_vector(*points.last()?),
        // (Found, or its axis alone: from either side. A path bends.)
        Approach::Found | Approach::Own { .. } | Approach::Path(_) => return None,
    };
    way.try_normalize()
}

/// How many cables `world` has, with those of what it places.
pub(crate) fn cables_in(world: &World) -> usize {
    let placed = world.instances.values().map(|i| cables_in(&i.world));
    world.cables.len() + placed.sum::<usize>()
}

/// The numbers a picture of `world` gives its cables `new`: they come
/// after all its bodies (see [`crate::quick::cables`]).
fn cables_of(world: &World, new: &[String]) -> Vec<std::ops::Range<usize>> {
    let bodies = solids(world);
    let own = world.cables.keys().enumerate();
    own.filter(|(_, name)| new.contains(name))
        .map(|(k, _)| bodies + k..bodies + k + 1)
        .collect()
}

/// What a picture of `world` numbers what `step` puts in by: its parts'
/// bodies, those of the cables the parts bring with them, and its cables.
fn new_of(world: &World, step: &InstructionStep) -> Vec<std::ops::Range<usize>> {
    let mut out = bodies_of(world, &step.placed);
    let mut at = solids(world) + world.cables.len();
    for (name, instance) in &world.instances {
        let n = cables_in(&instance.world);
        if n > 0 && step.placed.contains(name) {
            out.push(at..at + n);
        }
        at += n;
    }
    out.extend(cables_of(world, &step.cables));
    out
}

pub(crate) fn bodies_of(world: &World, new: &[String]) -> Vec<std::ops::Range<usize>> {
    let mut at = world
        .topo
        .bodies()
        .iter()
        .filter(|(_, b)| b.kind == workpiece_core::world::topo::BodyKind::Solid)
        .count();
    let mut out = Vec::new();
    for (name, instance) in &world.instances {
        let n = solids(&instance.world);
        if new.contains(name) {
            out.push(at..at + n);
        }
        at += n;
    }
    out
}

/// What step `k` (from 1) of the instructions says it puts in: each kind
/// of part once, by what the parts list calls it (a standard part by its
/// designation), with how many.
fn caption(k: &str, step: &InstructionStep, facts: &Facts, world: &World) -> String {
    let mut kinds: Vec<(String, usize)> = Vec::new();
    let call = |name: &String| {
        facts
            .placed
            .get(name)
            .cloned()
            .or_else(|| {
                world
                    .instances
                    .get(name)
                    .and_then(|i| i.world.designation.clone())
            })
            .unwrap_or_else(|| name.clone())
    };
    // (What a pattern that is a step of its own copies: the same part, placed
    // by a step before it.)
    let copied = |name: &String| {
        let of = &world.instances.get(name)?.world;
        let mut placed = facts.placed.iter();
        placed.find_map(|(other, called)| {
            let same = std::sync::Arc::ptr_eq(&world.instances.get(other)?.world, of);
            same.then(|| called.clone())
        })
    };
    for name in &step.placed {
        // (A copy, `pattern/2`, is called as what the step put in first: what it copies.
        // One out of the standards is called what it is: a screw and its nut are put in
        // by one step.)
        let copy = |i: &workpiece_core::world::Instance| i.world.designation.is_none();
        let copy = name.contains('/') && world.instances.get(name).is_none_or(copy);
        let called = match facts.placed.get(name) {
            Some(called) => called.clone(),
            None if copy => copied(name).unwrap_or_else(|| call(&step.placed[0])),
            None => call(name),
        };
        match kinds.iter_mut().find(|(c, _)| *c == called) {
            Some((_, n)) => *n += 1,
            None => kinds.push((called, 1)),
        }
    }
    let said: Vec<String> = kinds
        .into_iter()
        .map(|(called, n)| match n {
            1 => called,
            n => format!("{n} × {called}"),
        })
        .collect();
    // (A cable by its label, and from what to what it goes.)
    let laid = step.cables.iter().filter_map(|name| {
        let cable = world.cables.get(name)?;
        let end = |p: Option<&workpiece_core::world::CablePoint>| {
            Some(match p?.instance.first() {
                Some(part) => call(part),
                None => facts.name.clone(),
            })
        };
        let label = match cable.label.as_str() {
            "" => name,
            label => label,
        };
        let (from, to) = (end(cable.points.first())?, end(cable.points.last())?);
        Some(format!("{label}: {from} to {to}"))
    });
    let said: Vec<String> = said.into_iter().chain(laid).collect();
    format!("{k}   {}", said.join(", "))
}

/// What is said of the cable `name` of `world` under its step's caption:
/// what it is, and how long.
fn cable_note(world: &World, name: &str) -> Option<String> {
    let cable = world.cables.get(name)?;
    let length = match cable.lengths.is_empty() {
        true => cable.laid(world)?.length,
        false => cable.lengths.iter().sum(),
    };
    Some(match cable.kind.as_str() {
        "" => format!("{length:.0} mm long"),
        kind => format!("{kind}, {length:.0} mm long"),
    })
}

/// A step as the instructions show it: its number, what it says, the
/// assembly (or the subassembly) as it leaves it, and that cut open.
struct Shown {
    number: String,
    caption: String,
    notes: Vec<String>,
    world: World,
    new: Vec<std::ops::Range<usize>>,
    side: Side,
    /// From where its step says it is seen, if it says.
    view: Option<workpiece_core::world::Viewpoint>,
    key: String,
    /// The cables the step lays, by name.
    laying: Vec<String>,
    section: Option<(World, [Point3; 3], Vec<std::ops::Range<usize>>)>,
}

/// From where a section is looked at: square to its cut, from the side
/// it keeps, what is nearest the model's z up (as a section view by
/// itself on a drawing).
fn section_basis(cut: &Cutting) -> [Point3; 3] {
    let towards = cut.towards();
    let d = (cut.path[1] - cut.path[0]).normalize_or_zero();
    let d3 = cut.x * d.x + cut.y * d.y;
    let normal = cut.x.cross(cut.y);
    let up = if normal.z.abs() >= d3.z.abs() {
        normal * if normal.z < 0.0 { -1.0 } else { 1.0 }
    } else {
        d3 * d3.z.signum()
    };
    [up.cross(towards), up, towards]
}

impl InstructionsArgs {
    /// The steps of `world` (an assembly, or a subassembly `within` it:
    /// `housing_asm/`), as `facts` has them, numbered after `number`
    /// (`5.`): each subassembly's steps before the step that places it;
    /// cut by `cut` where there is one.
    #[allow(clippy::too_many_arguments)]
    fn shown(
        &self,
        world: &World,
        facts: &Facts,
        number: &str,
        within: &str,
        cut: Option<&Cutting>,
        aim: bool,
        out: &mut Vec<Shown>,
    ) {
        // (A subassembly's own steps are in its own order.)
        let steps = match within {
            "" => instruction_steps(world, &in_order(facts, &self.order)),
            _ => instruction_steps(world, facts),
        };
        // (Cut open once: each step's section the cut parts it shows.)
        let opened = cut.map(|cut| {
            let far = lay::world_reach(world) * 4.0 + cut.origin.length() + 1.0;
            crate::section::opened(world, cut, far)
        });
        let mut shown: Vec<&str> = Vec::new();
        let mut laid: Vec<&str> = Vec::new();
        for (k, step) in steps.iter().enumerate() {
            let at = format!("{number}{}", k + 1);
            let first = &step.steps[0];
            if self.subassemblies {
                let sub = facts.parts.get(first);
                let placed = step.placed.first().and_then(|n| world.instances.get(n));
                if let (Some(sub), Some(placed)) = (sub, placed)
                    && !placed.world.instances.is_empty()
                {
                    let inner = cut.map(|c| c.moved(placed.pose.inverse()));
                    self.shown(
                        &placed.world,
                        sub,
                        &format!("{at}."),
                        &format!("{within}{first}/"),
                        inner.as_ref(),
                        aim,
                        out,
                    );
                }
            }
            shown.extend(step.placed.iter().map(String::as_str));
            laid.extend(step.cables.iter().map(String::as_str));
            let after = |world: &World| {
                let mut after = world.clone();
                after
                    .instances
                    .retain(|name, _| shown.contains(&name.as_str()));
                after.cables.retain(|name, _| laid.contains(&name.as_str()));
                after.joints.clear();
                after.couplings.clear();
                after
            };
            let said = |id: &String| step.steps.iter().any(|s| *id == format!("{within}{s}"));
            let world_after = after(world);
            let new = new_of(&world_after, step);
            let section = opened.as_ref().zip(cut).map(|(opened, cut)| {
                let cut_after = after(opened);
                let new = new_of(&cut_after, step);
                (cut_after, section_basis(cut), new)
            });
            // How its step says it is shown: from where, and what is
            // said of it (each placed part's, once).
            let placed = |name: &String| world.instances.get(name).map(|i| &i.assembling);
            use workpiece_core::world::ShownFrom;
            let from = step
                .placed
                .iter()
                .find_map(|n| Some(placed(n)?.view.clone()))
                .unwrap_or_default();
            // (The step before: of this part's own, in its frame.)
            let before = out.iter().rev().find(|s| {
                s.key
                    .strip_prefix(within)
                    .is_some_and(|own| !own.contains('/'))
            });
            let (view, side_before) = match from {
                ShownFrom::Taken(view) => (Some(view), None),
                // (A view the part no longer has: as where it shows best.)
                ShownFrom::Named(name) => (world.views.get(&name).copied(), None),
                ShownFrom::Previous => before.map_or((None, None), |b| (b.view, Some(b.side))),
                ShownFrom::Auto => (None, None),
            };
            let mut notes: Vec<String> = Vec::new();
            // (Each line of it a note of its own.)
            for text in step.placed.iter().filter_map(|n| Some(&placed(n)?.text)) {
                for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                    if !notes.iter().any(|n| n == line) {
                        notes.push(line.to_owned());
                    }
                }
            }
            notes.extend(step.cables.iter().filter_map(|c| cable_note(world, c)));
            notes.extend(
                self.notes
                    .iter()
                    .filter(|n| said(&n.step) && !n.text.trim().is_empty())
                    .map(|n| n.text.clone()),
            );
            let side = match self.cameras.iter().find(|c| said(&c.step)) {
                Some(c) => c.side,
                // (As the step before is seen.)
                None if side_before.is_some() => side_before.unwrap_or(self.camera),
                // (Its own view says from where: the side is not looked for.)
                None if view.is_some() => self.camera,
                // (Else from where what the step puts in shows best.)
                // (Not looked for where no one looks: a check of the ways in.)
                None if !aim => self.camera,
                None => {
                    let comes =
                        (step.placed.iter()).find_map(|n| comes_from(world.instances.get(n)?));
                    let key = format!("{within}{first}");
                    best_side(&world_after, &new, self.camera, comes, &key)
                }
            };
            out.push(Shown {
                caption: caption(&at, step, facts, world),
                number: at,
                notes,
                world: world_after,
                new,
                side,
                view,
                key: format!("{within}{first}"),
                section,
                laying: step.cables.clone(),
            });
        }
    }

    /// The steps as they are shown, by the ids of the first step of each
    /// (of a subassembly's, after the id of the step that places it:
    /// `housing_asm/stator`): what [`film_steps`](Self::film_steps) shows.
    fn shown_keys(&self, world: &World, facts: &Facts, within: &str, out: &mut Vec<String>) {
        let steps = match within {
            "" => instruction_steps(world, &in_order(facts, &self.order)),
            _ => instruction_steps(world, facts),
        };
        for step in steps {
            let first = &step.steps[0];
            if self.subassemblies
                && let Some(sub) = facts.parts.get(first)
                && let Some(placed) = step.placed.first().and_then(|n| world.instances.get(n))
            {
                let within = format!("{within}{first}/");
                self.shown_keys(&placed.world, sub, &within, out);
            }
            out.push(format!("{within}{first}"));
        }
    }

    /// The same with the step `id` (one that places a part) put together
    /// one earlier, or one `later`, among the steps of `world`; `None`
    /// where it is the first, or the last, or a cable and a part it goes
    /// to would change places.
    fn moved(&self, world: &World, facts: &Facts, id: &str, later: bool) -> Option<Self> {
        let mut steps = instruction_steps(world, &in_order(facts, &self.order));
        let at = steps.iter().position(|s| s.steps[0] == id)?;
        let to = match later {
            true => at + 1,
            false => at.checked_sub(1)?,
        };
        if to >= steps.len() {
            return None;
        }
        let was = steps.clone();
        steps.swap(at, to);
        let moved = Self {
            order: steps.into_iter().flat_map(|s| s.steps).collect(),
            ..self.clone()
        };
        // (A cable stays after the parts it goes to.)
        let then = instruction_steps(world, &in_order(facts, &moved.order));
        (then != was).then_some(moved)
    }

    /// What is said of the step `key` (see [`shown_keys`](Self::shown_keys)),
    /// each note a line.
    fn note_of(&self, key: &str) -> String {
        let of = self.notes.iter().filter(|n| n.step == key);
        of.map(|n| n.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    /// The same with `text` said of the step `key`, each line a note; with
    /// nothing said of it where it is empty.
    fn noted(&self, key: &str, text: &str) -> Self {
        let mut notes = self.notes.clone();
        let at = notes.iter().position(|n| n.step == key);
        let at = at.unwrap_or(notes.len());
        notes.retain(|n| n.step != key);
        let lines = text.split('\n').filter(|_| !text.is_empty());
        let said = lines.map(|line| StepNote {
            step: key.to_owned(),
            text: line.to_owned(),
        });
        notes.splice(at..at, said);
        Self {
            notes,
            ..self.clone()
        }
    }

    /// The same with the placed part or the cable `name` taken off `world` next,
    /// `off` steps being off already: its step is the last of those left.
    /// The cables that go to it come off with it, before it. With how many
    /// steps are off then; `None` where it is off, or no step's.
    fn taken_off(
        &self,
        world: &World,
        facts: &Facts,
        name: &str,
        off: usize,
    ) -> Option<(Self, usize)> {
        let mut steps = instruction_steps(world, &in_order(facts, &self.order));
        let left = steps.len().checked_sub(off)?;
        let at = steps[..left]
            .iter()
            .position(|s| s.placed.iter().chain(&s.cables).any(|p| p == name))?;
        let goes_to = |step: &InstructionStep| {
            step.cables.iter().any(|name| {
                let points = world.cables.get(name).map_or(&[][..], |c| &c.points);
                let mut parts = points.iter().filter_map(|p| p.instance.first());
                parts.any(|part| steps[at].placed.contains(part))
            })
        };
        // (Off it come its cables, then it: put on, it comes first.)
        let (mut last, mut rest) = (vec![steps[at].clone()], Vec::new());
        for (k, step) in steps[..left].iter().enumerate() {
            match k {
                _ if k == at => {}
                _ if goes_to(step) => last.push(step.clone()),
                _ => rest.push(step.clone()),
            }
        }
        let off = off + last.len();
        rest.extend(last);
        rest.extend(steps.split_off(left));
        Some((
            Self {
                order: rest.into_iter().flat_map(|s| s.steps).collect(),
                ..self.clone()
            },
            off,
        ))
    }

    /// The fields while the assembly is taken apart, `off` steps being
    /// off, and the placed parts those put in: each click takes off what a
    /// step puts in, and the steps then go the other way round.
    fn taking_apart(
        &self,
        context: &EditContext<'_>,
        facts: &Facts,
        showing: Showing,
        off: usize,
    ) -> (Widget<Edit<Self, Showing>>, Vec<String>) {
        use workpiece_core::hotkey::Hotkey;
        use workpiece_core::reference::ReferenceKind;
        use workpiece_core::widgets::{Group, ReferenceInput, ToolButton};
        let steps = instruction_steps(context.world, &in_order(facts, &self.order));
        let off = off.min(steps.len());
        let left = steps.len() - off;
        let gone = steps[left..]
            .iter()
            .flat_map(|s| s.placed.iter().chain(&s.cables).cloned())
            .collect();
        let to = move |apart: Option<usize>| Showing { apart, ..showing };
        let field = {
            let (same, world, facts) = (self.clone(), context.world.clone(), facts.clone());
            let take = Rc::new(move |name: Option<&str>| {
                match name.and_then(|name| same.taken_off(&world, &facts, name, off)) {
                    Some((args, off)) => Edit::both(args, to(Some(off))),
                    None => Edit::state(to(Some(off))),
                }
            });
            let part = take.clone();
            ReferenceInput::of_kind("Take off", ReferenceKind::Body, None, move |source| {
                part(source.instance())
            })
            .of_placed(true)
            .or_cable(move |name| take(Some(&name)))
        };
        let said = match left {
            0 => "All of it is apart: put together, the steps go the other way".to_owned(),
            _ => format!("{off} of {} steps off", steps.len()),
        };
        let back = ToolButton::new("step-back", "Put back", Hotkey::shift(','), move || {
            Edit::state(to(Some(off.saturating_sub(1))))
        })
        .with_hint("Put back on what was taken off last")
        .disabled((off == 0).then(|| "Nothing is off".to_owned()));
        let done = ToolButton::new("play", "Done", Hotkey::shift('D'), move || {
            Edit::state(to(None))
        })
        .with_hint("Back to the steps, in the order they go together now");
        let group = Group::new(
            "Take apart",
            vec![
                field.into(),
                back.into(),
                done.into(),
                Widget::Label(Label::new("", said, Mood::Plain)),
            ],
        );
        (group.into(), gone)
    }

    /// The steps as a film shows them (see [`crate::video`]): each the
    /// assembly as it leaves it, what it puts in (by the placed parts'
    /// names), from where, and what its caption says.
    /// `aimed`: each step looked at from where what it puts in shows
    /// best (else from the instructions' camera: quicker, where the
    /// steps are only checked).
    pub fn film_steps(
        &self,
        world: &World,
        facts: &Facts,
        aimed: bool,
    ) -> Vec<crate::video::FilmStep> {
        let mut steps = Vec::new();
        self.shown(world, facts, "", "", None, aimed, &mut steps);
        steps
            .into_iter()
            .map(|s| crate::video::FilmStep {
                caption: s.caption,
                notes: s.notes,
                world: s.world,
                new: s.new,
                laying: s.laying,
                side: s.side,
                view: s.view,
            })
            .collect()
    }

    /// The pages, laid out: of `world` (the assembly as the steps
    /// before this one leave it), its steps as `facts` says.
    pub fn pages(&self, world: &World, facts: &Facts) -> Vec<lay::Page> {
        self.laid(world, facts, false)
    }

    /// The pages, to be written as a PDF: their pictures images already,
    /// what those are made of let go of page by page (the pages of a big
    /// assembly would otherwise fill memory first).
    pub fn pages_to_write(&self, world: &World, facts: &Facts) -> Vec<lay::Page> {
        self.laid(world, facts, true)
    }

    fn laid(&self, world: &World, facts: &Facts, pictured: bool) -> Vec<lay::Page> {
        let cut = (!self.section.is_empty())
            .then(|| world.sections.get(&self.section))
            .flatten();
        let mut steps = Vec::new();
        self.shown(world, facts, "", "", cut, true, &mut steps);
        let pictures: Vec<StepPicture<'_>> = steps
            .iter()
            .map(|step| StepPicture {
                caption: step.caption.clone(),
                notes: step.notes.clone(),
                world: &step.world,
                basis: match step.view {
                    Some(view) => [view.right, view.up, view.towards],
                    None => step.side.basis(),
                },
                key: Some(format!("{}:{}", step.number, step.key)),
                new: step.new.clone(),
                section: step
                    .section
                    .as_ref()
                    .map(|(world, basis, new)| StepSection {
                        world,
                        basis: *basis,
                        new: new.clone(),
                    }),
            })
            .collect();
        let title = if self.title.is_empty() {
            facts.name.clone()
        } else {
            self.title.clone()
        };
        let style = match self.drawn {
            Drawn::Shaded => PictureStyle::Shaded,
            Drawn::Lines => PictureStyle::Lines,
            Drawn::Wireframe => PictureStyle::Wireframe,
        };
        let (long, short) = self.format.sides();
        lay::pages(
            &title,
            &pictures,
            self.per_page.count(),
            style,
            [long, short],
            (self.dpi > 0.0).then_some(self.dpi / 25.4),
            pictured,
        )
    }
}

/// How many steps the instructions of `world` show, as `args` has them:
/// the subassemblies' with them.
pub fn shown_steps(args: &InstructionsArgs, world: &World, facts: &Facts) -> usize {
    let mut steps = Vec::new();
    // (Counted without cutting: the section changes no count.)
    args.shown(world, facts, "", "", None, true, &mut steps);
    steps.len()
}

/// What the parts each step of `world` puts in go through on their way
/// in (`world` is the assembly as its last step leaves it; its steps,
/// as `facts` has them, not those of the subassemblies it places): by
/// the step's id, what is said of it. Each step's parts against what the
/// steps before it put in, and the assembly's own bodies.
pub fn collisions(world: &World, facts: &Facts) -> Vec<(String, String)> {
    let steps = instruction_steps(world, facts);
    if steps.is_empty() {
        return Vec::new();
    }
    // (Its faces as fine as they are drawn anywhere: a bearing in its
    // bore fits to the facets.)
    let mut shape = crate::quick::Shape {
        coarse: 1,
        ..Default::default()
    };
    crate::quick::shape(world, workpiece_core::Pose::IDENTITY, &mut shape);
    let sharp: Vec<Vec<Point3>> = shape
        .runs
        .iter()
        .zip(&shape.smooth)
        .filter(|(_, smooth)| !**smooth)
        .map(|(run, _)| run.clone())
        .collect();
    let own = solids(world)
        - world
            .instances
            .values()
            .map(|i| solids(&i.world))
            .sum::<usize>();
    let mut there: Vec<std::ops::Range<usize>> = std::iter::once(0..own).collect();
    let mut out = Vec::new();
    for step in &steps {
        let new = bodies_of(world, &step.placed);
        let present = |b: usize| there.iter().any(|r| r.contains(&b));
        let ways = crate::way::ways(
            world,
            &shape.triangles,
            &shape.owners,
            &new,
            &sharp,
            &present,
        );
        for way in ways.iter().filter(|w| !w.clashes.is_empty()) {
            let through: Vec<&str> = way
                .clashes
                .iter()
                .map(|c| match c.with.as_str() {
                    "" => "the assembly's own body",
                    with => with,
                })
                .collect();
            use workpiece_core::world::Approach;
            let how = match world.instances.get(&way.part).map(|i| &i.assembling.way) {
                Some(Approach::Own { either: true, .. }) => {
                    "along its first mate's axis, from either side"
                }
                Some(Approach::Found) | None => "on every way in tried",
                Some(_) => "on the way its step says it goes in",
            };
            out.push((
                step.steps[0].clone(),
                format!(
                    "collision: {} goes through {} {how}",
                    way.part,
                    through.join(", ")
                ),
            ));
        }
        there.extend(new);
    }
    out
}

/// What shows while the instructions are edited: their steps played in
/// the 3D view one after another, as their film shows them, or their
/// pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Showing {
    /// Whether the pages show (else the steps play in the 3D view).
    pub pages: bool,
    /// Which page shows (from 0).
    pub page: usize,
    /// Which step plays first (from 0).
    pub step: usize,
    /// Whether the steps stand still, the step shown with its parts in.
    pub paused: bool,
    /// While the assembly is taken apart to say the order of the steps:
    /// how many of them are off, the last first.
    pub apart: Option<usize>,
}

impl Operation for InstructionsArgs {
    const KIND: &'static str = "Instructions";
    type EditState = Showing;

    fn output(&self) -> bool {
        true
    }

    fn make<'a>(&'a self, _id: &'a str, _: &dyn Builder) -> anyhow::Result<Made<'a>> {
        Ok(Made::default())
    }

    /// The steps it names: their order, and those with a note or a camera
    /// of their own (a subassembly's after the step that places it).
    fn follow(&mut self, from: &str, to: &str) {
        let named = self
            .order
            .iter_mut()
            .chain(self.notes.iter_mut().map(|n| &mut n.step))
            .chain(self.cameras.iter_mut().map(|c| &mut c.step));
        for step in named {
            if let Some(rest) = step.strip_prefix(from)
                && (rest.is_empty() || rest.starts_with('/'))
            {
                *step = format!("{to}{rest}");
            }
        }
        if self.section == from {
            to.clone_into(&mut self.section);
        }
    }

    fn summary(&self) -> String {
        format!(
            "{}, {}, {}",
            self.per_page.label(),
            self.drawn.label(),
            self.format.label()
        )
    }

    /// Its steps play in the 3D view, or its pages show in place of the
    /// model, one at a time; the fields over them, and its pages as a PDF
    /// and its film as a video to write.
    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        showing: &Showing,
    ) -> EditVisualization<Edit<Self, Showing>> {
        let facts = context.parts.facts();
        let showing = *showing;
        use workpiece_core::hotkey::Hotkey;
        use workpiece_core::widgets::{Group, TextInput, ToolButton};
        let mut fields: Vec<Widget<Edit<Self, Showing>>> =
            workpiece_core::Arguments::fields(self, context)
                .into_iter()
                .map(|w| w.map(Edit::args))
                .collect();
        // (In groups: the fields of each stacked, not each a column of
        // its own.)
        let mut groups: Vec<Widget<Edit<Self, Showing>>> = match <[_; 8]>::try_from(fields) {
            Ok(
                [
                    title,
                    steps,
                    drawn,
                    looking,
                    paper,
                    section,
                    subassemblies,
                    dpi,
                ],
            ) => vec![
                Group::new("Pages", vec![title, paper, steps]).into(),
                Group::new("Pictures", vec![drawn, looking, dpi]).into(),
                Group::new("Contents", vec![section, subassemblies]).into(),
            ],
            Err(all) => {
                fields = all;
                vec![Group::new("Instructions", fields).into()]
            }
        };
        let show = workpiece_core::widgets::Choice::new(
            "Show",
            vec!["Steps in 3D".to_owned(), "Pages".to_owned()],
            usize::from(showing.pages),
            move |i| {
                Edit::state(Showing {
                    pages: i == 1,
                    ..showing
                })
            },
        )
        .with_icon("instructions")
        .into();
        let exports = exports(self, context.world, &facts);
        if let Some(off) = showing.apart {
            let (group, gone) = self.taking_apart(context, &facts, showing, off);
            let mut shown = EditVisualization::new(VBox::new(vec![group]), BTreeMap::new());
            shown.off = gone;
            return shown;
        }
        if !showing.pages {
            // The steps, played in the 3D view: worked out beside the
            // interface (each part's way in is looked for).
            let shots = shots_beside(self, context.world, &facts);
            // (Which steps there are is known at once, before how they look
            // is: the step shown stays the one shown meanwhile.)
            let mut keys = Vec::new();
            self.shown_keys(context.world, &facts, "", &mut keys);
            let count = keys.len();
            let at = showing.step.min(count.saturating_sub(1));
            let to = move |step: usize| {
                Edit::state(Showing {
                    step,
                    paused: true,
                    ..showing
                })
            };
            // (Played, the view says which step shows: the dialog does
            // not know.)
            let said = match &shots {
                _ if showing.paused => format!("{} / {count}", at + 1),
                Some(_) => format!("{count} steps, playing"),
                None => "being worked out…".to_owned(),
            };
            let play = move || {
                Edit::state(Showing {
                    step: at,
                    paused: !showing.paused,
                    ..showing
                })
            };
            // The step shown, put together earlier or later than it is: a
            // step of a subassembly is moved in the subassembly.
            let key = keys.get(at).cloned().unwrap_or_default();
            let mover = |later: bool| {
                let moved = self.moved(context.world, &facts, &key, later);
                let why = if key.contains('/') {
                    Some("It is a step of a part placed: open that part to move it".to_owned())
                } else if !showing.paused {
                    Some("Pause at the step to move first".to_owned())
                } else if moved.is_none() {
                    let last = keys.iter().rposition(|k| !k.contains('/'));
                    let first = keys.iter().position(|k| !k.contains('/'));
                    let end = if later { last } else { first };
                    Some(match later {
                        _ if end != Some(at) => {
                            "A wire is laid once the parts it goes to are in".to_owned()
                        }
                        true => "It is the last step".to_owned(),
                        false => "It is the first step".to_owned(),
                    })
                } else {
                    None
                };
                // (On to where the step is then: it stays the one shown.)
                let then = moved.as_ref().map_or(at, |moved| {
                    let mut keys = Vec::new();
                    moved.shown_keys(context.world, &facts, "", &mut keys);
                    keys.iter().position(|k| *k == key).unwrap_or(at)
                });
                let (icon, label, hotkey) = match later {
                    true => ("step-later", "Later", Hotkey::shift('L')),
                    false => ("step-earlier", "Earlier", Hotkey::shift('E')),
                };
                let same = self.clone();
                ToolButton::new(icon, label, hotkey, move || {
                    Edit::both(
                        moved.clone().unwrap_or_else(|| same.clone()),
                        Showing {
                            step: then,
                            ..showing
                        },
                    )
                })
                .with_hint(match later {
                    true => "Put the parts of the step shown in one step later. The part's own steps stay as they are",
                    false => "Put the parts of the step shown in one step earlier. The part's own steps stay as they are",
                })
                .disabled(why)
            };
            let (earlier, later) = (mover(false), mover(true));
            let apart =
                ToolButton::new("take-apart", "Take apart", Hotkey::shift('A'), move || {
                    Edit::state(Showing {
                        apart: Some(0),
                        ..showing
                    })
                })
                .with_hint(
                    "Say the order by taking the assembly apart: click its parts off one after another, and the steps put them on the other way round",
                );
            groups
                .push(Group::new("Order", vec![apart.into(), earlier.into(), later.into()]).into());
            // What is said under the caption of the step shown.
            let said_of: Widget<Edit<Self, Showing>> = if showing.paused && !key.is_empty() {
                let same = self.clone();
                TextInput::new("Note", self.note_of(&key), move |text| {
                    Edit::args(same.noted(&key, &text))
                })
                .multiline()
                .into()
            } else {
                let why = "Pause at a step to write how it is done".to_owned();
                Widget::Label(Label::new("", why, Mood::Plain))
            };
            groups.push(Group::new("Said of the step", vec![said_of]).into());
            groups.push(
                Group::new(
                    "Show",
                    vec![
                        ToolButton::new("step-back", "Step back", Hotkey::shift(','), move || {
                            to(at.saturating_sub(1))
                        })
                        .into(),
                        ToolButton::new("step-on", "Step on", Hotkey::shift('.'), move || {
                            to((at + 1).min(count.saturating_sub(1)))
                        })
                        .into(),
                        match showing.paused {
                            true => ToolButton::new("play", "Play", Hotkey::shift('P'), play),
                            false => ToolButton::new("pause", "Pause", Hotkey::shift('P'), play),
                        }
                        .into(),
                        show,
                        Widget::Label(Label::new("Step", said, Mood::Plain)),
                    ],
                )
                .into(),
            );
            let mut shown = EditVisualization::new(VBox::new(groups), BTreeMap::new());
            shown.playback = Some(match shots {
                Some(shots) => workpiece_core::playback::Playback::Shots {
                    shots,
                    from: at,
                    playing: !showing.paused,
                },
                None => workpiece_core::playback::Playback::Preparing,
            });
            shown.exports = exports;
            return shown;
        }
        // (Laid out beside the interface: an arm's forty steps of
        // pictures take minutes. Until then, a blank page says so.)
        let pages = match pages_beside(self, context.world, &facts) {
            Some(pages) => pages,
            None => Rc::new(vec![lay::Page {
                size: [210.0, 297.0],
                wide: 0.5,
                problems: vec!["Being laid out…".to_owned()],
                ..lay::Page::default()
            }]),
        };
        let at = showing.page.min(pages.len().saturating_sub(1));
        let count = pages.len();
        let to = move |page: usize| Edit::state(Showing { page, ..showing });
        groups.push(
            Group::new(
                "Show",
                vec![
                    ToolButton::new("step-back", "Page back", Hotkey::shift(','), move || {
                        to(at.saturating_sub(1))
                    })
                    .into(),
                    ToolButton::new("step-on", "Page on", Hotkey::shift('.'), move || {
                        to((at + 1).min(count.saturating_sub(1)))
                    })
                    .into(),
                    show,
                    Widget::Label(Label::new(
                        "Page",
                        format!("{} / {count}", at + 1),
                        Mood::Plain,
                    )),
                ],
            )
            .into(),
        );
        let mut shown = EditVisualization::new(VBox::new(groups), BTreeMap::new());
        shown.placement = Placement::Workbench;
        let laid = &pages[at];
        let mut board = Board::new(laid.size, Rc::new(crate::bench::ink_of(laid)), |_| None);
        board.exports = exports;
        shown.board = Some(board);
        shown
    }
}

/// The files instructions `args` of `world` are written as: their pages
/// as one PDF, and (where films are made: not in a browser) their film.
fn exports(args: &InstructionsArgs, world: &Arc<World>, facts: &Facts) -> Vec<Export> {
    let (a, w, f) = (args.clone(), world.clone(), facts.clone());
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut all = vec![Export {
        label: "PDF",
        extension: "pdf",
        write: Rc::new(move || {
            let pages = a.pages_to_write(&w, &f);
            let sheets: Vec<&lay::Page> = pages.iter().collect();
            Ok(lay::pdf_pages(&sheets))
        }),
    }];
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (a, w, f) = (args.clone(), world.clone(), facts.clone());
        all.push(Export {
            label: "Video",
            extension: "mp4",
            write: Rc::new(move || {
                let steps = a.film_steps(&w, &f, true);
                let out = std::env::temp_dir()
                    .join(format!("workpiece-instructions-{}.mp4", std::process::id()));
                let written = crate::video::encode(&steps, &crate::video::Film::default(), &out);
                let bytes = written.and_then(|_| Ok(std::fs::read(&out)?));
                let _ = std::fs::remove_file(&out);
                bytes
            }),
        });
    }
    all
}

/// Instructions, the model they are of, and what was made of them, once it
/// was.
type Wanted<T> = (InstructionsArgs, Arc<World>, Facts, Option<Arc<T>>);

/// What is worked out beside the interface from instructions, and what came
/// of it once it did. One at a time: what is asked for while one is worked
/// on waits, and only the last asked for is worked out after it (each letter
/// of a title typed asks anew).
struct Beside<T> {
    asked: Option<Wanted<T>>,
    /// Whether a thread is at it.
    busy: bool,
}

type Shared<T> = std::sync::Mutex<Beside<T>>;

impl<T: Send + Sync + 'static> Beside<T> {
    const fn new() -> Shared<T> {
        std::sync::Mutex::new(Self {
            asked: None,
            busy: false,
        })
    }

    fn at(of: &Shared<T>) -> std::sync::MutexGuard<'_, Self> {
        of.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn is(&self, args: &InstructionsArgs, world: &Arc<World>, facts: &Facts) -> bool {
        self.asked
            .as_ref()
            .is_some_and(|(a, w, f, _)| a == args && Arc::ptr_eq(w, world) && f == facts)
    }

    /// Whether what was asked for last is not there yet.
    fn waited_for(of: &Shared<T>) -> bool {
        Self::at(of).asked.as_ref().is_some_and(|a| a.3.is_none())
    }

    /// What `work` makes of the instructions, if it is there; else it is
    /// asked for.
    fn get(
        of: &'static Shared<T>,
        (args, world, facts): (&InstructionsArgs, &Arc<World>, &Facts),
        work: fn(&InstructionsArgs, &World, &Facts) -> T,
    ) -> Option<Arc<T>> {
        let mut kept = Self::at(of);
        if kept.is(args, world, facts) {
            return kept.asked.as_ref()?.3.clone();
        }
        kept.asked = Some((args.clone(), world.clone(), facts.clone(), None));
        if std::mem::replace(&mut kept.busy, true) {
            return None;
        }
        drop(kept);
        let spawned = std::thread::Builder::new()
            .name("instructions".into())
            .spawn(move || {
                loop {
                    let next = {
                        let mut kept = Self::at(of);
                        let next = kept.asked.clone().filter(|a| a.3.is_none());
                        kept.busy = next.is_some();
                        next
                    };
                    let Some((a, w, f, _)) = next else { return };
                    // (Were it to go wrong, the next still gets its turn.)
                    let made =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&a, &w, &f)));
                    let mut kept = Self::at(of);
                    if kept.is(&a, &w, &f) {
                        match made {
                            Ok(made) => {
                                if let Some(asked) = &mut kept.asked {
                                    asked.3 = Some(Arc::new(made));
                                }
                            }
                            Err(_) => kept.asked = None,
                        }
                        drop(kept);
                        crate::bench::laid_beside_done();
                    }
                }
            });
        if spawned.is_err() {
            let made = Arc::new(work(args, world, facts));
            let mut kept = Self::at(of);
            kept.busy = false;
            kept.asked = Some((
                args.clone(),
                world.clone(),
                facts.clone(),
                Some(made.clone()),
            ));
            return Some(made);
        }
        None
    }
}

static SHOTS: Shared<Vec<workpiece_core::playback::Shot>> = Beside::new();
static PAGES: Shared<Vec<lay::Page>> = Beside::new();

/// The steps of `args` as the 3D view plays them, of the model `world`,
/// worked out on a thread of their own and kept: `None` while they are
/// being worked out (asked for, if they were not yet).
fn shots_beside(
    args: &InstructionsArgs,
    world: &Arc<World>,
    facts: &Facts,
) -> Option<Arc<Vec<workpiece_core::playback::Shot>>> {
    let work =
        |a: &InstructionsArgs, w: &World, f: &Facts| crate::video::shots(a.film_steps(w, f, true));
    if cfg!(target_arch = "wasm32") || crate::bench::at_once() {
        return Some(Arc::new(work(args, world, facts)));
    }
    Beside::get(&SHOTS, (args, world, facts), work)
}

/// Whether instructions are being laid out beside the interface.
pub(crate) fn laying_out() -> bool {
    Beside::waited_for(&PAGES) || Beside::waited_for(&SHOTS)
}

/// The pages of `args`, of the model `world`, laid out on a thread of
/// their own and kept: `None` while they are being laid out (asked for,
/// if they were not yet).
fn pages_beside(
    args: &InstructionsArgs,
    world: &Arc<World>,
    facts: &Facts,
) -> Option<Rc<Vec<lay::Page>>> {
    if cfg!(target_arch = "wasm32") {
        return Some(Rc::new(args.pages(world, facts)));
    }
    let get = || Beside::get(&PAGES, (args, world, facts), InstructionsArgs::pages);
    let mut pages = get();
    // A short document shows at once: waited for a little.
    for _ in 0..20 {
        if pages.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
        pages = get();
    }
    pages.map(|pages| Rc::new((*pages).clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use workpiece_core::world::Instance;

    #[test]
    fn a_part_and_its_screws_are_steps_of_their_own_and_a_pattern_goes_with_its_first() {
        let mut world = World::new();
        let part = Arc::new(World::new());
        for name in [
            "housing",
            "cover",
            "cover_screw",
            "cover_screws/2",
            "cover_screws/3",
            "bolt",
            "bolt_1",
        ] {
            world.instances.insert(
                name.into(),
                Instance {
                    pose: workpiece_core::Pose::IDENTITY,
                    world: part.clone(),
                    fixed: true,
                    assembling: Default::default(),
                },
            );
        }
        let facts = Facts {
            steps: [
                "housing",
                "section",
                "cover",
                "cover_screw",
                "cover_screws",
                "bolt",
                "bolt_1",
            ]
            .map(|id| ("AddPart", id.to_owned()))
            .to_vec(),
            ..Facts::default()
        };
        let steps = instruction_steps(&world, &facts);
        let firsts: Vec<&str> = steps.iter().map(|s| s.steps[0].as_str()).collect();
        assert_eq!(firsts, ["housing", "cover", "cover_screw", "bolt"]);
        assert_eq!(
            steps[2].placed.len(),
            3,
            "the screw and its pattern's copies"
        );
        assert_eq!(
            caption("3", &steps[2], &facts, &world),
            "3   3 × cover_screw"
        );
        // A pattern that is a step of its own is called what it copies.
        let named = Facts {
            placed: [("bolt".to_owned(), "BOLT 5".to_owned())].into(),
            ..facts.clone()
        };
        let own = InstructionStep {
            steps: vec!["cover_screws".into()],
            placed: vec!["cover_screws/2".into(), "cover_screws/3".into()],
            cables: Vec::new(),
        };
        assert_eq!(caption("5", &own, &named, &world), "5   2 × BOLT 5");
        // The pages: four steps on one page of four.
        let pages = InstructionsArgs::default().pages(&world, &facts);
        assert_eq!(pages.len(), 1);
        // Put together in another order than the part's steps have: the
        // screws go where their first is, what is not named comes after,
        // and a name of no step is passed over.
        let args = InstructionsArgs {
            order: ["cover", "gone", "housing"].map(str::to_owned).to_vec(),
            ..InstructionsArgs::default()
        };
        let keys = |args: &InstructionsArgs| {
            let mut keys = Vec::new();
            args.shown_keys(&world, &facts, "", &mut keys);
            keys
        };
        assert_eq!(keys(&args), ["cover", "housing", "cover_screw", "bolt"]);
        let shown: Vec<String> = args
            .film_steps(&world, &facts, false)
            .into_iter()
            .map(|s| s.caption)
            .collect();
        assert_eq!(shown[0], "1   cover");
        // One step earlier, and later; not past the ends.
        let moved = args
            .moved(&world, &facts, "cover_screw", false)
            .expect("moved");
        assert_eq!(keys(&moved), ["cover", "cover_screw", "housing", "bolt"]);
        let back = moved
            .moved(&world, &facts, "cover_screw", true)
            .expect("moved");
        assert_eq!(keys(&back), keys(&args));
        assert!(args.moved(&world, &facts, "cover", false).is_none());
        assert!(args.moved(&world, &facts, "bolt", true).is_none());
        // What is said of a step: a line a note, in the place it had, and
        // none where it is empty.
        let noted = args.noted("cover", "Grease the seal.\nTighten crosswise.");
        let noted = noted.noted("bolt", "Last.");
        assert_eq!(
            noted.note_of("cover"),
            "Grease the seal.\nTighten crosswise."
        );
        let noted = noted.noted("cover", "Dry.\n");
        assert_eq!(noted.note_of("cover"), "Dry.\n", "a line begun is kept");
        assert_eq!(noted.notes[0].step, "cover");
        let shown = noted.film_steps(&world, &facts, false);
        assert_eq!(shown[0].notes, ["Dry."]);
        assert_eq!(noted.noted("cover", "").noted("bolt", ""), args);
        // A step renamed keeps its place.
        let mut renamed = args.clone();
        renamed.follow("cover", "lid");
        assert_eq!(renamed.order, ["lid", "gone", "housing"]);
    }

    #[test]
    fn a_subassemblys_steps_come_before_the_step_that_places_it_numbered_under_it() {
        let part = Arc::new(World::new());
        let instance = |world: Arc<World>| Instance {
            pose: workpiece_core::Pose::IDENTITY,
            world,
            fixed: true,
            assembling: Default::default(),
        };
        // The housing assembly: the housing, the stator pressed in.
        let mut sub = World::new();
        for name in ["housing", "stator"] {
            sub.instances.insert(name.into(), instance(part.clone()));
        }
        let sub_facts = Facts {
            steps: ["housing", "stator"]
                .map(|id| ("AddPart", id.to_owned()))
                .to_vec(),
            ..Facts::default()
        };
        // The drive unit: the bulkhead, the housing assembly over it, its screws.
        let mut world = World::new();
        world
            .instances
            .insert("bulkhead".into(), instance(part.clone()));
        world
            .instances
            .insert("housing_asm".into(), instance(Arc::new(sub)));
        world
            .instances
            .insert("screw".into(), instance(part.clone()));
        let facts = Facts {
            steps: ["bulkhead", "housing_asm", "screw"]
                .map(|id| ("AddPart", id.to_owned()))
                .to_vec(),
            parts: [("housing_asm".to_owned(), sub_facts)].into(),
            ..Facts::default()
        };
        let args = InstructionsArgs {
            notes: vec![StepNote {
                step: "housing_asm/stator".into(),
                text: "Heat the housing to 100 °C.".into(),
            }],
            cameras: vec![StepCamera {
                step: "housing_asm/stator".into(),
                side: Side::IsometricBelowFrontLeft,
            }],
            ..InstructionsArgs::default()
        };
        let mut shown = Vec::new();
        args.shown(&world, &facts, "", "", None, true, &mut shown);
        let numbers: Vec<&str> = shown.iter().map(|s| s.number.as_str()).collect();
        assert_eq!(numbers, ["1", "2.1", "2.2", "2", "3"]);
        assert_eq!(shown[2].notes, ["Heat the housing to 100 °C."]);
        assert_eq!(shown[2].side, Side::IsometricBelowFrontLeft);
        assert_eq!(
            shown[2].world.instances.len(),
            2,
            "the subassembly, both its parts"
        );
        assert!(
            shown[3].notes.is_empty(),
            "a note of the subassembly's step is its own"
        );
        assert_eq!(shown_steps(&args, &world, &facts), 5);
        let flat = InstructionsArgs {
            subassemblies: false,
            ..args
        };
        assert_eq!(shown_steps(&flat, &world, &facts), 3);
    }

    #[test]
    fn of_all_that_is_asked_for_while_one_is_worked_on_only_the_last_is_made() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static MADE: AtomicUsize = AtomicUsize::new(0);
        static AT_WORK: AtomicUsize = AtomicUsize::new(0);
        static KEPT: Shared<String> = Beside::new();
        fn work(args: &InstructionsArgs, _: &World, _: &Facts) -> String {
            assert_eq!(AT_WORK.fetch_add(1, Ordering::SeqCst), 0);
            std::thread::sleep(std::time::Duration::from_millis(40));
            MADE.fetch_add(1, Ordering::SeqCst);
            AT_WORK.fetch_sub(1, Ordering::SeqCst);
            args.title.clone()
        }
        let (world, facts) = (Arc::new(World::new()), Facts::default());
        let mut args = InstructionsArgs::default();
        for letter in "A LONG TITLE".chars() {
            args.title.push(letter);
            assert!(Beside::get(&KEPT, (&args, &world, &facts), work).is_none());
        }
        let made = (0..200).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(5));
            Beside::get(&KEPT, (&args, &world, &facts), work)
        });
        assert_eq!(made.as_deref().map(String::as_str), Some("A LONG TITLE"));
        assert!(MADE.load(Ordering::SeqCst) <= 2);
        assert!(!Beside::waited_for(&KEPT));
    }
}
