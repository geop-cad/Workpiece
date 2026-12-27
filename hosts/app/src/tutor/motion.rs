//! What moves of an assembly, as it is put together: mating one part of a
//! linkage takes the others along, and they are dragged back to where they
//! stood, as a person straightens the wheels of a car.

use anyhow::Context as _;
use eframe::egui;
use glam::{DQuat, DVec3};
use workpiece_core::{Kept, Pose};
use workpiece_part::Part;
use workpiece_ui::{Message, Pointer};

use super::player::{Miss, Player};

/// The pose that the numbers of a cache's entry say.
fn pose_of(v: &[f64]) -> Option<Pose> {
    let [x, y, z, a, b, c, d] = *v else {
        return None;
    };
    let turn = DQuat::from_xyzw(a, b, c, d).normalize();
    Some(Pose::from_rotation_translation(turn, DVec3::new(x, y, z)))
}

/// How far `a` is from `b`, and how far turned, in degrees.
fn apart(a: &Pose, b: &Pose) -> (f64, f64) {
    let by = b.rotation() * a.rotation().inverse();
    let turned = 2.0 * libm::atan2(by.xyz().length(), by.w.abs());
    (
        a.translation().distance(b.translation()),
        turned.to_degrees(),
    )
}

/// Where the step `id` keeps what it places, and what moves inside that.
fn poses(part: &Part, id: &str) -> Vec<(String, Vec<f64>)> {
    let all = part.cache.of(id);
    all.filter(|(name, v)| (*name == "pose" || name.ends_with("/pose")) && v.len() == 7)
        .map(|(name, v)| (name.to_owned(), v.to_vec()))
        .collect()
}

impl Player {
    /// Has what the steps `done` placed where `file` has it, where a mate
    /// made since took it along: dragged there, as far as that shows, and
    /// then put where the file says to the last digit.
    pub fn straighten(&mut self, file: &Part, done: &[&str]) -> anyhow::Result<()> {
        let part = self.model().focused_part().context("no part is open")?;
        // (What was dragged takes the rest along: looked at again.)
        let mut tried: Vec<String> = Vec::new();
        let mut kept = 0;
        while kept < 4 {
            let mut off = Vec::new();
            for id in done {
                let to = poses(file, id);
                let is = |model: &workpiece_ui::Model| {
                    let part = model.workspace.parts.get(&part);
                    part.map(|p| poses(p, id)).unwrap_or_default()
                };
                let now = is(self.model());
                let far = to.iter().filter_map(|(name, to)| {
                    let (_, now) = now.iter().find(|(n, _)| n == name)?;
                    Some((name.clone(), apart(&pose_of(now)?, &pose_of(to)?)))
                });
                let far = far.max_by(|(_, a), (_, b)| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
                if let Some((name, by)) = far.filter(|(_, by)| by.0 > 0.02 || by.1 > 0.02) {
                    off.push(((*id).to_owned(), name, by, to));
                }
            }
            if off.is_empty() {
                break;
            }
            let far = off
                .iter()
                .find(|(id, _, by, _)| (by.0 > 0.5 || by.1 > 1.0) && !tried.contains(id));
            if let Some((id, name, by, to)) = far.filter(|_| tried.len() < 3) {
                tried.push(id.clone());
                self.moved.push(Miss {
                    step: format!("{}: {id}", self.part),
                    what: format!("{id} {:.2} mm, {:.2}°", by.0, by.1),
                });
                let to = to.iter().find(|(n, _)| n == name);
                if let Some(to) = to.and_then(|(_, v)| pose_of(v)) {
                    self.drag_to(id, name, &to)?;
                }
                continue;
            }
            kept += 1;
            for (id, _, _, to) in off {
                let kept: Kept = to;
                self.tell(Message::Keep {
                    part: part.clone(),
                    id,
                    kept,
                })?;
                self.stage.settle();
            }
        }
        Ok(())
    }

    /// Drags what the step `id` placed (or what moves in it, by the `name`
    /// it is kept by) to `to`, by a place on it from which it goes there.
    fn drag_to(&mut self, id: &str, name: &str, to: &Pose) -> anyhow::Result<()> {
        let part = self.model().focused_part().context("no part is open")?;
        let stands = |model: &workpiece_ui::Model| {
            let kept = poses(model.workspace.parts.get(&part)?, id);
            pose_of(&kept.into_iter().find(|(n, _)| n == name)?.1)
        };
        let inside = name.strip_suffix("/pose").map(str::to_owned);
        let at: Vec<String> = [id.to_owned()].into_iter().chain(inside).collect();
        let Some(now) = stands(self.model()) else {
            return Ok(());
        };
        let by = *to * now.inverse();
        self.home();
        let view = self.view_rect();
        let size = [view.width(), view.height()];
        let mut ways: Vec<([f32; 2], [f32; 2])> = Vec::new();
        for body in self.model().bodies_at(&at) {
            for place in self.places(&body) {
                let there = by.transform_point(place);
                if let (Some(a), Some(b)) =
                    (self.model().on_view(place), self.model().on_view(there))
                    && self.on_window(a).is_some()
                    && self.on_window(b).is_some()
                {
                    ways.push((a, b));
                }
            }
        }
        // (By what has furthest to go: it is had there most closely.)
        let long = |(a, b): &([f32; 2], [f32; 2])| (a[0] - b[0]).hypot(a[1] - b[1]);
        ways.sort_by(|a, b| long(b).total_cmp(&long(a)));
        ways.retain(|w| long(w) > 6.0);
        let step = (ways.len() / 12).max(1);
        let was = apart(&now, to);
        for (from, there) in ways.into_iter().step_by(step) {
            let mut trial = self.model().rehearsal();
            let mut tried = Ok(());
            for pointer in [
                Pointer::Moved {
                    position: from,
                    size,
                },
                Pointer::Press,
                Pointer::DragStart { outer: false },
                Pointer::Moved {
                    position: [(from[0] + there[0]) / 2.0, (from[1] + there[1]) / 2.0],
                    size,
                },
                Pointer::Moved {
                    position: there,
                    size,
                },
                Pointer::DragEnd,
            ] {
                tried = tried.and_then(|()| trial.update(Message::Pointer(pointer)));
            }
            let near = stands(&trial).map(|now| apart(&now, to));
            if tried.is_ok()
                && near.is_some_and(|n| n.0 <= was.0 * 0.4 + 0.1 && n.1 <= was.1 * 0.4 + 0.1)
            {
                self.say(format!("Drag {} back", at.join(" › ")));
                let on = |p: [f32; 2]| view.min + egui::vec2(p[0], p[1]);
                self.stage
                    .drag(on(from), on(there), egui::PointerButton::Primary);
                self.stage.settle();
                return Ok(());
            }
        }
        self.log(&format!("  {} is not dragged back", at.join(" › ")));
        Ok(())
    }
}
