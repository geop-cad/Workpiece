use anyhow::Context;
use std::collections::BTreeMap;

use workpiece_core::{Builder, Cache, Measure, Parameters};

use crate::AnyOperation;

/// A named number of a part, for the formulas of its operations'
/// arguments.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Parameter {
    /// Its name, as formulas write it.
    pub name: String,
    /// Its value: a number, or a formula over the parameters before it.
    pub value: Measure,
}

/// A variant of a part: a row of its table, giving some of its parameters
/// other values.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Variant {
    /// Its name, as placing the part chooses it.
    pub name: String,
    /// The parameters it sets, by name; the others keep the part's own
    /// values.
    #[serde(default)]
    pub values: BTreeMap<String, Measure>,
}

/// A part: a program of operations, and its outputs. Applying the
/// program to an empty world gives the part's geometry;
/// [`Workspace::build`](crate::Workspace::build) does that. The outputs
/// are made of what it gives: drawings, renderings, assembly
/// instructions.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Part {
    /// The operations that build the part and change it, in the order
    /// they are applied. No output is among them (see
    /// [`Part::outputs`]).
    pub program: Vec<AnyOperation>,
    /// The part's outputs: steps made of the part as its whole program
    /// leaves it, which change nothing of it (see
    /// [`Operation::output`](workpiece_core::Operation::output)) — its
    /// drawings, renderings and assembly instructions. Each is by
    /// itself: none reads another, so they are made side by side, after
    /// the program, and a change to one builds nothing again. A step
    /// that is an output is always here, never in the program, however
    /// the part was said (see [`Part::new`], [`Part::migrated`],
    /// [`Part::insert`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<AnyOperation>,
    /// The part's parameters, in order: each may use the ones before it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<Parameter>,
    /// The part's table: its variants.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<Variant>,
    /// The unit of length its numbers are in.
    #[serde(default, skip_serializing_if = "workpiece_core::Unit::is_default")]
    pub unit: workpiece_core::Unit,
    /// What the part is made of, where nothing else is said: a
    /// material, by its name in the library (see
    /// [`Library`](crate::Library)). Steps give single bodies and faces
    /// other materials and colours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// What the part says of itself, by property (see
    /// [`Schema`](crate::Schema)): what it does not say is as the
    /// property is by default.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub properties: std::collections::BTreeMap<String, String>,
    /// The script the part was made of, where a script made it (the
    /// browser's assistant keeps the Python it wrote here): to read and
    /// copy, and to start a change from. Nothing builds from it; the
    /// part may have been changed by hand since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Where the text of what is said of the model stands on it, by the
    /// annotation's name, where the user stood it elsewhere than it
    /// stands by itself: how far from the point it is about (see
    /// `Annotation::origin`), so that it goes along when that moves.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub note_places: std::collections::BTreeMap<String, [f64; 3]>,
    /// Where the operations start solving from: what they worked out the
    /// last time the part was built (see [`Cache`]). An input of the
    /// build like the program: it is saved with the part, since from
    /// another cache the part could build to another solution.
    #[serde(default, skip_serializing_if = "Cache::is_empty")]
    pub cache: Cache,
    /// A small picture of the part, taken when it was last saved: what
    /// lists of parts show of it. It is no part of the part (see
    /// [`Pictured`](crate::Pictured)): none, for a part never pictured.
    #[serde(default, skip_serializing_if = "crate::Pictured::is_none")]
    pub preview: crate::Pictured,
}

impl Part {
    /// The order its instructions put its parts together in, by the ids
    /// of the steps that place them; empty where that is the steps' own.
    pub fn build_order(&self) -> &[String] {
        self.outputs
            .iter()
            .find_map(|op| op.downcast_ref::<workpiece_ops_drawing::Instructions>())
            .map_or(&[], |i| &i.args.order)
    }

    /// A part of the steps `steps`, never built: those that are outputs
    /// are its outputs, the others its program, each in the order given.
    pub fn new(steps: Vec<AnyOperation>) -> Self {
        let (outputs, program) = steps.into_iter().partition(AnyOperation::output);
        Self {
            program,
            outputs,
            ..Self::default()
        }
    }

    /// Every step: the program's, in order, then the outputs.
    pub fn steps(&self) -> impl Iterator<Item = &AnyOperation> {
        self.program.iter().chain(&self.outputs)
    }

    /// The same, to change them.
    pub fn steps_mut(&mut self) -> impl Iterator<Item = &mut AnyOperation> {
        self.program.iter_mut().chain(&mut self.outputs)
    }

    /// Puts the step `op` in: an output at the end of the outputs, any
    /// other at position `at` of the program (its end, for `None` or a
    /// position past it). Where it went: whether among the outputs, and
    /// its position there.
    pub fn insert(&mut self, op: AnyOperation, at: Option<usize>) -> (bool, usize) {
        if op.output() {
            self.outputs.push(op);
            (true, self.outputs.len() - 1)
        } else {
            let at = at.unwrap_or(self.program.len()).min(self.program.len());
            self.program.insert(at, op);
            (false, at)
        }
    }

    /// The values of the parameters: of `variant`, or the part's own.
    /// Fails for a variant the part does not have, or a parameter whose
    /// formula cannot be valued (it may use the parameters before it).
    pub fn resolve(&self, variant: Option<&str>) -> anyhow::Result<Parameters> {
        let overrides = match variant {
            Some(name) => Some(
                &self
                    .variants
                    .iter()
                    .find(|v| v.name == name)
                    .with_context(|| format!("no variant {name:?}"))?
                    .values,
            ),
            None => None,
        };
        let mut values = Parameters::new();
        for parameter in &self.parameters {
            let measure = overrides
                .and_then(|o| o.get(&parameter.name))
                .unwrap_or(&parameter.value);
            let value = measure
                .resolve(&values)
                .with_context(|| format!("parameter {:?}", parameter.name))?;
            values.insert(parameter.name.clone(), value);
        }
        Ok(values)
    }

    /// Applies each operation in order to the world being built. Fails on
    /// the first operation that fails.
    pub fn apply(&self, builder: &mut dyn Builder) -> anyhow::Result<()> {
        self.apply_steps(builder, self.program.len())
    }

    /// Applies the first `steps` operations (all, if there are fewer).
    pub fn apply_steps(&self, builder: &mut dyn Builder, steps: usize) -> anyhow::Result<()> {
        self.apply_where(builder, &|i| i < steps)
    }

    /// Applies the operations whose positions `keep` takes, in order.
    pub fn apply_where(
        &self,
        builder: &mut dyn Builder,
        keep: &dyn Fn(usize) -> bool,
    ) -> anyhow::Result<()> {
        for op in self
            .program
            .iter()
            .enumerate()
            .filter(|(i, _)| keep(*i))
            .map(|(_, op)| op)
        {
            op.apply(builder)
                .with_context(|| format!("operation {:?}", op.id()))?;
        }
        Ok(())
    }

    /// What the part is, in a word: the same for two parts that build
    /// the same — whose steps, parameters, variants, unit and material
    /// are the same — whatever their caches hold. A preview says which
    /// part it is a picture of by it.
    pub fn stamp(&self) -> String {
        let mut stamp = crate::preview::Stamp::default();
        let what = (
            &self.program,
            &self.outputs,
            &self.parameters,
            &self.variants,
            &self.unit,
            &self.material,
        );
        // (Writing to a hasher does not fail.)
        let _ = serde_json::to_writer(&mut stamp, &what);
        format!("{:016x}", stamp.0)
    }

    /// The part's preview, if it has one of the part as it is now.
    pub fn fresh_preview(&self) -> Option<&crate::Preview> {
        self.preview.0.as_ref().filter(|p| p.of == self.stamp())
    }

    /// The part as file contents (JSON).
    pub fn to_text(&self) -> anyhow::Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// The part in file contents written by [`to_text`](Self::to_text).
    pub fn from_text(text: &str) -> anyhow::Result<Self> {
        // (Its steps are read by the operations there are.)
        crate::registry();
        let part: Part = serde_json::from_str(text)?;
        Ok(part.migrated())
    }

    /// Takes back what deletes a flat pattern a view of a drawing names
    /// (see [`Part::migrated`]).
    fn keep_drawn_flat_patterns(&mut self) {
        use workpiece_ops_bodies::DeleteBody;
        let drawn: Vec<String> = self
            .outputs
            .iter()
            .filter_map(|op| op.downcast_ref::<workpiece_ops_drawing::Drawing>())
            .flat_map(|d| d.args.views.iter().flat_map(|v| v.bodies.iter().cloned()))
            .filter(|name| {
                let step = self.program.iter().find(|op| op.id() == name);
                step.is_some_and(|op| op.kind() == "Unfold")
            })
            .collect();
        if drawn.is_empty() {
            return;
        }
        self.program.retain_mut(|op| {
            let Some(delete) = op.downcast_mut::<DeleteBody>() else {
                return true;
            };
            let bodies = &mut delete.args.bodies;
            let before = bodies.len();
            bodies.retain(|b| !drawn.iter().any(|name| name == b.name()));
            bodies.len() == before || !bodies.is_empty()
        });
    }

    /// The part with the faces of its meshes called by names of their own,
    /// where an older program called them by where they were among the
    /// faces (see [`MeshArgs::name_faces`](workpiece_ops_mesh::MeshArgs)):
    /// all that refers to them, by whatever step, does by the new names.
    fn with_named_faces(mut self) -> Self {
        let mut renamed = Vec::new();
        for op in &mut self.program {
            let id = op.id().to_owned();
            if let Some(mesh) = op.downcast_mut::<workpiece_ops_mesh::Mesh>() {
                let names = mesh.args.name_faces();
                if !names.is_empty() {
                    renamed.push((id, names.into_iter().collect()));
                }
            }
        }
        if renamed.is_empty() {
            return self;
        }
        let read = || -> anyhow::Result<Self> {
            let mut value = serde_json::to_value(&self)?;
            crate::naming::rename_faces(&mut value, &renamed);
            Ok(serde_json::from_value(value)?)
        };
        read().unwrap_or(self)
    }

    /// The part as this program writes it, of one an older program
    /// wrote: what its assembly instructions said of a step of its own
    /// (what is said of how it is done, from where it is seen) is said
    /// by the step that places the part — what a subassembly's step is
    /// said by stays where it was, as the subassembly's file is another.
    /// And of a part whose program had outputs among its steps (as every
    /// part had, before outputs were kept apart): they are its outputs,
    /// in the order they were in, after those it has. (Made of the part
    /// whole now, where each was of the steps before it: the same, but
    /// for a drawing that showed the part half made.)
    /// And of one whose meshes' faces were called by their number: by
    /// names of their own.
    /// And of one that deleted a flat pattern once it was drawn, so that
    /// it did not weigh with the part: it does not anyway now, and has to
    /// be there to be drawn.
    #[must_use]
    pub fn migrated(mut self) -> Self {
        use workpiece_core::world::ShownFrom;
        if self.program.iter().any(AnyOperation::output) {
            let (outputs, program): (Vec<_>, Vec<_>) = std::mem::take(&mut self.program)
                .into_iter()
                .partition(AnyOperation::output);
            self.program = program;
            self.outputs.extend(outputs);
        }
        self.keep_drawn_flat_patterns();
        self = self.with_named_faces();
        use workpiece_ops_drawing::Instructions;
        use workpiece_ops_instances::AddPart;
        use workpiece_ops_standard::StandardPart;
        // What an Add part step said of how it is shown, before how it is
        // held said it.
        for op in &mut self.program {
            if let Some(add) = op.downcast_mut::<AddPart>() {
                add.args.hold = add.args.held();
                add.args.old_view = None;
                add.args.old_text.clear();
            }
        }
        let mut said: Vec<(
            String,
            Option<String>,
            Option<workpiece_core::world::Viewpoint>,
        )> = Vec::new();
        for op in &mut self.outputs {
            let Some(instructions) = op.downcast_mut::<Instructions>() else {
                continue;
            };
            let args = &mut instructions.args;
            let own = |step: &str| !step.contains('/');
            for note in args.notes.iter().filter(|n| own(&n.step)) {
                said.push((note.step.clone(), Some(note.text.clone()), None));
            }
            for camera in args.cameras.iter().filter(|c| own(&c.step)) {
                let [right, up, towards] = camera.side.basis();
                let view = workpiece_core::world::Viewpoint {
                    right,
                    up,
                    towards,
                    orthographic: true,
                    at: None,
                };
                said.push((camera.step.clone(), None, Some(view)));
            }
        }
        if said.is_empty() {
            return self;
        }
        let mut moved: Vec<String> = Vec::new();
        for op in &mut self.program {
            let id = op.id().to_owned();
            let hold = if let Some(add) = op.downcast_mut::<AddPart>() {
                &mut add.args.hold
            } else if let Some(standard) = op.downcast_mut::<StandardPart>() {
                &mut standard.args.hold
            } else {
                continue;
            };
            for (step, text, view) in &said {
                if *step != id {
                    continue;
                }
                if let Some(text) = text {
                    hold.text = match hold.text.is_empty() {
                        true => text.clone(),
                        false => format!("{}\n{text}", hold.text),
                    };
                }
                if let Some(view) = view {
                    hold.view = ShownFrom::Taken(*view);
                }
                moved.push(step.clone());
            }
        }
        // (What found its step is said there, and only there.)
        for op in &mut self.outputs {
            if let Some(instructions) = op.downcast_mut::<Instructions>() {
                let args = &mut instructions.args;
                args.notes.retain(|n| !moved.contains(&n.step));
                args.cameras.retain(|c| !moved.contains(&c.step));
            }
        }
        self
    }

    /// Puts the part placed by the step `id` at `pose`: where it is is
    /// kept in the cache, not among the step's arguments.
    #[must_use]
    pub fn placing(mut self, id: &str, pose: &workpiece_core::Pose) -> Self {
        self.cache
            .replace(id, workpiece_ops_instances::assembly::kept(pose));
        self
    }

    /// The paths of the parts this part places, in order, without repeats:
    /// what has to be loaded with it.
    pub fn placed_parts(&self) -> Vec<String> {
        let mut parts: Vec<String> = Vec::new();
        for op in &self.program {
            if let Some((path, _)) = op.placed()
                && !parts.iter().any(|p| p == path)
            {
                parts.push(path.to_owned());
            }
        }
        parts
    }

    /// The paths of the parts it is built from: those it places, and the
    /// assemblies whose features edit it.
    pub fn needed_parts(&self) -> Vec<String> {
        let mut paths = self.placed_parts();
        for stands in self.program.iter().filter_map(crate::features::stands_for) {
            if !paths.contains(&stands.assembly) {
                paths.push(stands.assembly.clone());
            }
        }
        paths
    }

    /// The operation with this id, of the program or an output.
    pub fn operation(&self, id: &str) -> Option<&AnyOperation> {
        self.steps().find(|op| op.id() == id)
    }

    /// The operation with this id, for changing it.
    pub fn operation_mut(&mut self, id: &str) -> Option<&mut AnyOperation> {
        self.steps_mut().find(|op| op.id() == id)
    }

    /// Whether the step `id` is one of the outputs.
    pub fn is_output(&self, id: &str) -> bool {
        self.outputs.iter().any(|op| op.id() == id)
    }

    /// The first operation that refers to something an operation at or
    /// after it makes, with that operation: `None` for a program in an
    /// order it can be built in.
    fn out_of_order(&self) -> Option<(&str, &str)> {
        self.program.iter().enumerate().find_map(|(i, op)| {
            let references = op.references();
            let maker = self.program[i..]
                .iter()
                .find(|later| references.iter().any(|s| s.made_by(later.id())))?;
            Some((op.id(), maker.id()))
        })
    }

    /// Moves the operation `id` to position `to` of its list — the
    /// program, or the outputs for an output (the last, if there are
    /// fewer): an output stays among the outputs, a step of the program
    /// in the program. Fails if that puts an operation before one it
    /// refers to.
    pub fn move_operation(&mut self, id: &str, to: usize) -> anyhow::Result<()> {
        let list = if self.is_output(id) {
            &mut self.outputs
        } else {
            &mut self.program
        };
        let from = list
            .iter()
            .position(|op| op.id() == id)
            .with_context(|| format!("no operation {id:?}"))?;
        let op = list.remove(from);
        let to = to.min(list.len());
        list.insert(to, op);
        if let Some((user, maker)) = self.out_of_order() {
            anyhow::bail!("{user} uses {maker}, so it has to come after it");
        }
        Ok(())
    }

    /// Removes the operation `id`, with what it left in the cache. Fails
    /// if another operation refers to something it makes.
    pub fn remove_operation(&mut self, id: &str) -> anyhow::Result<()> {
        anyhow::ensure!(self.operation(id).is_some(), "no operation {id:?}");
        let users: Vec<&str> = self
            .steps()
            .filter(|op| op.id() != id && op.references().iter().any(|s| s.made_by(id)))
            .map(AnyOperation::id)
            .collect();
        anyhow::ensure!(
            users.is_empty(),
            "{id} is used by {}: remove or repoint {} first",
            users.join(", "),
            if users.len() == 1 { "it" } else { "them" }
        );
        self.program.retain(|op| op.id() != id);
        self.outputs.retain(|op| op.id() != id);
        self.cache.replace(id, []);
        Ok(())
    }

    /// Renames the operation `id` to `name`; the operations that refer to
    /// what it makes follow, and its cache goes with it. Fails for a name
    /// that is empty, has a `/` (names of what an operation makes are
    /// `"{id}/…"`), or is taken.
    pub fn rename_operation(&mut self, id: &str, name: &str) -> anyhow::Result<()> {
        let name = name.trim();
        if name == id {
            return Ok(());
        }
        anyhow::ensure!(!name.is_empty(), "a step needs a name");
        anyhow::ensure!(!name.contains('/'), "a step's name cannot have a / in it");
        anyhow::ensure!(
            self.operation(name).is_none(),
            "there is a step called {name:?} already"
        );
        self.operation_mut(id)
            .with_context(|| format!("no operation {id:?}"))?
            .set_id(name);
        for op in self.steps_mut() {
            op.follow_rename(id, name);
        }
        // (What a library part's faces are called starts with its step's
        // name; those of a part of a file are as that has them.)
        let library = self.operation(name).is_some_and(|op| {
            op.downcast_ref::<workpiece_ops_cable::HarnessPart>()
                .is_some_and(|part| part.args.file.is_none())
                || op
                    .downcast_ref::<workpiece_ops_standard::StandardPart>()
                    .is_some()
        });
        if library {
            for op in self.steps_mut() {
                op.follow_inside(id, name);
            }
        }
        self.cache.rename(id, name);
        Ok(())
    }

    /// An id not used by any operation yet: `prefix` followed by the
    /// smallest free number from 1.
    pub fn fresh_id(&self, prefix: &str) -> String {
        (1..)
            .map(|n| format!("{prefix}{n}"))
            .find(|id| self.operation(id).is_none())
            .expect("unbounded range")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workspace;
    use std::collections::BTreeMap;
    use workpiece_core::math::Point3;
    use workpiece_core::world::Datum;
    use workpiece_core::{Pose, Reference, Widget, World};
    use workpiece_ops_datum::AddFrameArgs;
    use workpiece_ops_datum::{AddFrame, AddPlane, AddPlaneArgs, PlaneMode};
    use workpiece_ops_instances::{AddPart, AddPartArgs};

    /// A frame, and a plane offset from that frame's XY plane.
    fn part() -> Part {
        Part {
            program: vec![
                AddFrameArgs::at("frame", Pose::from_translation(Point3::Z)).into(),
                AddPlane {
                    id: "plane".into(),
                    args: AddPlaneArgs {
                        mode: PlaneMode::Offset,
                        references: vec![
                            (Reference::<()>::frame_axis("frame", workpiece_core::Axis::Z).source)
                                .into(),
                        ],
                        distance: 2.0,
                        ..AddPlaneArgs::default()
                    },
                }
                .into(),
            ],
            ..Default::default()
        }
    }

    /// Builds `part`, and keeps what was worked out with it, as a file of
    /// it does.
    fn built(part: &mut Part) -> anyhow::Result<std::sync::Arc<World>> {
        let ws = Workspace {
            parts: BTreeMap::from([("part".to_owned(), part.clone())]),
            ..Workspace::default()
        };
        let (world, cache) = ws.build_cached("part", &|_| true)?;
        part.cache = cache;
        Ok(world)
    }

    #[test]
    fn a_shell_stays_open_where_it_was_when_its_mesh_changes() -> anyhow::Result<()> {
        use workpiece_ops_faces::{Shell, ShellArgs};
        use workpiece_ops_mesh::poly::Item;
        use workpiece_ops_mesh::{Mesh, MeshArgs, Primitive, ops};
        use workpiece_shape::weigh::solid_bodies;
        let mesh = Primitive::Box.mesh(20.0, 1, Point3::ZERO).with_names();
        let mut part = Part::new(vec![
            Mesh {
                id: "box".into(),
                args: MeshArgs {
                    mesh,
                    smooth: false,
                    ..MeshArgs::default()
                },
            }
            .into(),
            Shell {
                id: "shell".into(),
                args: ShellArgs {
                    faces: vec![Reference::topology("box/f4")],
                    thickness: 1.0.into(),
                },
            }
            .into(),
        ]);
        let volume = |w: &World| -> f64 {
            let all = w.topo.bodies().iter();
            let read = all.map(|(body, _)| workpiece_boolean::read(&w.topo, body).expect("read"));
            read.map(|s| workpiece_boolean::measure(&s).volume).sum()
        };
        let was = volume(&*built(&mut part)?);
        assert!((was - (8000.0 - 18.0 * 18.0 * 19.0)).abs() < 1e-3, "{was}");
        // A face before it cut in four: it is another in the row of them.
        let mesh_of = |part: &mut Part, now: &dyn Fn(&workpiece_ops_mesh::poly::Poly) -> _| {
            let step = part.program[0].downcast_mut::<Mesh>().expect("the mesh");
            step.args.mesh = now(&step.args.mesh);
        };
        mesh_of(&mut part, &|mesh| {
            let mut mesh = ops::inset(mesh, &[Item::Face(0)], 4.0, 0.0, false)
                .expect("inset")
                .0;
            mesh.faces.rotate_left(3);
            mesh.with_names()
        });
        let world = built(&mut part)?;
        assert_eq!(solid_bodies(&world), 1);
        assert!((volume(&world) - was).abs() < was * 1e-6);
        // Gone, and another near where it was: missed, as nobody
        // picked that.
        mesh_of(&mut part, &|mesh| {
            let mut mesh = mesh.clone();
            let old = mesh.faces.iter().position(|f| f.called.id == Some(4));
            let old = mesh.faces.remove(old.expect("the face"));
            let ring: Vec<usize> = old.iter().copied().collect();
            let away = (0..mesh.faces.len()).fold(Point3::ZERO, |sum, f| sum - mesh.center(f));
            for &p in &ring {
                mesh.points[p] += away.normalize() * 2.0;
            }
            mesh.faces.push(ring.into());
            mesh.with_names()
        });
        let error = built(&mut part).map(|_| ()).expect_err("the face is gone");
        assert!(format!("{error:#}").contains("box/f4"), "{error:#}");
        Ok(())
    }

    #[test]
    fn a_file_with_old_names_of_mesh_faces_is_read_with_the_new() -> anyhow::Result<()> {
        use workpiece_ops_faces::{Shell, ShellArgs};
        use workpiece_ops_mesh::poly::Poly;
        use workpiece_ops_mesh::{Mesh, MeshArgs, Primitive};
        // Half a box, and its mirror image: that had the numbers from 5 on.
        let whole = Primitive::Box.mesh(20.0, 1, Point3::Y * 10.0);
        let mut half: Poly = whole.clone();
        half.faces
            .retain(|f| f.iter().any(|&p| whole.points[p].y.abs() > 1e-9));
        assert_eq!((half.faces.len(), half.named), (5, 0));
        let mut part = Part::new(vec![
            Mesh {
                id: "box".into(),
                args: MeshArgs {
                    mesh: half,
                    smooth: false,
                    mirror: [false, true, false],
                    ..MeshArgs::default()
                },
            }
            .into(),
            Shell {
                id: "shell".into(),
                args: ShellArgs {
                    faces: vec![Reference::topology("box/f7")],
                    thickness: 1.0.into(),
                },
            }
            .into(),
        ]);
        let text = part.to_text()?;
        part = Part::from_text(&text)?;
        let shell = part.program[1].downcast_ref::<Shell>().expect("the shell");
        let picked = format!("{:?}", shell.args.faces);
        assert!(picked.contains("box/f2y"), "{picked}");
        built(&mut part)?;
        // (Once: written and read again, it stays.)
        let again = part.to_text()?;
        assert_eq!(Part::from_text(&again)?.to_text()?, again);
        Ok(())
    }

    /// A bent sheet, its flat pattern and a sheet of each.
    fn cover() -> anyhow::Result<Part> {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/sheet_metal_cover/sheet_metal_cover.wpc"
        );
        Part::from_text(&std::fs::read_to_string(file)?)
    }

    #[test]
    fn a_flat_pattern_is_there_but_no_part_of_the_part() -> anyhow::Result<()> {
        use workpiece_core::Unit;
        use workpiece_shape::weigh::{solid_bodies, weight};
        let mut bent = cover()?;
        bent.program
            .retain(|op| !["flat", "developed"].contains(&op.id()));
        let place = AddPart {
            id: "placed".into(),
            args: AddPartArgs {
                part: "cover".into(),
                ..AddPartArgs::default()
            },
        };
        let ws = Workspace {
            parts: BTreeMap::from([
                ("cover".to_owned(), cover()?),
                ("bent".to_owned(), bent),
                ("top".to_owned(), Part::new(vec![place.into()])),
            ]),
            ..Workspace::default()
        };
        let cover = ws.build("cover")?;
        let bodies = |w: &World| w.topo.bodies().iter().count();
        // It is in the model, and its size too, but not in the part.
        assert_eq!(bodies(&cover), 2);
        assert!(cover.annotations.contains_key("developed"));
        let part = cover.part();
        assert_eq!(bodies(&part), 1);
        assert!(!part.annotations.contains_key("developed"));
        assert_ne!(part.stamp, cover.stamp);
        // It weighs as if it had none, and is placed without it.
        let steel = BTreeMap::from([("Steel".to_owned(), 7850.0)]);
        let kg = |w: &World| weight(w, Unit::Millimetre, &steel).kg;
        assert!(kg(&cover) > 0.0);
        assert_eq!(kg(&cover), kg(&*ws.build("bent")?));
        assert_eq!(solid_bodies(&cover), 1);
        let top = ws.build("top")?;
        assert_eq!(bodies(&top.instances["placed"].world), 1);
        Ok(())
    }

    #[test]
    fn a_file_that_deleted_its_drawn_flat_pattern_is_read_with_it() -> anyhow::Result<()> {
        use workpiece_ops_bodies::{DeleteBody, DeleteBodyArgs};
        let delete = |bodies: &[&str]| -> AnyOperation {
            DeleteBody {
                id: "gone".into(),
                args: DeleteBodyArgs {
                    bodies: bodies.iter().map(|b| Reference::topology(*b)).collect(),
                },
            }
            .into()
        };
        let read = |with: AnyOperation| -> anyhow::Result<Part> {
            let mut part = cover()?;
            part.program.push(with);
            Part::from_text(&part.to_text()?)
        };
        assert!(read(delete(&["flat"]))?.operation("gone").is_none());
        // What else it deletes, it does; and a body that is no flat
        // pattern is deleted, drawn or not.
        let both = read(delete(&["flat", "base"]))?;
        let kept = both.operation("gone").context("the step")?;
        assert_eq!(kept.references().len(), 1);
        assert!(read(delete(&["base"]))?.operation("gone").is_some());
        Ok(())
    }

    /// A part placing `part()` twice.
    fn pair() -> Part {
        let add = |id: &str| -> AnyOperation {
            AddPart {
                id: id.into(),
                args: AddPartArgs {
                    part: "single".into(),
                    variant: None,
                    hold: Default::default(),
                    bodies: Vec::new(),
                    ..Default::default()
                },
            }
            .into()
        };
        let at = |x: f64| Pose::from_translation(Point3::new(x, 0.0, 0.0));
        Part::new(vec![add("left"), add("right")])
            .placing("left", &at(-1.0))
            .placing("right", &at(1.0))
    }

    fn sheet(id: &str) -> AnyOperation {
        workpiece_ops_drawing::Drawing {
            id: id.into(),
            args: workpiece_ops_drawing::Sheet::default(),
        }
        .into()
    }

    #[test]
    fn an_output_is_never_among_the_steps_that_build() -> anyhow::Result<()> {
        let frame = |id: &str| -> AnyOperation { AddFrameArgs::at(id, Pose::IDENTITY).into() };
        // Said among the steps: the outputs are set apart, in order.
        let mut part = Part::new(vec![frame("a"), sheet("one"), frame("b"), sheet("two")]);
        let ids = |ops: &[AnyOperation]| ops.iter().map(|o| o.id().to_owned()).collect::<Vec<_>>();
        assert_eq!(ids(&part.program), ["a", "b"]);
        assert_eq!(ids(&part.outputs), ["one", "two"]);
        // Put in at a place in the program: an output still goes last
        // among the outputs, a step of the program where it is put.
        assert_eq!(part.insert(sheet("three"), Some(0)), (true, 2));
        assert_eq!(part.insert(frame("c"), Some(1)), (false, 1));
        assert_eq!(ids(&part.program), ["a", "c", "b"]);
        // Moved, each stays in its list.
        part.move_operation("three", 0)?;
        assert_eq!(ids(&part.outputs), ["three", "one", "two"]);
        part.move_operation("b", 0)?;
        assert_eq!(ids(&part.program), ["b", "a", "c"]);
        // Found, renamed and removed by name wherever it is.
        assert!(part.is_output("one") && !part.is_output("a"));
        part.rename_operation("one", "first")?;
        assert!(part.operation("first").is_some());
        part.remove_operation("two")?;
        assert_eq!(ids(&part.outputs), ["three", "first"]);
        Ok(())
    }

    #[test]
    fn a_file_with_a_drawing_among_its_steps_reads_with_it_an_output() -> anyhow::Result<()> {
        // (As an older program wrote it: the drawing between two steps.)
        let mut old = serde_json::to_value(Part::new(vec![
            AddFrameArgs::at("a", Pose::IDENTITY).into(),
            AddFrameArgs::at("b", Pose::IDENTITY).into(),
        ]))?;
        let drawing = serde_json::to_value(sheet("sheet"))?;
        old["program"]
            .as_array_mut()
            .expect("a program")
            .insert(1, drawing);
        let part = Part::from_text(&old.to_string())?;
        let ids: Vec<&str> = part.program.iter().map(AnyOperation::id).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(part.outputs.len(), 1);
        assert_eq!(part.outputs[0].id(), "sheet");
        // And written so: the outputs after the program.
        let text = part.to_text()?;
        assert!(text.find("\"outputs\"") > text.find("\"program\""));
        Ok(())
    }

    #[test]
    fn what_old_instructions_said_of_a_step_is_said_by_the_step() -> anyhow::Result<()> {
        use workpiece_ops_drawing::sheet::Side;
        use workpiece_ops_drawing::{Instructions, InstructionsArgs, StepCamera, StepNote};
        let note = |step: &str, text: &str| StepNote {
            step: step.into(),
            text: text.into(),
        };
        let part = Part::new(vec![
            AddPart {
                id: "wing".into(),
                args: AddPartArgs {
                    part: "wing.wpc".into(),
                    ..Default::default()
                },
            }
            .into(),
            Instructions {
                id: "instructions".into(),
                args: InstructionsArgs {
                    notes: vec![
                        note("wing", "Lower it onto the saddle"),
                        note("wing", "Slide it forward"),
                        note("wing_asm/spar", "Glue the spar"),
                    ],
                    cameras: vec![StepCamera {
                        step: "wing".into(),
                        side: Side::Top,
                    }],
                    ..Default::default()
                },
            }
            .into(),
        ]);
        let text = part.to_text()?;
        let read = Part::from_text(&text)?;
        let wing = read.program[0].downcast_ref::<AddPart>().expect("the step");
        assert_eq!(
            wing.args.hold.text,
            "Lower it onto the saddle\nSlide it forward"
        );
        let workpiece_core::world::ShownFrom::Taken(view) = wing.args.hold.view else {
            panic!("its view taken: {:?}", wing.args.hold.view);
        };
        assert!(view.towards.abs_diff_eq(Point3::Z, 1e-12));
        // What is of a subassembly's step stays with the instructions.
        let instructions = read.outputs[0]
            .downcast_ref::<Instructions>()
            .expect("the instructions");
        assert_eq!(
            instructions.args.notes,
            [note("wing_asm/spar", "Glue the spar")]
        );
        assert!(instructions.args.cameras.is_empty());
        // An Add part step as it said how it is shown before how it is
        // held said it.
        let before = r#"{"program":[{"AddPart":{"id":"lid","args":{"part":"lid.wpc",
            "hold":{"mates":[],"fixed":true},"text":"Snap it on",
            "view":{"right":[1,0,0],"up":[0,1,0],"towards":[0,0,1],"orthographic":true}}}}]}"#;
        let read = Part::from_text(before)?;
        let lid = read.program[0].downcast_ref::<AddPart>().expect("the step");
        assert_eq!(lid.args.hold.text, "Snap it on");
        assert!(matches!(
            lid.args.hold.view,
            workpiece_core::world::ShownFrom::Taken(_)
        ));
        let written = read.to_text()?;
        let again = Part::from_text(&written)?;
        assert_eq!(again, read);
        Ok(())
    }

    #[test]
    fn building_applies_the_program_in_order() -> anyhow::Result<()> {
        let ws = Workspace::new(BTreeMap::from([("single".into(), part())]));
        let world = ws.build("single")?;
        let Some(Datum::Plane(p)) = world.datums.get("plane") else {
            anyhow::bail!("no plane");
        };
        assert!(p.origin().abs_diff_eq(Point3::new(0.0, 0.0, 3.0), 1e-12));

        let mut broken = part();
        broken.program.swap(0, 1);
        let ws = Workspace::new(BTreeMap::from([("single".into(), broken)]));
        let err = ws.build("single").expect_err("plane needs the frame first");
        assert!(format!("{err:#}").contains("operation \"plane\""));
        Ok(())
    }

    #[test]
    fn parts_place_other_parts() -> anyhow::Result<()> {
        let ws = Workspace::new(BTreeMap::from([
            ("single".into(), part()),
            ("pair".into(), pair()),
        ]));
        let pair = ws.build("pair")?;
        let right = &pair.instances["right"];
        assert!(right.world.datums.contains_key("plane"));
        assert!(right.pose.translation().abs_diff_eq(Point3::X, 1e-12));
        Ok(())
    }

    #[test]
    fn edits_produce_the_edited_operation() -> anyhow::Result<()> {
        let part = part();
        let op = &part.program[0];
        let world = std::sync::Arc::new(World::new());
        let cache = workpiece_core::Cache::default();
        let context = workpiece_core::EditContext::standalone(&world, &cache);
        let Widget::VBox(fields) = op.visualize_edit(&context, None).dialog else {
            anyhow::bail!("expected the fields");
        };
        let Some(Widget::PoseInput(pose)) = fields.children.into_iter().nth(2) else {
            anyhow::bail!("expected the pose fields");
        };
        let edit = pose.set_position(workpiece_core::Axis::X, 5.0);
        let edited = edit.and_then(|e| e.op);
        let Some(frame) = edited.as_ref().and_then(|op| op.downcast_ref::<AddFrame>()) else {
            anyhow::bail!("expected the edited frame");
        };
        assert_eq!(frame.id, "frame");
        assert!(
            frame
                .args
                .pose
                .translation()
                .abs_diff_eq(Point3::new(5.0, 0.0, 1.0), 1e-12)
        );
        Ok(())
    }

    #[test]
    fn fresh_ids_skip_used_ones() {
        assert_eq!(part().fresh_id("frame"), "frame1");
        let mut p = part();
        p.program
            .push(AddFrameArgs::at("frame1", Pose::IDENTITY).into());
        assert_eq!(p.fresh_id("frame"), "frame2");
    }

    #[test]
    fn parts_round_trip_through_text() -> anyhow::Result<()> {
        let mut p = part();
        p.program.push(
            AddPart {
                id: "bolt1".into(),
                args: AddPartArgs {
                    part: "bolt.wpc".into(),
                    variant: None,
                    hold: Default::default(),
                    bodies: Vec::new(),
                    ..Default::default()
                },
            }
            .into(),
        );
        let at = Pose::from_translation(Point3::new(1.0, 2.0, 3.0));
        let p = p.placing("bolt1", &at);
        let text = p.to_text()?;
        let back = Part::from_text(&text)?;
        assert_eq!(back.placed_parts(), ["bolt.wpc"]);
        // Where the part is comes back with the part's cache.
        let placed = workpiece_ops_instances::assembly::placed(&back.cache, "bolt1");
        assert!(
            placed
                .translation()
                .abs_diff_eq(Point3::new(1.0, 2.0, 3.0), 1e-12)
        );
        assert_eq!(back.program[..2], p.program[..2]);
        Ok(())
    }
}
