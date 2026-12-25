//! The model's side of the viewport: the camera, what is built and
//! rasterized for the active part, and what is under the pointer.

use std::sync::Arc;

use workpiece_core::world::Visibility;
use workpiece_core::{Pose, World};
use workpiece_part::{Cancel, Engine, Workspace};
use workpiece_rasterize::{Drawing, Scenes, Style};

use super::Camera;
use super::camera::Transition;
use super::focus::locate;
use crate::picking::Candidate;

/// What the viewport shows: the focused part built up to the edited step
/// (or the scrubber, or its end) in color, and the parts around it as
/// ghosts.
#[derive(Debug, Clone, Default)]
pub struct Shown {
    /// The focused part, pickable, in the active part's coordinates.
    pub scene: Arc<Drawing>,
    /// The parts the focused part is placed in, up to where it is placed.
    pub ghosts: Arc<Drawing>,
    /// The world the edited step is applied to, in the focused part's
    /// coordinates: what its references resolve in. Without an edit, the
    /// shown world.
    pub before: Arc<World>,
    /// The focused part's world as shown, in its own coordinates: what is
    /// picked.
    pub world: Arc<World>,
    /// What of it is hidden.
    pub visibility: Visibility,
    /// What it is shown cut open by, in its own coordinates: what that
    /// takes away is not picked either.
    pub cut: Option<workpiece_core::world::Cutting>,
    /// Where the focused part sits in the active part.
    pub pose: Pose,
    /// Why something could not be built.
    pub error: Option<String>,
    /// The focused part's step that failed, by its id, and why.
    pub failed: Option<(String, String)>,
    /// The focused part's cache as the build left it: what its operations
    /// worked out, to keep with the part.
    pub cache: Option<workpiece_core::Cache>,
    /// The references of the part's steps that lost what they named
    /// and were found again: its program follows them.
    pub repaired: Vec<workpiece_part::Repair>,
    /// The bodies of each part the focused part places, by its path
    /// and variant: what a dialog offers to take along of it.
    pub placed: std::collections::BTreeMap<(String, Option<String>), Vec<String>>,
    /// The same parts, each built whole: what is shown of a body of one
    /// that the step placing it leaves out.
    pub whole: std::collections::BTreeMap<(String, Option<String>), Arc<World>>,
    /// What became of the focused part's outputs, made of its program
    /// whole, by their ids: why each that could not be made could not.
    /// Empty where less than the whole program is shown (scrubbed back,
    /// a step of it edited): they are of the part whole.
    pub outputs: std::collections::BTreeMap<String, String>,
    /// The focused part, by its path, with all its steps, as it was built
    /// last (none: it could not be). While a step is edited it stays what
    /// it was: the steps after that one are built again once the edit is
    /// done.
    pub whole_part: Option<(String, Option<Arc<World>>)>,
}

/// Where the pointer is in the viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerAt {
    /// Pixels from the viewport's top left.
    pub position: [f32; 2],
    /// The viewport's size in pixels.
    pub size: [f32; 2],
}

/// A placed part being moved by the pointer.
#[derive(Debug, Clone, PartialEq)]
pub struct Moving {
    /// The path of the part whose assembly is solved: the one the moved
    /// instance is placed in.
    pub part: String,
    /// The instances from the shown world down to that assembly.
    pub within: Vec<String>,
    /// The instance moved.
    pub instance: String,
    /// The point of it the pointer holds, in its coordinates.
    pub local: workpiece_core::math::Point3,
    /// Where that point was when it was grabbed, in the view's
    /// coordinates: the pointer moves it in the plane through there
    /// that faces the view.
    pub grabbed: workpiece_core::math::Point3,
}

/// What the pointer is doing with its left button down: one of these,
/// never two.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Gesture {
    /// Nothing: the button is up, or went down on nothing.
    #[default]
    Idle,
    /// The button went down and the pointer has not moved yet: what was
    /// under it then, and where — what a drag grabs, and where it
    /// starts.
    Pressed {
        /// What was under the pointer.
        on: Candidate,
        /// Where the pointer was.
        at: PointerAt,
    },
    /// A handle is dragged.
    Handle {
        /// The handle.
        handle: Candidate,
        /// For a gizmo: where it was and where the pointer was when the
        /// drag started, and how much it has scaled since.
        gizmo: Option<GizmoDrag>,
    },
    /// A placed part is moved.
    Part(Moving),
}

impl Gesture {
    /// Whether it changes the model step by step as the pointer moves:
    /// those steps are one change to undo.
    pub fn continues(&self) -> bool {
        matches!(self, Gesture::Handle { .. } | Gesture::Part(_))
    }
}

/// The viewport's state.
#[derive(Debug, Clone, Default)]
pub struct Viewport {
    /// The camera, as it is now.
    pub camera: Camera,
    /// Where the camera is going, while it is on its way to a new view.
    pub transition: Option<Transition>,
    /// What is built and shown.
    pub shown: Shown,
    /// The pointer, while it is over the viewport.
    pub pointer: Option<PointerAt>,
    /// The viewport's size in pixels.
    pub size: [f32; 2],
    /// What is under the pointer and may be picked, in picking order.
    pub candidates: Vec<Candidate>,
    /// The current candidate, cycled with the right mouse button.
    pub candidate: usize,
    /// The ray the pointer was at when cycling went past the edited step's
    /// handles, on to the canvas under them: while it rests there, they
    /// are not in the way.
    pub past_grips: Option<workpiece_core::Ray>,
    /// What the pointer is doing with its button down.
    pub gesture: Gesture,
    /// What the edited step's gizmo does.
    pub gizmo: workpiece_core::handles::GizmoKind,
    /// While something is moved, turned or scaled from the keyboard (the
    /// gesture is that of its gizmo, with no button down): what is typed.
    pub keyed: Option<super::gizmo::Keyed>,
    /// How everything was when the gizmo that is held was taken hold of.
    pub(crate) before: Option<super::gizmo::Before>,
    /// Whether the button went down to keep what was moved from the
    /// keyboard: what follows of that click does nothing more.
    pub(crate) spent: bool,
    /// What the point moved or placed snapped to last, while it shows.
    pub snapped: Option<workpiece_core::handles::Snap>,
}

/// A drag of a gizmo, from where it started: moves and turns are worked
/// out from there (snapped where the pointer is), not step by step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GizmoDrag {
    /// The gizmo's pose when the drag started.
    pub pose: workpiece_core::Pose,
    /// Where the pointer was.
    pub at: PointerAt,
    /// Where it took the gizmo.
    pub now: workpiece_core::Pose,
    /// How far it turned it, in radians.
    pub angle: f64,
    /// How much it has scaled along each axis since.
    pub factors: workpiece_core::math::Point3,
}

impl Viewport {
    /// The handle being dragged.
    pub fn dragging(&self) -> Option<&Candidate> {
        match &self.gesture {
            Gesture::Handle { handle, .. } => Some(handle),
            _ => None,
        }
    }

    /// The placed part the pointer is moving.
    pub fn moving(&self) -> Option<&Moving> {
        match &self.gesture {
            Gesture::Part(moving) => Some(moving),
            _ => None,
        }
    }

    /// The gizmo being dragged, as it was when the drag started.
    pub fn gizmo_drag(&self) -> Option<GizmoDrag> {
        match &self.gesture {
            Gesture::Handle { gizmo, .. } => *gizmo,
            _ => None,
        }
    }

    /// The current candidate under the pointer.
    pub fn hovered(&self) -> Option<&Candidate> {
        self.candidates.get(self.candidate)
    }
}

/// The step a build failed at, and why.
fn failing(e: &anyhow::Error) -> Option<(String, String)> {
    let step = e.downcast_ref::<workpiece_part::StepFailed>()?;
    Some((step.0.clone(), format!("{e:#}")))
}

/// Builds what the viewport shows of the part at `active`, focused on the
/// placed part at `focus`: up to the step `editing` (its last id, in the
/// focused part) with and without it, or up to `scrub` steps. Without
/// `preview`, the edited step is not applied. The active part shows as
/// its `variant`.
///
/// While a step is edited, those after it are not built: they show as
/// they are in the part as it `was` built whole last, if it was.
///
/// The ghosts are everything else: each part the focus is placed in,
/// whole but for the step placing it, and what the focused part's later
/// steps add (what they build that the shown world, by name, has not).
#[allow(clippy::too_many_arguments)]
pub(crate) fn shown(
    scenes: &Scenes,
    engine: &Engine,
    cancel: &Cancel,
    workspace: &Arc<Workspace>,
    active: &str,
    focus: &[String],
    editing: Option<&str>,
    scrub: Option<usize>,
    preview: bool,
    variant: Option<&str>,
    visibility: &dyn Fn(&str, &World) -> Visibility,
    display: super::display::Display,
    was: Option<(String, Option<Arc<World>>)>,
) -> Shown {
    let mut shown = Shown::default();
    let mut errors = Vec::new();
    let located = match locate(workspace, active, focus) {
        Ok(located) => located,
        Err(e) => {
            shown.error = Some(format!("{e:#}"));
            return shown;
        }
    };
    // The focused part shows as the variant it is placed as; the active
    // part itself as the variant asked for.
    let variant = located
        .variant
        .as_deref()
        .or(variant.filter(|_| focus.is_empty()));
    let mut ghosts = Drawing::default();
    let ghost = |ghosts: &mut Drawing, world: &World, pose, hide: &Visibility| {
        ghosts.extend(scenes.draw(world, pose, Style::Ghost, hide));
    };
    // A section of a part around the focused one (an assembly's, while one
    // of its parts is edited) still cuts: found in the nearest part on the
    // way that has it, as it cuts in that part, and moved into the
    // focused part's own frame.
    let around = |name: &str| {
        located.contexts.iter().rev().find_map(|context| {
            let built = engine.build(workspace, &context.part, None, &|_| true, cancel);
            let cutting = built.ok()?.world.sections.get(name)?.clone();
            Some(cutting.moved(located.pose.inverse() * context.pose))
        })
    };
    let outer = display
        .cut
        .as_deref()
        .filter(|_| !located.contexts.is_empty())
        .and_then(around);
    let program = workspace
        .part(&located.part)
        .map(|p| &p.program[..])
        .unwrap_or_default();
    let edited = editing.and_then(|id| program.iter().position(|op| op.id() == id));
    // (An output edited is of the program whole, whatever the scrubber
    // says.)
    let output_edited =
        editing.is_some_and(|id| workspace.part(&located.part).is_ok_and(|p| p.is_output(id)));
    let steps = match (edited, output_edited) {
        (Some(at), _) => at,
        (None, true) => program.len(),
        (None, false) => scrub.unwrap_or(program.len()).min(program.len()),
    };
    let mut first = None;
    let mut repaired = Vec::new();
    let before = match engine.build(workspace, &located.part, variant, &|i| i < steps, cancel) {
        Ok(built) => {
            // The outputs, of the program whole where it is shown whole.
            if edited.is_none() && steps >= program.len() {
                match engine.outputs(workspace, &located.part, variant, &built) {
                    Ok(made) => {
                        shown.outputs = made
                            .into_iter()
                            .filter_map(|(id, said)| Some((id, said.err()?)))
                            .collect();
                    }
                    Err(e) => errors.push(format!("{e:#}")),
                }
            }
            first = Some(built.cache);
            repaired = built.repaired;
            built.world
        }
        Err(e) => {
            shown.failed = failing(&e);
            errors.push(format!("{e:#}"));
            Arc::new(World::new())
        }
    };
    // The build that shows what is edited also leaves what it worked out.
    let mut cache = None;
    // What the step edited got, where it failed after it had made
    // something: shown in red over the part.
    let mut attempted: Option<Arc<World>> = None;
    let after = match edited {
        Some(step) if preview => {
            match engine.build(workspace, &located.part, variant, &|i| i <= step, cancel) {
                Ok(built) => {
                    // (The step edited, left out of the build — the part it
                    // places cannot be read — fails as it is edited.)
                    if let Some(id) = program.get(step).map(|op| op.id())
                        && let Some(why) = built.world.warnings.get(id)
                        && let Some(why) = why.iter().find(|w| w.starts_with("left out: "))
                    {
                        errors.push(why.trim_start_matches("left out: ").to_owned());
                    }
                    cache = Some(built.cache);
                    built.world
                }
                Err(e) => {
                    shown.failed = shown.failed.take().or_else(|| failing(&e));
                    errors.push(format!("{e:#}"));
                    attempted = workpiece_core::Attempted::in_error(&e).map(|a| a.world.clone());
                    before.clone()
                }
            }
        }
        _ => before.clone(),
    };
    // The part whole: what shows, if that is all of it; while a step is
    // edited, as it was (built, if it never was); else built.
    let shown_steps = edited.map_or(steps, |step| step + 1);
    let failed = !errors.is_empty();
    let known = was;
    let was = known
        .clone()
        .filter(|(part, _)| edited.is_some() && *part == located.part);
    let whole = std::cell::OnceCell::new();
    let whole_part = || -> Result<Arc<World>, String> {
        let make = || {
            if shown_steps >= program.len() {
                return Ok(after.clone());
            }
            if let Some((_, world)) = &was {
                return world.clone().ok_or_else(String::new);
            }
            engine
                .build(workspace, &located.part, variant, &|_| true, cancel)
                .map(|built| built.world)
                .map_err(|e| format!("{e:#}"))
        };
        whole.get_or_init(make).clone()
    };
    // What the view is cut open by, in the focused part's frame: the plane a sketch is drawn on, a
    // section of the focused part, or one of a part around it. The ghosts are cut by it too.
    let named = display
        .cut
        .as_ref()
        .and_then(|name| after.sections.get(name))
        .cloned();
    // (A section the steps shown have not made yet — scrubbed back, or a step before it edited —
    // still cuts, as the part's later step makes it; else one of a part around it.)
    let later = display
        .cut
        .as_deref()
        .filter(|name| !after.sections.contains_key(*name))
        .and_then(|name| whole_part().ok()?.sections.get(name).cloned());
    let fallback = later.or_else(|| outer.clone());
    let focus_cut = display.plane.clone().or(named).or_else(|| fallback.clone());
    let cut_open = |world: Arc<World>, into: workpiece_core::Pose| match &focus_cut {
        Some(cutting) => super::display::Display {
            plane: Some(cutting.moved(into)),
            ..super::display::Display::default()
        }
        .of(&world),
        None => world,
    };
    for context in &located.contexts {
        let placing = context.steps;
        match engine.build(workspace, &context.part, None, &|i| i != placing, cancel) {
            Ok(built) => {
                // (Cut as the focused part is, by the same plane, in this part's frame.)
                let world = cut_open(built.world, context.pose.inverse() * located.pose);
                ghost(&mut ghosts, &world, context.pose, &Visibility::ALL);
            }
            Err(e) => errors.push(format!("{e:#}")),
        }
    }
    if let Some(world) = &attempted {
        ghosts.extend(scenes.draw(world, located.pose, Style::Failed, &Visibility::ALL));
    }
    // The steps after what is shown, as ghosts of what they add.
    if shown_steps < program.len() && preview {
        match whole_part() {
            Ok(end) => {
                // (Cut open as what shows is.)
                let end = cut_open(end, workpiece_core::Pose::IDENTITY);
                ghost(&mut ghosts, &end, located.pose, &Visibility::of(&after));
            }
            // (While a step is edited, what is wrong with those after it
            // is told when they are built.)
            Err(e) if was.is_none() => errors.push(e),
            Err(_) => {}
        }
    }
    // (One that could not be built leaves what was built before.)
    let all = shown_steps >= program.len();
    let built = match whole.get() {
        Some(Ok(world)) => Some(world.clone()),
        None if all => Some(after.clone()),
        _ => None,
    };
    let kept = known.filter(|(part, _)| *part == located.part);
    let whole_part = match built.filter(|_| !(all && failed)) {
        Some(world) => Some((located.part.clone(), Some(world))),
        None if edited.is_some() || failed => kept.or(Some((located.part.clone(), None))),
        None => kept,
    };

    // The bodies of the parts it places, each built whole (as its
    // build placed it, so kept already).
    let mut placed = std::collections::BTreeMap::new();
    let mut whole = std::collections::BTreeMap::new();
    for (path, variant) in program.iter().filter_map(|op| op.placed()) {
        let key = (path.to_owned(), variant.map(str::to_owned));
        if placed.contains_key(&key) {
            continue;
        }
        if let Ok(built) = engine.build(workspace, path, variant, &|_| true, cancel) {
            let topo = &built.world.topo;
            let names = topo.bodies().iter().filter_map(|(id, _)| topo.name_of(id));
            placed.insert(key.clone(), names.map(str::to_owned).collect());
            whole.insert(key, built.world);
        }
    }

    let visibility = visibility(&located.part, &after);
    // (Drawn cut open or apart, if it is displayed so: what is picked
    // and measured is the world as it is.)
    // (A section that is edited shows as it cuts: its offset is
    // dragged to where the inside shows.)
    let cutting = editing.filter(|id| edited.is_some() && after.sections.contains_key(*id));
    let display = match cutting {
        Some(id) => super::display::Display {
            cut: Some(id.to_owned()),
            ..display.clone()
        },
        // (A section the shown steps do not have, but a later step or a
        // part around it does: that one's plane, in this part's frame.)
        None => match fallback.filter(|_| {
            display.plane.is_none()
                && !display
                    .cut
                    .as_ref()
                    .is_some_and(|name| after.sections.contains_key(name))
        }) {
            Some(cutting) => super::display::Display {
                cut: None,
                plane: Some(cutting),
                ..display.clone()
            },
            None => display.clone(),
        },
    };
    let named = display
        .cut
        .as_ref()
        .and_then(|name| after.sections.get(name));
    let cut = display.plane.as_ref().or(named).cloned();
    let scene = scenes.draw(
        &display.of(&after),
        located.pose,
        Style::Normal,
        &visibility,
    );

    Shown {
        failed: shown.failed,
        scene: Arc::new(scene),
        ghosts: Arc::new(ghosts),
        before,
        world: after,
        visibility,
        cut,
        pose: located.pose,
        error: (!errors.is_empty()).then(|| errors.join("\n")),
        // A variant's solution is not the part's; nor what a build of only
        // some of its steps worked out (scrubbed back): that would leave the
        // part without what its later steps settled, and every assembly
        // that places it would be built again.
        cache: cache
            .or(first.filter(|_| edited.is_none() && steps >= program.len()))
            .filter(|_| variant.is_none()),
        repaired,
        placed,
        whole,
        outputs: shown.outputs,
        whole_part,
    }
}
