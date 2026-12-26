//! What the 3D view plays while a step is edited (see
//! [`workpiece_core::playback`]): assembly steps one after another, or
//! the edited step's part going in once — a frame each tick, the camera
//! flying to each step's view.

use std::collections::BTreeMap;
use std::sync::Arc;

use workpiece_core::Pose;
use workpiece_core::math::Point3;
use workpiece_core::playback::{self, Playback, Shot};
use workpiece_core::world::Viewpoint;
use workpiece_rasterize::Drawing;

use super::Model;

/// What is being played, and where it is.
#[derive(Debug, Clone, Default)]
pub(crate) struct Played {
    /// What it was started for: started again when that changes.
    key: Option<Key>,
    /// The steps it plays; none while they are worked out.
    shots: Option<Arc<Vec<Shot>>>,
    /// Which shows now.
    at: usize,
    /// How far into it, in seconds.
    time: f64,
    /// Whether time passes.
    playing: bool,
    /// Whether it stops after its last (the edited step's part going in,
    /// once); else it starts again from the first.
    once: bool,
    /// What shows: the step's assembly with its parts where they are on
    /// their way, and what is said of it.
    pub(crate) frame: Option<(Arc<Drawing>, String)>,
}

/// What a playback was started for.
#[derive(Debug, Clone, PartialEq)]
enum Key {
    /// Steps worked out: by which (their address), from which, and
    /// whether they play.
    Shots(usize, usize, bool),
    /// The edited step's part going in: which, and the how many times
    /// it was asked for.
    Inserting(String, u32),
    /// Steps being worked out.
    Preparing,
}

impl Played {
    /// Whether time has to pass for what shows to go on.
    pub(crate) fn animating(&self) -> bool {
        self.playing && self.shots.is_some()
    }

    /// Whether what is to be played is still being worked out.
    pub(crate) fn waiting(&self) -> bool {
        self.key == Some(Key::Preparing)
    }
}

impl Model {
    /// Starts, goes on with or stops what the 3D view plays, as the
    /// edited step says (see [`Playback`]).
    pub(crate) fn sync_playback(&mut self) {
        let asked = self
            .session()
            .and_then(|session| session.visualization.playback.clone());
        let Some(asked) = asked else {
            self.played = Played::default();
            return;
        };
        let key = match &asked {
            Playback::Shots {
                shots,
                from,
                playing,
            } => Key::Shots(Arc::as_ptr(shots) as usize, *from, *playing),
            Playback::Inserting { instance, run } => Key::Inserting(instance.clone(), *run),
            Playback::Preparing => Key::Preparing,
        };
        if self.played.key.as_ref() == Some(&key) {
            return;
        }
        // (A step that only stops or goes on again stays where it is.)
        let same_steps = matches!(
            (&self.played.key, &key),
            (Some(Key::Shots(a, from_a, _)), Key::Shots(b, from_b, _)) if a == b && from_a == from_b
        );
        self.played.key = Some(key);
        match asked {
            Playback::Shots {
                shots,
                from,
                playing,
            } => {
                let at = from.min(shots.len().saturating_sub(1));
                let fresh = !same_steps || self.played.shots.is_none();
                self.played.shots = Some(shots);
                self.played.once = false;
                self.played.playing = playing;
                if fresh {
                    self.played.at = at;
                    // (Standing still, its parts are in.)
                    self.played.time = if playing { 0.0 } else { playback::COMING };
                    self.fly_to_shot();
                }
            }
            Playback::Inserting { instance, .. } => {
                let world = self.viewport.shown.world.clone();
                let own_view = world
                    .instances
                    .get(&instance)
                    .and_then(|i| i.assembling.view.view_in(&world.views));
                let shot = workpiece_ops_drawing::video::inserting(&world, &instance);
                self.played.shots = shot.map(|shot| Arc::new(vec![shot]));
                self.played.at = 0;
                self.played.time = 0.0;
                self.played.once = true;
                self.played.playing = self.played.shots.is_some();
                // (Seen from where its step says, if it says; else as
                // the view is.)
                if own_view.is_some() {
                    self.fly_to_shot();
                }
            }
            Playback::Preparing => {
                self.played.shots = None;
                self.played.playing = false;
            }
        }
        self.draw_frame();
    }

    /// Lets `seconds` pass in what plays.
    pub(crate) fn tick_playback(&mut self, seconds: f64) {
        if !self.played.animating() {
            return;
        }
        let count = self.played.shots.as_ref().map_or(0, |s| s.len());
        self.played.time += seconds;
        let (_, over) = playback::at(self.played.time);
        if over {
            if self.played.once && self.played.at + 1 >= count {
                // Played once: the step shows as it is again.
                self.played.playing = false;
                self.played.shots = None;
                self.played.frame = None;
                return;
            }
            self.played.at = (self.played.at + 1) % count.max(1);
            self.played.time = 0.0;
            self.fly_to_shot();
        }
        self.draw_frame();
    }

    /// Draws what shows now of what plays.
    fn draw_frame(&mut self) {
        let Some(shots) = &self.played.shots else {
            self.played.frame = (self.played.key == Some(Key::Preparing)).then(|| {
                (
                    self.viewport.shown.scene.clone(),
                    "Working out how each step's parts go in…".to_owned(),
                )
            });
            return;
        };
        let Some(shot) = shots.get(self.played.at) else {
            self.played.frame = None;
            return;
        };
        let (out, _) = playback::at(self.played.time);
        let pose = self.viewport.shown.pose;
        let visibility = match self.played.once {
            true => self.viewport.shown.visibility.clone(),
            false => Default::default(),
        };
        let drawing = frame(shot, out, pose, &self.scenes, &visibility);
        // (And what a part goes through on its way, if it does.)
        let through = shot
            .movers
            .iter()
            .filter(|m| !m.through.is_empty())
            .map(|m| format!("⚠ {} goes through {}", m.instance, m.through.join(", ")));
        let said = std::iter::once(shot.caption.clone())
            .chain(shot.notes.iter().cloned())
            .chain(through)
            .collect::<Vec<_>>()
            .join("\n");
        self.played.frame = Some((Arc::new(drawing), said));
    }

    /// Sends the camera to where the step that plays is seen from: onto
    /// all of its assembly, unless its view says what it looks at.
    fn fly_to_shot(&mut self) {
        let Some(shot) = self
            .played
            .shots
            .as_ref()
            .and_then(|s| s.get(self.played.at))
        else {
            return;
        };
        let pose = self.viewport.shown.pose;
        let Viewpoint {
            up,
            towards,
            orthographic,
            at,
            ..
        } = shot.view;
        let base = self
            .viewport
            .transition
            .map_or(self.viewport.camera, |t| t.to);
        let (target, distance) = match at {
            Some((target, distance)) => (pose.transform_point(target), distance as f32),
            None => {
                let Some((lo, hi)) = shot.world.extent() else {
                    return;
                };
                let across = (hi - lo).length() as f32;
                let target = pose.transform_point((lo + hi) / 2.0);
                (
                    target,
                    across * 0.75 / libm::tanf(base.fov_y / 2.0).max(1e-3),
                )
            }
        };
        let mut to = base.facing(
            target.as_vec3(),
            pose.transform_vector(towards).as_vec3(),
            pose.transform_vector(up).as_vec3(),
        );
        if distance > 0.0 {
            to.distance = distance;
        }
        to.orthographic = orthographic;
        self.fly(to);
    }
}

/// `shot` drawn with its parts `out` along their ways (1: where they
/// start; 0: in their places), stretched as they give way, placed by
/// `pose`.
fn frame(
    shot: &Shot,
    out: f64,
    pose: Pose,
    scenes: &workpiece_rasterize::Scenes,
    visibility: &workpiece_core::world::Visibility,
) -> Drawing {
    let mut world = (*shot.world).clone();
    let mut warps = BTreeMap::new();
    for mover in &shot.movers {
        let Some(placed) = world.instances.get_mut(&mover.instance) else {
            continue;
        };
        let shift = mover.offset(out);
        placed.pose = Pose::from_translation(shift) * placed.pose;
        let by = mover.stretched(out);
        if let Some((centre, axis, _)) = mover.stretch
            && (by - 1.0).abs() > 1e-9
        {
            warps.insert(
                vec![mover.instance.clone()],
                warp(pose, centre + shift, axis, by),
            );
        }
    }
    let style = workpiece_rasterize::Style::Normal;
    if shot.laying.is_empty() || out <= 0.0 {
        return scenes.draw_warped(&world, pose, style, visibility, &warps);
    }
    // (Those it lays, as far as they are laid, apart from the others.)
    let mut others = visibility.clone();
    others.cables.extend(shot.laying.iter().cloned());
    let mut drawing = scenes.draw_warped(&world, pose, style, &others, &warps);
    let rest = world.cables.keys().filter(|n| !shot.laying.contains(n));
    let rest = visibility.cables.iter().chain(rest).cloned().collect();
    if let Some(laying) = workpiece_rasterize::cable::growing(&world, style, &rest, &|_| 1.0 - out)
    {
        drawing.push(laying, pose);
    }
    drawing
}

/// The transform of the drawing's coordinates that stretches what is
/// about `centre` by `by` across `axis` (both in the coordinates `pose`
/// places): along the axis it stays as it is.
fn warp(pose: Pose, centre: Point3, axis: Point3, by: f64) -> glam::DMat4 {
    let c = pose.transform_point(centre);
    let a = pose.transform_vector(axis).normalize_or_zero();
    let across = glam::DMat3::from_diagonal(Point3::splat(by))
        + glam::DMat3::from_cols(a * a.x, a * a.y, a * a.z) * (1.0 - by);
    glam::DMat4::from_translation(c)
        * glam::DMat4::from_mat3(across)
        * glam::DMat4::from_translation(-c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warp_stretches_across_its_axis_about_its_centre() {
        let w = warp(Pose::IDENTITY, Point3::new(1.0, 0.0, 0.0), Point3::Z, 1.5);
        // The centre stays; along the axis nothing moves.
        let p = |q: Point3| w.transform_point3(q);
        assert!((p(Point3::new(1.0, 0.0, 0.0)) - Point3::new(1.0, 0.0, 0.0)).length() < 1e-12);
        assert!((p(Point3::new(1.0, 0.0, 3.0)) - Point3::new(1.0, 0.0, 3.0)).length() < 1e-12);
        // Across it, half as far again.
        assert!((p(Point3::new(3.0, 0.0, 0.0)) - Point3::new(4.0, 0.0, 0.0)).length() < 1e-12);
        assert!((p(Point3::new(1.0, 2.0, 1.0)) - Point3::new(1.0, 3.0, 1.0)).length() < 1e-12);
    }
}
