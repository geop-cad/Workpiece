//! What the model does about how parts are looked at: named camera
//! views, sections, the drawings made of them, and what parts say of
//! themselves.

use anyhow::Context;
use workpiece_ops_drawing::{CameraView, Looking};

use super::Model;

impl Model {
    /// The camera view that is edited, if the step that is edited is
    /// one: the part it is of, and the step.
    pub fn camera_view(&self) -> Option<(String, CameraView)> {
        let part = self.focused_part()?;
        let step = self.editing().last()?;
        let op = self.workspace.part(&part).ok()?.operation(step)?;
        Some((part, op.downcast_ref::<CameraView>()?.clone()))
    }

    /// Whether the step that is edited is a camera view that looks as
    /// the view does, and the view is turned otherwise than it has it:
    /// it is to take the view once that rests.
    pub fn takes_view(&self) -> bool {
        self.camera_view().is_some_and(|(_, view)| {
            view.args.looking == Looking::Current && view.args.view != Some(self.stance())
        })
    }

    /// The camera as it is, or where it is flying to, as a step keeps
    /// it.
    pub(crate) fn stance(&self) -> workpiece_ops_appearance::View {
        let camera = self
            .viewport
            .transition
            .map_or(self.viewport.camera, |t| t.to);
        workpiece_ops_appearance::View {
            target: camera.target.to_array(),
            rotation: camera.rotation.to_array(),
            distance: camera.distance,
            fov_y: camera.fov_y,
            orthographic: camera.orthographic,
        }
    }

    /// Sends the camera to the named view `name` of what shows.
    pub(crate) fn look_from(&mut self, name: &str) -> anyhow::Result<()> {
        let world = &self.viewport.shown.world;
        let seen = *world
            .views
            .get(name)
            .with_context(|| format!("there is no camera view {name}"))?;
        let pose = self.viewport.shown.pose;
        let base = self
            .viewport
            .transition
            .map_or(self.viewport.camera, |t| t.to);
        let mut to = match seen.at {
            Some((target, distance)) => {
                let mut to = base.facing(
                    pose.transform_point(target).as_vec3(),
                    pose.transform_vector(seen.towards).as_vec3(),
                    pose.transform_vector(seen.up).as_vec3(),
                );
                to.distance = distance as f32;
                to
            }
            None => base.facing(
                base.target,
                pose.transform_vector(seen.towards).as_vec3(),
                pose.transform_vector(seen.up).as_vec3(),
            ),
        };
        to.orthographic = seen.orthographic;
        self.fly(to);
        Ok(())
    }

    /// What the focused part says of itself, by property: its own
    /// values, what the properties are by default, and its name, its
    /// material and its mass.
    pub fn properties(&self) -> std::collections::BTreeMap<String, String> {
        let Some(path) = self.focused_part() else {
            return Default::default();
        };
        let facts = self.workspace.facts(&path);
        let mut all = facts.properties;
        // What it weighs, with what is placed in it, as every sheet
        // says it (kept by the world: measuring it takes long).
        use workpiece_shape::weigh::{mass_text, solid_bodies, weight};
        let world = &self.viewport.shown.world;
        let (kg, unweighed) = weighed(world.stamp, facts.unit, &facts.densities, || {
            let w = weight(world, facts.unit, &facts.densities);
            (w.kg, w.unweighed.len())
        });
        all.insert(
            "Mass".to_owned(),
            mass_text(kg, unweighed, solid_bodies(world), facts.unit),
        );
        all
    }
}

/// What the world stamped `stamp` weighs (in kilograms, and how many of
/// its bodies are not weighed), in `unit` and by `densities`: kept from
/// the last time for the same of them, else what `weigh` finds. (A
/// world not built by an engine has no stamp, and is weighed again.)
fn weighed(
    stamp: u64,
    unit: workpiece_core::Unit,
    densities: &std::collections::BTreeMap<String, f64>,
    weigh: impl FnOnce() -> (f64, usize),
) -> (f64, usize) {
    use std::hash::{Hash, Hasher};
    /// The world's stamp, what it was weighed by, and what it weighs.
    type Weighed = (u64, u64, (f64, usize));
    static KEPT: std::sync::Mutex<Option<Weighed>> = std::sync::Mutex::new(None);
    if stamp == 0 {
        return weigh();
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    format!("{unit:?}{densities:?}").hash(&mut hasher);
    let by = hasher.finish();
    let mut kept = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match *kept {
        Some((s, b, found)) if s == stamp && b == by => found,
        _ => {
            let found = weigh();
            *kept = Some((stamp, by, found));
            found
        }
    }
}
