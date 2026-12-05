//! What the model does about how parts are looked at: named camera
//! views, sections, the drawings made of them, and what parts say of
//! themselves.

use anyhow::Context;
use workpiece_ops_drawing::{CameraView, Drawing, Looking, Sheet};

use super::Model;
use crate::Message;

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

    /// Adds a drawing to the focused part and opens it: made from the
    /// sheet template `template`, or (`None`) an empty sheet like the
    /// first template's.
    pub(crate) fn new_drawing(&mut self, template: Option<&str>) -> anyhow::Result<()> {
        let part = self.focused_part().context("no active part")?;
        let sheets = &self.workspace.sheets;
        let from = match template {
            Some(name) => sheets
                .get(name)
                .with_context(|| format!("there is no sheet template {name}"))?
                .clone(),
            None => {
                let mut first = sheets.templates.first().cloned().unwrap_or_else(|| {
                    workpiece_ops_drawing::Template::three_views(
                        "ISO A3",
                        workpiece_ops_drawing::sheet::Format::A3,
                        false,
                    )
                });
                first.views.clear();
                first
            }
        };
        let program = self.workspace.part(&part)?;
        let id = program.fresh_id("drawing");
        let sheet = Sheet::of(&self.viewport.shown.world, program.unit, &id, &from);
        self.panel = None;
        self.update(Message::AddOperation {
            part,
            op: Drawing { id, args: sheet }.into(),
        })
    }

    /// What the focused part says of itself, by property: its own
    /// values, what the properties are by default, and its name, its
    /// material and its mass.
    pub fn properties(&self) -> std::collections::BTreeMap<String, String> {
        let Some(path) = self.focused_part() else {
            return Default::default();
        };
        let Ok(part) = self.workspace.part(&path) else {
            return Default::default();
        };
        let mut all = self.workspace.schema.values(&part.properties);
        let name = all.entry("Name".to_owned()).or_default();
        if name.trim().is_empty() {
            *name = std::path::Path::new(&path)
                .file_stem()
                .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
        }
        all.insert(
            "Material".to_owned(),
            part.material.clone().unwrap_or_default(),
        );
        // What it weighs, with what is placed in it, as every sheet
        // says it (kept by the world: measuring it takes long).
        let world = self.drawn();
        let densities: std::collections::BTreeMap<String, f64> = self
            .workspace
            .library
            .materials
            .iter()
            .map(|m| (m.name.clone(), m.density))
            .collect();
        use workpiece_ops_drawing::lay::{mass_text, solid_bodies, weight};
        let weighed = || weight(world, part.unit, &densities);
        let (kg, unweighed) = match world.stamp {
            0 => {
                let w = weighed();
                (w.kg, w.unweighed.len())
            }
            stamp => {
                let mut found = None;
                let kg = self.sheets_kept.number(format!("{stamp}/kg"), || {
                    let w = weighed();
                    found = Some(w.unweighed.len());
                    w.kg
                });
                let unweighed = self.sheets_kept.number(format!("{stamp}/unweighed"), || {
                    found.unwrap_or_else(|| weighed().unweighed.len()) as f64
                });
                (kg, unweighed as usize)
            }
        };
        all.insert(
            "Mass".to_owned(),
            mass_text(kg, unweighed, solid_bodies(world), part.unit),
        );
        all
    }
}
