//! What is moved, turned and scaled by the edited step's gizmo: held and
//! dragged, or from the keyboard — G, R or S and it follows the pointer,
//! no button down, till a click (or Enter) keeps it or a right click (or
//! Escape) puts it back; X, Y and Z bind it to an axis, with Shift to the
//! plane across it, and a number typed is how far.

use workpiece_core::handles::{Gizmo, GizmoKind, GizmoPart, Handle, shape};
use workpiece_core::math::{Axis, Point3};
use workpiece_core::{AnyEditState, Ray};
use workpiece_rasterize::palette::{AXES, HANDLE, PREVIEW};
use workpiece_rasterize::{Label, Line, Scene, Vertex};

use super::Model;
use super::viewport::{Gesture, GizmoDrag, PointerAt};
use crate::message::{Message, Pointer};
use crate::picking::{self, Candidate};

/// A key's part in moving, turning and scaling from the keyboard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Transform {
    /// Start, bound to no axis (another kind than the one going on: that
    /// one is put back first).
    Begin(GizmoKind),
    /// Bind it to this axis; again, to none.
    Along(Axis),
    /// Bind it to the plane across this axis; again, to none.
    Across(Axis),
    /// A digit, a point or a minus of how far.
    Type(char),
    /// Take the last of those back.
    Erase,
    /// Keep it.
    Confirm,
    /// Put it back.
    Cancel,
}

/// What a move, turn or scaling from the keyboard is besides a drag.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Keyed {
    /// How far, as typed so far.
    pub typed: String,
    /// Whether it started with the pointer outside the view: it follows
    /// it from where it comes in.
    pub unplaced: bool,
}

/// How everything was when a gizmo was taken hold of, to go back to.
#[derive(Debug, Clone, PartialEq)]
pub struct Before {
    /// How many changes there were to undo.
    depth: usize,
    /// The state of the edit session.
    state: Option<AnyEditState>,
}

/// The angles turns snap to, in degrees.
const ANGLE_STEP: f64 = 5.0;
/// The factors scaling snaps to.
const FACTOR_STEP: f64 = 0.1;
/// A factor nothing is scaled below: what is scaled flat can still be
/// scaled up again while it is dragged on.
const LEAST_FACTOR: f64 = 1e-9;

/// `x` in no more digits than it takes, three after the point at most.
fn short(x: f64) -> String {
    let text = format!("{x:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_owned()
}

impl Model {
    /// The edited step's gizmo: its name, and whether it can scale.
    fn gizmo(&self) -> Option<(String, bool)> {
        let session = self.session()?;
        let mut all = session.visualization.handles.iter();
        all.find_map(|(name, handle)| match handle {
            Handle::Gizmo(g) => Some((name.clone(), g.on_scale.is_some())),
            _ => None,
        })
    }

    /// What the gizmo that shows does, and whether it can scale; none
    /// while there is none.
    pub fn gizmo_shown(&self) -> Option<(GizmoKind, bool)> {
        let (_, scales) = self.gizmo()?;
        let kind = match self.viewport.gizmo {
            GizmoKind::Scale if !scales => GizmoKind::Move,
            kind => kind,
        };
        Some((kind, scales))
    }

    /// Where `at` points, in the coordinates handles live in: the
    /// focused part's.
    pub(super) fn local_ray(&self, at: PointerAt) -> Option<Ray> {
        picking::place(&self.ray(at)?, self.viewport.shown.pose.inverse())
    }

    /// Takes hold of `handle` with the pointer at `at`.
    pub(super) fn take_hold(&mut self, handle: Candidate, at: PointerAt) {
        let pose = match &handle {
            Candidate::Handle { name, .. } => {
                self.session()
                    .and_then(|session| match session.visualization.handles.get(name) {
                        Some(Handle::Gizmo(g)) => Some(g.pose),
                        _ => None,
                    })
            }
            _ => None,
        };
        let gizmo = pose.map(|pose| GizmoDrag {
            pose,
            at,
            now: pose,
            angle: 0.0,
            factors: Point3::ONE,
        });
        // (A change of its own, that can be put back.)
        self.history.seal();
        self.viewport.before = gizmo.map(|_| Before {
            depth: self.history.depth(),
            state: self.edit.as_ref().and_then(|e| e.state.clone()),
        });
        self.viewport.gesture = Gesture::Handle { handle, gizmo };
    }

    /// Puts back what the gizmo that is held did, and lets go of it.
    /// Says whether there was any.
    pub(super) fn let_go(&mut self) -> bool {
        let held = self.viewport.gizmo_drag().is_some();
        let Some(before) = self.viewport.before.take().filter(|_| held) else {
            return false;
        };
        self.viewport.keyed = None;
        self.viewport.snapped = None;
        self.viewport.gesture = Gesture::Idle;
        self.history.undo_to(before.depth, &mut self.workspace);
        self.history.seal();
        if let Some(edit) = &mut self.edit {
            edit.state = before.state;
        }
        true
    }

    /// Keeps what is moved from the keyboard as it is, if anything is.
    pub(super) fn keep_keyed(&mut self) -> anyhow::Result<()> {
        if self.viewport.keyed.take().is_some() {
            self.pointer(Pointer::DragEnd)?;
        }
        Ok(())
    }

    /// What `key` does. Says whether the part is to be built again.
    pub(super) fn transform(&mut self, key: Transform) -> anyhow::Result<bool> {
        let part = match (&self.viewport.keyed, &self.viewport.gesture) {
            (
                Some(_),
                Gesture::Handle {
                    handle: Candidate::Handle { part, .. },
                    ..
                },
            ) => *part,
            _ => None,
        };
        let Some(part) = part else {
            // (Escape while the gizmo is dragged puts it back too.)
            return match key {
                Transform::Cancel => Ok(self.let_go()),
                Transform::Begin(kind) => {
                    self.begin_keyed(kind);
                    Ok(false)
                }
                _ => Ok(false),
            };
        };
        let kind = part.kind();
        let bound = match key {
            Transform::Begin(other) if other == kind => return Ok(false),
            Transform::Begin(other) => {
                self.let_go();
                self.rebuild();
                self.begin_keyed(other);
                return Ok(false);
            }
            Transform::Confirm => {
                self.keep_keyed()?;
                return Ok(false);
            }
            Transform::Cancel => return Ok(self.let_go()),
            Transform::Along(axis) => kind.along(axis),
            Transform::Across(axis) => kind.across(axis),
            Transform::Type(_) | Transform::Erase => part,
        };
        if let Some(keyed) = &mut self.viewport.keyed {
            match key {
                // (Nothing is scaled to its mirror image.)
                Transform::Type('-') if kind == GizmoKind::Scale => {}
                Transform::Type('-') if keyed.typed.starts_with('-') => {
                    keyed.typed.remove(0);
                }
                Transform::Type('-') => keyed.typed.insert(0, '-'),
                Transform::Type(',' | '.') if !keyed.typed.contains('.') => keyed.typed.push('.'),
                Transform::Type(c) if c.is_ascii_digit() => keyed.typed.push(c),
                Transform::Erase => {
                    keyed.typed.pop();
                }
                _ => {}
            }
        }
        let binds = matches!(key, Transform::Along(_) | Transform::Across(_));
        if let Gesture::Handle {
            handle: Candidate::Handle { part: now, .. },
            ..
        } = &mut self.viewport.gesture
        {
            *now = Some(if binds && bound == part {
                kind.free()
            } else {
                bound
            });
        }
        let start = self.viewport.gizmo_drag().map(|d| d.at);
        if let Some(at) = self.viewport.pointer.or(start) {
            self.drag(at, at)?;
        }
        Ok(false)
    }

    fn begin_keyed(&mut self, kind: GizmoKind) {
        let Some((name, scales)) = self.gizmo() else {
            return;
        };
        if self.viewport.gesture != Gesture::Idle || (kind == GizmoKind::Scale && !scales) {
            return;
        }
        let handle = Candidate::Handle {
            name,
            part: Some(kind.free()),
        };
        let size = self.viewport.size;
        let at = self.viewport.pointer.unwrap_or(PointerAt {
            position: [size[0] / 2.0, size[1] / 2.0],
            size,
        });
        self.viewport.candidates.clear();
        self.take_hold(handle, at);
        self.viewport.keyed = Some(Keyed {
            typed: String::new(),
            unplaced: self.viewport.pointer.is_none(),
        });
    }

    /// The message of a drag of `part` of the gizmo called `name` with
    /// the pointer at `to`, from where it was taken hold of; onto what it
    /// snaps to, or as far as was typed.
    pub(super) fn drag_gizmo(
        &mut self,
        name: &str,
        part: GizmoPart,
        to: PointerAt,
    ) -> Option<Message> {
        let mut drag = self.viewport.gizmo_drag()?;
        if let Some(keyed) = self.viewport.keyed.as_mut().filter(|k| k.unplaced)
            && self.viewport.pointer.is_some()
        {
            keyed.unplaced = false;
            drag.at = to;
        }
        let (from, to) = (self.local_ray(drag.at)?, self.local_ray(to)?);
        let keyed = self.viewport.keyed.is_some();
        let typed = self
            .viewport
            .keyed
            .as_ref()
            .and_then(|k| k.typed.parse::<f64>().ok())
            .filter(|x| x.is_finite());
        if typed.is_some() || part.kind() != GizmoKind::Move {
            // (It goes as far as said, onto nothing.)
            self.viewport.snapped = None;
        }
        let size = self.gizmo_size(name)?;
        let reach = size * shape::RING_RADIUS;
        let start = drag.pose;
        let scaled = match part.kind() {
            GizmoKind::Scale => {
                let factor = match typed {
                    Some(typed) => typed,
                    None => {
                        let camera = &self.viewport.camera;
                        let grows = (camera.right() + camera.up()).as_dvec3();
                        let back = self.viewport.shown.pose.inverse();
                        let held = (!keyed).then(|| back.transform_vector(grows));
                        let factor = Gizmo::<Message>::factor(start, part, &from, &to, held, size)?;
                        match self.snaps_gizmo() {
                            true => (factor / FACTOR_STEP).round() * FACTOR_STEP,
                            false => factor,
                        }
                    }
                };
                let factors = part.factors(factor.max(LEAST_FACTOR));
                let by = factors / drag.factors;
                drag.factors = factors;
                Some(by)
            }
            GizmoKind::Rotate => {
                let held = (!keyed).then_some(reach);
                let (axis, angle) = Gizmo::<Message>::angle(start, part, &from, &to, held)?;
                drag.angle = match typed {
                    Some(typed) => typed.to_radians(),
                    None if self.snaps_gizmo() => {
                        let step = ANGLE_STEP.to_radians();
                        (angle / step).round() * step
                    }
                    None => angle,
                };
                drag.now = Gizmo::<Message>::turned(start, axis, drag.angle);
                None
            }
            GizmoKind::Move => {
                drag.now = match typed {
                    Some(typed) => {
                        // (Bound to no axis, along the first.)
                        let axis = part.axes().first().copied().unwrap_or(Axis::X);
                        start.with_translation(start.translation() + start.axis(axis) * typed)
                    }
                    None => {
                        let moved = Gizmo::<Message>::moved(start, part, &from, &to)?;
                        let own = self
                            .session()
                            .and_then(|s| s.space().map(|(_, space)| space.targets.clone()));
                        match own.filter(|_| self.snaps_gizmo()) {
                            Some(own) => self.snap_gizmo(&own, start, part, moved, &to),
                            None => moved,
                        }
                    }
                };
                None
            }
        };
        if let Gesture::Handle { gizmo, .. } = &mut self.viewport.gesture {
            *gizmo = Some(drag);
        }
        let session = self.session()?;
        let Some(Handle::Gizmo(g)) = session.visualization.handles.get(name) else {
            return None;
        };
        match scaled {
            Some(by) => g.on_scale.as_ref().map(|on| on(by)),
            None => Some((g.on_drag)(drag.now)),
        }
    }

    /// How large the gizmo called `name` is, in the model's units.
    fn gizmo_size(&self, name: &str) -> Option<f64> {
        let session = self.session()?;
        let Handle::Gizmo(g) = session.visualization.handles.get(name)? else {
            return None;
        };
        let at = self.viewport.shown.pose.transform_point(g.origin());
        Some(g.length.unwrap_or(g.size * self.pixel(at)))
    }

    /// Whether a gizmo that is dragged snaps: while Ctrl is held. It goes
    /// with the pointer otherwise — what it would snap to is all around
    /// it, and it would jump from one to the next.
    fn snaps_gizmo(&self) -> bool {
        self.ctrl_held && !self.snaps_held
    }

    /// What a gizmo let go of says, if it does.
    pub(super) fn gizmo_ended(&self) -> Option<Message> {
        self.viewport.gizmo_drag()?;
        let Some(Candidate::Handle { name, .. }) = self.viewport.dragging() else {
            return None;
        };
        let session = self.session()?;
        match session.visualization.handles.get(name)? {
            Handle::Gizmo(g) => g.on_end.as_ref().map(|on| on(())),
            _ => None,
        }
    }

    /// While a gizmo is dragged, in its place: the axes it is bound to,
    /// through where it was; the ring it turns by; its middle; and how far
    /// it went.
    pub(super) fn draw_gizmo_drag(&self, scene: &mut Scene) {
        let Some(Candidate::Handle {
            name,
            part: Some(part),
        }) = self.viewport.dragging()
        else {
            return;
        };
        let (Some(drag), Some(size)) = (self.viewport.gizmo_drag(), self.gizmo_size(name)) else {
            return;
        };
        let pose = self.viewport.shown.pose;
        let place = |p: Point3| pose.transform_point(p).as_vec3();
        let origin = drag.pose.translation();
        let mut line = |a: Point3, b: Point3, width: f32, color| {
            scene.lines.lines.push(Line {
                a: place(a),
                b: place(b),
                width: [width; 2],
                color,
                pick: None,
            });
        };
        for axis in part.axes() {
            let along = drag.pose.axis(axis) * size * 20.0;
            line(origin - along, origin + along, 1.6, AXES[axis.index()]);
        }
        if part.kind() == GizmoKind::Rotate {
            let about = part.axes().first().copied();
            let normal = match about {
                Some(axis) => drag.pose.axis(axis),
                None => {
                    let eye = self
                        .viewport
                        .camera
                        .right()
                        .cross(self.viewport.camera.up());
                    let back = pose.inverse();
                    back.transform_vector(eye.as_dvec3()).normalize_or_zero()
                }
            };
            let color = about.map_or(HANDLE, |a| AXES[a.index()]);
            for [a, b] in shape::ring_pieces(origin, normal, size * shape::RING_RADIUS, None) {
                line(a, b, 2.6, color);
            }
        }
        let at = drag.now.translation();
        scene.vertices.vertices.push(Vertex {
            position: place(at),
            size: 8.0,
            color: HANDLE,
            pick: None,
        });
        let right = self.viewport.camera.right();
        let px = self.pixel(pose.transform_point(at)) as f32;
        scene.labels.push(Label {
            position: place(at) + (self.viewport.camera.up() - right) * px * 22.0,
            along: right,
            text: self.how_far(*part, &drag),
            upper: String::new(),
            lower: String::new(),
            color: PREVIEW,
            badge: true,
        });
    }

    /// How far a drag of `part` went, in a few words.
    fn how_far(&self, part: GizmoPart, drag: &GizmoDrag) -> String {
        let typed = self.viewport.keyed.as_ref().map(|k| k.typed.as_str());
        let typed = typed.filter(|t| !t.is_empty());
        let axes = part.axes();
        let names: Vec<&str> = axes.iter().map(|a| a.name()).collect();
        let names = names.join("").to_uppercase();
        let said = match (part.kind(), typed) {
            (GizmoKind::Move, Some(typed)) if axes.is_empty() => format!("X {typed}"),
            (GizmoKind::Move, Some(typed)) => return format!("{} {typed}", &names[..1]),
            (GizmoKind::Move, None) => {
                let by = drag.now.translation() - drag.pose.translation();
                if axes.is_empty() {
                    return short(by.length());
                }
                let each = axes.iter().map(|&a| {
                    let far = short(by.dot(drag.pose.axis(a)));
                    format!("{} {far}", a.name().to_uppercase())
                });
                return each.collect::<Vec<_>>().join("  ");
            }
            (GizmoKind::Rotate, Some(typed)) => format!("{typed}°"),
            (GizmoKind::Rotate, None) => format!("{}°", short(drag.angle.to_degrees())),
            (GizmoKind::Scale, Some(typed)) => format!("×{typed}"),
            (GizmoKind::Scale, None) => {
                let axis = axes.first().map_or(0, |a| a.index());
                format!("×{}", short(drag.factors[axis]))
            }
        };
        format!("{names} {said}").trim().to_owned()
    }

    /// While a gizmo is dragged, what the keys do.
    pub(super) fn keyed_hint(&self) -> Option<String> {
        self.viewport.gizmo_drag()?;
        let said = match self.viewport.keyed {
            Some(_) => {
                "X, Y, Z: along that axis (Shift: across it) · type how far · Ctrl: snap · click or Enter keeps it, right click or Esc puts it back"
            }
            None => "Ctrl: snap · Esc puts it back",
        };
        Some(said.to_owned())
    }

    /// Where the gizmo stands.
    #[cfg(test)]
    pub(crate) fn gizmo_pose(&self) -> Option<workpiece_core::Pose> {
        let (name, _) = self.gizmo()?;
        let session = self.session()?;
        match session.visualization.handles.get(&name)? {
            Handle::Gizmo(g) => Some(g.pose),
            _ => None,
        }
    }
}
