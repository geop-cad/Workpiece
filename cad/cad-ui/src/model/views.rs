//! What the model does about how parts are looked at: named camera
//! views, sections, the drawings made of them, and what parts say of
//! themselves.

use anyhow::Context;
use workpiece_ops_drawing::{CameraView, Looking};

use super::{Model, VIEW_PREFIX};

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

    /// How the 3D view looks at the focused part (or where it is flying
    /// to), in the part's own frame.
    pub(crate) fn viewpoint(&self) -> workpiece_core::world::Viewpoint {
        let camera = self
            .viewport
            .transition
            .map_or(self.viewport.camera, |t| t.to);
        let back = self.viewport.shown.pose.inverse();
        let along = |v: glam::Vec3| back.transform_vector(v.as_dvec3()).normalize_or_zero();
        workpiece_core::world::Viewpoint {
            right: along(camera.right()),
            up: along(camera.up()),
            towards: along(camera.back()),
            orthographic: camera.orthographic,
            at: Some((
                back.transform_point(camera.target.as_dvec3()),
                f64::from(camera.distance),
            )),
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
    /// By the world's stamp and what it was weighed by: what it weighs.
    static KEPT: workpiece_core::Memo<(u64, u64), (f64, usize)> = workpiece_core::Memo::new(8);
    if stamp == 0 {
        return weigh();
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    format!("{unit:?}{densities:?}").hash(&mut hasher);
    KEPT.get_or((stamp, hasher.finish()), weigh)
}

impl Model {
    /// Keeps the view as it is as a step. Whether the model is to be built again.
    pub(super) fn on_save_view(&mut self) -> anyhow::Result<bool> {
        let rebuild = {
            let part = self.focused_part().context("no active part")?;
            let hidden: Vec<String> = self
                .user_hidden
                .iter()
                .filter(|(p, _)| *p == part)
                .map(|(_, n)| n.clone())
                .collect();
            let c = self.viewport.camera;
            let kept = serde_json::json!({
                "hidden": hidden,
                "camera": {
                    "target": c.target.to_array(),
                    "rotation": c.rotation.to_array(),
                    "distance": c.distance,
                    "fov_y": c.fov_y,
                    "orthographic": c.orthographic,
                },
            })
            .to_string();
            self.change(None, |ws| {
                let p = ws.part_mut(&part)?;
                let n = (1..)
                    .find(|n| !p.properties.contains_key(&format!("{VIEW_PREFIX}View {n}")))
                    .unwrap_or(1);
                p.properties.insert(format!("{VIEW_PREFIX}View {n}"), kept);
                Ok(())
            })?;
            true
        };
        Ok(rebuild)
    }

    /// Looks as the camera view `name` does. Whether the model is to be built again.
    pub(super) fn on_apply_view(&mut self, name: String) -> anyhow::Result<bool> {
        let rebuild = {
            let part = self.focused_part().context("no active part")?;
            let text = self
                .workspace
                .part(&part)?
                .properties
                .get(&format!("{VIEW_PREFIX}{name}"))
                .cloned()
                .context("no such view")?;
            let kept: serde_json::Value = serde_json::from_str(&text)?;
            self.user_hidden.retain(|(p, _)| *p != part);
            for name in kept["hidden"].as_array().into_iter().flatten() {
                if let Some(name) = name.as_str() {
                    self.user_hidden.insert((part.clone(), name.to_owned()));
                }
            }
            let c = &kept["camera"];
            let floats = |v: &serde_json::Value| -> Vec<f32> {
                v.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_f64().map(|x| x as f32))
                    .collect()
            };
            let (t, r) = (floats(&c["target"]), floats(&c["rotation"]));
            if let ([x, y, z], [a, b, cc, d]) = (&t[..], &r[..]) {
                let camera = &mut self.viewport.camera;
                camera.target = glam::Vec3::new(*x, *y, *z);
                camera.rotation = glam::Quat::from_xyzw(*a, *b, *cc, *d).normalize();
                if let Some(distance) = c["distance"].as_f64() {
                    camera.distance = distance as f32;
                }
                if let Some(fov) = c["fov_y"].as_f64() {
                    camera.fov_y = fov as f32;
                }
                camera.orthographic = c["orthographic"].as_bool().unwrap_or(camera.orthographic);
            }
            true
        };
        Ok(rebuild)
    }
}
