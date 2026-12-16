//! What the model does when a note's text is moved: the arm of
//! [`Model::update`](super::Model::update) for what is said of the model.

use anyhow::Context;

use super::{HeldNote, Model};

impl Model {
    /// Moves the text of the note `name` to `at`; `settled` once it is dropped. Whether the model is to be built again.
    pub(super) fn on_move_note(
        &mut self,
        name: String,
        at: [f64; 3],
        settled: bool,
    ) -> anyhow::Result<bool> {
        let rebuild = {
            let part = self.focused_part().context("no active part")?;
            // (Kept where it is in the part itself, wherever the
            // part is placed.)
            let back = self.viewport.shown.pose.inverse();
            let at = back.transform_point(workpiece_core::math::Point3::from_array(at));
            let key = (part.clone(), format!("note {name}"));
            // A sketch's dimension stands where its sketch says: its
            // text is moved there, in the sketch's plane.
            let of = self
                .viewport
                .shown
                .world
                .annotations
                .get(&name)
                .and_then(|note| note.sketch.clone());
            if let Some(of) = of {
                // (Where the line of sight through where it is
                // dropped meets the sketch's plane.)
                let camera = &self.viewport.camera;
                let seen = self.viewport.shown.pose.transform_point(at);
                let sight = if camera.orthographic {
                    camera.back().as_dvec3()
                } else {
                    seen - camera.eye().as_dvec3()
                };
                let sight = back.transform_vector(sight);
                let normal = of.x.cross(of.y);
                let across = sight.dot(normal);
                let at = if across.abs() > 1e-9 * sight.length() {
                    at - sight * ((at - of.origin).dot(normal) / across)
                } else {
                    at
                };
                // While it is dragged it is only shown there: the
                // sketch, and every step after it, is built again
                // once, when it is dropped.
                self.held_note = Some(HeldNote {
                    name,
                    at,
                    dropped: settled,
                });
                if !settled {
                    return Ok(false);
                }
                let label = workpiece_core::math::Point2::new(
                    (at - of.origin).dot(of.x),
                    (at - of.origin).dot(of.y),
                );
                self.change(Some(key), |ws| {
                    let sketch = ws
                        .part_mut(&part)?
                        .operation_mut(&of.id)
                        .and_then(|op| op.downcast_mut::<workpiece_ops_sketch::Sketch>())
                        .with_context(|| format!("there is no sketch {:?}", of.id))?;
                    let dimension = sketch
                        .args
                        .constraints
                        .get_mut(&of.constraint)
                        .and_then(|c| c.dimension.as_mut())
                        .context("the sketch has no such dimension")?;
                    dimension.label = label;
                    Ok(())
                })?;
                // (The sketch is built again, its dimension there;
                // till that shows, it is shown where it was dropped.)
                true
            } else {
                // (Kept as far from what it is about as it is put.)
                let from = self
                    .viewport
                    .shown
                    .world
                    .annotations
                    .get(&name)
                    .map_or(workpiece_core::math::Point3::ZERO, |note| note.origin());
                // (Moved step by step while it is dragged: one change.)
                let was = std::mem::replace(&mut self.continuing, true);
                let moved = self.change(Some(key), |ws| {
                    let places = &mut ws.part_mut(&part)?.note_places;
                    places.insert(name, (at - from).to_array());
                    Ok(())
                });
                self.continuing = was;
                moved?;
                if settled {
                    self.history.seal();
                }
                false
            }
        };
        Ok(rebuild)
    }
}
