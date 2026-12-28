//! The model and view driven by messages, as the app drives them.

use crate::model::display::Display;
use std::collections::BTreeMap;
use workpiece_ops_datum::AddFrameArgs;
use workpiece_ops_instances::MateArgs;

use glam::Vec3;
use workpiece_core::math::{Axis, Point3};
use workpiece_core::{Pose, Source, Widget};
use workpiece_ops_instances::{AddPart, AddPartArgs};
use workpiece_part::{AnyOperation, Part, Workspace};
use workpiece_rasterize::Pick;

use crate::view::{ProgramStep, View};
use crate::{CameraMove, Candidate, Message, Model, Pointer};

const SIZE: [f32; 2] = [800.0, 600.0];

fn frame(id: &str, x: f64) -> AnyOperation {
    AddFrameArgs::at(id, Pose::from_translation(Point3::new(x, 0.0, 0.0))).into()
}

/// A box `id` of `size` centred on `frame`: a rectangle sketched on its
/// xy plane (`{id}-sketch`) and extruded half each way, two steps.
fn block(id: &str, frame: &str, size: [f64; 3]) -> Vec<AnyOperation> {
    let (sketch, extrude) = workpiece_ops_testing::block_steps(id, frame, size);
    vec![sketch.into(), extrude.into()]
}

/// The name of the face `which` (`top`, `right`, …) of the box `id` (see
/// [`block`]).
fn side(id: &str, which: &str) -> String {
    workpiece_ops_testing::block_face(id, which)
}

fn place(id: &str, part: &str) -> AnyOperation {
    AddPart {
        id: id.into(),
        args: AddPartArgs {
            part: part.into(),
            variant: None,
            hold: Default::default(),
            bodies: Vec::new(),
            ..Default::default()
        },
    }
    .into()
}

/// `x` along the x axis: where a placed part is put.
fn along(x: f64) -> Pose {
    Pose::from_translation(Point3::new(x, 0.0, 0.0))
}

/// `m` seen as the tests look at it: parts a few units across, from
/// close by, their datums one unit long.
fn small(mut m: Model) -> Model {
    m.viewport.camera.distance = 6.0;
    m.datum_size = Some(1.0);
    m
}

/// Two empty parts, `bolt` and `nut`.
pub(crate) fn model() -> Model {
    small(Model::new(Workspace::new(BTreeMap::from([
        ("bolt".into(), Part::default()),
        ("nut".into(), Part::default()),
    ]))))
}

/// `bolt` places `nut`, which holds a frame; `bolt` is open.
fn assembly() -> anyhow::Result<Model> {
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([
        (
            "bolt".into(),
            Part::new(vec![frame("f", 0.0), place("nut1", "nut")]).placing("nut1", &along(5.0)),
        ),
        (
            "nut".into(),
            Part {
                program: vec![frame("g", 1.0)],
                ..Default::default()
            },
        ),
    ]))));
    m.update(Message::Open("bolt".into()))?;
    Ok(m)
}

/// Adds a box of 1 on `frame` to the part in focus, as it is drawn: a
/// square sketched on the frame's xy plane (`box1-sketch`), done, then
/// its extrusion half each way (`box1`), its dialog left open. (The view,
/// sent off to face the sketch as it opened, stays where it is: the
/// tests look from where they put it.)
fn add_box_on(m: &mut Model, frame: &str) -> anyhow::Result<()> {
    let part = m.focused_part().expect("a part");
    let id = m.workspace.part(&part)?.fresh_id("box");
    let (sketch, extrude) = workpiece_ops_testing::block_steps(&id, frame, [1.0; 3]);
    m.update(Message::AddOperation {
        part: part.clone(),
        op: sketch.into(),
    })?;
    m.update(Message::FinishEdit)?;
    m.viewport.transition = None;
    m.update(Message::AddOperation {
        part,
        op: extrude.into(),
    })
}

/// [`add_box_on`] the origin.
fn add_box(m: &mut Model) -> anyhow::Result<()> {
    add_box_on(m, "origin")
}

/// Clicks the ribbon's tool `label`, on whichever tab it is.
fn click(m: &mut Model, label: &str) -> anyhow::Result<()> {
    // A tool of the ribbon, or one a menu of it offers.
    let find = |view: &View| {
        view.ribbon
            .tools
            .iter()
            .flat_map(|t| std::iter::once(t).chain(&t.menu))
            .find(|t| t.button.label == label)
            .map(|t| t.button.click())
    };
    for tab in crate::Tab::ALL {
        if let Some(message) = find(&View::new(m)) {
            return m.update(scaled(message));
        }
        m.update(Message::SetTab(tab))?;
    }
    let Some(message) = find(&View::new(m)) else {
        anyhow::bail!("no tool {label:?}");
    };
    m.update(scaled(message))
}

/// The drawing that is edited, as its own workbench has it: the part
/// it is a step of, the step, its sheet, and the sheet laid out.
struct Sheeted {
    part: String,
    id: String,
    sheet: workpiece_ops_drawing::Sheet,
    state: workpiece_ops_drawing::bench::DrawingState,
    subject: workpiece_ops_drawing::bench::Subjected,
    laid: workpiece_ops_drawing::lay::Laid,
}

impl Sheeted {
    /// The message that makes the drawing's sheet `sheet`.
    fn set(&self, sheet: workpiece_ops_drawing::Sheet) -> Message {
        Message::ReplaceOperation {
            part: self.part.clone(),
            op: workpiece_ops_drawing::Drawing {
                id: self.id.clone(),
                args: sheet,
            }
            .into(),
        }
    }

    /// The message that puts the state of its workbench as `change`
    /// leaves it.
    fn state(
        &self,
        change: impl FnOnce(&mut workpiece_ops_drawing::bench::DrawingState),
    ) -> Message {
        let mut state = self.state.clone();
        change(&mut state);
        Message::EditState(workpiece_part::AnyEditState::new(state))
    }
}

/// The drawing `m` edits, if the step it edits is one (see [`Sheeted`]).
fn sheet_shown(m: &Model) -> Option<Sheeted> {
    use workpiece_ops_drawing::bench;
    let part = m.focused_part()?;
    let id = m.editing().last()?.clone();
    let op = m.workspace.part(&part).ok()?.operation(&id)?;
    let sheet = op
        .downcast_ref::<workpiece_ops_drawing::Drawing>()?
        .args
        .clone();
    let state = m
        .edit
        .as_ref()
        .and_then(|e| e.state.as_ref())
        .and_then(|s| s.downcast_ref::<bench::DrawingState>())
        .cloned()
        .unwrap_or_default();
    let subject = bench::Subjected::of(&m.viewport.shown.before, m.workspace.facts(&part), &id);
    let laid = bench::laid(&sheet, &subject, &state);
    Some(Sheeted {
        part,
        id,
        sheet,
        state,
        subject,
        laid,
    })
}

/// Puts the note `note` of the model on the drawing `m` edits, as a
/// click on it where it shows as missing does.
fn place_note(m: &mut Model, note: &str, view: Option<&str>) -> anyhow::Result<()> {
    let shown = sheet_shown(m).ok_or_else(|| anyhow::anyhow!("no drawing is open"))?;
    let sheet =
        workpiece_ops_drawing::bench::with_note(&shown.sheet, &shown.subject, note, view, None)?;
    m.update(shown.set(sheet))
}

/// The choice called `label` in the panel at the side of the step `m`
/// edits, chosen as its option `option`.
fn choose(m: &mut Model, label: &str, option: &str) -> anyhow::Result<()> {
    let view = View::new(m);
    let dialog = view
        .edit_dialog
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
    let Some(Widget::VBox(fields)) = dialog.inspector() else {
        anyhow::bail!("no panel at the side");
    };
    for field in &fields.children {
        if let Widget::Choice(choice) = field
            && choice.label == label
        {
            let k = choice
                .options
                .iter()
                .position(|o| o == option)
                .ok_or_else(|| anyhow::anyhow!("no option {option:?} of {label:?}"))?;
            let message = (choice.on_change)(k);
            return m.update(message);
        }
    }
    anyhow::bail!("no choice {label:?}")
}

/// Adds a drawing to the part `m` shows and lays it out as the sheet
/// template `template`.
fn new_drawing(m: &mut Model, template: &str) -> anyhow::Result<()> {
    workpiece_ops_drawing::bench::lay_at_once();
    click(m, "Drawing")?;
    choose(m, "Template", template)
}

/// `message`, a tool's click, with the step it adds brought down to the
/// size of the tests' parts, which are a few units across: tools start
/// at sizes for parts ten times that.
fn scaled(message: Message) -> Message {
    let Message::AddOperation { part, mut op } = message else {
        return message;
    };
    if let Some(mesh) = op.downcast_ref::<workpiece_ops_mesh::Mesh>() {
        op = workpiece_ops_mesh::MeshArgs::starting(mesh.id.clone(), 2.0, mesh.args.smooth).into();
    } else if let Some(fillet) = op.downcast_mut::<workpiece_ops_blend::Fillet>() {
        fillet.args.size = workpiece_core::Measure::new(0.1);
    } else if let Some(extrude) = op.downcast_mut::<workpiece_ops_sweep::Extrude>() {
        extrude.args.distance = workpiece_core::Measure::new(1.0);
    } else if let Some(hole) = op.downcast_mut::<workpiece_ops_features::Hole>() {
        hole.args.diameter = workpiece_core::Measure::new(0.2);
        hole.args.depth = workpiece_core::Measure::new(0.3);
    }
    Message::AddOperation { part, op }
}

fn program(m: &Model, part: &str) -> Vec<String> {
    m.workspace.parts[part]
        .program
        .iter()
        .map(|op| op.id().to_owned())
        .collect()
}

/// Where `p` is on screen.
fn screen(m: &Model, p: Vec3) -> [f32; 2] {
    let clip = m
        .viewport
        .camera
        .view_proj(SIZE[0] / SIZE[1])
        .project_point3(p);
    [
        (clip.x + 1.0) / 2.0 * SIZE[0],
        (1.0 - clip.y) / 2.0 * SIZE[1],
    ]
}

fn hover(m: &mut Model, p: Vec3) -> anyhow::Result<()> {
    let position = screen(m, p);
    m.update(Message::Pointer(Pointer::Moved {
        position,
        size: SIZE,
    }))
}

#[test]
fn adding_opens_the_dialog_and_cancelling_removes_the_step() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    add_box(&mut m)?;
    assert_eq!(m.editing(), ["box1"]);
    let dialog = View::new(&m)
        .edit_dialog
        .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
    assert_eq!(dialog.title, "box1");
    m.update(Message::CancelEdit)?;
    assert!(m.editing().is_empty());
    // (The sketch, done before, stays.)
    assert_eq!(program(&m, "bolt"), ["box1-sketch"]);
    assert!(!m.can_redo(), "a cancelled edit cannot be redone");

    click(&mut m, "Frame")?;
    m.update(Message::FinishEdit)?;
    assert_eq!(program(&m, "bolt"), ["box1-sketch", "frame1"]);
    m.update(Message::Undo)?;
    assert_eq!(program(&m, "bolt"), ["box1-sketch"]);
    Ok(())
}

#[test]
fn a_part_made_by_a_script_replaces_the_open_one_as_one_undo_step() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    click(&mut m, "Frame")?;
    m.update(Message::FinishEdit)?;
    let mut made = Part::new(vec![frame("a", 1.0), place("p", "made_nut")]);
    made.script = Some("from workpiece import Part".into());
    let placed = BTreeMap::from([("made_nut".to_owned(), Part::new(vec![frame("n", 0.0)]))]);
    m.update(Message::ReplacePart {
        part: Box::new(made.clone()),
        placed,
    })?;
    assert_eq!(program(&m, "bolt"), ["a", "p"]);
    assert_eq!(m.workspace.part("bolt")?.script, made.script);
    assert!(m.workspace.part("made_nut").is_ok());
    m.update(Message::Undo)?;
    assert_eq!(
        program(&m, "bolt"),
        ["frame1"],
        "one undo step takes it all back"
    );
    assert!(m.workspace.part("made_nut").is_err());
    m.update(Message::Redo)?;
    assert_eq!(program(&m, "bolt"), ["a", "p"]);
    Ok(())
}

#[test]
fn edits_that_continue_are_one_undo_step_and_others_each_their_own() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    click(&mut m, "Frame")?;
    let x = |m: &Model| match m.workspace.parts["bolt"].program[0]
        .downcast_ref::<workpiece_ops_datum::AddFrame>()
    {
        Some(f) => f.args.pose.translation().x,
        None => f64::NAN,
    };
    let set_x = |m: &Model, v: f64| -> anyhow::Result<_> {
        let dialog = View::new(m)
            .edit_dialog
            .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
        let Widget::VBox(fields) = dialog.fields() else {
            anyhow::bail!("expected the fields");
        };
        let Some(Widget::PoseInput(pose)) = fields.children.get(2) else {
            anyhow::bail!("expected the pose fields");
        };
        pose.set_position(Axis::X, v)
            .ok_or_else(|| anyhow::anyhow!("no edit"))
    };
    // A value dragged or typed is many edits that continue one another:
    // one undo step, until the drag ends.
    for v in 1..=3 {
        let message = set_x(&m, f64::from(v))?;
        m.update(Message::Continuing(Box::new(message)))?;
    }
    m.update(Message::EndEdit)?;
    let message = set_x(&m, 9.0)?;
    m.update(Message::Continuing(Box::new(message)))?;
    assert_eq!(x(&m), 9.0);
    m.update(Message::Undo)?;
    assert_eq!(x(&m), 3.0);
    m.update(Message::Undo)?;
    assert_eq!(x(&m), 0.0);
    // Edits that do not say they continue are each a step of their own,
    // though they are of the same step and nothing ended them.
    for v in [4.0, 5.0] {
        let message = set_x(&m, v)?;
        m.update(message)?;
    }
    m.update(Message::Undo)?;
    assert_eq!(x(&m), 4.0);
    m.update(Message::Undo)?;
    assert_eq!(x(&m), 0.0);
    Ok(())
}

#[test]
fn the_timeline_filters_steps_by_kind_through_placed_parts() -> anyhow::Result<()> {
    let mut m = assembly()?;
    let timeline = View::new(&m).timeline;
    // The kinds of the bolt's steps and the nut's, each counted.
    let kinds: Vec<(&str, usize)> = timeline
        .kinds
        .iter()
        .map(|(k, _, n)| (k.as_str(), *n))
        .collect();
    assert!(kinds.len() >= 2, "{kinds:?}");
    let placed = m.workspace.part(m.active_part.as_deref().unwrap())?.program[1]
        .kind()
        .to_owned();
    let nut = m.workspace.part("nut")?.program[0].kind().to_owned();
    m.update(Message::FilterSteps([nut.clone()].into()))?;
    let timeline = View::new(&m).timeline;
    // The nut's step, as one list, with its path through the bolt.
    assert!(
        timeline.steps.iter().any(|s| s.path == ["nut1", "g"]),
        "{:?}",
        timeline.steps
    );
    assert!(timeline.steps.iter().all(|s| s.children.is_none()));
    assert!(timeline.scrubber.is_none());
    if placed != nut {
        assert!(!timeline.steps.iter().any(|s| s.path == ["nut1"]));
    }
    m.update(Message::FilterSteps(Default::default()))?;
    assert_eq!(View::new(&m).timeline.steps.len(), 2);
    Ok(())
}

#[test]
fn a_step_edited_from_the_filtered_list_leaves_the_focus_where_it_was() -> anyhow::Result<()> {
    let mut m = assembly()?;
    let nut = m.workspace.part("nut")?.program[0].kind().to_owned();
    m.update(Message::FilterSteps([nut.clone()].into()))?;
    for end in [Message::FinishEdit, Message::CancelEdit] {
        assert!(m.focus.is_empty());
        // Opened from the list: the nut is in focus while its step is edited.
        m.update(Message::Edit(vec!["nut1".into(), "g".into()]))?;
        assert_eq!(m.focus, ["nut1"]);
        m.update(end)?;
        // Done or cancelled: the assembly again, the list as it was.
        assert!(m.focus.is_empty(), "{:?}", m.focus);
        assert_eq!(m.step_filter, [nut.clone()].into());
        let timeline = View::new(&m).timeline;
        assert!(timeline.steps.iter().any(|s| s.path == ["nut1", "g"]));
    }
    // (Without the list, a step opened in a placed part keeps it in focus.)
    m.update(Message::FilterSteps(Default::default()))?;
    m.update(Message::Edit(vec!["nut1".into(), "g".into()]))?;
    m.update(Message::FinishEdit)?;
    assert_eq!(m.focus, ["nut1"]);
    Ok(())
}

#[test]
fn placed_parts_are_tree_nodes_and_edit_in_context() -> anyhow::Result<()> {
    let mut m = assembly()?;
    // What is placed in it is counted: its bill of materials.
    assert_eq!(View::new(&m).overview.placed, [("nut".to_owned(), 1)]);
    let steps = View::new(&m).timeline.steps;
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[1].children.as_deref(), Some(&[][..]), "collapsed");
    m.update(Message::Toggle(vec!["nut1".into()]))?;
    let steps = View::new(&m).timeline.steps;
    let children: &[ProgramStep] = steps[1].children.as_deref().unwrap_or_default();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].path, ["nut1", "g"]);

    // Editing the nut's frame from inside the bolt: the bolt up to the
    // nut is a ghost, the nut is in color, placed where the bolt puts it.
    m.update(Message::Edit(vec!["nut1".into(), "g".into()]))?;
    assert_eq!(m.focus, ["nut1"]);
    let shown = &m.viewport.shown;
    assert!(shown.error.is_none(), "{:?}", shown.error);
    assert!(!shown.ghosts.is_empty());
    assert!(shown.ghosts.picks().is_empty());
    assert!(
        shown
            .pose
            .translation()
            .abs_diff_eq(Point3::new(5.0, 0.0, 0.0), 1e-12)
    );
    assert!(
        !shown.before.datums.contains_key("g"),
        "before the edited step"
    );
    let g = Pick::Entity {
        instance: Vec::new(),
        source: Source::Datum("g".into()),
    };
    // (The frame edited shows as its gizmo only, as large as it.)
    assert!(shown.scene.index_of(&g).is_none());
    let gizmo = m.handle_scene();
    assert!(!gizmo.front.triangles.is_empty(), "the gizmo's squares");
    // The dialog's edits go to the nut's definition.
    let dialog = View::new(&m)
        .edit_dialog
        .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
    let Widget::VBox(fields) = dialog.fields() else {
        anyhow::bail!("expected the fields");
    };
    let Some(Widget::PoseInput(pose)) = fields.children.get(2) else {
        anyhow::bail!("expected the pose fields");
    };
    let Some(Message::ReplaceOperation { part, .. }) = pose.set_angle(Axis::Z, 45.0) else {
        anyhow::bail!("expected an edit");
    };
    assert_eq!(part, "nut");
    Ok(())
}

#[test]
fn placing_a_part_opens_its_file_field() -> anyhow::Result<()> {
    let mut m = assembly()?;
    click(&mut m, "Add part")?;
    let dialog = View::new(&m)
        .edit_dialog
        .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
    // (First, in the group that says what part it is.)
    let Some(Widget::FileInput(file)) = dialog.fields().at(&[0, 0]) else {
        anyhow::bail!("expected the file field");
    };
    assert_eq!(file.extension, "wpc");
    // No part chosen yet: the step cannot be built.
    assert!(m.viewport.shown.error.is_some());
    m.update(file.set("nut"))?;
    assert!(
        m.viewport.shown.error.is_none(),
        "{:?}",
        m.viewport.shown.error
    );
    Ok(())
}

#[test]
fn a_placed_part_brings_the_bodies_ticked() -> anyhow::Result<()> {
    use anyhow::Context;
    let cube = |id: &str, frame: &str, size: f64| block(id, frame, [size; 3]);
    // `pair` has two bodies, a cube of 1 and one of 2 beside it;
    // `bolt` places it.
    let pair = Part::new(
        [
            vec![frame("there", 3.0)],
            cube("a", "origin", 1.0),
            cube("b", "there", 2.0),
        ]
        .concat(),
    );
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([
        ("pair".into(), pair),
        ("bolt".into(), Part::new(vec![place("p", "pair")])),
    ]))));
    m.update(Message::Open("bolt".into()))?;
    let bodies = |m: &Model| {
        let placed = &m.viewport.shown.world.instances["p"].world;
        let topo = &placed.topo;
        let mut names: Vec<String> = topo
            .bodies()
            .iter()
            .filter_map(|(id, _)| topo.name_of(id).map(str::to_owned))
            .collect();
        names.sort();
        names
    };
    assert_eq!(bodies(&m), ["a", "b"]);
    let whole = m.viewport.shown.world.instances["p"].world.stamp;
    // Its dialog has a table of them, each ticked; the one left out
    // stays behind.
    m.update(Message::Edit(vec!["p".into()]))?;
    let row = |m: &Model, name: &str, k: usize| -> Option<Message> {
        let dialog = View::new(m).edit_dialog?;
        let mut found = None;
        dialog.fields().visit(&mut |w| {
            if let Widget::Table(table) = w {
                for row in &table.rows {
                    let cells = row.children();
                    if matches!(cells.first(), Some(Widget::Check(c)) if c.label == name) {
                        found = match &cells[k] {
                            Widget::Check(c) => c.toggle(),
                            Widget::ToolButton(t) => t.click(),
                            _ => None,
                        };
                    }
                }
            }
        });
        found
    };
    m.update(row(&m, "b", 0).context("a tick for b")?)?;
    // A row under the pointer shows its body over everything, the one
    // left out too (as the part has it whole).
    assert!(m.hovered_scene().items.is_empty());
    m.update(Message::Point(Some(workpiece_core::widgets::Pointed {
        instance: vec!["p".into()],
        source: Source::Topology("b".into()),
    })))?;
    let over = m.hovered_scene();
    let scene = &over.items.first().context("b over the model")?.scene;
    assert!(scene.lines.lines.len() >= 12, "b's edges");
    assert!(!scene.front.triangles.is_empty(), "b's faces");
    // It is the same scene as long as the pointer is at the same, however
    // the view turns: not made again for every frame.
    m.update(Message::Camera(CameraMove::Orbit([30.0, 10.0])))?;
    assert!(std::sync::Arc::ptr_eq(&over, &m.hovered_scene()));
    m.update(Message::Point(None))?;
    assert!(m.hovered_scene().items.is_empty());
    m.update(Message::FinishEdit)?;
    let Some(AddPart { args, .. }) = m.workspace.parts["bolt"].program[0].downcast_ref::<AddPart>()
    else {
        anyhow::bail!("the step");
    };
    assert_eq!(args.bodies, ["a"]);
    assert_eq!(bodies(&m), ["a"]);
    // What comes along is that body whole: the cube of 1.
    let volume = |m: &Model| -> anyhow::Result<f64> {
        let placed = &m.viewport.shown.world.instances["p"].world;
        let topo = &placed.topo;
        let body = topo.resolve::<workpiece_core::world::topo::BodyId>("a");
        let body = body.context("the body a")?;
        Ok(workpiece_boolean::measure(&workpiece_boolean::read(topo, body)?).volume)
    };
    assert!((volume(&m)? - 1.0).abs() < 1e-9);
    // Solo: b alone; solo again, both.
    m.update(Message::Edit(vec!["p".into()]))?;
    m.update(row(&m, "b", 1).context("b's solo")?)?;
    assert_eq!(bodies(&m), ["b"]);
    m.update(row(&m, "b", 1).context("b's solo")?)?;
    assert_eq!(bodies(&m), ["a", "b"]);
    m.update(row(&m, "b", 0).context("a tick for b")?)?;
    m.update(Message::FinishEdit)?;
    assert_eq!(bodies(&m), ["a"]);
    // (Not drawn as the whole part is: it is another world.)
    assert_ne!(m.viewport.shown.world.instances["p"].world.stamp, whole);
    // The part it is of still builds it: changed there, it is changed
    // here.
    for op in cube("a", "origin", 1.5) {
        m.update(Message::ReplaceOperation {
            part: "pair".into(),
            op,
        })?;
    }
    m.update(Message::FinishEdit)?;
    let placed = m.viewport.shown.world.instances["p"].world.clone();
    let a = placed.topo.resolve("a").context("the body a")?;
    let solid = workpiece_boolean::read(&placed.topo, a)?;
    let hi = solid
        .vertices
        .iter()
        .map(|v| v.point.x)
        .fold(f64::MIN, f64::max);
    assert!((hi - 0.75).abs() < 1e-9, "{hi}");
    Ok(())
}

#[test]
fn used_frames_stay_and_hide_when_hidden() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    let datum = |m: &Model, name: &str| {
        let overview = View::new(m).overview;
        overview
            .datums
            .into_iter()
            .find(|i| i.name == name)
            .map(|i| (i.visible, i.auto_hidden))
    };
    click(&mut m, "Frame")?;
    m.update(Message::FinishEdit)?;
    assert_eq!(datum(&m, "frame1"), Some((true, false)));
    // A box standing on the frame leaves it showing: a frame is where
    // things are put, again and again (the origin, used or not, always
    // shows).
    add_box_on(&mut m, "frame1")?;
    m.update(Message::FinishEdit)?;
    assert_eq!(datum(&m, "frame1"), Some((true, false)));
    assert!(!m.viewport.shown.visibility.datums.contains("frame1"));
    assert_eq!(datum(&m, "origin"), Some((true, false)));
    // The user hides it, and shows it again; and hides the box.
    m.update(Message::SetVisible {
        name: "frame1".into(),
        visible: false,
    })?;
    assert_eq!(datum(&m, "frame1"), Some((false, false)));
    assert!(m.viewport.shown.visibility.datums.contains("frame1"));
    m.update(Message::SetVisible {
        name: "frame1".into(),
        visible: true,
    })?;
    assert_eq!(datum(&m, "frame1"), Some((true, false)));
    m.update(Message::SetVisible {
        name: "box1".into(),
        visible: false,
    })?;
    assert!(m.viewport.shown.visibility.bodies.contains("box1"));
    // The part's numbers are inches from now on; undone, millimetres.
    m.update(Message::SetUnit(workpiece_core::Unit::Inch))?;
    assert_eq!(View::new(&m).overview.unit.label(), "in");
    m.update(Message::Undo)?;
    assert_eq!(m.unit(), workpiece_core::Unit::Millimetre);
    // The part is made of brass from now on: its bodies show as that.
    m.update(Message::SetPartMaterial(Some("Brass".into())))?;
    assert_eq!(m.viewport.shown.world.material.as_deref(), Some("Brass"));
    assert_eq!(
        View::new(&m).overview.bodies[0].colour,
        Some([201, 170, 92])
    );
    let overview = View::new(&m).overview;
    assert_eq!(
        overview
            .bodies
            .iter()
            .map(|i| (i.name.as_str(), i.visible))
            .collect::<Vec<_>>(),
        [("box1", false)]
    );
    Ok(())
}

#[test]
fn a_part_placed_opens_in_a_tab_of_its_own() -> anyhow::Result<()> {
    let mut m = Model::default();
    let nut = Part {
        program: vec![frame("g", 1.0)],
        ..Default::default()
    };
    let bolt = Part::new(vec![place("nut1", "nut.wpc")]).placing("nut1", &along(1.0));
    m.update(Message::Load {
        parts: BTreeMap::from([
            ("bolt.wpc".into(), bolt),
            ("nut.wpc".into(), nut),
            ("washer.wpc".into(), Part::default()),
        ]),
        open: Some("bolt.wpc".into()),
    })?;
    assert_eq!(m.tabs, ["bolt.wpc"]);
    // The placed part opens beside the part placing it, which keeps its
    // tab; one open already is only turned to.
    m.update(Message::Open("washer.wpc".into()))?;
    m.update(Message::Open("bolt.wpc".into()))?;
    m.update(Message::Open("nut.wpc".into()))?;
    assert_eq!(m.tabs, ["bolt.wpc", "nut.wpc", "washer.wpc"]);
    m.update(Message::Open("bolt.wpc".into()))?;
    assert_eq!(m.tabs, ["bolt.wpc", "nut.wpc", "washer.wpc"]);
    let view = View::new(&m);
    let active: Vec<_> = view
        .tabs
        .iter()
        .filter(|t| t.active)
        .map(|t| &t.path)
        .collect();
    assert_eq!(active, ["bolt.wpc"]);
    // Closing the nut's tab keeps the nut, which the bolt places, and
    // turns to the tab that took its place.
    m.update(Message::Open("nut.wpc".into()))?;
    assert!(m.closing().is_empty(), "the bolt still places it");
    m.update(Message::Close)?;
    assert!(m.workspace.parts.contains_key("nut.wpc"));
    assert_eq!(m.tabs, ["bolt.wpc", "washer.wpc"]);
    assert_eq!(m.active_part.as_deref(), Some("washer.wpc"));
    // Saved as another file, a tab shows the new one.
    m.update(Message::SaveAs("ring.wpc".into()))?;
    assert_eq!(m.tabs, ["bolt.wpc", "ring.wpc"]);
    // The last tab closed, the one before it is worked on.
    m.update(Message::Close)?;
    assert_eq!(m.tabs, ["bolt.wpc"]);
    assert_eq!(m.active_part.as_deref(), Some("bolt.wpc"));
    m.update(Message::Close)?;
    assert!(m.tabs.is_empty() && m.active_part.is_none());
    Ok(())
}

#[test]
fn files_load_save_and_close() -> anyhow::Result<()> {
    let mut m = Model::default();
    let nut = Part {
        program: vec![frame("g", 1.0)],
        ..Default::default()
    };
    let bolt = Part::new(vec![place("nut1", "nut.wpc")]).placing("nut1", &along(1.0));
    m.update(Message::Load {
        parts: BTreeMap::from([("bolt.wpc".into(), bolt), ("nut.wpc".into(), nut)]),
        open: Some("bolt.wpc".into()),
    })?;
    assert_eq!(m.active_part.as_deref(), Some("bolt.wpc"));
    assert!(!m.is_dirty("bolt.wpc"));
    // A file opened is one opened recently.
    assert_eq!(m.settings.recent, ["bolt.wpc"]);
    click(&mut m, "Frame")?;
    m.update(Message::FinishEdit)?;
    assert!(m.is_dirty("bolt.wpc"));
    m.update(Message::Saved("bolt.wpc".into()))?;
    assert!(!m.is_dirty("bolt.wpc"));
    // Saving as another file; then closing drops it, and the nut that
    // only it placed.
    m.update(Message::SaveAs("bolt2.wpc".into()))?;
    assert!(m.is_dirty("bolt2.wpc"), "never written");
    assert!(!m.workspace.parts.contains_key("bolt.wpc"));
    assert_eq!(m.closing(), ["nut.wpc", "bolt2.wpc"]);
    m.update(Message::Close)?;
    assert_eq!(m.active_part, None);
    assert!(m.workspace.parts.is_empty());
    m.update(Message::Load {
        parts: BTreeMap::from([("nut.wpc".into(), Part::default())]),
        open: None,
    })?;
    m.update(Message::New("new.wpc".into()))?;
    assert_eq!(m.active_part.as_deref(), Some("new.wpc"));
    assert!(m.is_dirty("new.wpc"), "never saved");
    assert!(m.update(Message::New("new.wpc".into())).is_err());
    assert!(!m.would_lose("new.wpc"), "empty, as it started");
    m.update(Message::Close)?;
    assert!(m.workspace.parts.contains_key("nut.wpc"));
    // Recent files, the latest first: a new part, never written, is
    // none; one saved or opened is.
    assert_eq!(m.settings.recent, ["bolt.wpc"]);
    m.update(Message::Open("nut.wpc".into()))?;
    assert_eq!(m.settings.recent, ["nut.wpc", "bolt.wpc"]);
    m.update(Message::Open("nut.wpc".into()))?;
    assert_eq!(m.settings.recent, ["nut.wpc", "bolt.wpc"], "once each");
    Ok(())
}

#[test]
fn an_assembly_saved_opens_again_with_the_parts_made_in_it() -> anyhow::Result<()> {
    use workpiece_part::file_set;
    let mut m = Model::default();
    let top = "robot/top.wpc".to_owned();
    m.update(Message::New(top.clone()))?;
    m.update(Message::Saved(top.clone()))?;
    // A new part made in it (the host writes its file first: it is
    // saved), and in that one another, in a folder of its own.
    for new in ["robot/gearbox.wpc", "robot/screws/screw.wpc"] {
        m.update(Message::NewPartHere(Some(new.into())))?;
        m.update(Message::Saved(new.into()))?;
    }
    assert_eq!(m.focused_part().as_deref(), Some("robot/screws/screw.wpc"));
    m.update(Message::AddOperation {
        part: "robot/screws/screw.wpc".into(),
        op: frame("g", 1.0),
    })?;
    m.update(Message::FinishEdit)?;
    // What is not saved shows: on the part worked on, and on each step
    // that places a part not saved as it is (or that places one).
    let view = View::new(&m);
    assert_eq!(view.document, Some((top.clone(), true)));
    assert_eq!(
        view.timeline.steps[0].placed,
        Some(("robot/gearbox.wpc".to_owned(), true))
    );
    assert!(m.would_lose("robot/screws/screw.wpc"));
    assert_eq!(m.unsaved_all().len(), 3);
    // Saving the top writes what it needs, a part after what it places.
    let unsaved = m.unsaved(&top);
    assert_eq!(
        unsaved,
        [
            "robot/screws/screw.wpc",
            "robot/gearbox.wpc",
            "robot/top.wpc"
        ]
    );
    let mut disk = BTreeMap::new();
    for path in &unsaved {
        disk.insert(path.clone(), m.workspace.part(path)?.to_file(path)?);
        m.update(Message::Saved(path.clone()))?;
    }
    assert!(m.unsaved_all().is_empty());
    assert_eq!(View::new(&m).document, Some((top.clone(), false)));
    // Each file names what it places beside itself.
    assert!(disk["robot/top.wpc"].contains("\"gearbox.wpc\""));
    assert!(disk["robot/gearbox.wpc"].contains("\"screws/screw.wpc\""));
    // Read from the files alone, it is as it was.
    let mut read = BTreeMap::new();
    let mut todo = vec![top.clone()];
    while let Some(path) = todo.pop() {
        let part = Part::from_file(&path, &disk[&path])?;
        todo.extend(part.placed_parts());
        read.insert(path, part);
    }
    assert_eq!(read, m.workspace.parts);
    let again = Workspace::new(read).build(&top)?;
    let screw = &again.instances["gearbox"].world.instances["screw"].world;
    assert!(screw.datums.contains_key("g"), "{:?}", screw.datums.keys());
    assert_eq!(
        file_set::relative_to(&top, "robot/screws/screw.wpc"),
        "screws/screw.wpc"
    );
    Ok(())
}

#[test]
fn steps_go_in_at_the_scrubber_and_an_edit_comes_back_to_it() -> anyhow::Result<()> {
    let mut m = model();
    m.workspace.part_mut("bolt")?.program = vec![frame("a", 0.0), frame("b", 1.0), frame("c", 2.0)];
    m.update(Message::Open("bolt".into()))?;
    // Scrubbed back to after the first step: a step added goes in
    // there, and the scrubber after it.
    m.update(Message::Scrub(Some(1)))?;
    click(&mut m, "Frame")?;
    let added = program(&m, "bolt")[1].clone();
    assert_eq!(program(&m, "bolt"), ["a", added.as_str(), "b", "c"]);
    assert_eq!(m.scrub, Some(2));
    m.update(Message::FinishEdit)?;
    assert_eq!((m.scrub, m.shown_steps()), (Some(2), 2));
    // A step after the scrubber edited: shown while it is, and when the
    // edit is done the scrubber is where it was.
    m.update(Message::Edit(vec!["c".into()]))?;
    assert_eq!(m.shown_steps(), 4);
    m.update(Message::FinishEdit)?;
    assert_eq!((m.scrub, m.shown_steps()), (Some(2), 2));
    // A step added there and cancelled: the scrubber stays.
    click(&mut m, "Frame")?;
    assert_eq!((program(&m, "bolt").len(), m.scrub), (5, Some(3)));
    m.update(Message::CancelEdit)?;
    assert_eq!((program(&m, "bolt").len(), m.scrub), (4, Some(2)));
    // With all shown, at the end.
    m.update(Message::Scrub(None))?;
    click(&mut m, "Pattern")?;
    let last = m.workspace.parts["bolt"].program.last().expect("a step");
    let pattern = last
        .downcast_ref::<workpiece_ops_bodies::Pattern>()
        .expect("the pattern, last");
    // (Four of what is repeated, to begin with.)
    assert_eq!((pattern.args.count, m.scrub), (4, None));
    Ok(())
}

#[test]
fn the_scrubber_shows_fewer_steps() -> anyhow::Result<()> {
    let mut m = assembly()?;
    let shown = |m: &Model| m.viewport.shown.before.instances.len();
    assert_eq!(shown(&m), 1);
    m.update(Message::Scrub(Some(1)))?;
    assert_eq!(shown(&m), 0);
    let timeline = View::new(&m).timeline;
    assert_eq!(timeline.scrubber.map(|s| (s.at, s.of)), Some((1, 2)));
    assert!(timeline.steps[1].rolled_back);
    m.update(Message::Focus(vec!["nut1".into()]))?;
    assert_eq!(m.scrub, None, "focusing shows the whole part");
    assert!(!m.viewport.shown.ghosts.is_empty());
    m.update(Message::Focus(Vec::new()))?;
    assert!(m.viewport.shown.ghosts.is_empty());
    assert!(
        m.update(Message::Focus(vec!["f".into()])).is_err(),
        "f places nothing"
    );
    Ok(())
}

#[test]
fn hovering_finds_candidates_and_clicking_selects_or_picks() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    m.update(Message::Camera(CameraMove::LookFrom([0.3, -0.2, 1.0])))?;
    m.update(Message::Tick(1.0))?;
    add_box(&mut m)?;
    assert_eq!(m.picking().cloned(), None, "nothing more to pick");
    m.update(Message::FinishEdit)?;

    // Over the middle of the top: the top face (the origin frame's z
    // arrow pokes out through it, too).
    hover(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    let top = Candidate::Reference {
        instance: Vec::new(),
        source: Source::Topology(side("box1", "top")),
    };
    assert_eq!(m.viewport.hovered(), Some(&top));
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(m.selection, std::slice::from_ref(&top));
    let n = m.viewport.candidates.len();
    assert!(n >= 2, "the bottom is under the top");
    m.update(Message::Pointer(Pointer::Cycle))?;
    assert_ne!(m.viewport.hovered(), Some(&top));
    // Moving starts again at the first candidate.
    hover(&mut m, Vec3::new(0.21, 0.15, 0.5))?;
    assert_eq!(m.viewport.hovered(), Some(&top));

    // Editing an offset plane and picking its plane: only planes are
    // candidates, and clicking sets the field.
    // Opening a plane starts picking into its references: nothing is
    // preselected.
    m.update(Message::ClearSelection)?;
    click(&mut m, "Plane")?;
    assert_eq!(m.picking().cloned(), Some(vec![0]), "the reference box");
    hover(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    assert_eq!(m.viewport.hovered(), Some(&top));
    let topo = &m.viewport.shown.world.topo;
    assert!(
        m.viewport.candidates.iter().all(|p| match p {
            Candidate::Reference {
                source: Source::Topology(n),
                ..
            } => topo
                .resolve::<workpiece_core::world::topo::EdgeId>(n)
                .is_none(),
            _ => true,
        }),
        "edges are no planes"
    );
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(m.picking().cloned(), Some(vec![0]), "the box keeps picking");
    let Some(op) =
        m.workspace.parts["bolt"].program[2].downcast_ref::<workpiece_ops_datum::AddPlane>()
    else {
        anyhow::bail!("expected the plane");
    };
    assert_eq!(op.args.references, [Source::Topology(side("box1", "top"))]);
    assert_eq!(op.args.mode, workpiece_ops_datum::PlaneMode::Offset);
    // A frame, though it can stand at a pose alone, starts picking its
    // references as well.
    m.update(Message::FinishEdit)?;
    m.update(Message::ClearSelection)?;
    click(&mut m, "Frame")?;
    assert_eq!(
        m.picking().cloned(),
        Some(vec![0]),
        "the frame's reference box"
    );
    hover(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    let Some(op) =
        m.workspace.parts["bolt"].program[3].downcast_ref::<workpiece_ops_datum::AddFrame>()
    else {
        anyhow::bail!("expected the frame");
    };
    // (On the plane just made there.)
    assert_eq!(op.args.references, [Source::Datum("plane1".into())]);
    assert_eq!(op.args.mode, workpiece_ops_datum::FrameMode::OnPlane);
    Ok(())
}

#[test]
fn dragging_a_handle_edits_the_step() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    m.update(Message::Camera(CameraMove::LookFrom([0.0, -1.0, 0.0])))?;
    m.update(Message::Tick(1.0))?;
    add_box(&mut m)?;
    // The distance arrow's knob at the top's centre (half the distance
    // up, the box being extruded half each way).
    hover(&mut m, Vec3::new(0.0, 0.0, 0.5))?;
    let distance = Candidate::Handle {
        name: "distance".into(),
        part: None,
    };
    assert_eq!(m.viewport.hovered(), Some(&distance));
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, Vec3::new(0.0, 0.0, 1.0))?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let Some(extrude) =
        m.workspace.parts["bolt"].program[1].downcast_ref::<workpiece_ops_sweep::Extrude>()
    else {
        anyhow::bail!("expected the extrusion");
    };
    let distance = &extrude.args.distance;
    assert!((distance.value - 2.0).abs() < 1e-3, "{distance}");
    assert_eq!(extrude.args.extent, workpiece_ops_sweep::Extent::Symmetric);
    // One undo step for the drag, one for adding the extrusion.
    m.update(Message::Undo)?;
    assert_eq!(program(&m, "bolt"), ["box1-sketch", "box1"]);
    Ok(())
}

#[test]
fn editing_in_context_ghosts_what_comes_after() -> anyhow::Result<()> {
    let mut m = assembly()?;
    // The nut gets a second frame after the one edited.
    m.update(Message::Focus(vec!["nut1".into()]))?;
    m.update(Message::AddOperation {
        part: "nut".into(),
        op: frame("h", 2.0),
    })?;
    m.update(Message::FinishEdit)?;
    m.update(Message::Edit(vec!["nut1".into(), "g".into()]))?;
    // Ghosts: the bolt without the nut (its origin and f), and the nut's
    // later frame h — not what is shown in color.
    let origins = |m: &Model| -> usize {
        let ghosts = &m.viewport.shown.ghosts;
        ghosts
            .items
            .iter()
            .map(|i| i.scene.front.vertices.len())
            .sum()
    };
    assert_eq!(origins(&m), 3);
    // Without the preview, neither the edited step nor what follows it
    // is built; the bolt around stays.
    m.update(Message::SetPreview(false))?;
    assert_eq!(origins(&m), 2);
    assert!(!m.viewport.shown.world.datums.contains_key("g"));
    Ok(())
}

#[test]
fn without_the_preview_edits_do_not_rebuild() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    add_box(&mut m)?;
    m.update(Message::SetPreview(false))?;
    let scene = m.viewport.shown.scene.clone();
    // The distance field: its value, and what setting it to 3 sends.
    let field = |m: &Model| -> anyhow::Result<_> {
        let dialog = View::new(m)
            .edit_dialog
            .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
        assert!(!dialog.preview);
        let mut found = None;
        dialog.fields().visit(&mut |w| {
            if let Widget::NumericInput(input) = w
                && input.label == "Distance"
            {
                found = Some((input.value, input.set(3.0)));
            }
        });
        found.ok_or_else(|| anyhow::anyhow!("expected the distance"))
    };
    let message = field(&m)?.1.ok_or_else(|| anyhow::anyhow!("no edit"))?;
    m.update(message)?;
    assert!(
        std::sync::Arc::ptr_eq(&scene, &m.viewport.shown.scene),
        "not rebuilt"
    );
    assert_eq!(field(&m)?.0, 3.0, "the dialog shows the edit");
    m.update(Message::FinishEdit)?;
    assert!(
        !std::sync::Arc::ptr_eq(&scene, &m.viewport.shown.scene),
        "rebuilt on closing"
    );
    Ok(())
}

#[test]
fn a_drag_grabs_what_was_pressed() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    click(&mut m, "Frame")?;
    m.update(Message::Camera(CameraMove::LookFrom([0.0, -1.0, 0.0])))?;
    m.update(Message::Tick(1.0))?;
    // Press on the gizmo's center, which moves freely.
    hover(&mut m, Vec3::ZERO)?;
    let free = Candidate::Handle {
        name: "pose".into(),
        part: Some(workpiece_core::handles::GizmoPart::Free),
    };
    assert_eq!(m.viewport.hovered(), Some(&free));
    m.update(Message::Pointer(Pointer::Press))?;
    // The drag only starts once the pointer has moved (here onto the x
    // arrow), but grabs the center, and moves from where it was pressed.
    hover(&mut m, Vec3::new(0.3, 0.0, 0.0))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    assert_eq!(m.viewport.dragging().cloned(), Some(free));
    hover(&mut m, Vec3::new(0.3, 0.0, 0.5))?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let Some(f) =
        m.workspace.parts["bolt"].program[0].downcast_ref::<workpiece_ops_datum::AddFrame>()
    else {
        anyhow::bail!("expected the frame");
    };
    let t = f.args.pose.translation();
    assert!((t.x - 0.3).abs() < 1e-3 && (t.z - 0.5).abs() < 1e-3, "{t}");
    Ok(())
}

/// A part with a box, open.
fn with_box() -> anyhow::Result<Model> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    m.update(Message::Camera(CameraMove::LookFrom([0.3, -0.2, 1.0])))?;
    m.update(Message::Tick(1.0))?;
    add_box(&mut m)?;
    m.update(Message::FinishEdit)?;
    Ok(m)
}

fn select(m: &mut Model, at: Vec3, add: bool) -> anyhow::Result<()> {
    hover(m, at)?;
    m.update(Message::Pointer(Pointer::Click { add }))
}

#[test]
fn the_selection_becomes_the_references_and_picks_the_mode() -> anyhow::Result<()> {
    let mut m = with_box()?;
    // The top, then (Ctrl) the bottom: two planes.
    select(&mut m, Vec3::new(0.2, 0.15, 0.5), false)?;
    m.update(Message::Pointer(Pointer::Cycle))?; // From the top to the bottom.
    m.update(Message::Pointer(Pointer::Click { add: true }))?;
    assert_eq!(m.selection.len(), 2);
    click(&mut m, "Plane")?;
    assert!(m.selection.is_empty(), "the selection went into the step");
    let Some(op) =
        m.workspace.parts["bolt"].program[2].downcast_ref::<workpiece_ops_datum::AddPlane>()
    else {
        anyhow::bail!("expected the plane");
    };
    assert_eq!(op.args.mode, workpiece_ops_datum::PlaneMode::Midplane);
    assert_eq!(op.args.references.len(), 2);
    // The modes two planes do not fit are greyed out.
    let dialog = View::new(&m)
        .edit_dialog
        .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
    let Widget::VBox(fields) = dialog.fields() else {
        anyhow::bail!("expected fields");
    };
    let Some(Widget::Choice(modes)) = fields.children.get(1) else {
        anyhow::bail!("expected the modes");
    };
    let enabled: Vec<_> = modes
        .options
        .iter()
        .zip(&modes.enabled)
        .filter(|(_, e)| **e)
        .map(|(o, _)| o.as_str())
        .collect();
    assert_eq!(enabled, ["Midplane"]);
    m.update(Message::FinishEdit)?;
    let Some(workpiece_core::world::Datum::Plane(mid)) =
        m.viewport.shown.world.datums.get("plane1")
    else {
        anyhow::bail!("no midplane: {:?}", m.viewport.shown.error);
    };
    assert!(
        mid.origin().z.abs() < 1e-9,
        "halfway between top and bottom"
    );
    Ok(())
}

#[test]
fn a_hole_goes_where_its_face_is_clicked_and_is_then_placed() -> anyhow::Result<()> {
    use workpiece_ops_features::{Hole, HolePlace};
    let mut m = with_box()?;
    let hole = |m: &Model| -> Hole {
        m.workspace.parts["bolt"].program[2]
            .downcast_ref::<Hole>()
            .expect("the hole")
            .clone()
    };
    // The dialog opens picking the face, the first field of "Where".
    click(&mut m, "Hole")?;
    assert_eq!(m.picking().cloned(), Some(vec![0, 0]), "picking the face");
    // The top clicked: the hole is there at once, where it was clicked.
    let at = Vec3::new(0.2, 0.15, 0.5);
    select(&mut m, at, false)?;
    let args = hole(&m).args;
    assert_eq!(
        args.face,
        Some(Source::Topology(side("box1", "top")).into())
    );
    assert_eq!(args.place, HolePlace::Point);
    let on: workpiece_core::world::DatumPlane =
        m.viewport
            .shown
            .world
            .resolve(&workpiece_core::Reference::new(Source::Topology(side(
                "box1", "top",
            ))))?;
    let clicked = on.origin() + on.x_dir() * args.at[0].value + on.y_dir() * args.at[1].value;
    assert!(
        (clicked - Point3::new(0.2, 0.15, 0.5)).length() < 0.02,
        "{clicked:?}"
    );
    m.update(Message::Tick(1.0))?;
    let shown = &m.viewport.shown;
    assert!(shown.error.is_none(), "{:?}", shown.error);
    assert!(
        shown.world.annotations.contains_key("hole1/callout"),
        "the hole previews"
    );
    // Then how it is placed, by the placement's pictures: off two
    // edges, whose fields come in its place.
    let dialog = View::new(&m)
        .edit_dialog
        .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
    let Widget::VBox(fields) = dialog.fields() else {
        anyhow::bail!("expected fields");
    };
    let Some(Widget::Group(where_)) = fields.children.first() else {
        anyhow::bail!("expected where");
    };
    assert_eq!(where_.label, "Where");
    let Some(Widget::Choice(place)) = where_.children.get(1) else {
        anyhow::bail!("expected the placement");
    };
    assert!(place.pictured(), "radio buttons with icons");
    assert_eq!(place.options, ["Point", "Two edges", "Axis", "Sketch"]);
    if let Some(message) = place.set(1) {
        m.update(message)?;
    }
    assert_eq!(hole(&m).args.place, HolePlace::Offsets);
    let dialog = View::new(&m)
        .edit_dialog
        .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
    let Widget::VBox(fields) = dialog.fields() else {
        anyhow::bail!("expected fields");
    };
    let Some(Widget::Group(where_)) = fields.children.first() else {
        anyhow::bail!("expected where");
    };
    let labels: Vec<String> = where_
        .children
        .iter()
        .filter_map(|w| match w {
            Widget::ReferenceInput(r) => Some(r.label.clone()),
            Widget::ReferenceList(r) => Some(r.label.clone()),
            Widget::HBox(row) => match row.children.first() {
                Some(Widget::ReferenceInput(r)) => Some(r.label.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["On", "From", "And", "In"]);
    // Until they are picked, the hole stays where the face was clicked;
    // picked, their distances are where it is: it stays there.
    let centre = |m: &mut Model| -> anyhow::Result<Point3> {
        m.update(Message::Tick(1.0))?;
        let shown = &m.viewport.shown;
        anyhow::ensure!(shown.error.is_none(), "{:?}", shown.error);
        match shown
            .world
            .annotations
            .get("hole1/callout")
            .map(|a| &a.note)
        {
            Some(workpiece_core::world::Note::Hole { centre, .. }) => Ok(*centre),
            _ => anyhow::bail!("no hole"),
        }
    };
    assert!((centre(&mut m)? - clicked).length() < 1e-9);
    for (k, which) in [(0, "right"), (1, "back")] {
        let dialog = View::new(&m)
            .edit_dialog
            .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
        let Widget::VBox(fields) = dialog.fields() else {
            anyhow::bail!("expected fields");
        };
        let Some(Widget::Group(where_)) = fields.children.first() else {
            anyhow::bail!("expected where");
        };
        let Some(Widget::HBox(row)) = where_.children.get(2 + k) else {
            anyhow::bail!("expected a plane and its distance");
        };
        let Some(Widget::ReferenceInput(input)) = row.children.first() else {
            anyhow::bail!("expected the plane");
        };
        m.update(input.set(Source::Topology(side("box1", which))))?;
    }
    let args = hole(&m).args;
    assert!(args.first.is_some() && args.second.is_some());
    assert!((centre(&mut m)? - clicked).length() < 1e-3);
    // The knob at the hole moves it over the face, as a gizmo's centre
    // does: both distances follow.
    let was = centre(&mut m)?;
    hover(&mut m, was.as_vec3())?;
    let knob = Candidate::Handle {
        name: "place".into(),
        part: Some(workpiece_core::handles::GizmoPart::Free),
    };
    assert_eq!(m.viewport.hovered(), Some(&knob));
    let to = Point3::new(-0.1, -0.2, 0.5);
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, Vec3::new(0.05, 0.0, 0.5))?;
    hover(&mut m, to.as_vec3())?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    assert!(
        (centre(&mut m)? - to).length() < 1e-2,
        "{:?}",
        centre(&mut m)?
    );
    let moved = hole(&m).args;
    assert!(moved.first_offset != args.first_offset && moved.second_offset != args.second_offset);
    Ok(())
}

#[test]
fn ctrl_clicks_toggle_the_selection_set() -> anyhow::Result<()> {
    let mut m = with_box()?;
    let top = Vec3::new(0.2, 0.15, 0.5);
    select(&mut m, top, true)?;
    select(&mut m, top, true)?;
    assert!(m.selection.is_empty(), "added, then removed");
    select(&mut m, top, false)?;
    assert_eq!(m.selection.len(), 1);
    // A plain click on nothing clears it.
    select(&mut m, Vec3::new(30.0, 30.0, 30.0), false)?;
    assert!(m.selection.is_empty());
    Ok(())
}

#[test]
fn the_context_menu_offers_what_fits() -> anyhow::Result<()> {
    let mut m = with_box()?;
    select(&mut m, Vec3::new(0.2, 0.15, 0.5), false)?;
    m.update(Message::ContextMenu(Some([10.0, 10.0])))?;
    let labels = |m: &Model| -> Vec<String> {
        let menu = View::new(m).context_menu;
        menu.into_iter()
            .flat_map(|c| c.groups)
            .flatten()
            .map(|i| i.button.label)
            .collect()
    };
    // One face: what is made of one — a sketch on it, a plane off it,
    // a frame on it, and what works on faces; an axis is not.
    let offered = labels(&m);
    for wanted in [
        "Sketch",
        "Plane",
        "Frame",
        "Extrude",
        "Shell",
        "Clear selection",
    ] {
        assert!(
            offered.iter().any(|l| l == wanted),
            "{wanted} of {offered:?}"
        );
    }
    assert!(!offered.iter().any(|l| l == "Axis"), "{offered:?}");
    // Nothing selected: what one starts with, several of them; and
    // hiding what is under the pointer.
    m.update(Message::ClearSelection)?;
    assert_eq!(
        labels(&m),
        [
            "Sketch",
            "Plane",
            "Axis",
            "Frame",
            "Curve through points",
            "Hide"
        ]
    );
    // Hidden, it no longer shows (nor is under the pointer); shown again.
    m.update(Message::HideSelected)?;
    assert!(m.anything_hidden());
    m.update(Message::ShowAll)?;
    assert!(!m.anything_hidden());
    // While editing: closing the dialog.
    click(&mut m, "Frame")?;
    m.update(Message::ContextMenu(Some([10.0, 10.0])))?;
    assert_eq!(labels(&m), ["Done", "Cancel"]);
    Ok(())
}

#[test]
fn handles_drag_while_picking() -> anyhow::Result<()> {
    let mut m = with_box()?;
    select(&mut m, Vec3::new(0.2, 0.15, 0.5), false)?;
    click(&mut m, "Plane")?;
    m.update(Message::Camera(CameraMove::LookFrom([1.0, -1.0, 0.3])))?;
    m.update(Message::Tick(1.0))?;
    // The offset fits, so nothing more is needed; pick on anyway.
    m.update(Message::Pick(Some(vec![0])))?;
    assert!(m.picking().cloned().is_some());
    // The distance arrow's knob, one up from the top's plane (anchored
    // where the world's origin falls on it): a handle, first.
    hover(&mut m, Vec3::new(0.0, 0.0, 1.5))?;
    let distance = Candidate::Handle {
        name: "distance".into(),
        part: None,
    };
    assert_eq!(m.viewport.hovered(), Some(&distance));
    // Clicking it picks nothing; dragging it drags.
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    m.update(Message::Pointer(Pointer::Press))?;
    hover(&mut m, Vec3::new(0.0, 0.0, 2.0))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, Vec3::new(-0.5, -0.5, 2.5))?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let Some(op) =
        m.workspace.parts["bolt"].program[2].downcast_ref::<workpiece_ops_datum::AddPlane>()
    else {
        anyhow::bail!("expected the plane");
    };
    assert_eq!(op.args.references.len(), 1, "nothing picked");
    assert!(
        (op.args.distance - 2.0).abs() < 1e-3,
        "{}",
        op.args.distance
    );
    Ok(())
}

#[test]
fn new_steps_say_nothing_wrong_until_changed() -> anyhow::Result<()> {
    let mut m = with_box()?;
    click(&mut m, "Plane")?;
    assert!(m.viewport.shown.error.is_some(), "it lacks its plane");
    let dialog = |m: &Model| View::new(m).edit_dialog.and_then(|d| d.error);
    assert_eq!(dialog(&m), None, "not yet said");
    assert_eq!(View::new(&m).viewport.error, None);
    // Picking the top makes it whole; removing it again (a change) leaves
    // it lacking, and now that is said.
    hover(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert!(m.viewport.shown.error.is_none());
    let view = View::new(&m);
    let Some(Widget::VBox(fields)) = view.edit_dialog.as_ref().map(|d| d.fields()) else {
        anyhow::bail!("expected the fields");
    };
    let Some(Widget::ReferenceList(references)) = fields.children.first() else {
        anyhow::bail!("expected the references");
    };
    m.update(references.remove(0))?;
    assert!(dialog(&m).is_some(), "now said");
    // Reopened steps say what is wrong at once.
    m.update(Message::FinishEdit)?;
    m.update(Message::Edit(vec!["plane1".into()]))?;
    assert!(dialog(&m).is_some());
    Ok(())
}

/// A model with a sketch on the origin's XY plane open, the view facing
/// it.
fn sketching() -> anyhow::Result<Model> {
    sketching_with(model())
}

fn sketching_with(mut m: Model) -> anyhow::Result<Model> {
    m.update(Message::Open("bolt".into()))?;
    hover(&mut m, Vec3::new(0.3, 0.3, 0.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(
        m.selected_sources(),
        [Source::FrameAxis {
            frame: "origin".into(),
            axis: Axis::Z
        }]
    );
    click(&mut m, "Sketch")?;
    Ok(m)
}

fn press_key(m: &mut Model, key: workpiece_core::Hotkey) -> anyhow::Result<()> {
    let view = View::new(m);
    let keys = view.hotkeys();
    let Some((_, press)) = keys.iter().find(|(k, _)| *k == key) else {
        anyhow::bail!("nothing on {key}");
    };
    let message = view
        .press(press)
        .ok_or_else(|| anyhow::anyhow!("{key} does nothing"))?;
    m.update(scaled(message))?;
    m.update(Message::EndEdit)
}

fn click_at(m: &mut Model, x: f32, y: f32) -> anyhow::Result<()> {
    hover(m, Vec3::new(x, y, 0.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))
}

fn sketch(m: &Model) -> &workpiece_ops_sketch::SketchArgs {
    match m.workspace.parts["bolt"].program[0].downcast_ref::<workpiece_ops_sketch::Sketch>() {
        Some(sketch) => &sketch.args,
        None => panic!("expected a sketch, found another step"),
    }
}

#[test]
fn sketches_open_in_the_ribbon_and_the_view_flies_to_face_them() -> anyhow::Result<()> {
    let mut m = sketching()?;
    assert_eq!(m.editing(), ["sketch1"]);
    assert_eq!(m.picking().cloned(), None, "the selected plane was taken");
    // The view is on its way to facing the plane, and gets there in time.
    let view = View::new(&m);
    assert!(view.viewport.animating);
    let dialog = view.edit_dialog.as_ref().expect("the sketch's ribbon");
    assert_eq!(dialog.placement, workpiece_core::Placement::Ribbon);
    let before = m.viewport.camera;
    m.update(Message::Tick(0.1))?;
    assert_ne!(m.viewport.camera, before);
    assert!(m.viewport.transition.is_some());
    m.update(Message::Tick(1.0))?;
    assert!(m.viewport.transition.is_none());
    // By the smallest turn: seen from above as it was, and what was
    // nearest to upright (the far side of the view, −x) is up; nothing
    // is turned on its head.
    assert!(m.viewport.camera.back().abs_diff_eq(Vec3::Z, 1e-5));
    assert!(m.viewport.camera.up().abs_diff_eq(-Vec3::X, 1e-5));
    // Looked at from below, it is faced from below.
    m.update(Message::Camera(CameraMove::LookFrom([0.3, 1.0, -2.0])))?;
    m.update(Message::Tick(1.0))?;
    m.update(Message::Camera(CameraMove::FacePlane))?;
    m.update(Message::Tick(1.0))?;
    assert!(m.viewport.camera.back().abs_diff_eq(-Vec3::Z, 1e-5));
    assert!(m.viewport.camera.up().abs_diff_eq(Vec3::Y, 1e-5));
    // Turning the view by hand ends a flight where it is.
    m.update(Message::Camera(CameraMove::Home))?;
    m.update(Message::Tick(0.1))?;
    m.update(Message::Camera(CameraMove::Zoom(10.0)))?;
    assert!(m.viewport.transition.is_none());
    Ok(())
}

#[test]
fn a_sketch_on_a_side_face_is_faced_upright() -> anyhow::Result<()> {
    let mut m = with_box()?;
    m.update(Message::Camera(CameraMove::LookFrom([-1.0, 0.2, 0.3])))?;
    m.update(Message::Tick(1.0))?;
    select(&mut m, Vec3::new(-0.5, 0.1, 0.1), false)?;
    assert!(matches!(m.selected_sources()[..], [Source::Topology(_)]));
    click(&mut m, "Sketch")?;
    m.update(Message::Tick(1.0))?;
    // The face looks along −x, its v is up: the view shows the model
    // upright, whatever way round the view was before.
    assert!(m.viewport.camera.back().abs_diff_eq(-Vec3::X, 1e-5));
    assert!(m.viewport.camera.up().abs_diff_eq(Vec3::Z, 1e-5));
    m.update(Message::Camera(CameraMove::LookFrom([-1.0, -0.2, 0.3])))?;
    m.update(Message::Tick(1.0))?;
    m.update(Message::Camera(CameraMove::FacePlane))?;
    m.update(Message::Tick(1.0))?;
    assert!(m.viewport.camera.up().abs_diff_eq(Vec3::Z, 1e-5));
    Ok(())
}

#[test]
fn the_canvas_takes_the_pointer_and_hotkeys_choose_tools() -> anyhow::Result<()> {
    let mut m = sketching()?;
    m.update(Message::Tick(1.0))?;
    // R is the rectangle here (the ribbon's own tools are away).
    press_key(&mut m, workpiece_core::Hotkey::key('R'))?;
    click_at(&mut m, 0.5, 0.5)?;
    // Only the origin and the two axes.
    assert_eq!(
        sketch(&m).entities.len(),
        3,
        "one click is no rectangle yet"
    );
    click_at(&mut m, 1.5, 1.0)?;
    let lines = |m: &Model| {
        sketch(m)
            .entities
            .keys()
            .filter(|&&e| sketch(m).is_line(e) && !sketch(m).is_axis(e))
            .count()
    };
    assert_eq!(lines(&m), 4);
    // The canvas shows it, with a badge for each level line; the world's
    // own drawing of the sketch is hidden while it is edited.
    let view = View::new(&m);
    assert_eq!(
        view.viewport
            .handles
            .labels
            .iter()
            .filter(|l| l.badge)
            .count(),
        4
    );
    assert!(m.viewport.shown.visibility.profiles.contains("sketch1"));
    assert_eq!(m.viewport.shown.world.profiles["sketch1"].edges.len(), 4);
    // What the build worked out is kept with the part, as the start of
    // its next build; undo takes the rectangle back in one step.
    assert!(
        m.workspace.parts["bolt"]
            .cache
            .get("sketch1/args")
            .is_some()
    );
    m.update(Message::Undo)?;
    assert_eq!(lines(&m), 0);
    m.update(Message::Redo)?;
    assert_eq!(lines(&m), 4);

    // Dragging a corner moves it, as one undo step.
    press_key(
        &mut m,
        workpiece_core::Hotkey::named(workpiece_core::Key::Escape),
    )?;
    hover(&mut m, Vec3::new(1.5, 1.0, 0.0))?;
    m.update(Message::Pointer(Pointer::Press))?;
    hover(&mut m, Vec3::new(1.6, 1.1, 0.0))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, Vec3::new(2.0, 1.5, 0.0))?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let moved = |m: &Model, x: f64, y: f64| {
        sketch(m)
            .points
            .values()
            .any(|p| p.at.abs_diff_eq(glam::DVec2::new(x, y), 1e-3))
    };
    assert!(moved(&m, 2.0, 1.5) && moved(&m, 0.5, 0.5) && moved(&m, 2.0, 0.5));
    m.update(Message::Undo)?;
    assert!(moved(&m, 1.5, 1.0));

    // Two lines selected: the menu offers what fits them.
    click_at(&mut m, 1.0, 0.5)?;
    hover(&mut m, Vec3::new(1.5, 0.75, 0.0))?;
    m.update(Message::Pointer(Pointer::Click { add: true }))?;
    m.update(Message::ContextMenu(Some([10.0, 10.0])))?;
    let view = View::new(&m);
    let menu = view.context_menu.as_ref().expect("the menu");
    let offered: Vec<&str> = menu.groups[0]
        .iter()
        .map(|i| i.button.label.as_str())
        .collect();
    assert!(
        offered.contains(&"Perpendicular") && offered.contains(&"Dimension"),
        "{offered:?}"
    );
    assert!(
        menu.groups
            .iter()
            .flatten()
            .all(|i| i.button.hotkey.is_some())
    );
    // Enter finishes the sketch; its profile shows in the world.
    press_key(
        &mut m,
        workpiece_core::Hotkey::named(workpiece_core::Key::Enter),
    )?;
    assert!(m.editing().is_empty());
    assert!(!m.viewport.shown.visibility.profiles.contains("sketch1"));
    assert_eq!(View::new(&m).overview.sketches.len(), 1);
    Ok(())
}

#[test]
fn every_tool_has_a_hotkey_of_its_own() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    let view = View::new(&m);
    // (A menu's button only opens it: its tools have the keys.)
    let tools: Vec<&crate::view::Tool> = view
        .ribbon
        .tools
        .iter()
        .flat_map(|t| {
            if t.menu.is_empty() {
                vec![t]
            } else {
                t.menu.iter().collect()
            }
        })
        .collect();
    assert!(tools.iter().all(|t| t.button.hotkey.is_some()));
    let mut keys: Vec<_> = tools.iter().filter_map(|t| t.button.hotkey).collect();
    keys.extend(
        [view.viewport.home.hotkey, view.viewport.projection.hotkey]
            .into_iter()
            .flatten(),
    );
    let count = keys.len();
    keys.sort();
    let twice: Vec<String> = keys
        .windows(2)
        .filter(|w| w[0] == w[1])
        .map(|w| {
            tools
                .iter()
                .filter(|t| t.button.hotkey == Some(w[0]))
                .map(|t| t.button.label.clone())
                .collect::<Vec<_>>()
                .join(" and ")
        })
        .collect();
    keys.dedup();
    assert_eq!(keys.len(), count, "no key twice: {twice:?}");
    // E adds an extrusion, whose dialog's buttons have keys too.
    press_key(&mut m, workpiece_core::Hotkey::key('E'))?;
    assert_eq!(m.editing(), ["extrude1"]);
    let view = View::new(&m);
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    assert_eq!(
        dialog.cancel.hotkey,
        Some(workpiece_core::Hotkey::named(workpiece_core::Key::Escape))
    );
    press_key(
        &mut m,
        workpiece_core::Hotkey::named(workpiece_core::Key::Escape),
    )?;
    assert!(m.editing().is_empty() && program(&m, "bolt").is_empty());
    Ok(())
}

#[test]
fn parameters_drive_steps_and_variants_show_and_place() -> anyhow::Result<()> {
    use workpiece_core::Measure;
    use workpiece_part::{Parameter, Variant};

    let mut m = model();
    m.update(Message::Open("nut".into()))?;
    add_box(&mut m)?;
    // A parameter, and a variant that makes it bigger.
    let mut table = View::new(&m).table.expect("the table");
    table.parameters.push(Parameter {
        name: table.fresh_parameter("p"),
        value: Measure::new(2.0),
    });
    table.variants.push(Variant {
        name: "L".into(),
        values: BTreeMap::from([("p1".to_owned(), Measure::new(6.0))]),
    });
    m.update(table.store())?;
    assert_eq!(
        View::new(&m).table.expect("the table").values,
        Ok(BTreeMap::from([("p1".to_owned(), 2.0)]))
    );
    // The box's height (how far it is extruded, half each way) becomes
    // a formula, entered in its field.
    let view = View::new(&m);
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    let mut distance = None;
    dialog.fields().visit(&mut |w| {
        if let Widget::NumericInput(input) = w
            && input.label == "Distance"
        {
            distance = input.enter("= p1 * 2");
        }
    });
    m.update(distance.expect("the distance takes formulas"))?;
    m.update(Message::FinishEdit)?;
    let reach = |m: &Model| {
        let vertices = m
            .viewport
            .shown
            .world
            .topo
            .vertices()
            .iter()
            .map(|(_, v)| v.point.z);
        vertices.fold(0.0, f64::max)
    };
    assert!((reach(&m) - 2.0).abs() < 1e-12);
    let step = &View::new(&m).timeline.steps[1];
    assert!(
        step.description
            .starts_with("box1-sketch, =p1 * 2 both ways"),
        "{}",
        step.description
    );
    // Shown as the variant, it is three times as tall; the file is not.
    m.update(Message::ShowVariant(Some("L".into())))?;
    assert!((reach(&m) - 6.0).abs() < 1e-12);
    assert!(m.update(Message::ShowVariant(Some("XL".into()))).is_err());
    m.update(Message::ShowVariant(None))?;

    // Placing the part offers its variants.
    m.update(Message::Open("bolt".into()))?;
    click(&mut m, "Add part")?;
    let view = View::new(&m);
    let Some(Widget::FileInput(file)) = view
        .edit_dialog
        .as_ref()
        .and_then(|d| d.fields().at(&[0, 0]))
    else {
        anyhow::bail!("expected the file field");
    };
    m.update(file.set("nut"))?;
    let view = View::new(&m);
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    let Some(Widget::Choice(variants)) = dialog.fields().at(&[0, 1]) else {
        anyhow::bail!("expected the variants");
    };
    assert_eq!(variants.options, ["Default", "L"]);
    m.update(variants.set(1).expect("L can be chosen"))?;
    let placed = &m.viewport.shown.world.instances["part1"].world;
    let tall = placed
        .topo
        .vertices()
        .iter()
        .map(|(_, v)| v.point.z)
        .fold(0.0, f64::max);
    assert!((tall - 6.0).abs() < 1e-12);
    let step = &View::new(&m).timeline.steps[0];
    assert_eq!(step.description, "places nut [L]");
    // Taking the table back is one undo step in the part it is of.
    m.update(Message::FinishEdit)?;
    m.update(Message::Open("nut".into()))?;
    let mut table = View::new(&m).table.expect("the table");
    table.parameters[0].name = "width".into();
    m.update(table.store())?;
    assert!(
        m.error().is_some_and(|e| e.contains("no parameter \"p1\"")),
        "{:?}",
        m.error()
    );
    m.update(Message::Undo)?;
    assert_eq!(m.error(), None);
    Ok(())
}

#[test]
fn steps_move_rename_and_go_unless_that_breaks_what_uses_them() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    for op in [frame("f", 0.0), frame("g", 1.0)] {
        m.update(Message::AddOperation {
            part: "bolt".into(),
            op,
        })?;
        m.update(Message::FinishEdit)?;
    }
    // A box on the frame `f`: its sketch on the frame's xy plane, and
    // the extrusion of that.
    for op in block("box1", "f", [1.0; 3]) {
        m.update(Message::AddOperation {
            part: "bolt".into(),
            op,
        })?;
        m.update(Message::FinishEdit)?;
    }
    assert_eq!(program(&m, "bolt"), ["f", "g", "box1-sketch", "box1"]);
    let path = |id: &str| vec![id.to_owned()];

    // Steps move within the program, but not before what they use.
    m.update(Message::MoveOperation {
        path: path("g"),
        to: 3,
    })?;
    assert_eq!(program(&m, "bolt"), ["f", "box1-sketch", "box1", "g"]);
    let refused = m
        .update(Message::MoveOperation {
            path: path("box1-sketch"),
            to: 0,
        })
        .expect_err("before its frame");
    assert!(
        format!("{refused:#}").contains("box1-sketch uses f"),
        "{refused:#}"
    );
    assert_eq!(program(&m, "bolt"), ["f", "box1-sketch", "box1", "g"]);
    m.update(Message::Undo)?;
    assert_eq!(program(&m, "bolt"), ["f", "g", "box1-sketch", "box1"]);

    // A rename takes the steps that use it along.
    m.update(Message::RenameOperation {
        path: path("f"),
        name: "base".into(),
    })?;
    assert_eq!(program(&m, "bolt"), ["base", "g", "box1-sketch", "box1"]);
    let part = m.workspace.part("bolt")?;
    assert_eq!(
        part.operation("box1-sketch").map(AnyOperation::references),
        Some(vec![Source::FrameAxis {
            frame: "base".into(),
            axis: Axis::Z
        }])
    );
    assert!(m.error().is_none(), "{:?}", m.error());
    for name in ["g", "", "a/b"] {
        let taken = m.update(Message::RenameOperation {
            path: path("base"),
            name: name.into(),
        });
        assert!(taken.is_err(), "{name:?}");
    }

    // The selected step goes with Delete, unless something uses it.
    m.update(Message::SelectStep(Some(path("base"))))?;
    let view = View::new(&m);
    assert!(view.timeline.steps[0].selected);
    let delete = workpiece_core::Hotkey::named(workpiece_core::Key::Delete);
    let refused = press_key(&mut m, delete).expect_err("in use");
    assert!(
        format!("{refused:#}").contains("base is used by box1-sketch"),
        "{refused:#}"
    );
    m.update(Message::SelectStep(Some(path("g"))))?;
    press_key(&mut m, delete)?;
    assert_eq!(program(&m, "bolt"), ["base", "box1-sketch", "box1"]);
    assert_eq!(m.step, None);
    m.update(Message::RemoveOperation(path("box1")))?;
    m.update(Message::RemoveOperation(path("box1-sketch")))?;
    m.update(Message::RemoveOperation(path("base")))?;
    assert!(program(&m, "bolt").is_empty());
    Ok(())
}

/// A sketch with a circle of radius 1 at `x`, dimensioned.
fn dimensioned(id: &str, x: f64) -> AnyOperation {
    use workpiece_ops_sketch::{Kind, Shape};
    let mut sketch = workpiece_ops_sketch::SketchArgs::new(id);
    sketch.args.plane = Some(workpiece_core::Reference::frame_axis("origin", Axis::Z));
    let center = sketch
        .args
        .add_point(workpiece_core::math::Point2::new(x, 0.0));
    let circle = sketch.args.add(Shape::Circle {
        center,
        radius: 1.0,
    });
    sketch.args.dimension(
        Kind::Size(circle),
        1.0,
        workpiece_core::math::Point2::new(x + 1.5, 1.0),
    );
    sketch.into()
}

#[test]
fn sketch_dimensions_lie_in_their_plane_and_are_drawn_once_while_edited() -> anyhow::Result<()> {
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([(
        "bolt".into(),
        Part::new(vec![dimensioned("a", 0.0), dimensioned("b", 4.0)]),
    )]))));
    m.update(Message::Open("bolt".into()))?;
    m.update(Message::SetTab(crate::Tab::Annotate))?;
    let names = |m: &Model| -> Vec<String> {
        let notes = View::new(m).viewport.notes;
        notes.into_iter().map(|n| n.name).collect()
    };
    // Both sketches' dimensions, as the part is looked at.
    let all = names(&m);
    assert!(all.iter().any(|n| n.starts_with("a/")), "{all:?}");
    assert!(all.iter().any(|n| n.starts_with("b/")), "{all:?}");
    // Drawn in the plane (z = 0) whichever way the view is turned.
    for turn in [[0.0, 0.0], [140.0, 70.0], [-60.0, -30.0]] {
        m.update(Message::Camera(CameraMove::Orbit(turn)))?;
        m.update(Message::Tick(10.0))?;
        for note in View::new(&m).viewport.notes {
            assert!(!note.strokes.is_empty());
            let points = note
                .strokes
                .iter()
                .flat_map(|(a, b)| [*a, *b])
                .chain(note.fills.iter().flatten().copied())
                .chain(note.texts.iter().map(|t| t.at));
            for p in points {
                assert!(p.z.abs() < 1e-4, "{} leaves the plane: {p:?}", note.name);
            }
        }
    }
    // While one is edited the sketcher draws its dimensions (once): no
    // note is drawn over them, of it or of anything else.
    m.update(Message::Edit(vec!["a".into()]))?;
    assert!(names(&m).is_empty(), "{:?}", names(&m));
    m.update(Message::FinishEdit)?;
    m.update(Message::SetTab(crate::Tab::Annotate))?;
    assert!(!names(&m).is_empty());
    Ok(())
}

#[test]
fn dragging_the_view_turns_it_as_set() -> anyhow::Result<()> {
    let mut m = Model::default();
    // A turntable by default; as a trackball the drag rolls the view.
    assert!(View::new(&m).viewport.turntable);
    m.update(Message::SetTurntable(false))?;
    m.update(Message::Camera(CameraMove::Orbit([120.0, 60.0])))?;
    assert!(m.viewport.camera.right().z.abs() > 1e-3);
    // As a turntable, the view comes upright and stays so.
    m.update(Message::SetTurntable(true))?;
    assert!(View::new(&m).viewport.turntable);
    for turn in [[120.0, 60.0], [-40.0, 200.0]] {
        m.update(Message::Camera(CameraMove::Orbit(turn)))?;
        let right = m.viewport.camera.right();
        assert!(right.z.abs() < 1e-5, "{right:?}");
    }
    m.update(Message::SetTurntable(false))?;
    assert!(!m.settings.turntable);
    Ok(())
}

#[test]
fn the_normal_view_faces_the_sketch_again() -> anyhow::Result<()> {
    let mut m = sketching()?;
    m.update(Message::Tick(10.0))?;
    let facing = m.viewport.camera;
    m.update(Message::Camera(CameraMove::Orbit([120.0, 60.0])))?;
    assert_ne!(m.viewport.camera, facing);
    // Only while a step with a plane is edited is there such a view.
    assert!(View::new(&m).viewport.normal.is_some());
    press_key(&mut m, workpiece_core::Hotkey::key('Q'))?;
    m.update(Message::Tick(10.0))?;
    let back = m.viewport.camera.back();
    assert!(back.abs_diff_eq(facing.back(), 1e-4), "{back:?}");
    m.update(Message::FinishEdit)?;
    assert!(View::new(&m).viewport.normal.is_none());
    Ok(())
}

#[test]
fn a_sketch_on_a_plane_cuts_the_model_open_there() -> anyhow::Result<()> {
    // Drawing a sketch on a plane cuts the model at that plane (away
    // from the view), and leaving it puts the display back.
    let mut m = sketching()?;
    m.update(Message::Tick(10.0))?;
    let plane = m.display.plane.clone().expect("cut at the sketch plane");
    assert!(m.display.cut.is_none());
    // The side the view looks from is what is cut away.
    let back = m.viewport.camera.back().as_dvec3();
    assert!(
        plane
            .y
            .dot(m.viewport.shown.pose.inverse().transform_vector(back))
            > 0.5
    );
    // The user can put it away meanwhile; it stays so while sketching.
    m.update(Message::SetDisplay(Display::default()))?;
    m.update(Message::Tick(1.0))?;
    assert!(m.display.plane.is_none());
    m.update(Message::FinishEdit)?;
    assert_eq!(m.display, Display::default());
    // What was chosen before comes back.
    let mut m = sketching()?;
    m.update(Message::FinishEdit)?;
    let id = m
        .workspace
        .part("bolt")?
        .program
        .last()
        .unwrap()
        .id()
        .to_owned();
    m.update(Message::SetDisplay(Display {
        explode: 0.5,
        ..Display::default()
    }))?;
    m.update(Message::Edit(vec![id]))?;
    m.update(Message::Tick(10.0))?;
    assert!(m.display.plane.is_some() && m.display.explode == 0.5);
    m.update(Message::FinishEdit)?;
    assert!(m.display.plane.is_none() && m.display.explode == 0.5);
    // With the setting off nothing changes.
    let mut start = model();
    start.settings.sketch_section = false;
    let mut m = sketching_with(start)?;
    m.update(Message::Tick(10.0))?;
    assert_eq!(m.display, Display::default());
    Ok(())
}

#[test]
fn zebra_stripes_turn_and_thicken_without_drawing_the_faces_anew() -> anyhow::Result<()> {
    use crate::model::display::{Analysis, Zebra};
    let mut m = with_box()?;
    m.update(Message::Tick(1.0))?;
    let scenes = |m: &Model| -> Vec<usize> {
        m.viewport
            .shown
            .scene
            .items
            .iter()
            .map(|i| std::sync::Arc::as_ptr(&i.scene) as usize)
            .collect()
    };
    let zebra = |m: &mut Model, zebra: Zebra| -> anyhow::Result<()> {
        m.update(Message::SetDisplay(Display {
            analysis: Analysis::Zebra,
            zebra,
            ..Display::default()
        }))?;
        m.update(Message::Tick(1.0))?;
        Ok(())
    };
    // Zebra stripes on, as they are at first: the faces as drawn.
    let plain = scenes(&m);
    zebra(&mut m, Zebra::default())?;
    assert_eq!(scenes(&m), plain);
    // Turned and made finer: the same faces, only the stripes change.
    zebra(
        &mut m,
        Zebra {
            angle: 45.0,
            stripes: 40,
            ..Zebra::default()
        },
    )?;
    assert_eq!(scenes(&m), plain);
    assert_eq!(View::new(&m).viewport.display.zebra.stripes, 40);
    // Drawn more finely: anew, with more triangles.
    zebra(
        &mut m,
        Zebra {
            fineness: 3,
            ..Zebra::default()
        },
    )?;
    let fine = scenes(&m);
    assert_ne!(fine, plain);
    let triangles = |m: &Model| -> usize {
        m.viewport
            .shown
            .scene
            .items
            .iter()
            .map(|i| i.scene.triangles.triangles.len())
            .sum()
    };
    let many = triangles(&m);
    // As fine again: not drawn anew.
    zebra(
        &mut m,
        Zebra {
            fineness: 3,
            angle: 10.0,
            ..Zebra::default()
        },
    )?;
    assert_eq!(scenes(&m), fine);
    // Off: as at first (kept, not drawn again).
    m.update(Message::SetDisplay(Display::default()))?;
    m.update(Message::Tick(1.0))?;
    assert_eq!(scenes(&m), plain);
    assert!(many >= triangles(&m));
    Ok(())
}

#[test]
fn tabs_hold_the_tools_and_sketches_extrude_into_bodies() -> anyhow::Result<()> {
    let mut m = sketching()?;
    m.update(Message::Tick(1.0))?;
    // A rectangle, drawn in the sketch.
    press_key(&mut m, workpiece_core::Hotkey::key('R'))?;
    click_at(&mut m, 0.5, 0.5)?;
    click_at(&mut m, 1.5, 1.0)?;
    m.update(Message::FinishEdit)?;
    // Modeling has extrude, revolve and combine; surfacing no combine;
    // assembly adding parts (STEP files among them, each with its joint),
    // making new ones in place, and mechanisms.
    let labels = |m: &Model| -> Vec<String> {
        let view = View::new(m);
        let tools = view.ribbon.tools.iter();
        tools.map(|t| t.button.label.clone()).collect()
    };
    let has = |m: &Model, label: &str| labels(m).iter().any(|l| l == label);
    assert!(has(&m, "Extrude") && has(&m, "Revolve") && has(&m, "Combine"));
    assert!(!has(&m, "Add part"));
    press_key(&mut m, workpiece_core::Hotkey::ctrl('2'))?;
    assert_eq!(m.tab, crate::Tab::Surfacing);
    assert!(has(&m, "Extrude") && !has(&m, "Combine"));
    press_key(&mut m, workpiece_core::Hotkey::ctrl('5'))?;
    assert_eq!(m.tab, crate::Tab::Assembly);
    assert_eq!(
        labels(&m),
        [
            "Undo",
            "Redo",
            "New part",
            "Add part",
            "Standard part",
            "Pattern part",
            "Mirror part",
            "Mechanism",
            "Fasteners",
            "Instructions"
        ]
    );
    // A line stands between the parts and what joins them.
    let groups: Vec<&str> = View::new(&m)
        .ribbon
        .tools
        .iter()
        .skip(2)
        .map(|t| t.group)
        .collect();
    assert_eq!(groups[..5], ["Parts"; 5]);
    assert_eq!(groups[5..], ["Join", "Join", "Instructions"]);
    press_key(&mut m, workpiece_core::Hotkey::ctrl('6'))?;
    assert_eq!(
        labels(&m),
        [
            "Undo",
            "Redo",
            "Harness",
            "Place component",
            "Designate",
            "Place wire",
            "Port",
            "Cable"
        ]
    );
    assert!(!has(&m, "Import STEP"));
    // What is built on starts the tabs that model alike: the same tools,
    // as large.
    let starts = |m: &Model| -> Vec<(String, bool)> {
        let tools = View::new(m).ribbon.tools;
        let built_on = tools
            .iter()
            .filter(|t| matches!(t.group, "Sketch" | "Construct"));
        built_on
            .map(|t| (t.button.label.clone(), t.small))
            .collect()
    };
    let mut alike = Vec::new();
    for (key, tab) in [
        ('1', crate::Tab::Modeling),
        ('2', crate::Tab::Surfacing),
        ('3', crate::Tab::SheetMetal),
    ] {
        press_key(&mut m, workpiece_core::Hotkey::ctrl(key))?;
        assert_eq!(m.tab, tab);
        alike.push(starts(&m));
    }
    assert_eq!(
        alike[0],
        [
            ("Sketch", false),
            ("Plane", false),
            ("Axis", true),
            ("Frame", true),
            ("Curve", true)
        ]
        .map(|(l, small)| (l.to_owned(), small))
    );
    assert!(alike.iter().all(|a| *a == alike[0]), "{alike:?}");
    press_key(&mut m, workpiece_core::Hotkey::ctrl('1'))?;

    // Extrude takes the sketch just drawn and still picks: a click on
    // it (off the arrow in its middle) takes it for good, and it makes a
    // body of it.
    press_key(&mut m, workpiece_core::Hotkey::key('E'))?;
    assert_eq!(m.editing(), ["extrude1"]);
    assert_eq!(m.picking().cloned(), Some(vec![0]));
    click_at(&mut m, 0.7, 0.6)?;
    assert_eq!(m.picking().cloned(), None);
    assert!(m.error().is_none(), "{:?}", m.error());
    m.update(Message::FinishEdit)?;
    let world = &m.viewport.shown.world;
    let body = world.topo.resolve("extrude1").expect("the body");
    assert_eq!(world.topo.body_faces(body).map(|f| f.len()), Some(6));
    // As a surface, it is a sheet: drawn in the surfaces' color.
    press_key(&mut m, workpiece_core::Hotkey::ctrl('2'))?;
    press_key(&mut m, workpiece_core::Hotkey::key('E'))?;
    assert_eq!(m.editing(), ["surface1"]);
    // It is made of curves picked one by one: the sketch's (used by
    // now, it shows again to be picked), each by itself, before the
    // edge of the body where it is.
    click_at(&mut m, 1.0, 0.5)?;
    click_at(&mut m, 1.5, 0.75)?;
    assert!(m.error().is_none(), "{:?}", m.error());
    let surface = match m.workspace.parts["bolt"]
        .program
        .last()
        .and_then(|op| op.downcast_ref::<workpiece_ops_sweep::Extrude>())
    {
        Some(extrude) => extrude.args.clone(),
        None => panic!("expected an extrusion, found another step"),
    };
    assert!(surface.sketch.is_none());
    assert_eq!(surface.curves.len(), 2);
    assert!(surface.curves.iter().all(|c| matches!(
        &c.source,
        Source::Profile(name) if name.starts_with("sketch1/e")
    )));
    m.update(Message::FinishEdit)?;
    let world = &m.viewport.shown.world;
    let sheet = world.topo.resolve("surface1").expect("the sheet");
    let kind = world.topo.body(sheet).map(|b| b.kind);
    assert_eq!(kind, Some(workpiece_core::world::topo::BodyKind::Sheet));
    let scene = &m.viewport.shown.scene;
    let surface = workpiece_rasterize::palette::SURFACE;
    let triangles = scene
        .items
        .iter()
        .flat_map(|i| &i.scene.triangles.triangles);
    assert!(triangles.into_iter().any(|t| t.color == surface));
    Ok(())
}

#[test]
fn sweeps_pick_sketches_and_bodies_and_drag_their_distance() -> anyhow::Result<()> {
    let mut m = sketching()?;
    m.update(Message::Tick(1.0))?;
    press_key(&mut m, workpiece_core::Hotkey::key('R'))?;
    click_at(&mut m, 0.5, 0.5)?;
    click_at(&mut m, 1.5, 1.0)?;
    m.update(Message::FinishEdit)?;
    m.update(Message::Camera(CameraMove::Home))?;
    m.update(Message::Tick(1.0))?;
    press_key(&mut m, workpiece_core::Hotkey::key('E'))?;
    let extrude = |m: &Model| match m.workspace.parts["bolt"]
        .program
        .last()
        .and_then(|op| op.downcast_ref::<workpiece_ops_sweep::Extrude>())
    {
        Some(extrude) => extrude.args.clone(),
        None => panic!("expected an extrusion, found another step"),
    };
    // The sketch just drawn, which nothing uses yet, is taken; the field
    // still picks sketches (by a curve or inside an area), so a click
    // takes another.
    assert_eq!(
        extrude(&m).sketch,
        Some(Source::Profile("sketch1".into()).into())
    );
    assert_eq!(m.picking().cloned(), Some(vec![0]));
    assert!(m.error().is_none(), "{:?}", m.error());
    hover(&mut m, Vec3::new(1.0, 0.75, 0.0))?;
    let sketch = Candidate::Reference {
        instance: Vec::new(),
        source: Source::Profile("sketch1".into()),
    };
    assert_eq!(m.viewport.hovered(), Some(&sketch));
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(m.picking().cloned(), None);
    assert_eq!(
        extrude(&m).sketch,
        Some(Source::Profile("sketch1".into()).into())
    );

    // The arrow at the middle of the area drags the distance, though the
    // sketch's plane takes the pointer everywhere else.
    hover(&mut m, Vec3::new(1.0, 0.75, 1.0))?;
    let arrow = Candidate::Handle {
        name: "distance".into(),
        part: None,
    };
    assert_eq!(m.viewport.hovered(), Some(&arrow));
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, Vec3::new(1.0, 0.75, 2.0))?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let distance = extrude(&m).distance.value;
    assert!((distance - 2.0).abs() < 1e-3, "{distance}");
    // Dragged through the sketch, it turns around.
    hover(&mut m, Vec3::new(1.0, 0.75, 2.0))?;
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, Vec3::new(1.0, 0.75, -0.5))?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let args = extrude(&m);
    assert!(args.flip && (args.distance.value - 0.5).abs() < 1e-3);
    // The button beside the distance turns it back.
    press_key(&mut m, workpiece_core::Hotkey::key('X'))?;
    assert!(!extrude(&m).flip);
    // Off the arrow, a click still picks the area under it.
    click_at(&mut m, 0.7, 0.6)?;
    assert_eq!(extrude(&m).areas.len(), 1);
    assert!(m.error().is_none(), "{:?}", m.error());
    m.update(Message::FinishEdit)?;

    // Combining asks for a body, picked by any of its faces.
    press_key(&mut m, workpiece_core::Hotkey::key('J'))?;
    assert_eq!(m.picking().cloned(), Some(vec![0]));
    hover(&mut m, Vec3::new(1.0, 0.75, 0.5))?;
    let body = Candidate::Reference {
        instance: Vec::new(),
        source: Source::Topology("extrude1".into()),
    };
    assert_eq!(m.viewport.hovered(), Some(&body));
    // It shows outlined.
    let over = m.hovered_scene();
    assert!(!over.items[0].scene.lines.lines.is_empty());
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    let Some(combine) = m.workspace.parts["bolt"]
        .program
        .last()
        .and_then(|op| op.downcast_ref::<workpiece_ops_bodies::CombineBodies>())
    else {
        anyhow::bail!("expected the combination");
    };
    assert_eq!(
        combine.args.target,
        Some(Source::Topology("extrude1".into()).into())
    );
    // Next, the body to combine it with.
    assert_eq!(m.picking().cloned(), Some(vec![2]));
    Ok(())
}

#[test]
fn a_revolve_takes_the_last_sketch_and_its_rotation_axis() -> anyhow::Result<()> {
    let revolve = |m: &Model| match m.workspace.parts["bolt"]
        .program
        .last()
        .and_then(|op| op.downcast_ref::<workpiece_ops_sweep::Revolve>())
    {
        Some(revolve) => revolve.args.clone(),
        None => panic!("expected a revolution, found another step"),
    };
    // A rectangle beside a rotation axis, both drawn in the sketch.
    let mut m = sketching()?;
    m.update(Message::Tick(1.0))?;
    press_key(&mut m, workpiece_core::Hotkey::key('R'))?;
    click_at(&mut m, 0.5, 0.5)?;
    click_at(&mut m, 1.5, 1.0)?;
    press_key(&mut m, workpiece_core::Hotkey::shift('Z'))?;
    click_at(&mut m, 2.0, 0.0)?;
    click_at(&mut m, 2.0, 1.0)?;
    m.update(Message::FinishEdit)?;
    // Revolve takes the sketch and its one rotation axis (a datum of the
    // sketch's), and still picks the sketch.
    click(&mut m, "Revolve")?;
    let args = revolve(&m);
    assert_eq!(args.sketch, Some(Source::Profile("sketch1".into()).into()));
    let axes = workpiece_ops_sweep::drawn_axes(&m.viewport.shown.world, "sketch1");
    assert_eq!(axes.len(), 1);
    assert_eq!(args.axis, Some(Source::Datum(axes[0].clone()).into()));
    assert_eq!(
        m.picking().cloned(),
        Some(vec![0]),
        "still picking the sketch"
    );
    assert!(m.error().is_none(), "{:?}", m.error());
    // Another axis may be picked in its place: the field takes axes,
    // datum axes and straight edges, in the view.
    let view = View::new(&m);
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    let mut takes = None;
    dialog.fields().visit(&mut |w| {
        if let Widget::ReferenceInput(input) = w
            && input.label == "Rotation axis"
        {
            takes = Some(input.kind);
        }
    });
    assert_eq!(takes, Some(workpiece_core::ReferenceKind::Axis));
    m.update(Message::FinishEdit)?;
    // Used now, the sketch is not taken again: the next revolution asks
    // for one.
    click(&mut m, "Revolve")?;
    assert_eq!(revolve(&m).sketch, None);
    assert_eq!(m.picking().cloned(), Some(vec![0]));
    Ok(())
}

/// An assembly of two blocks: a base that is fixed, and an arm hinged to
/// it around the z axis at the origin.
fn hinged() -> anyhow::Result<Model> {
    use workpiece_core::world::JointKind;
    use workpiece_ops_instances::Anchor;
    use workpiece_ops_instances::connector::Snap;
    let block = |size: [f64; 3]| Part::new(block("body", workpiece_core::world::ORIGIN, size));
    let place = |id: &str, part: &str, fixed: bool| -> AnyOperation {
        AddPart {
            id: id.into(),
            args: AddPartArgs {
                part: part.into(),
                variant: None,
                hold: if fixed {
                    workpiece_ops_instances::Hold::fixed()
                } else {
                    Default::default()
                },
                bodies: Vec::new(),
                ..Default::default()
            },
        }
        .into()
    };
    let origin = |instance: &str| {
        Some(Anchor {
            instance: vec![instance.into()],
            source: Source::Datum(workpiece_core::world::ORIGIN.into()),
            snap: Snap::Datum,
        })
    };
    let mut hinge = MateArgs::of("hinge", JointKind::Revolute);
    hinge.args.a = origin("base");
    hinge.args.b = origin("arm");
    let assembly = Part::new(vec![
        place("base", "base.wpc", true),
        place("arm", "arm.wpc", false),
        hinge.into(),
    ]);
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([
        ("base.wpc".into(), block([2.0, 2.0, 0.5])),
        ("arm.wpc".into(), block([6.0, 0.6, 0.6])),
        ("hinged.wpc".into(), assembly),
    ]))));
    m.update(Message::Open("hinged.wpc".into()))?;
    m.update(Message::Tick(1.0))?;
    Ok(m)
}

#[test]
fn parts_are_dragged_as_far_as_their_joints_let_them() -> anyhow::Result<()> {
    let mut m = hinged()?;
    let arm = |m: &Model| m.viewport.shown.world.instances["arm"].pose;
    assert!(arm(&m).translation().length() < 1e-9);
    let drawn = m.viewport.shown.scene.clone();
    let arm_scene = |m: &Model| {
        let scene = &m.viewport.shown.scene;
        let item = scene.items.iter().find(|i| i.instance == ["arm"]);
        item.map(|i| i.scene.clone()).expect("the arm is drawn")
    };
    let meshes = arm_scene(&m);

    // Grab the arm near its far end and pull it around.
    let grab = Point3::new(2.7, 0.0, 0.3);
    let to = Point3::new(0.0, 2.7, 0.3);
    hover(&mut m, grab.as_vec3())?;
    let Some(Candidate::Reference { instance, .. }) = m.viewport.hovered() else {
        anyhow::bail!("nothing of the arm under the pointer");
    };
    assert_eq!(instance, &["arm".to_owned()]);
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    assert!(m.viewport.moving().cloned().is_some());
    for step in 1..=20 {
        let at = grab.lerp(to, f64::from(step) / 20.0);
        hover(&mut m, at.as_vec3())?;
    }
    m.update(Message::Pointer(Pointer::DragEnd))?;
    assert!(m.viewport.moving().cloned().is_none());

    // The hinge held: the arm turned, about where it was pulled to.
    let pose = arm(&m);
    assert!(pose.translation().length() < 1e-6, "{pose:?}");
    let along = pose.axis(Axis::X);
    assert!(along.y > 0.5, "the arm did not turn: {along}");
    assert!(pose.axis(Axis::Z).abs_diff_eq(Point3::Z, 1e-6));
    // The base, fixed, stayed.
    assert_eq!(
        m.viewport.shown.world.instances["base"].pose,
        Pose::IDENTITY
    );
    // Where the arm is belongs to the assembly's part, not to its steps.
    let part = m.workspace.part("hinged.wpc")?;
    assert!(part.cache.get("arm/pose").is_some());
    // Nothing was rasterized again: the same scenes, at other poses.
    assert!(!std::sync::Arc::ptr_eq(&drawn, &m.viewport.shown.scene));
    assert!(std::sync::Arc::ptr_eq(&meshes, &arm_scene(&m)));
    // The whole drag is one step to undo.
    m.update(Message::Undo)?;
    assert!(arm(&m).translation().length() < 1e-9);
    assert!(arm(&m).axis(Axis::X).abs_diff_eq(Point3::X, 1e-9));
    Ok(())
}

#[test]
fn parts_dragged_are_kept_there_or_put_back_as_one_move() -> anyhow::Result<()> {
    let mut m = hinged()?;
    let arm = |m: &Model| m.viewport.shown.world.instances["arm"].pose;
    let drag = |m: &mut Model| -> anyhow::Result<()> {
        let grab = Point3::new(2.7, 0.0, 0.3);
        let to = Point3::new(0.0, 2.7, 0.3);
        hover(m, grab.as_vec3())?;
        m.update(Message::Pointer(Pointer::Press))?;
        m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
        for step in 1..=10 {
            hover(m, grab.lerp(to, f64::from(step) / 10.0).as_vec3())?;
        }
        m.update(Message::Pointer(Pointer::DragEnd))
    };
    // Dragged where no step is edited: a move, said over the view.
    drag(&mut m)?;
    assert!(arm(&m).axis(Axis::X).y > 0.5);
    assert_eq!(View::new(&m).viewport.moved, Some(vec!["arm".to_owned()]));
    // Cancelled: back where it was, the panel gone.
    m.update(Message::CancelMove)?;
    assert!(arm(&m).axis(Axis::X).abs_diff_eq(Point3::X, 1e-9));
    assert_eq!(View::new(&m).viewport.moved, None);
    // Applied: it stays.
    drag(&mut m)?;
    m.update(Message::ApplyMove)?;
    assert!(arm(&m).axis(Axis::X).y > 0.5);
    assert_eq!(View::new(&m).viewport.moved, None);
    // Something else done to the model keeps a move too.
    drag(&mut m)?;
    m.update(Message::Edit(vec!["arm".into()]))?;
    assert!(m.moved.is_none());
    Ok(())
}

#[test]
fn a_placed_part_s_going_in_plays_in_the_view_once_and_its_view_is_taken() -> anyhow::Result<()> {
    let mut m = hinged()?;
    m.update(Message::Edit(vec!["arm".into()]))?;
    let shown = m.viewport.shown.scene.clone();
    let button = |m: &Model, label: &str| {
        let view = View::new(m);
        let dialog = view.edit_dialog.as_ref().expect("the dialog");
        let mut found = None;
        dialog.fields().visit(&mut |w| {
            if let Widget::ToolButton(tool) = w
                && tool.label == label
            {
                found = tool.click();
            }
        });
        found
    };
    // The view as it is, taken by the step: chosen in the View box.
    let take = {
        let view = View::new(&m);
        let dialog = view.edit_dialog.as_ref().expect("the dialog");
        let mut found = None;
        dialog.fields().visit(&mut |w| {
            if let Widget::Choice(choice) = w
                && choice.label == "View"
            {
                assert_eq!(choice.options.first().map(String::as_str), Some("Previous"));
                assert_eq!(choice.options[choice.selected], "Auto");
                found = choice.set(choice.options.len() - 1);
            }
        });
        found.expect("the View box")
    };
    m.update(take)?;
    let add = |m: &Model| {
        m.workspace
            .part("hinged.wpc")
            .ok()
            .and_then(|p| p.operation("arm"))
            .and_then(|op| op.downcast_ref::<workpiece_ops_instances::AddPart>())
            .cloned()
            .expect("the step")
    };
    let workpiece_core::world::ShownFrom::Taken(taken) = add(&m).args.hold.view else {
        panic!("a view taken");
    };
    let back = m.viewport.camera.back().as_dvec3();
    assert!(taken.towards.abs_diff_eq(back, 1e-6), "{taken:?}");
    // Preview: its going in plays, the arm out on its way at first.
    let preview = button(&m, "Preview assembly").expect("Preview assembly");
    m.update(preview)?;
    let View { viewport, .. } = View::new(&m);
    assert!(viewport.animating);
    assert!(viewport.caption.is_some_and(|c| c.contains("arm")));
    assert!(!std::sync::Arc::ptr_eq(&viewport.scene, &shown));
    let arm_at = |m: &Model| {
        let view = View::new(m);
        let item = view
            .viewport
            .scene
            .items
            .iter()
            .find(|i| i.instance == ["arm"])
            .cloned();
        item.expect("the arm is drawn").pose.translation()
    };
    let start = arm_at(&m);
    assert!(start.length() > 1.0, "{start:?}");
    // Time passes: it comes in, and once it is in, the step shows as it is.
    for _ in 0..40 {
        m.update(Message::Tick(0.1))?;
    }
    let View { viewport, .. } = View::new(&m);
    assert!(!viewport.animating && viewport.caption.is_none());
    assert!(std::sync::Arc::ptr_eq(
        &viewport.scene,
        &m.viewport.shown.scene
    ));
    Ok(())
}

#[test]
fn assembly_instructions_play_their_steps_in_the_view_or_show_their_pages() -> anyhow::Result<()> {
    workpiece_ops_drawing::bench::lay_at_once();
    let mut m = hinged()?;
    let instructions = workpiece_ops_drawing::Instructions {
        id: "instructions".into(),
        args: Default::default(),
    };
    m.update(Message::AddOperation {
        part: "hinged.wpc".into(),
        op: instructions.into(),
    })?;
    // Its steps play in the view, from the first: base, then arm.
    let caption = |m: &Model| View::new(m).viewport.caption.unwrap_or_default();
    assert!(caption(&m).starts_with("1 "), "{}", caption(&m));
    assert!(View::new(&m).viewport.animating);
    let mut said = vec![caption(&m)];
    for _ in 0..30 {
        m.update(Message::Tick(0.1))?;
        if caption(&m) != *said.last().expect("one") {
            said.push(caption(&m));
        }
    }
    assert!(said.iter().any(|c| c.starts_with("2 ")), "{said:?}");
    // It is written as a PDF or (here) a video.
    let view = View::new(&m);
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    let kinds: Vec<&str> = dialog.exports().iter().map(|e| e.extension).collect();
    assert!(
        kinds.contains(&"pdf") && kinds.contains(&"mp4"),
        "{kinds:?}"
    );
    // Its pages, in place of the model.
    let mut show = None;
    dialog.fields().visit(&mut |w| {
        if let Widget::Choice(choice) = w
            && choice.label == "Show"
        {
            show = choice.set(1);
        }
    });
    m.update(show.expect("the choice of what shows"))?;
    let view = View::new(&m);
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    assert!(dialog.board().is_some());
    let kinds: Vec<&str> = dialog.exports().iter().map(|e| e.extension).collect();
    assert!(
        kinds.contains(&"pdf") && kinds.contains(&"mp4"),
        "{kinds:?}"
    );
    assert!(view.viewport.caption.is_none());
    Ok(())
}

#[test]
fn a_new_part_is_named_in_its_step_and_made_once_the_step_is_done() -> anyhow::Result<()> {
    let mut m = hinged()?;
    m.update(Message::NewPartHere(None))?;
    // Its step's dialog: what part (a name), held, goes in, shown.
    let view = View::new(&m);
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    let groups: Vec<String> = dialog
        .fields()
        .children()
        .iter()
        .filter_map(|w| match w {
            Widget::Group(g) => Some(g.label.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(groups, ["Part", "Held", "Goes in", "Instructions"]);
    let mut named = None;
    dialog.fields().visit(&mut |w| {
        if let Widget::TextInput(input) = w
            && input.label == "Name"
        {
            assert_eq!(input.value, "part1");
            named = Some(input.set("bracket"));
        }
    });
    m.update(named.expect("the Name field"))?;
    // Nothing is made till it is done.
    assert!(!m.workspace.parts.contains_key("bracket.wpc"));
    m.update(Message::FinishEdit)?;
    assert!(m.workspace.parts.contains_key("bracket.wpc"));
    let add = m
        .workspace
        .part("hinged.wpc")?
        .operation("part1")
        .and_then(|op| op.downcast_ref::<workpiece_ops_instances::AddPart>())
        .cloned()
        .expect("the step");
    assert_eq!(
        (add.args.part.as_str(), add.args.new.as_deref()),
        ("bracket.wpc", None)
    );
    // Worked on where it is in the assembly.
    assert_eq!(m.focus.last().map(String::as_str), Some("part1"));
    // A second is named as no other part is.
    m.update(Message::Focus(Vec::new()))?;
    m.update(Message::NewPartHere(None))?;
    let mut name = None;
    View::new(&m)
        .edit_dialog
        .as_ref()
        .expect("the dialog")
        .fields()
        .visit(&mut |w| {
            if let Widget::TextInput(input) = w
                && input.label == "Name"
            {
                name = Some(input.value.clone());
            }
        });
    assert_eq!(name.as_deref(), Some("part2"));
    // One named as a part there is already is refused, the dialog open.
    let mut again = None;
    View::new(&m)
        .edit_dialog
        .as_ref()
        .expect("the dialog")
        .fields()
        .visit(&mut |w| {
            if let Widget::TextInput(input) = w
                && input.label == "Name"
            {
                again = Some(input.set("bracket"));
            }
        });
    m.update(again.expect("the Name field"))?;
    assert!(m.update(Message::FinishEdit).is_err());
    assert!(View::new(&m).edit_dialog.is_some());
    Ok(())
}

#[test]
fn parts_build_beside_the_interface_and_show_when_done() -> anyhow::Result<()> {
    let mut m = hinged()?;
    m.engine = workpiece_part::Engine::threaded(2);
    m.background = true;
    let before = m.viewport.shown.scene.clone();
    // A change asks for a build and returns at once: what was shown
    // stays until the build is done.
    let wait = |m: &mut Model| {
        for _ in 0..2000 {
            if !m.poll() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the build never finished");
    };
    m.update(Message::Scrub(Some(1)))?;
    assert!(m.is_building() || m.viewport.shown.world.instances.len() == 1);
    wait(&mut m);
    assert!(!m.is_building());
    assert_eq!(m.viewport.shown.world.instances.len(), 1);
    assert!(!std::sync::Arc::ptr_eq(&before, &m.viewport.shown.scene));
    // A build that is overtaken is dropped: only the last one shows.
    m.update(Message::Scrub(Some(2)))?;
    m.update(Message::Scrub(None))?;
    wait(&mut m);
    assert_eq!(m.viewport.shown.world.instances.len(), 2);
    assert_eq!(m.viewport.shown.world.joints.len(), 1);
    Ok(())
}

#[test]
fn a_joint_is_made_by_pointing_at_the_two_parts() -> anyhow::Result<()> {
    use workpiece_core::world::JointKind;

    let mut m = hinged()?;
    // Without the hinge, and with the arm lying somewhere else.
    m.update(Message::RemoveOperation(vec!["hinge".into()]))?;
    let away = Pose::from_translation(Point3::new(1.0, 4.0, 2.0));
    m.update(Message::Keep {
        part: "hinged.wpc".into(),
        id: "arm".into(),
        kept: workpiece_ops_instances::assembly::kept(&away),
    })?;
    assert_eq!(m.viewport.shown.world.instances["arm"].pose, away);

    m.update(Message::AddOperation {
        part: "hinged.wpc".into(),
        op: MateArgs::of("joint1", JointKind::Fastened).into(),
    })?;
    // It asks for its first connector right away.
    let picking = |m: &Model| {
        let view = View::new(m);
        let dialog = view.edit_dialog.as_ref()?;
        let field = dialog.fields().at(m.picking().cloned().as_ref()?)?;
        match field {
            Widget::ConnectorInput(input) => Some(input.label.clone()),
            _ => None,
        }
    };
    assert_eq!(picking(&m).as_deref(), Some("First"));
    // The top of the base, away from its edges: the face's middle is
    // offered, drawn as a frame.
    hover(&mut m, Vec3::new(0.7, -0.7, 0.25))?;
    let frame = m.handle_scene();
    assert_eq!(frame.front.lines.len(), 3, "the offered connector's axes");
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(picking(&m).as_deref(), Some("Second"));
    // The top of the arm, where it lies now.
    hover(&mut m, Vec3::new(1.5, 4.1, 2.3))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(m.picking().cloned(), None);
    m.update(Message::FinishEdit)?;
    assert_eq!(m.error(), None);

    // The arm came to the base: the middle of its top on the middle of
    // the base's, facing the same way.
    let world = &m.viewport.shown.world;
    assert_eq!(world.joints.len(), 1);
    let arm = world.instances["arm"].pose;
    let top = arm.transform_point(Point3::new(0.0, 0.0, 0.3));
    assert!(top.abs_diff_eq(Point3::new(0.0, 0.0, 0.25), 1e-6), "{top}");
    assert!(arm.axis(Axis::Z).abs_diff_eq(Point3::Z, 1e-6));
    Ok(())
}

#[test]
fn a_drag_moves_the_first_part_up_that_is_not_fixed() -> anyhow::Result<()> {
    let mut m = hinged()?;
    // The hinged pair, placed in an assembly above it.
    m.update(Message::Load {
        parts: BTreeMap::from([(
            "top.wpc".to_owned(),
            Part::new(vec![
                AddPart {
                    id: "sub".into(),
                    args: AddPartArgs {
                        part: "hinged.wpc".into(),
                        variant: None,
                        hold: Default::default(),
                        bodies: Vec::new(),
                        ..Default::default()
                    },
                }
                .into(),
            ]),
        )]),
        open: Some("top.wpc".into()),
    })?;
    m.update(Message::Tick(1.0))?;
    let grab = Point3::new(2.7, 0.0, 0.3);
    let start = |m: &mut Model| -> anyhow::Result<()> {
        hover(m, grab.as_vec3())?;
        m.update(Message::Pointer(Pointer::Press))?;
        m.update(Message::Pointer(Pointer::DragStart { outer: false }))
    };
    // The arm is free in its own assembly: that is where it moves.
    start(&mut m)?;
    let moving = m
        .viewport
        .moving()
        .cloned()
        .clone()
        .expect("the arm is grabbed");
    assert_eq!(moving.part, "hinged.wpc");
    assert_eq!(moving.within, ["sub"]);
    assert_eq!(moving.instance, "arm");
    hover(&mut m, Vec3::new(1.5, 2.0, 0.3))?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    assert!(
        m.workspace
            .part("hinged.wpc")?
            .cache
            .get("arm/pose")
            .is_some()
    );
    assert!(m.workspace.part("top.wpc")?.cache.get("sub/pose").is_none());
    m.update(Message::Undo)?;

    // Fixed in its own assembly, it takes that whole assembly along.
    {
        let part = m.workspace.part_mut("hinged.wpc")?;
        let Some(add) = part.program[1].downcast_mut::<workpiece_ops_instances::AddPart>() else {
            anyhow::bail!("expected the arm's step");
        };
        add.args.hold = workpiece_ops_instances::Hold::fixed();
    }
    m.update(Message::Open("top.wpc".into()))?;
    start(&mut m)?;
    let moving = m
        .viewport
        .moving()
        .cloned()
        .clone()
        .expect("the pair is grabbed");
    assert_eq!(moving.part, "top.wpc");
    assert!(moving.within.is_empty());
    assert_eq!(moving.instance, "sub");
    hover(&mut m, (grab + Point3::new(1.0, 0.5, 0.0)).as_vec3())?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let sub = m.viewport.shown.world.instances["sub"].pose;
    assert!(sub.translation().length() > 0.5, "{sub:?}");
    Ok(())
}

#[test]
fn a_part_is_added_with_its_joint_and_previewed_where_it_goes() -> anyhow::Result<()> {
    use workpiece_core::world::JointKind;
    let mut m = hinged()?;
    // The base alone; the arm is added again: a reference on each of
    // the two, and then the constraint between them.
    m.update(Message::RemoveOperation(vec!["hinge".into()]))?;
    m.update(Message::RemoveOperation(vec!["arm".into()]))?;
    m.update(Message::AddOperation {
        part: "hinged.wpc".into(),
        op: AddPart {
            id: "arm".into(),
            args: AddPartArgs {
                part: "arm.wpc".into(),
                variant: None,
                hold: workpiece_ops_instances::Hold::to_pick(),
                bodies: Vec::new(),
                ..Default::default()
            },
        }
        .into(),
    })?;
    let picking = |m: &Model| {
        let view = View::new(m);
        let field = view
            .edit_dialog
            .as_ref()?
            .fields()
            .at(m.picking().cloned().as_ref()?)?;
        match field {
            Widget::ConnectorInput(input) => Some(input.label.clone()),
            _ => None,
        }
    };
    // First what it goes onto: only what is not the new part itself.
    assert_eq!(picking(&m).as_deref(), Some("Onto"));
    hover(&mut m, Vec3::new(0.7, -0.7, 0.25))?;
    let Some(Candidate::Reference { instance, .. }) = m.viewport.hovered() else {
        anyhow::bail!("nothing of the base under the pointer");
    };
    assert_eq!(instance, &["base".to_owned()]);
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    // Then the connector on the part: pointing at it shows the part
    // where the joint would bring it, before anything is picked.
    assert_eq!(picking(&m).as_deref(), Some("With"));
    assert!(m.joint_preview().is_empty());
    hover(&mut m, Vec3::new(2.5, 0.1, 0.3))?;
    let preview = m.joint_preview();
    assert!(!preview.is_empty(), "the part is previewed");
    let ghost = preview.items[0]
        .pose
        .transform_point(Point3::new(0.0, 0.0, 0.3));
    assert!(
        ghost.abs_diff_eq(Point3::new(0.0, 0.0, 0.25), 1e-6),
        "{ghost}"
    );
    assert!(View::new(&m).viewport.ghosts.items.len() > m.viewport.shown.ghosts.items.len());
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    // With the pair complete, the constraints that fit it are offered
    // as a drop-down, and one of them is chosen already.
    let view = View::new(&m);
    let fields = &view.edit_dialog.as_ref().expect("the dialog").fields();
    let mut constraint = None;
    fields.visit(&mut |w| {
        if let Widget::Choice(c) = w
            && c.label == "Constraint"
        {
            constraint = Some((c.shown, c.options.clone(), c.pictured()));
        }
    });
    let (shown, options, pictured) = constraint.expect("the constraint's choice");
    assert_eq!(shown, workpiece_core::widgets::Shown::DropDown);
    assert!(options.len() > 2 && pictured, "{options:?}");
    let added = m.workspace.part("hinged.wpc")?;
    let added = added.operation("arm").expect("the step");
    let hold = &added.downcast_ref::<AddPart>().expect("a part").args.hold;
    assert_eq!(hold.mates[0].kind, JointKind::Fastened);
    m.update(Message::FinishEdit)?;
    assert_eq!(m.error(), None);
    // It lies where it was previewed, held by a joint named after it.
    let world = &m.viewport.shown.world;
    assert_eq!(world.joints.len(), 1);
    assert_eq!(world.joints[0].name, "arm");
    let top = world.instances["arm"]
        .pose
        .transform_point(Point3::new(0.0, 0.0, 0.3));
    assert!(top.abs_diff_eq(Point3::new(0.0, 0.0, 0.25), 1e-6), "{top}");
    Ok(())
}

#[test]
fn a_new_part_is_made_in_place_and_worked_on_there() -> anyhow::Result<()> {
    let mut m = hinged()?;
    m.update(Message::NewPartHere(Some("cover.wpc".into())))?;
    assert!(m.workspace.parts.contains_key("cover.wpc"));
    // Added to the assembly, and focused: the next step goes into it.
    let assembly = m.workspace.part("hinged.wpc")?;
    assert!(assembly.operation("cover").is_some());
    assert_eq!(m.focus, ["cover"]);
    assert_eq!(m.focused_part().as_deref(), Some("cover.wpc"));
    // One step to undo.
    m.update(Message::Undo)?;
    assert!(!m.workspace.parts.contains_key("cover.wpc"));
    assert!(m.workspace.part("hinged.wpc")?.operation("cover").is_none());
    Ok(())
}

#[test]
fn a_mechanism_ties_two_joints_pointed_at_in_the_view() -> anyhow::Result<()> {
    use workpiece_core::world::CouplingKind;
    use workpiece_ops_instances::{Mechanism, MechanismArgs};
    let mut m = hinged()?;
    m.update(Message::AddOperation {
        part: "hinged.wpc".into(),
        op: MechanismArgs::new("mesh").into(),
    })?;
    // It asks for its first joint at once: the joints that turn are
    // drawn where they are, the hinge at the base's origin.
    let picking = |m: &Model| {
        let view = View::new(m);
        let field = view
            .edit_dialog
            .as_ref()?
            .fields()
            .at(m.picking().cloned().as_ref()?)?;
        match field {
            Widget::JointInput(input) => Some(input.label.clone()),
            _ => None,
        }
    };
    assert_eq!(picking(&m).as_deref(), Some("First joint"));
    let quiet = m.handle_scene().front.lines.len();
    assert!(quiet > 20, "the hinge's glyph");
    // Pointed at, it is the candidate, named at the pointer, and
    // highlighted; clicked, it is the mechanism's first joint.
    hover(&mut m, Vec3::new(0.0, 0.0, 0.0))?;
    assert!(matches!(
        m.viewport.hovered(),
        Some(Candidate::Joint { name, .. }) if name == "hinge"
    ));
    let view = View::new(&m);
    let said = view.viewport.candidate.map(|c| c.2);
    assert_eq!(said.as_deref(), Some("Revolute joint hinge"));
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    let mechanism = |m: &Model| -> Option<MechanismArgs> {
        let part = m.workspace.part("hinged.wpc").ok()?;
        let op = part.operation("mesh")?;
        Some(op.downcast_ref::<Mechanism>()?.args.clone())
    };
    assert_eq!(mechanism(&m).and_then(|a| a.a).as_deref(), Some("hinge"));
    // On to the second; the same hinge twice is refused.
    assert_eq!(picking(&m).as_deref(), Some("Second joint"));
    hover(&mut m, Vec3::new(0.0, 0.0, 0.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    let args = mechanism(&m).expect("the mechanism");
    assert_eq!(args.b.as_deref(), Some("hinge"));
    assert!(matches!(args.kind, CouplingKind::Gear { .. }));
    assert!(
        m.error().is_some_and(|e| e.contains("two joints")),
        "{:?}",
        m.error()
    );
    Ok(())
}

#[test]
fn parts_are_dragged_while_they_are_placed_and_fixed_ones_stay() -> anyhow::Result<()> {
    let mut m = hinged()?;
    // Another arm is added, lying off to the side: it asks for what it
    // goes onto, and has no gizmo — it is dragged.
    m.update(Message::AddOperation {
        part: "hinged.wpc".into(),
        op: AddPart {
            id: "arm2".into(),
            args: AddPartArgs {
                part: "arm.wpc".into(),
                variant: None,
                hold: workpiece_ops_instances::Hold::to_pick(),
                bodies: Vec::new(),
                ..Default::default()
            },
        }
        .into(),
    })?;
    m.update(Message::Keep {
        part: "hinged.wpc".into(),
        id: "arm2".into(),
        kept: workpiece_ops_instances::assembly::kept(&Pose::from_translation(Point3::new(
            0.0, 3.0, 0.0,
        ))),
    })?;
    assert!(m.picking().cloned().is_some());
    assert!(
        m.session()
            .is_some_and(|s| s.visualization.handles.is_empty())
    );
    let pose = |m: &Model, name: &str| m.viewport.shown.world.instances[name].pose;
    let drag = |m: &mut Model, from: Point3, to: Point3| -> anyhow::Result<()> {
        hover(m, from.as_vec3())?;
        m.update(Message::Pointer(Pointer::Press))?;
        m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
        for step in 1..=10 {
            hover(m, from.lerp(to, f64::from(step) / 10.0).as_vec3())?;
        }
        m.update(Message::Pointer(Pointer::DragEnd))
    };
    // Free, it goes where it is pulled; the step is still edited.
    drag(
        &mut m,
        Point3::new(2.0, 3.0, 0.3),
        Point3::new(2.0, 4.5, 0.3),
    )?;
    // (Its point under the pointer follows the pointer, in the plane
    // through where it was grabbed that faces the view.)
    let moved = pose(&m, "arm2").translation();
    assert!(moved.distance(Point3::new(0.0, 3.0, 0.0)) > 0.8, "{moved}");
    assert!(moved.y > 3.8, "{moved}");
    assert_eq!(m.editing(), ["arm2"]);
    // The base is fixed: pulled, it stays where it is.
    drag(
        &mut m,
        Point3::new(-0.7, -0.7, 0.25),
        Point3::new(-2.0, -2.0, 0.25),
    )?;
    assert_eq!(pose(&m, "base"), Pose::IDENTITY);
    Ok(())
}

#[test]
fn edges_are_picked_into_a_fillet_and_rounded() -> anyhow::Result<()> {
    let mut m = with_box()?;
    click(&mut m, "Fillet")?;
    // The dialog opens asking for edges, and takes them one by one.
    assert_eq!(m.editing(), ["fillet1"]);
    assert_eq!(m.picking().cloned(), Some(vec![0]));
    let fillet = |m: &Model| match m.workspace.parts["bolt"]
        .program
        .last()
        .and_then(|op| op.downcast_ref::<workpiece_ops_blend::Fillet>())
    {
        Some(fillet) => fillet.args.clone(),
        None => panic!("expected a fillet, found another step"),
    };
    hover(&mut m, Vec3::new(0.5, 0.1, 0.5))?;
    let is_edge = |c: &Candidate| {
        let topo = &m.viewport.shown.world.topo;
        matches!(c, Candidate::Reference { source: Source::Topology(name), .. }
            if topo.resolve::<workpiece_core::world::topo::EdgeId>(name).is_some())
    };
    let edge = m
        .viewport
        .candidates
        .iter()
        .position(is_edge)
        .ok_or_else(|| anyhow::anyhow!("no edge under the pointer"))?;
    for _ in 0..edge {
        m.update(Message::Pointer(Pointer::Cycle))?;
    }
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(fillet(&m).edges.len(), 1, "{:?}", m.viewport.candidates);
    // The round shows while the step is edited, and the list goes on
    // taking edges.
    assert_eq!(m.viewport.shown.error, None);
    let rounded = |m: &Model| {
        let topo = &m.viewport.shown.world.topo;
        topo.faces()
            .iter()
            .filter(|(id, _)| topo.name_of(*id).is_some_and(|n| n.starts_with("fillet1/")))
            .count()
    };
    assert_eq!(rounded(&m), 1);
    assert_eq!(m.picking().cloned(), Some(vec![0]));
    // The edge it rounds is gone from what shows, and can still be
    // pointed at (to take it out again); the edges beside it, shorter
    // now, are what they were.
    let picked = fillet(&m).edges[0].name().to_owned();
    let offered = |m: &Model, name: &str| {
        m.viewport.candidates.iter().any(
            |c| matches!(c, Candidate::Reference { source: Source::Topology(n), .. } if n == name),
        )
    };
    hover(&mut m, Vec3::new(0.5, 0.1, 0.5))?;
    assert!(offered(&m, &picked));
    hover(&mut m, Vec3::new(0.5, 0.5, 0.0))?;
    assert!(m.viewport.candidates.iter().any(|c| {
        matches!(c, Candidate::Reference { source: Source::Topology(n), .. }
            if m.viewport.shown.world.topo.resolve::<workpiece_core::world::topo::EdgeId>(n).is_some())
    }));
    m.update(Message::FinishEdit)?;
    assert_eq!(rounded(&m), 1);
    let step = View::new(&m)
        .timeline
        .steps
        .last()
        .cloned()
        .expect("the step");
    assert_eq!(step.description, "radius 0.1 on 1 pick");
    Ok(())
}

#[test]
fn the_model_is_drawn_cut_open_without_being_changed() -> anyhow::Result<()> {
    use crate::model::display::Display;
    use std::sync::Arc;
    use workpiece_core::math::Point3;
    use workpiece_core::world::{Instance, World};
    // A 2 x 3 x 4 block cut halfway along x: half of it is drawn.
    let mut world = World::new();
    let axes = [Point3::X, Point3::Y, Point3::Z];
    let block = workpiece_boolean::block("b", Point3::ZERO, axes, [2.0, 3.0, 4.0])?;
    workpiece_boolean::write(&mut world.topo, &block, "b")?;
    let half = workpiece_core::world::Cutting::plane(Point3::new(1.0, 0.0, 0.0), Point3::X);
    world.sections.insert("half".into(), half);
    let world = Arc::new(world);
    let volume = |w: &World| -> anyhow::Result<f64> {
        let body = w.topo.bodies().ids().next().expect("a body");
        Ok(workpiece_boolean::measure(&workpiece_boolean::read(&w.topo, body)?).volume)
    };
    let cut = Display {
        cut: Some("half".into()),
        explode: 0.0,
        ..Display::default()
    };
    let drawn = cut.of(&world);
    assert_eq!(drawn.topo.validate(), Ok(()));
    assert!((volume(&drawn)? - 12.0).abs() < 1e-9);
    assert!((volume(&world)? - 24.0).abs() < 1e-9);
    // Two of them placed 10 apart: drawn apart, they are 20 apart.
    let mut both = World::new();
    for (name, x) in [("left", -5.0), ("right", 5.0)] {
        both.instances.insert(
            name.into(),
            Instance {
                pose: workpiece_core::Pose::from_translation(Point3::new(x, 0.0, 0.0)),
                world: world.clone(),
                fixed: false,
                assembling: Default::default(),
            },
        );
    }
    let apart = Display {
        explode: 1.0,
        ..Display::default()
    }
    .of(&Arc::new(both));
    let x = |name: &str| apart.instances[name].pose.translation().x;
    assert!((x("right") - x("left") - 20.0).abs() < 1e-9);
    Ok(())
}

#[test]
fn an_assembly_is_measured_as_a_whole() -> anyhow::Result<()> {
    use std::sync::Arc;
    use workpiece_core::math::Point3;
    use workpiece_core::world::{Instance, World};
    // Three 2 x 2 x 2 blocks, the second 1 along x from the first (4 of
    // each is in the other) and the third well apart: 24 in all.
    let mut part = World::new();
    let axes = [Point3::X, Point3::Y, Point3::Z];
    let block = workpiece_boolean::block("b", Point3::ZERO, axes, [2.0; 3])?;
    workpiece_boolean::write(&mut part.topo, &block, "b")?;
    let lowest = part
        .topo
        .vertices()
        .iter()
        .find(|(_, v)| v.point.length() < 1e-12)
        .map(|(id, _)| id)
        .expect("the corner at the origin");
    let corner_name = part.topo.name_of(lowest).expect("its name").to_owned();
    let part = Arc::new(part);
    let mut both = World::new();
    for (name, x) in [("left", 0.0), ("right", 1.0), ("far", 6.0)] {
        both.instances.insert(
            name.into(),
            Instance {
                pose: workpiece_core::Pose::from_translation(Point3::new(x, 0.0, 0.0)),
                world: part.clone(),
                fixed: false,
                assembling: Default::default(),
            },
        );
    }
    let assembly = Arc::new(both);
    let readings = crate::view::inspect::of_assembly_now(&assembly);
    let says = |label: &str| {
        let found = readings.iter().find(|r| r.label == label);
        found.map(|r| r.value.clone())
    };
    assert_eq!(says("Volume of all").as_deref(), Some("24"));
    // (The third is 3 from the second.)
    assert_eq!(says("Least clearance").as_deref(), Some("≈ 3 (far, right)"));
    assert_eq!(says("left in right").as_deref(), Some("4"));
    // The low corners of the first and of the third, selected each in
    // its part: 6 apart, as the parts are placed.
    let corner = |part: &str| crate::picking::Candidate::Reference {
        instance: vec![part.to_owned()],
        source: workpiece_core::Source::Topology(corner_name.clone()),
    };
    let between = crate::view::inspect::readings(&assembly, &[corner("left"), corner("far")], None);
    let distance = between.iter().find(|r| r.label == "Distance");
    assert_eq!(distance.map(|r| r.value.as_str()), Some("6"));
    Ok(())
}

#[test]
fn models_are_drawn_in_three_views_with_what_is_hidden_apart() -> anyhow::Result<()> {
    use workpiece_core::math::Point3;
    use workpiece_core::world::World;
    use workpiece_ops_drawing::quick::ThreeViews as Drawing;
    // A 2 x 3 x 4 block: in each view its outline, four sides long, in
    // view; nothing of it is hidden but what lies right behind that.
    let axes = [Point3::X, Point3::Y, Point3::Z];
    let mut world = World::new();
    let block = workpiece_boolean::block("b", Point3::ZERO, axes, [2.0, 3.0, 4.0])?;
    workpiece_boolean::write(&mut world.topo, &block, "b")?;
    let drawing = Drawing::of(&world, "bracket", None)?;
    let long = |name: &str, behind: bool| -> f64 {
        let view = drawing
            .views
            .iter()
            .find(|v| v.name == name)
            .expect("the view");
        let lines = view.lines.iter().filter(|l| l.2 == behind);
        lines.map(|(a, b, _)| a.distance(*b)).sum()
    };
    // (Each side of the outline is two edges, one behind the other.)
    assert!((long("FRONT", false) + long("FRONT", true) - 2.0 * 12.0).abs() < 1e-9);
    assert!(
        (long("FRONT", false) - 12.0).abs() < 1e-9,
        "{}",
        long("FRONT", false)
    );
    // A small block behind it, seen from the front: all of it hidden.
    let small = workpiece_boolean::block("s", Point3::new(0.5, 5.0, 1.0), axes, [1.0; 3])?;
    workpiece_boolean::write(&mut world.topo, &small, "s")?;
    let drawing = Drawing::of(&world, "bracket", None)?;
    let long = |name: &str, behind: bool| -> f64 {
        let view = drawing
            .views
            .iter()
            .find(|v| v.name == name)
            .expect("the view");
        let lines = view.lines.iter().filter(|l| l.2 == behind);
        lines.map(|(a, b, _)| a.distance(*b)).sum()
    };
    assert!(
        (long("FRONT", false) - 12.0).abs() < 1e-9,
        "{}",
        long("FRONT", false)
    );
    assert!(long("FRONT", true) > 12.0 + 7.9);
    // A square hole, 0.5 wide, down through the big block: open in the
    // section through the middle, where its two walls show, in view.
    let big = workpiece_boolean::read(&world.topo, world.topo.resolve("b").expect("the block"))?;
    let rod = workpiece_boolean::block("r", Point3::new(0.75, 1.25, -1.0), axes, [0.5, 0.5, 6.0])?;
    let drilled = workpiece_boolean::combine(workpiece_boolean::Op::Cut, &big, &rod)?.solid;
    let mut holed = World::new();
    workpiece_boolean::write(&mut holed.topo, &drilled, "b")?;
    let section = Drawing::of(&holed, "holed", None)?;
    // (Upright lines inside the outline: the hole's walls. From the
    // front they are hidden; in the section they are in view.)
    let walls = |name: &str, hidden: bool| -> f64 {
        let view = section
            .views
            .iter()
            .find(|v| v.name == name)
            .expect("the view");
        let inside = view.lines.iter().filter(|(a, b, behind)| {
            let across = a.x - view.corner.x;
            *behind == hidden && (a.x - b.x).abs() < 1e-9 && across > 0.1 && across < 1.9
        });
        inside.map(|(a, b, _)| a.distance(*b)).sum()
    };
    assert!(walls("FRONT", false) < 1e-9 && walls("FRONT", true) > 15.9);
    assert!(
        walls("SECTION", false) > 15.9,
        "{}",
        walls("SECTION", false)
    );
    // Cut where it is asked for instead — square to z, halfway up: seen
    // from above, as wide and deep as the block.
    let across = Drawing::of(&holed, "holed", Some((workpiece_core::math::Axis::Z, 0.5)))?;
    assert!(
        across
            .dxf(workpiece_core::Unit::Millimetre)
            .contains("square to z, 50% along")
    );
    let cut = across
        .views
        .iter()
        .find(|v| v.name == "SECTION")
        .expect("the section");
    assert_eq!((cut.size.x, cut.size.y), (2.0, 3.0));
    // A washer seen from above: its two diameters are written.
    let washer = workpiece_ops_standard::standard(
        "w",
        workpiece_ops_standard::StandardKind::Washer,
        "M10",
        0.0,
    )?;
    let mut round = World::new();
    workpiece_boolean::write(&mut round.topo, &washer, "w")?;
    let ring = Drawing::of(&round, "washer", None)?;
    let top = ring
        .views
        .iter()
        .find(|v| v.name == "TOP")
        .expect("the view from above");
    let mut said: Vec<&str> = top.notes.iter().map(|n| n.1.as_str()).collect();
    said.sort_unstable();
    assert_eq!(said, ["DIA 10.5", "DIA 20"]);
    // The sketches' dimensions are a table beside the title.
    let mut drawing = drawing;
    drawing.dimensions = vec![("s".into(), vec!["12 ±0.1".into(), "Ø6".into()])];
    assert!(
        drawing
            .dxf(workpiece_core::Unit::Millimetre)
            .contains("s: 12 +/-0.1, DIA 6")
    );
    // As files: a DXF with layers for what is hidden, a PDF of one page.
    let text = drawing.dxf(workpiece_core::Unit::Millimetre);
    assert!(text.contains("$INSUNITS\n70\n4\n") && text.ends_with("0\nEOF\n"));
    assert!(text.contains("FRONT_HIDDEN") && text.contains("FRONT 2 x 4 mm"));
    assert!(text.contains("TITLE") && text.contains("bracket") && text.contains("SECTION A-A"));
    let pdf = drawing.pdf(workpiece_core::Unit::Millimetre);
    assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
    if let Ok(to) = std::env::var("WORKPIECE_PDF") {
        std::fs::write(to, &pdf)?;
    }
    assert!(Drawing::of(&World::new(), "nothing", None).is_err());
    Ok(())
}

#[test]
fn a_3mf_file_written_reads_back_as_the_solid() -> anyhow::Result<()> {
    use workpiece_core::math::Point3;
    let mut world = workpiece_core::world::World::new();
    let axes = [Point3::X, Point3::Y, Point3::Z];
    let block = workpiece_boolean::block("b", Point3::ZERO, axes, [2.0, 3.0, 4.0])?;
    workpiece_boolean::write(&mut world.topo, &block, "b")?;
    let file =
        workpiece_rasterize::tessellate::three_mf(&world.topo, workpiece_core::Unit::Millimetre);
    let back = workpiece_ops_step::import_3mf(&file, "mesh")?;
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].faces.len(), 6);
    assert!((workpiece_boolean::measure(&back[0]).volume - 24.0).abs() < 1e-9);
    Ok(())
}

#[test]
fn a_plate_with_a_hole_is_cut_hole_first() -> anyhow::Result<()> {
    use workpiece_core::math::Point3;
    // A plate 6 x 4 x 1 with a square hole 1 wide: two outlines, the
    // hole's (4 around) before the plate's (20 around).
    let axes = [Point3::X, Point3::Y, Point3::Z];
    let plate = workpiece_boolean::block("p", Point3::ZERO, axes, [6.0, 4.0, 1.0])?;
    let hole = workpiece_boolean::block("h", Point3::new(1.0, 1.0, -1.0), axes, [1.0, 1.0, 3.0])?;
    let holed = workpiece_boolean::combine(workpiece_boolean::Op::Cut, &plate, &hole)?.solid;
    let mut world = workpiece_core::world::World::new();
    workpiece_boolean::write(&mut world.topo, &holed, "p")?;
    let code = crate::cam::cut_path(&world, workpiece_core::Unit::Millimetre, 800.0)?;
    assert!(code.contains("G21") && code.ends_with("M2\n"));
    // How long each outline is, in the order they are cut.
    let mut long = Vec::new();
    let mut at: Option<(f64, f64)> = None;
    for line in code.lines() {
        let xy = || -> Option<(f64, f64)> {
            let mut words = line.split_whitespace().skip(1);
            let x = words.next()?.strip_prefix('X')?.parse().ok()?;
            let y = words.next()?.strip_prefix('Y')?.parse().ok()?;
            Some((x, y))
        };
        if line.starts_with("G0 ") {
            long.push(0.0);
            at = xy();
        } else if line.starts_with("G1 ")
            && let (Some(from), Some(to), Some(last)) = (at, xy(), long.last_mut())
        {
            *last += libm::hypot(to.0 - from.0, to.1 - from.1);
            at = Some(to);
        }
    }
    assert_eq!(long.len(), 2);
    assert!(
        (long[0] - 4.0).abs() < 1e-3 && (long[1] - 20.0).abs() < 1e-3,
        "{long:?}"
    );
    assert_eq!(code.matches("M3").count(), 2);
    // Milled instead, in passes 0.4 deep: three times around each
    // outline, the tool kept to the waste side, down to the bottom.
    let milled = crate::cam::mill_path(&world, workpiece_core::Unit::Millimetre, 600.0, 0.5, 0.4)?;
    assert_eq!(milled.matches("G42 D1").count(), 6);
    assert_eq!(milled.matches("G40").count(), 6);
    assert!(milled.contains("G1 Z0.0000") && milled.ends_with("M5\nM2\n"));
    Ok(())
}

#[test]
fn a_joint_is_run_along_its_travel() -> anyhow::Result<()> {
    use crate::model::display::{Display, drivable};
    use std::sync::Arc;
    use workpiece_core::math::{Axis, Point3};
    use workpiece_core::world::{Connector, Instance, Joint, JointKind, Limits, World};
    // A lid hinged to a base, to turn half a radian either way: run
    // from one limit to the other, it turns by one radian.
    let mut world = World::new();
    for (name, fixed) in [("base", true), ("lid", false)] {
        world.instances.insert(
            name.into(),
            Instance {
                pose: workpiece_core::Pose::IDENTITY,
                world: Arc::new(World::new()),
                fixed,
                assembling: Default::default(),
            },
        );
    }
    let at = |name: &str| Connector {
        instance: Some(name.to_owned()),
        frame: workpiece_core::Pose::from_translation(Point3::new(1.0, 0.0, 0.0)),
    };
    world.joints.push(Joint {
        name: "hinge".into(),
        kind: JointKind::Revolute,
        a: at("base"),
        b: at("lid"),
        limits: Limits {
            angle: Some((-0.5, 0.5)),
            distance: None,
        },
    });
    let world = Arc::new(world);
    assert_eq!(drivable(&world), ["hinge"]);
    let lid_at = |along: f64| {
        let display = Display {
            motion: Some((0, along)),
            ..Display::default()
        };
        display.of(&world).instances["lid"].pose.axis(Axis::X)
    };
    let turned = libm::acos(lid_at(0.0).dot(lid_at(1.0)).clamp(-1.0, 1.0));
    assert!((turned - 1.0).abs() < 1e-6, "{turned}");
    Ok(())
}

#[test]
fn sheet_metal_has_a_tab_of_its_own() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    let tools = |m: &Model| -> Vec<String> {
        let ribbon = View::new(m).ribbon;
        ribbon
            .tools
            .iter()
            .map(|t| t.button.label.clone())
            .collect()
    };
    // Modeling has neither of them.
    let modeling = tools(&m);
    assert!(modeling.contains(&"Extrude".to_owned()), "{modeling:?}");
    assert!(!modeling.iter().any(|t| t == "Flange" || t == "Unfold"));
    // The tab, by its key, has both, and what a plate is made with.
    press_key(&mut m, workpiece_core::Hotkey::ctrl('3'))?;
    assert_eq!(m.tab, crate::Tab::SheetMetal);
    let sheet = tools(&m);
    for tool in ["Sketch", "Extrude", "Flange", "Unfold", "Hole"] {
        assert!(sheet.contains(&tool.to_owned()), "no {tool} in {sheet:?}");
    }
    // A flange is added from there, and edited with the dialog its
    // arguments give.
    click(&mut m, "Flange")?;
    assert_eq!(program(&m, "bolt"), ["flange1"]);
    assert_eq!(m.editing().last().map(String::as_str), Some("flange1"));
    Ok(())
}

#[test]
fn a_reference_that_lost_its_name_is_found_again_and_said() -> anyhow::Result<()> {
    use workpiece_ops_blend::{Fillet, FilletArgs};
    let round = |edge: &str| -> AnyOperation {
        Fillet {
            id: "round".into(),
            args: FilletArgs {
                edges: vec![Source::Topology(edge.to_owned()).into()],
                ..Default::default()
            },
        }
        .into()
    };
    let mut m = with_box()?;
    m.update(Message::AddOperation {
        part: "bolt".into(),
        op: round("box1/start/e11"),
    })?;
    m.update(Message::FinishEdit)?;
    assert_eq!(m.error(), None);
    assert_eq!(m.notice(), None);
    // Where the edge is was kept with the part.
    let kept = m.workspace.parts["bolt"]
        .cache
        .get("round@refs/box1/start/e11");
    let kept = kept.expect("where the edge is").to_vec();
    // The edge under a name that is no more, as after a change upstream.
    let part = m.workspace.part_mut("bolt")?;
    let last = part.program.len() - 1;
    part.program[last] = round("box1/gone");
    part.cache
        .replace("round@refs", [("box1/gone".to_owned(), kept)]);
    if let Ok(path) = std::env::var("WORKPIECE_DUMP_LOST") {
        std::fs::write(path, m.workspace.parts["bolt"].to_text()?)?;
    }
    m.update(Message::Open("bolt".into()))?;
    // It is found where it was: the step refers to it again, and the
    // user is told.
    assert_eq!(m.error(), None);
    let Some(fillet) = m.workspace.parts["bolt"].program[last].downcast_ref::<Fillet>() else {
        anyhow::bail!("expected the fillet");
    };
    assert_eq!(fillet.args.edges[0].name(), "box1/start/e11");
    let notice = m.notice().expect("a notice");
    assert!(
        notice.contains("box1/gone") && notice.contains("box1/start/e11"),
        "{notice}"
    );
    // It stays while it is read, and goes by itself after a while.
    m.poll();
    assert!(m.notice().is_some());
    assert!(m.told_for().is_some_and(|left| left.as_secs() < 30));
    m.told.as_mut().expect("what was told").1 = web_time::Instant::now();
    m.poll();
    assert_eq!((m.notice(), m.told_for()), (None, None));
    Ok(())
}

/// The candidate under the pointer that is a face, brought to the front.
fn face_under(m: &mut Model, at: Vec3) -> anyhow::Result<()> {
    hover(m, at)?;
    let topo = &m.viewport.shown.world.topo;
    let face = m
        .viewport
        .candidates
        .iter()
        .position(|c| {
            matches!(c, Candidate::Reference { source: Source::Topology(name), .. }
            if topo.resolve::<workpiece_core::world::topo::FaceId>(name).is_some())
        })
        .ok_or_else(|| {
            anyhow::anyhow!(
                "no face under the pointer: {:?} picking {:?}",
                m.viewport.candidates,
                m.picking().cloned()
            )
        })?;
    for _ in 0..face {
        m.update(Message::Pointer(Pointer::Cycle))?;
    }
    Ok(())
}

#[test]
fn tools_take_what_is_selected() -> anyhow::Result<()> {
    let mut m = with_box()?;
    face_under(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    // A shell opens with the face picked as where it is open.
    click(&mut m, "Shell")?;
    let shell = m.workspace.parts["bolt"]
        .program
        .last()
        .and_then(|op| op.downcast_ref::<workpiece_ops_faces::Shell>())
        .expect("a shell");
    assert_eq!(shell.args.faces.len(), 1);
    Ok(())
}

#[test]
fn a_plane_picked_for_a_sketch_gets_one_drawn_first() -> anyhow::Result<()> {
    let mut m = with_box()?;
    click(&mut m, "Extrude")?;
    assert_eq!(m.editing(), ["extrude1"]);
    assert!(m.picking().cloned().is_some(), "picking the sketch");
    // A face where the sketch is asked for: a sketch on it, before the
    // extrusion, and it is drawn first.
    face_under(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(
        program(&m, "bolt"),
        ["box1-sketch", "box1", "sketch1", "extrude1"]
    );
    assert_eq!(m.editing(), ["sketch1"]);
    let sketch_of = |m: &Model| {
        m.workspace.parts["bolt"]
            .operation("extrude1")
            .and_then(|op| op.downcast_ref::<workpiece_ops_sweep::Extrude>())
            .and_then(|e| e.args.sketch.as_ref().map(|s| s.name().to_owned()))
    };
    assert_eq!(sketch_of(&m).as_deref(), Some("sketch1"));
    // Done drawing: on with the extrusion.
    m.update(Message::FinishEdit)?;
    assert_eq!(m.editing(), ["extrude1"]);
    // Cancelling it now takes only it away: the sketch stays.
    m.update(Message::CancelEdit)?;
    assert!(m.editing().is_empty());
    assert_eq!(program(&m, "bolt"), ["box1-sketch", "box1", "sketch1"]);
    // Cancelling the sketch instead goes back to the extrusion as it
    // was, still asking.
    click(&mut m, "Extrude")?;
    face_under(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(m.editing(), ["sketch2"]);
    m.update(Message::CancelEdit)?;
    assert_eq!(m.editing(), ["extrude1"]);
    assert_eq!(
        program(&m, "bolt"),
        ["box1-sketch", "box1", "sketch1", "extrude1"]
    );
    Ok(())
}

#[test]
fn a_sketch_drawn_for_a_step_stays_though_a_second_one_is_cancelled() -> anyhow::Result<()> {
    let mut m = with_box()?;
    click(&mut m, "Extrude")?;
    let field = m.picking().cloned().expect("picking the sketch");
    face_under(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(m.editing(), ["sketch1"]);
    m.update(Message::FinishEdit)?;
    assert_eq!(m.editing(), ["extrude1"]);
    // Another sketch for the same field, begun and given up: the
    // extrusion's edit is as it was before that, the first sketch its.
    m.update(Message::Pick(Some(field)))?;
    face_under(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(m.editing(), ["sketch2"]);
    m.update(Message::CancelEdit)?;
    assert_eq!(m.editing(), ["extrude1"]);
    // Cancelling the extrusion still takes only it away.
    m.update(Message::CancelEdit)?;
    assert!(m.editing().is_empty());
    assert_eq!(program(&m, "bolt"), ["box1-sketch", "box1", "sketch1"]);
    Ok(())
}

#[test]
fn the_selection_filter_leaves_one_kind_to_point_at() -> anyhow::Result<()> {
    use workpiece_core::ReferenceKind;
    use workpiece_core::world::topo::{BodyId, EdgeId, FaceId};
    let mut m = with_box()?;
    let at = Vec3::new(0.2, 0.15, 0.5);
    let kinds = |m: &Model| -> (usize, usize, usize) {
        let topo = &m.viewport.shown.world.topo;
        let count = |is: &dyn Fn(&str) -> bool| {
            m.viewport
                .candidates
                .iter()
                .filter(|c| matches!(c, Candidate::Reference { source: Source::Topology(n), .. } if is(n)))
                .count()
        };
        (
            count(&|n| topo.resolve::<BodyId>(n).is_some()),
            count(&|n| topo.resolve::<FaceId>(n).is_some()),
            count(&|n| topo.resolve::<EdgeId>(n).is_some()),
        )
    };
    // All: the face under the pointer, no whole body.
    hover(&mut m, at)?;
    let (bodies, faces, _) = kinds(&m);
    assert!(faces > 0 && bodies == 0, "{:?}", m.viewport.candidates);
    // Bodies only: the box, nothing else; a click selects it.
    m.update(Message::SelectOnly(Some(ReferenceKind::Body)))?;
    hover(&mut m, at)?;
    assert_eq!(kinds(&m), (1, 0, 0), "{:?}", m.viewport.candidates);
    assert_eq!(m.viewport.candidates.len(), 1);
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(m.selection.len(), 1);
    // Faces only; and all again.
    m.update(Message::SelectOnly(Some(ReferenceKind::Face)))?;
    hover(&mut m, at)?;
    let (bodies, faces, edges) = kinds(&m);
    assert!(faces > 0 && bodies == 0 && edges == 0);
    assert_eq!(
        View::new(&m).viewport.select_only,
        Some(ReferenceKind::Face)
    );
    m.update(Message::SelectOnly(None))?;
    assert_eq!(View::new(&m).viewport.select_only, None);
    Ok(())
}

#[test]
fn a_body_clicked_in_the_contents_is_picked_and_its_opacity_can_be_set() -> anyhow::Result<()> {
    use workpiece_ops_appearance::{Appearance, AppearanceArgs};
    let mut m = with_box()?;
    let part = m.focused_part().expect("a part");
    m.update(Message::AddOperation {
        part: part.clone(),
        op: Appearance {
            id: "appearance1".into(),
            args: AppearanceArgs::default(),
        }
        .into(),
    })?;
    // Its field asks for bodies or faces: the body's name clicked in the
    // contents is taken, as the body clicked in the scene is.
    assert!(m.picking().is_some());
    let pick = View::new(&m)
        .overview
        .bodies
        .iter()
        .find(|b| b.name == "box1")
        .expect("the box")
        .pick
        .click();
    m.update(pick)?;
    let of = |m: &Model| {
        let op = m
            .workspace
            .part(&part)
            .unwrap()
            .operation("appearance1")
            .unwrap()
            .clone();
        op.downcast_ref::<Appearance>().unwrap().args.clone()
    };
    assert_eq!(of(&m).of, [workpiece_core::Reference::topology("box1")]);
    // While the field picks, what it holds shows selected in the scene.
    assert!(m.picking().is_some());
    assert_eq!(View::new(&m).viewport.selected.len(), 1);
    m.update(Message::Pick(None))?;
    assert!(View::new(&m).viewport.selected.is_empty());
    // How much of it shows is a field of the dialog.
    let dialog = View::new(&m).edit_dialog.expect("its dialog");
    let mut found = false;
    dialog.fields().visit(&mut |widget| {
        if let workpiece_core::Widget::NumericInput(field) = widget {
            found |= field.label.starts_with("Opacity");
        }
    });
    assert!(found, "no field for the opacity");
    Ok(())
}

#[test]
fn a_part_is_made_of_a_material_and_steps_give_faces_their_own() -> anyhow::Result<()> {
    use workpiece_core::world::Look;
    use workpiece_core::world::topo::FaceId;
    use workpiece_ops_appearance::{Appearance, AppearanceArgs};
    let mut m = with_box()?;
    // The materials are the library's; their panel shows when asked
    // for, whatever the tab.
    assert!(View::new(&m).materials.is_none());
    m.update(Message::ShowPanel(Some(crate::Panel::Materials)))?;
    let materials = View::new(&m).materials.expect("the materials");
    assert!(materials.library.iter().any(|x| x.name == "Oak"));
    m.update(Message::ShowPanel(None))?;
    // Of oak: all of it, and it weighs by oak's density (a cubic
    // millimetre at 750 kg/m³).
    assert!(m.density().is_none());
    m.update(Message::SetPartMaterial(Some("Oak".into())))?;
    let density = m.density().expect("a density");
    assert!((density - 750.0e-9).abs() < 1e-15, "{density}");
    let look = |m: &Model, face: &str| {
        let world = &m.viewport.shown.world;
        let face = world.topo.resolve::<FaceId>(face).expect("the face");
        world.face_look(face, Some("box1"))
    };
    assert_eq!(
        look(&m, &side("box1", "top")).material.as_deref(),
        Some("Oak")
    );
    // A step gives the top another material and a colour: it stands
    // among the part's steps, and the other faces stay as they are.
    let part = m.focused_part().expect("a part");
    m.update(Message::AddOperation {
        part,
        op: Appearance {
            id: "appearance1".into(),
            args: AppearanceArgs {
                of: vec![workpiece_core::Reference::topology(side("box1", "top"))],
                material: Some("Brass".into()),
                colour: Some([200, 0, 0]),
                opacity: None,
            },
        }
        .into(),
    })?;
    // Its dialog offers the library's materials, and a colour.
    let dialog = View::new(&m).edit_dialog.expect("its dialog");
    let mut choose = None;
    dialog.fields().visit(&mut |widget| {
        if let workpiece_core::Widget::Choice(choice) = widget
            && choice.label == "Material"
        {
            let copper = choice.options.iter().position(|o| o == "Copper");
            choose = copper.map(|i| (choice.on_change)(i));
        }
    });
    m.update(choose.expect("copper is offered"))?;
    m.update(Message::FinishEdit)?;
    assert_eq!(program(&m, "bolt"), ["box1-sketch", "box1", "appearance1"]);
    assert_eq!(
        look(&m, &side("box1", "top")).material.as_deref(),
        Some("Copper")
    );
    // (And back to brass, by the step's arguments.)
    let part = m.focused_part().expect("a part");
    m.update(Message::ReplaceOperation {
        part,
        op: Appearance {
            id: "appearance1".into(),
            args: AppearanceArgs {
                of: vec![workpiece_core::Reference::topology(side("box1", "top"))],
                material: Some("Brass".into()),
                colour: Some([200, 0, 0]),
                opacity: None,
            },
        }
        .into(),
    })?;
    let painted = Look {
        material: Some("Brass".into()),
        colour: Some([200, 0, 0]),
        ..Look::default()
    };
    assert_eq!(look(&m, &side("box1", "top")), painted);
    assert_eq!(
        look(&m, &side("box1", "bottom")).material.as_deref(),
        Some("Oak")
    );
    assert_eq!(look(&m, &side("box1", "bottom")).colour, None);
    // A material changed in the library is changed for the part; and
    // that can be undone.
    let mut library = m.workspace.library.materials.clone();
    for material in library.iter_mut().filter(|x| x.name == "Oak") {
        material.density = 800.0;
    }
    m.update(Message::SetLibrary { materials: library })?;
    assert!((m.density().expect("a density") - 800.0e-9).abs() < 1e-15);
    m.update(Message::Undo)?;
    assert!((m.density().expect("a density") - 750.0e-9).abs() < 1e-15);
    Ok(())
}

#[test]
fn a_picture_is_a_step_taken_from_where_the_view_is() -> anyhow::Result<()> {
    use workpiece_ops_appearance::{Render, Shot};
    let mut m = with_box()?;
    assert!(View::new(&m).picture.is_none());
    let part = m.focused_part().expect("a part");
    m.update(Message::AddOperation {
        part,
        op: Render {
            id: "render1".into(),
            args: Shot::default(),
        }
        .into(),
    })?;
    // While it is edited, the picture shows: what is traced is the
    // box, and no view is taken yet.
    let picture = View::new(&m).picture.expect("the picture");
    assert!(picture.scene.bounds().is_some());
    assert!(!picture.taken);
    // The view as it is becomes the picture's; turned, it is another.
    m.update(Message::TakeView)?;
    let picture = View::new(&m).picture.expect("the picture");
    assert!(picture.taken);
    assert_eq!(
        picture.shot.view.map(|v| v.distance),
        Some(m.viewport.camera.distance)
    );
    m.update(Message::Camera(CameraMove::LookFrom([1.0, 0.2, 0.4])))?;
    m.update(Message::Tick(1.0))?;
    assert!(!View::new(&m).picture.expect("the picture").taken);
    // Done, the model shows again; edited again, the view goes back
    // to where the picture was taken from.
    m.update(Message::FinishEdit)?;
    assert!(View::new(&m).picture.is_none());
    m.update(Message::Edit(vec!["render1".into()]))?;
    m.update(Message::Tick(1.0))?;
    assert!(View::new(&m).picture.expect("the picture").taken);
    Ok(())
}

#[test]
fn moving_things_on_a_sheet_builds_and_sees_nothing_again() -> anyhow::Result<()> {
    let mut m = with_box()?;
    new_drawing(&mut m, "ISO A3, three views")?;
    let shown = sheet_shown(&m).expect("the sheet");
    let kept_now = || workpiece_ops_drawing::lay::kept().len();
    let (applied, kept) = (m.engine.applied(), kept_now());
    // A view dragged across the sheet, step by step.
    for k in 1..=5 {
        let shown = sheet_shown(&m).expect("the sheet");
        let mut sheet = shown.sheet.clone();
        sheet.views[0].at[0] += 2.0 * f64::from(k);
        m.update(shown.set(sheet))?;
        assert!(sheet_shown(&m).is_some());
    }
    // Only the drawing's own step was applied again, never one before
    // it; and what its views see was kept, not worked out anew.
    assert!(
        m.engine.applied() - applied <= 5,
        "{}",
        m.engine.applied() - applied
    );
    assert_eq!(kept_now(), kept);
    drop(shown);
    Ok(())
}

#[test]
fn what_the_pointer_does_on_a_sheet_is_its_step_s_and_a_drag_is_one_change() -> anyhow::Result<()> {
    use workpiece_core::handles::{CanvasEvent, CanvasEventKind, CanvasView};
    use workpiece_ops_drawing::bench::Selected;
    let mut m = with_box()?;
    new_drawing(&mut m, "ISO A3, three views")?;
    let shown = sheet_shown(&m).expect("the sheet");
    let front = shown
        .laid
        .views
        .iter()
        .find(|v| v.id == "front")
        .expect("it");
    let (from, was) = (front.centre, shown.sheet.view("front").expect("it").at);
    let held = std::cell::Cell::new(false);
    let event = |kind, at| {
        Message::Board(CanvasEvent {
            kind,
            at,
            add: false,
            free: held.get(),
            view: CanvasView {
                pixel: 0.5,
                ..CanvasView::default()
            },
        })
    };
    // Hovering finds the view under the pointer; nothing of the part
    // changes.
    let depth = m.can_undo();
    m.update(event(CanvasEventKind::Hover, from))?;
    let board = View::new(&m).edit_dialog.expect("the dialog");
    let tip = board
        .board()
        .and_then(|b| b.tip.clone())
        .unwrap_or_default();
    assert!(!tip.is_empty(), "what is under the pointer is said");
    assert_eq!(m.can_undo(), depth);
    // Pressed and dragged, the view is selected and goes along, step
    // by step; let go, it stays. (With Shift held: as far as the pointer.)
    held.set(true);
    let by = workpiece_core::math::Point2::new(20.0, 10.0);
    m.update(event(CanvasEventKind::Press, from))?;
    for k in 1..=4 {
        m.update(event(
            CanvasEventKind::Drag,
            from + by * (f64::from(k) / 4.0),
        ))?;
    }
    m.update(event(CanvasEventKind::Release, from + by))?;
    let shown = sheet_shown(&m).expect("the sheet");
    assert_eq!(shown.state.selected, Some(Selected::View("front".into())));
    let now = shown.sheet.view("front").expect("it").at;
    assert!((now[0] - was[0] - 20.0).abs() < 1e-9 && (now[1] - was[1] - 10.0).abs() < 1e-9);
    // All of the drag is one change to undo.
    m.update(Message::Undo)?;
    let shown = sheet_shown(&m).expect("the sheet");
    assert_eq!(shown.sheet.view("front").expect("it").at, was);
    // Without, it comes to stand in line with another, or at whole
    // millimetres.
    held.set(false);
    m.update(event(CanvasEventKind::Press, from))?;
    m.update(event(CanvasEventKind::Drag, from + by))?;
    m.update(event(CanvasEventKind::Release, from + by))?;
    let shown = sheet_shown(&m).expect("the sheet");
    let now = shown.sheet.view("front").expect("it").at;
    for i in 0..2 {
        let mut others = shown.sheet.views.iter().filter(|v| v.id != "front");
        assert!(now[i] == now[i].round() || others.any(|v| v.at[i] == now[i]));
        assert!((now[i] - was[i] - by[i]).abs() <= 3.0, "{now:?}");
    }
    m.update(Message::Undo)?;
    let shown = sheet_shown(&m).expect("the sheet");
    assert_eq!(shown.sheet.view("front").expect("it").at, was);
    // What is missing shows where it would stand; a click on it puts
    // it on the sheet.
    let before = shown.sheet.lines.len() + shown.sheet.notes.len();
    m.update(shown.state(|state| state.show_missing = true))?;
    let shown = sheet_shown(&m).expect("the sheet");
    let missing = shown.laid.notes.iter().find(|n| n.preview.is_some());
    if let Some(note) = missing {
        let at = (note.rect[0] + note.rect[1]) / 2.0;
        m.update(event(CanvasEventKind::Click, at))?;
        let shown = sheet_shown(&m).expect("the sheet");
        assert_eq!(
            shown.sheet.lines.len() + shown.sheet.notes.len(),
            before + 1
        );
    }
    Ok(())
}

#[test]
fn sheet_templates_are_worked_on_where_a_drawing_is_and_are_the_workspace_s() -> anyhow::Result<()>
{
    use workpiece_core::handles::{CanvasEvent, CanvasEventKind, CanvasView};
    use workpiece_ops_drawing::bench::templates::{Picked, TemplatesState};
    use workpiece_ops_drawing::bench::templates_of;
    let mut m = with_box()?;
    click(&mut m, "Drawing")?;
    let shown = sheet_shown(&m).expect("the sheet");
    // The templates show in place of the sheet, on the same board.
    m.update(shown.state(|state| state.templates = Some(TemplatesState::default())))?;
    let dialog = View::new(&m).edit_dialog.expect("the dialog");
    let board = dialog.board().expect("the template's picture");
    assert_eq!(board.size, [420.0, 297.0]);
    let event = |kind, at: [f64; 2]| {
        Message::Board(CanvasEvent {
            kind,
            at: workpiece_core::math::Point2::from_array(at),
            add: false,
            free: false,
            view: CanvasView {
                pixel: 0.25,
                ..CanvasView::default()
            },
        })
    };
    // A view of the template dragged: the template is the workspace's,
    // kept by the kind of step that shares it, and the drag is one
    // change to undo.
    let was = templates_of(&m.workspace.shared).templates[0].views[0].at;
    m.update(event(CanvasEventKind::Press, was))?;
    for k in 1..=3 {
        let at = [was[0] + 10.0 * f64::from(k), was[1]];
        m.update(event(CanvasEventKind::Drag, at))?;
    }
    m.update(event(CanvasEventKind::Release, [was[0] + 30.0, was[1]]))?;
    let now = templates_of(&m.workspace.shared).templates[0].views[0].at;
    assert!((now[0] - was[0] - 30.0).abs() < 1e-9, "{now:?}");
    let picked = sheet_shown(&m)
        .and_then(|s| s.state.templates)
        .map(|t| t.picked);
    assert_eq!(picked, Some(Picked::View(0)));
    m.update(Message::Undo)?;
    assert_eq!(
        templates_of(&m.workspace.shared).templates[0].views[0].at,
        was
    );
    // A template added in the ribbon is one more, and shows.
    let before = templates_of(&m.workspace.shared).templates.len();
    let dialog = View::new(&m).edit_dialog.expect("the dialog");
    let mut tools = Vec::new();
    fn buttons<'a>(
        w: &'a Widget<Message>,
        out: &mut Vec<&'a workpiece_core::widgets::ToolButton<Message>>,
    ) {
        match w {
            Widget::ToolButton(t) => out.push(t),
            Widget::HBox(b) => b.children.iter().for_each(|c| buttons(c, out)),
            Widget::VBox(b) => b.children.iter().for_each(|c| buttons(c, out)),
            Widget::Group(g) => g.children.iter().for_each(|c| buttons(c, out)),
            _ => {}
        }
    }
    buttons(dialog.fields(), &mut tools);
    let new = tools.iter().find(|t| t.label == "New").expect("the tool");
    m.update(new.click().expect("its message"))?;
    assert_eq!(
        templates_of(&m.workspace.shared).templates.len(),
        before + 1
    );
    Ok(())
}

#[test]
fn a_drawing_shows_the_model_and_what_is_said_of_it() -> anyhow::Result<()> {
    use workpiece_notation::Tolerance;
    use workpiece_ops_annotate::{
        DatumFeature, DatumFeatureArgs, Dimension, DimensionArgs, DimensionKind,
        GeometricTolerance, GeometricToleranceArgs, Of,
    };
    use workpiece_ops_drawing::sheet::{Beside, SheetView, Style, ViewKind};
    let mut m = with_box()?;
    let face = |name: &str| Source::Topology(side("box1", name));
    let add = |m: &mut Model, op: AnyOperation| -> anyhow::Result<()> {
        m.update(Message::AddOperation {
            part: "bolt".into(),
            op,
        })?;
        m.update(Message::FinishEdit)
    };
    // Said of the box: how high it is, that its bottom is datum A, and
    // how flat its top is.
    add(
        &mut m,
        Dimension {
            id: "height".into(),
            args: DimensionArgs {
                kind: DimensionKind::Auto,
                of: vec![face("top").into(), face("bottom").into()],
                tolerance: Tolerance::Symmetric(0.1),
                ..Default::default()
            },
        }
        .into(),
    )?;
    add(
        &mut m,
        DatumFeature {
            id: "datum1".into(),
            args: DatumFeatureArgs {
                feature: Some(face("bottom").into()),
                letter: "A".into(),
                at: None,
            },
        }
        .into(),
    )?;
    add(
        &mut m,
        GeometricTolerance {
            id: "flat".into(),
            args: GeometricToleranceArgs {
                feature: Some(face("top").into()),
                characteristic: Of(workpiece_core::world::Characteristic::Parallelism),
                value: workpiece_core::Measure::new(0.05),
                diametral: false,
                datums: "A".into(),
                at: None,
            },
        }
        .into(),
    )?;
    // They show on the model where what is said of it is looked at —
    // the Annotate tab, not the others — and stand where they are
    // dragged to.
    m.update(Message::SetTab(crate::Tab::Modeling))?;
    assert!(View::new(&m).viewport.notes.is_empty());
    m.update(Message::SetTab(crate::Tab::Annotate))?;
    // (With what the extrusion says of how far it goes.)
    let notes = View::new(&m).viewport.notes;
    let names: Vec<&str> = notes.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["box1/distance", "datum1", "flat", "height"]);
    let height = notes.iter().find(|n| n.name == "height").expect("it");
    assert_eq!(height.text, "1 ±0,1");
    // (As a drawing has it: two extension lines and the dimension
    // line, an arrowhead at each end, the value along the line.)
    assert!(height.strokes.len() >= 3 && height.fills.len() == 2);
    assert_eq!(height.texts.len(), 1);
    assert_eq!(height.texts[0].text, "1 ±0,1");
    let to = [3.0, 0.5, 2.0];
    m.update(Message::MoveNote {
        name: "height".into(),
        at: to,
        settled: true,
    })?;
    let notes = View::new(&m).viewport.notes;
    let height = notes.iter().find(|n| n.name == "height").expect("it");
    assert_eq!(height.at, glam::Vec3::new(3.0, 0.5, 2.0));
    // (Kept as far from what it is about as it was put: it goes along.)
    let from = m.viewport.shown.world.annotations["height"].origin();
    let kept = m.workspace.parts["bolt"].note_places["height"];
    let kept = from + workpiece_core::math::Point3::from_array(kept);
    assert!(kept.distance(workpiece_core::math::Point3::from_array(to)) < 1e-9);
    // Where the part is cut open is the part's: two Section steps,
    // across it upright and level — what a sheet's section views show.
    for (id, axis) in [("section1", Axis::Y), ("section2", Axis::Z)] {
        add(
            &mut m,
            workpiece_ops_drawing::Section {
                id: id.into(),
                args: workpiece_ops_drawing::SectionArgs {
                    along: workpiece_ops_drawing::Along::Plane,
                    plane: Some(workpiece_core::Reference::frame_axis("origin", axis)),
                    offset: workpiece_core::Measure::new(0.5),
                    ..workpiece_ops_drawing::SectionArgs::default()
                },
            }
            .into(),
        )?;
    }
    // A drawing is a step: an A3 with the model from the front, from
    // the left and from above, framed and titled; all that is said of
    // the model is missing on it.
    assert!(sheet_shown(&m).is_none());
    // (It starts as an empty sheet, shown in place of the model on the
    // board of its own workbench; a sheet template chosen on it lays
    // it out, with its views.)
    click(&mut m, "Drawing")?;
    let dialog = View::new(&m).edit_dialog.expect("its dialog");
    assert_eq!(dialog.placement, workpiece_core::Placement::Workbench);
    assert!(dialog.board().is_some());
    assert!(sheet_shown(&m).expect("the sheet").sheet.views.is_empty());
    choose(&mut m, "Template", "ISO A3, three views")?;
    let shown = sheet_shown(&m).expect("the sheet");
    assert_eq!(shown.id, "drawing1");
    assert_eq!(shown.laid.size, [420.0, 297.0]);
    assert_eq!(shown.laid.views.len(), 3);
    assert!(shown.laid.problems.is_empty(), "{:?}", shown.laid.problems);
    let said = |laid: &workpiece_ops_drawing::lay::Laid, what: &str| {
        laid.texts.iter().any(|t| t.text == what)
    };
    assert!(said(&shown.laid, "Legal owner") && said(&shown.laid, "bolt"));
    assert_eq!(shown.laid.missing.len(), 4);
    assert!(shown.laid.notes.is_empty());
    // Asked for, what is missing shows as what it would be, in every
    // view that sees it true: the view from above sees the height end
    // on, the front view sees it true.
    m.update(shown.state(|state| state.show_missing = true))?;
    let shown = sheet_shown(&m).expect("the sheet");
    let previews = |laid: &workpiece_ops_drawing::lay::Laid, name: &str| -> Vec<String> {
        let of = laid
            .notes
            .iter()
            .filter(|n| n.preview.as_ref().is_some_and(|preview| preview.0 == name));
        of.map(|n| n.view.clone()).collect()
    };
    let height = previews(&shown.laid, "height");
    assert!(height.contains(&"front".to_owned()) && !height.contains(&"top".to_owned()));
    assert!(shown.laid.strokes.iter().any(|s| s.preview));
    // (In one view only, if one is asked for.)
    m.update(shown.state(|state| {
        state.show_missing = true;
        state.selected = Some(workpiece_ops_drawing::bench::Selected::View("left".into()));
    }))?;
    let shown = sheet_shown(&m).expect("the sheet");
    assert_eq!(previews(&shown.laid, "height"), ["left"]);
    m.update(shown.state(|state| {
        state.show_missing = false;
        state.selected = None;
    }))?;
    assert!(place_note(&mut m, "height", Some("top")).is_err());
    // Each put on the sheet, where it fits by itself: nothing is
    // missing, and they are drawn as a drawing says them.
    for note in ["height", "datum1", "flat", "box1/distance"] {
        place_note(&mut m, note, None)?;
    }
    let shown = sheet_shown(&m).expect("the sheet");
    assert!(shown.laid.missing.is_empty());
    // (The box's height and its extrusion's distance say the same span
    // in the same view: it is said once.)
    assert_eq!(shown.laid.notes.len(), 3);
    // (No line runs through the value of the dimension.)
    for note in shown.laid.notes.iter().filter(|n| n.index == 0) {
        let middle = (note.rect[0] + note.rect[1]) / 2.0;
        let through = shown.laid.strokes.iter().any(|s| {
            let d = s.b - s.a;
            let t = ((middle - s.a).dot(d) / d.length_squared().max(1e-12)).clamp(0.0, 1.0);
            (s.a + d * t).distance(middle) < 0.3
        });
        assert!(!through, "a line through the text of a note");
    }
    assert!(shown.laid.problems.is_empty(), "{:?}", shown.laid.problems);
    assert!(said(&shown.laid, "1 ±0,1") && said(&shown.laid, "A") && said(&shown.laid, "0,05"));
    // A detail of the front view, twice as large.
    let mut sheet = shown.sheet.clone();
    let lines = shown.laid.strokes.len();
    // (Something drawn on the sheet by hand: a line.)
    let mut hand = sheet.hand();
    let (a, b) = (
        hand.args
            .add_point(workpiece_core::math::Point2::new(20.0, 250.0)),
        hand.args
            .add_point(workpiece_core::math::Point2::new(60.0, 250.0)),
    );
    hand.args.add_line(a, b);
    sheet.drawn = Some(hand.args);
    sheet.views.push(SheetView {
        id: "detail1".into(),
        kind: ViewKind::Detail {
            of: "front".into(),
            centre: [0.4, 0.4],
            radius: 0.2,
            letter: "B".into(),
            letter_at: None,
        },
        at: [60.0, 60.0],
        scale: Some([2, 1]),
        style: Style::HiddenRemoved,
        bodies: Vec::new(),
        cut_only: false,
        half: None,
        section: None,
        caption_at: None,
    });
    sheet.views.push(SheetView {
        id: "back".into(),
        kind: ViewKind::Projected {
            of: "left".into(),
            beside: Beside::Right,
        },
        at: [380.0, 200.0],
        scale: None,
        style: Style::Shaded,
        bodies: Vec::new(),
        cut_only: false,
        half: None,
        section: None,
        caption_at: None,
    });
    m.update(shown.set(sheet))?;
    m.update(Message::EndEdit)?;
    // Sections through the front view, hatched where they cut: of the
    // part's sections (the sheet draws none of its own), their cutting
    // lines shown in that view.
    let shown = sheet_shown(&m).expect("the sheet");
    let sections: Vec<&String> = m.viewport.shown.before.sections.keys().collect();
    assert_eq!(sections, ["section1", "section2"]);
    let mut sheet = shown.sheet.clone();
    // (Clear of the title block, which a view may not stand on.)
    for (section, at) in [("section1", [330.0, 100.0]), ("section2", [170.0, 40.0])] {
        let id = sheet.fresh_view("section");
        let letter = sheet.fresh_letter();
        sheet.views.push(SheetView {
            id,
            kind: ViewKind::Section {
                of: Some("front".into()),
                section: section.into(),
                letter,
                turn: 0.0,
            },
            at,
            scale: None,
            style: Style::HiddenRemoved,
            bodies: Vec::new(),
            cut_only: false,
            half: None,
            section: None,
            caption_at: None,
        });
    }
    m.update(shown.set(sheet))?;
    m.update(Message::EndEdit)?;
    let shown = sheet_shown(&m).expect("the sheet");
    assert_eq!(shown.laid.cuts.len(), 2);
    // The model itself shows cut open so, if asked.
    let shown = sheet_shown(&m).expect("the sheet");
    assert_eq!(shown.laid.views.len(), 7);
    assert!(shown.laid.problems.is_empty(), "{:?}", shown.laid.problems);
    assert!(shown.laid.strokes.len() > lines);
    assert!(said(&shown.laid, "A–A") && said(&shown.laid, "B (2:1)") && said(&shown.laid, "C–C"));
    assert!(!shown.laid.fills.is_empty());
    let drawn = shown.laid.strokes.iter().any(|s| {
        s.pen == workpiece_ops_drawing::lay::Pen::Wide
            && s.a.distance(workpiece_core::math::Point2::new(20.0, 250.0)) < 1e-9
            && s.b.distance(workpiece_core::math::Point2::new(60.0, 250.0)) < 1e-9
    });
    assert!(drawn, "what is drawn by hand is on the sheet");
    // (The sketch that draws on it lies on the sheet, with its tools:
    // drawn on by hand, the board is the sketch's.)
    m.update(shown.state(|state| state.by_hand = true))?;
    let dialog = View::new(&m).edit_dialog.expect("its dialog");
    assert!(dialog.board().is_some());
    m.update(shown.state(|state| state.by_hand = false))?;
    // As other files: line for line.
    assert!(shown.laid.dxf().contains("\nLINE\n8\nVISIBLE\n"));
    assert!(shown.laid.svg().starts_with("<svg") && shown.laid.svg().contains("A–A"));
    // As a file: a PDF of the sheet's size.
    let pdf = shown.laid.pdf();
    assert!(pdf.starts_with(b"%PDF-1.4"));
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/MediaBox [0 0 1190.551 841.890]"), "the A3");
    // A view taken away takes what was made of it and stood in it.
    let without = shown.sheet.without_view("front");
    assert!(without.views.is_empty() && without.notes.is_empty());
    // And it is the part's: undone, the section views and the detail
    // are gone — the part's sections stay; the model shows again when
    // the sheet is closed.
    for _ in 0..2 {
        m.update(Message::Undo)?;
    }
    assert_eq!(sheet_shown(&m).expect("the sheet").laid.views.len(), 3);
    assert!(m.workspace.parts["bolt"].operation("section1").is_some());
    m.update(Message::FinishEdit)?;
    assert!(sheet_shown(&m).is_none());
    let part = &m.workspace.parts["bolt"];
    let step = part.operation("drawing1").expect("the step");
    assert_eq!(step.summary(), "A3, 50:1, 3 views");
    // Edited again, it shows again, with what stands on it.
    m.update(Message::Edit(vec!["drawing1".into()]))?;
    assert_eq!(sheet_shown(&m).expect("the sheet").laid.notes.len(), 3);
    Ok(())
}

/// How long a sheet of the part file `WORKPIECE_SHEET_OF` takes to lay out:
/// run by hand, `WORKPIECE_SHEET_OF=part.wpc cargo test --release -p
/// workpiece-ui a_sheet_is_timed -- --ignored --nocapture`.
#[test]
#[ignore = "run by hand, with a part file"]
fn a_sheet_is_timed() -> anyhow::Result<()> {
    let path = std::env::var("WORKPIECE_SHEET_OF")?;
    let part = Part::from_text(&std::fs::read_to_string(&path)?)?;
    let mut m = Model::new(Workspace::new(BTreeMap::from([("it".to_owned(), part)])));
    m.update(Message::Open("it".into()))?;
    let started = std::time::Instant::now();
    new_drawing(&mut m, "ISO A3, three views")?;
    let shown = sheet_shown(&m).expect("the sheet");
    eprintln!(
        "{:?}: {} lines, {} missing, problems {:?}",
        started.elapsed(),
        shown.laid.strokes.len(),
        shown.laid.missing.len(),
        shown.laid.problems
    );
    if let Ok(out) = std::env::var("WORKPIECE_SHEET_PDF") {
        // Everything that is missing, put where it fits by itself.
        m.update(shown.state(|state| state.show_missing = true))?;
        let shown = sheet_shown(&m).expect("the sheet");
        let mut names: Vec<String> = shown
            .laid
            .notes
            .iter()
            .filter_map(|n| n.preview.as_ref().map(|p| p.0.clone()))
            .collect();
        names.dedup();
        for note in names {
            let _ = place_note(&mut m, &note, None);
        }
        let shown = sheet_shown(&m).expect("the sheet");
        m.update(shown.state(|state| state.show_missing = false))?;
        let shown = sheet_shown(&m).expect("the sheet");
        std::fs::write(out, shown.laid.pdf())?;
    }
    Ok(())
}

/// The mesh being edited, and the state of its edit session.
fn mesh(m: &Model) -> (workpiece_ops_mesh::MeshArgs, workpiece_ops_mesh::MeshState) {
    let op = m.workspace.parts["bolt"]
        .program
        .last()
        .and_then(|op| op.downcast_ref::<workpiece_ops_mesh::Mesh>())
        .expect("a mesh");
    let state = m
        .edit
        .as_ref()
        .and_then(|e| e.state.as_ref())
        .and_then(|s| s.downcast_ref::<workpiece_ops_mesh::MeshState>())
        .cloned()
        .unwrap_or_default();
    (op.args.clone(), state)
}

#[test]
fn meshes_are_edited_by_their_faces_edges_and_points() -> anyhow::Result<()> {
    use workpiece_ops_mesh::Item;
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    click(&mut m, "SubD")?;
    assert_eq!(m.tab, crate::Tab::Modeling);
    assert_eq!(m.editing(), ["subd1"]);
    // A box to start from, which makes something round.
    let (args, state) = mesh(&m);
    assert_eq!((args.mesh.faces.len(), args.smooth), (6, true));
    assert!(state.picked.is_empty());
    assert!(m.viewport.shown.world.topo.lookup("subd1").is_some());
    // The face on top is picked by a click on it, and extruded.
    hover(&mut m, Vec3::new(0.2, 0.1, 1.0))?;
    assert!(matches!(mesh(&m).1.hover, Some(Item::Face(_))));
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    let (args, state) = mesh(&m);
    let [Item::Face(top)] = state.picked[..] else {
        anyhow::bail!("expected a face picked, not {:?}", state.picked);
    };
    assert!(args.mesh.normal(top).z > 0.9);
    press_key(&mut m, workpiece_core::Hotkey::key('E'))?;
    let (args, state) = mesh(&m);
    assert_eq!(args.mesh.faces.len(), 10);
    assert!(args.mesh.center(top).z > 1.5);
    assert!(state.last.is_some(), "its distance can still be typed");
    // Its gizmo moves it on: the arrow up, dragged (free of snapping:
    // Alt is held).
    m.update(Message::SuspendSnaps(true))?;
    let at = args.mesh.center(top).as_vec3();
    hover(&mut m, at + Vec3::Z * 0.2)?;
    assert!(matches!(
        m.viewport.hovered(),
        Some(Candidate::Handle { .. })
    ));
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, at + Vec3::Z * 0.7)?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let (moved, _) = mesh(&m);
    let up = moved.mesh.center(top).z - args.mesh.center(top).z;
    assert!((up - 0.5).abs() < 0.05, "{up}");
    m.update(Message::SuspendSnaps(false))?;
    // A frame dragged open beside the mesh and over it picks what is
    // inside.
    m.update(Message::Pointer(Pointer::Moved {
        position: [5.0, 5.0],
        size: SIZE,
    }))?;
    m.update(Message::Pointer(Pointer::Press))?;
    // (A drag starts once the pointer has moved.)
    m.update(Message::Pointer(Pointer::Moved {
        position: [9.0, 9.0],
        size: SIZE,
    }))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    m.update(Message::Pointer(Pointer::Moved {
        position: [SIZE[0] - 5.0, SIZE[1] - 5.0],
        size: SIZE,
    }))?;
    assert!(mesh(&m).1.band.is_some());
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let (args, state) = mesh(&m);
    // (All that show: the top is above the view.)
    let showing = (0..args.mesh.points.len())
        .filter(|&v| {
            let [x, y] = screen(&m, args.mesh.points[v].as_vec3());
            x > 9.0 && y > 9.0 && x < SIZE[0] - 5.0 && y < SIZE[1] - 5.0
        })
        .count();
    assert!(showing >= 8);
    assert_eq!(args.mesh.points_of(&state.picked).len(), showing);
    assert!(state.band.is_none());
    // One undo step for each: the move, the extrusion, the step.
    m.update(Message::Undo)?;
    m.update(Message::Undo)?;
    assert_eq!(mesh(&m).0.mesh.faces.len(), 6);
    m.update(Message::Redo)?;
    m.update(Message::FinishEdit)?;
    assert!(m.viewport.shown.world.topo.lookup("subd1").is_some());
    Ok(())
}

#[test]
fn a_click_on_a_mesh_picks_the_point_edge_or_face_there() -> anyhow::Result<()> {
    use workpiece_ops_mesh::Item;
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    click(&mut m, "Mesh")?;
    let rest = |m: &mut Model| -> anyhow::Result<()> {
        // (As the host does each frame on a canvas with no handle under
        // the pointer: it is where it was.)
        if !m.viewport.candidates.is_empty() {
            return Ok(());
        }
        let at = m.viewport.pointer.expect("a pointer");
        m.update(Message::Pointer(Pointer::Moved {
            position: at.position,
            size: at.size,
        }))
        .map(|_| ())
    };
    let cycle = |m: &mut Model| m.update(Message::Pointer(Pointer::Cycle)).map(|_| ());
    let pick = |m: &mut Model, add: bool| -> anyhow::Result<Vec<Item>> {
        m.update(Message::Pointer(Pointer::Press))?;
        m.update(Message::Pointer(Pointer::Click { add }))?;
        Ok(mesh(m).1.picked)
    };
    // At a corner its point, along an edge the edge, else the face; with
    // Ctrl, all three.
    // (Each away from the gizmo of the one before.)
    hover(&mut m, Vec3::new(1.0, 1.0, 1.0))?;
    assert!(matches!(pick(&mut m, false)?[..], [Item::Vertex(_)]));
    hover(&mut m, Vec3::new(0.3, 1.0, -1.0))?;
    assert!(matches!(pick(&mut m, false)?[..], [Item::Edge(..)]));
    hover(&mut m, Vec3::new(1.0, 1.0, 1.0))?;
    pick(&mut m, true)?;
    hover(&mut m, Vec3::new(-0.6, 0.5, 1.0))?;
    let picked = pick(&mut m, true)?;
    assert!(
        matches!(picked[..], [Item::Edge(..), Item::Vertex(_), Item::Face(_)]),
        "{picked:?}"
    );
    // The right button goes on to what is behind, which holds while the
    // pointer rests, and is what a click picks; then round to the first.
    hover(&mut m, Vec3::new(0.2, 0.3, 1.0))?;
    let Some(front) = mesh(&m).1.hover else {
        anyhow::bail!("nothing under the pointer");
    };
    cycle(&mut m)?;
    rest(&mut m)?;
    let back = mesh(&m).1.hover;
    assert!(matches!(back, Some(Item::Face(_))) && back != Some(front));
    assert_eq!(pick(&mut m, false)?, back.into_iter().collect::<Vec<_>>());
    cycle(&mut m)?;
    assert_eq!(mesh(&m).1.hover, Some(front));
    // Moved, it starts again at the first.
    cycle(&mut m)?;
    hover(&mut m, Vec3::new(0.25, 0.35, 1.0))?;
    assert_eq!(mesh(&m).1.hover, Some(front));
    // Over the gizmo of what is picked it goes on past the gizmo.
    pick(&mut m, false)?;
    hover(&mut m, Vec3::new(0.0, 0.0, 1.0))?;
    let grips = m.viewport.candidates.len();
    assert!(grips > 0, "the gizmo is under the pointer");
    for _ in 0..grips {
        cycle(&mut m)?;
        rest(&mut m)?;
        if m.viewport.candidates.is_empty() {
            break;
        }
    }
    assert!(m.viewport.candidates.is_empty());
    assert_eq!(mesh(&m).1.hover, Some(front));
    cycle(&mut m)?;
    rest(&mut m)?;
    let behind = mesh(&m).1.hover;
    assert_ne!(behind, Some(front));
    assert_eq!(pick(&mut m, false)?, behind.into_iter().collect::<Vec<_>>());
    Ok(())
}

#[test]
fn a_mesh_is_stretched_by_the_bars_of_its_gizmo_and_cut_by_a_loop() -> anyhow::Result<()> {
    use workpiece_core::handles::{GizmoKind, GizmoPart};
    use workpiece_ops_mesh::Item;
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    click(&mut m, "Mesh")?;
    assert!(!mesh(&m).0.smooth);
    hover(&mut m, Vec3::new(0.2, 0.1, 1.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    // The bar along x of the gizmo that scales, dragged twice as far out
    // (free of snapping).
    m.update(Message::SuspendSnaps(true))?;
    m.update(Message::SetGizmo(GizmoKind::Scale))?;
    let out = 45.0 * m.pixel(Point3::Z) as f32;
    hover(&mut m, Vec3::new(out, 0.0, 1.0))?;
    assert!(matches!(
        m.viewport.hovered(),
        Some(Candidate::Handle {
            part: Some(GizmoPart::Stretch(Axis::X)),
            ..
        })
    ));
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, Vec3::new(2.0 * out, 0.0, 1.0))?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let (args, state) = mesh(&m);
    let [Item::Face(top)] = state.picked[..] else {
        anyhow::bail!("expected the face still picked");
    };
    let wide = args.mesh.faces[top]
        .iter()
        .map(|&v| args.mesh.points[v].x.abs())
        .fold(0.0, f64::max);
    assert!((wide - 2.0).abs() < 0.05, "{wide}");
    // The loop cut tool: a click on an edge cuts around, across it.
    press_key(&mut m, workpiece_core::Hotkey::ctrl('R'))?;
    hover(&mut m, Vec3::new(0.3, 1.0, -1.0))?;
    assert!(matches!(mesh(&m).1.hover, Some(Item::Edge(..))));
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    let (args, state) = mesh(&m);
    assert_eq!(args.mesh.faces.len(), 10);
    assert_eq!(state.picked.len(), 4);
    assert!(matches!(state.picked[0], Item::Edge(..)));
    m.update(Message::FinishEdit)?;
    assert!(m.viewport.shown.world.topo.lookup("mesh1").is_some());
    Ok(())
}

#[test]
fn a_part_has_views_and_sections_of_its_own_and_shows_cut_open() -> anyhow::Result<()> {
    use crate::model::display::Display;
    use workpiece_ops_drawing::{Along, CameraView, CameraViewArgs, Looking, Section, SectionArgs};
    let mut m = with_box()?;
    let add = |m: &mut Model, op: AnyOperation| {
        m.update(Message::AddOperation {
            part: "bolt".into(),
            op,
        })
    };
    // A camera view from above: the part has it by name, and the
    // camera is sent to it.
    add(
        &mut m,
        CameraView {
            id: "above".into(),
            args: CameraViewArgs {
                looking: Looking::Side(workpiece_ops_drawing::sheet::Side::Top),
                ..CameraViewArgs::default()
            },
        }
        .into(),
    )?;
    m.update(Message::FinishEdit)?;
    assert_eq!(m.viewport.shown.world.views["above"].towards, Point3::Z);
    assert_eq!(View::new(&m).viewport.views, ["above"]);
    m.update(Message::LookFrom("above".into()))?;
    let to = m.viewport.transition.expect("on its way").to;
    assert!((to.rotation * glam::Vec3::Z).distance(glam::Vec3::Z) < 1e-6);
    // One that looks as the view does takes the view once it rests.
    add(
        &mut m,
        CameraView {
            id: "mine".into(),
            args: CameraViewArgs::default(),
        }
        .into(),
    )?;
    assert!(View::new(&m).viewport.takes_view);
    m.update(Message::TakeView)?;
    assert!(!View::new(&m).viewport.takes_view);
    m.update(Message::FinishEdit)?;
    let mine = m.viewport.shown.world.views["mine"];
    assert!(mine.towards.distance(Point3::Z) < 1e-6 && mine.at.is_some());
    // A section along a plane of the origin: the model shows cut open
    // by it — drawn otherwise than whole — and whole again.
    add(
        &mut m,
        Section {
            id: "half".into(),
            args: SectionArgs {
                along: Along::Plane,
                plane: Some(workpiece_core::Reference::frame_axis("origin", Axis::X)),
                offset: workpiece_core::Measure::new(0.5),
                ..SectionArgs::default()
            },
        }
        .into(),
    )?;
    m.update(Message::FinishEdit)?;
    assert_eq!(View::new(&m).viewport.sections, ["half"]);
    let whole = View::new(&m).viewport.scene;
    let cut = Display {
        cut: Some("half".into()),
        ..Display::default()
    };
    m.update(Message::SetDisplay(cut))?;
    let opened = View::new(&m).viewport.scene;
    assert!(!std::sync::Arc::ptr_eq(
        &whole.items[0].scene,
        &opened.items[0].scene
    ));
    m.update(Message::SetDisplay(Display::default()))?;
    let again = View::new(&m).viewport.scene;
    assert!(std::sync::Arc::ptr_eq(
        &whole.items[0].scene,
        &again.items[0].scene
    ));
    Ok(())
}

#[test]
fn parts_say_properties_and_title_blocks_read_them() -> anyhow::Result<()> {
    let mut m = with_box()?;
    // What parts say of themselves is of a kind: a day is a day.
    let set = |m: &mut Model, name: &str, value: &str| {
        m.update(Message::SetProperty {
            name: name.into(),
            value: value.into(),
        })
    };
    assert!(set(&mut m, "Date", "tomorrow").is_err());
    set(&mut m, "Date", "2026-11-22")?;
    set(&mut m, "Part number", "P-0042")?;
    m.update(Message::ShowPanel(Some(crate::Panel::Properties)))?;
    let shown = View::new(&m).properties.expect("the panel");
    assert_eq!(shown.said["Part number"], "P-0042");
    assert!(shown.problems.is_empty());
    // A drawing's title block says them, and what is by default; an
    // empty sheet has no views.
    click(&mut m, "Drawing")?;
    let shown = sheet_shown(&m).expect("the sheet");
    assert!(shown.laid.views.is_empty());
    let cell = |laid: &workpiece_ops_drawing::lay::Laid, label: &str| {
        let cell = laid.cells.iter().find(|c| c.label == label).expect("it");
        cell.value.clone()
    };
    assert_eq!(cell(&shown.laid, "Identification number"), "P-0042");
    assert_eq!(cell(&shown.laid, "Date of issue"), "2026-11-22");
    assert_eq!(cell(&shown.laid, "Rev."), "A");
    assert_eq!(cell(&shown.laid, "Title"), "bolt");
    // The properties parts have are the workspace's, as its sheet
    // templates are.
    let mut properties = m.workspace.schema.properties.clone();
    properties.retain(|p| p.name != "Revision");
    m.update(Message::SetSchema { properties })?;
    let shown = sheet_shown(&m).expect("the sheet");
    assert_eq!(cell(&shown.laid, "Rev."), "");
    // (What drawings share across the workspace is theirs to read and
    // to write: the workspace keeps it by their kind.)
    let mut templates = workpiece_ops_drawing::bench::templates_of(&m.workspace.shared);
    templates.templates[0].block.truncate(1);
    m.update(Message::SetShared {
        kind: "Drawing".into(),
        shared: serde_json::to_value(&templates)?,
    })?;
    m.update(Message::FinishEdit)?;
    new_drawing(&mut m, "ISO A3, three views")?;
    let shown = sheet_shown(&m).expect("the sheet");
    assert_eq!((shown.laid.cells.len(), shown.laid.views.len()), (1, 3));
    Ok(())
}

#[test]
fn parts_keep_building_beside_the_interface_and_a_build_can_be_stopped() -> anyhow::Result<()> {
    let mut m = assembly()?;
    m.engine = workpiece_part::Engine::threaded(2);
    m.background = true;
    // Another part opened builds where the first did.
    m.update(Message::Open("nut".into()))?;
    assert!(m.background && m.engine.pool().is_some());
    // A build that is stopped shows nothing new, and says so; the next
    // change builds again.
    m.update(Message::StopBuild)?;
    assert!(!m.is_building());
    m.update(Message::Open("bolt".into()))?;
    while m.poll() {
        std::thread::yield_now();
    }
    assert!(m.viewport.shown.error.is_none());
    assert!(!m.viewport.shown.world.instances.is_empty());
    Ok(())
}

#[test]
fn a_part_is_pictured_as_it_is_and_is_no_other_part_for_it() -> anyhow::Result<()> {
    let mut m = with_box()?;
    let path = m.active_part.clone().expect("a part");
    m.update(Message::Saved(path.clone()))?;
    assert!(m.workspace.part(&path)?.preview.is_none());
    m.take_preview(&path)?;
    // A picture of the box: of the part as it is, and no change of it.
    let part = m.workspace.part(&path)?;
    let taken = part.fresh_preview().expect("a preview").clone();
    assert!(!m.is_dirty(&path));
    let (width, height, rgba) = crate::preview::pixels(&taken).expect("a picture");
    assert_eq!(
        (width, height),
        (crate::preview::WIDTH, crate::preview::HEIGHT)
    );
    let corner = &rgba[..3];
    assert!(
        rgba.as_chunks::<4>().0.iter().any(|p| &p[..3] != corner),
        "the box shows"
    );
    // It comes back from the file, and is not taken again while the
    // part stays what it was.
    let read = workpiece_part::Part::from_text(&part.to_text()?)?;
    assert_eq!(read.fresh_preview().map(|p| p.png()), Some(taken.png()));
    m.take_preview(&path)?;
    assert_eq!(
        m.workspace.part(&path)?.preview.0.as_ref().map(|p| &p.of),
        Some(&taken.of)
    );
    // Another part, once a step is added: its preview is of what it was.
    add_box(&mut m)?;
    m.update(Message::FinishEdit)?;
    assert!(m.workspace.part(&path)?.fresh_preview().is_none());
    m.take_preview(&path)?;
    let again = m.workspace.part(&path)?.fresh_preview().expect("a new one");
    assert_ne!(again.of, taken.of);
    Ok(())
}

/// A sketch on the z = 0 plane with a dimension of every kind: distance,
/// horizontal and vertical, radius, diameter, diameter about an axis,
/// angle, and one that is driven.
fn all_dimensions(id: &str) -> AnyOperation {
    use workpiece_core::math::Point2;
    use workpiece_ops_sketch::{Kind, Shape, SketchAxis};
    let mut sketch = workpiece_ops_sketch::SketchArgs::new(id);
    let a = &mut sketch.args;
    a.plane = Some(workpiece_core::Reference::frame_axis("origin", Axis::Z));
    let (p0, p1, p2) = (
        a.add_point(Point2::new(0.0, 0.0)),
        a.add_point(Point2::new(4.0, 0.0)),
        a.add_point(Point2::new(4.0, 3.0)),
    );
    let (l0, l1) = (a.add(Shape::Line(p0, p1)), a.add(Shape::Line(p1, p2)));
    let centre = |a: &mut workpiece_ops_sketch::SketchArgs, x: f64, y: f64| {
        let c = a.add_point(Point2::new(x, y));
        a.add(Shape::Circle {
            center: c,
            radius: 1.5,
        })
    };
    let (c1, c2) = (centre(a, 8.0, 2.0), centre(a, 8.0, -3.0));
    a.dimension(Kind::Distance(p0, p1), 4.0, Point2::new(2.0, -1.5));
    a.dimension(
        Kind::DistanceAlong {
            a: p0,
            b: p2,
            axis: SketchAxis::U,
        },
        4.0,
        Point2::new(1.0, 4.5),
    );
    a.dimension(
        Kind::DistanceAlong {
            a: p0,
            b: p2,
            axis: SketchAxis::V,
        },
        3.0,
        Point2::new(-2.0, 1.5),
    );
    a.dimension(Kind::Size(c1), 1.5, Point2::new(9.6, 3.5));
    a.dimension_of(Kind::Size(c2), 3.0, Point2::new(9.8, -3.8), true);
    a.dimension_of(
        Kind::PointLine {
            point: p2,
            line: l0,
        },
        6.0,
        Point2::new(6.0, 0.5),
        true,
    );
    a.dimension(Kind::Angle(l0, l1), 90.0, Point2::new(5.5, 1.0));
    let driven = a.dimension(Kind::Distance(p0, p2), 5.0, Point2::new(1.0, 2.5));
    a.set_driven(driven, true);
    sketch.into()
}

/// A model of `all_dimensions`, on the Annotate tab, seen from `back`.
fn dimensioned_from(back: [f32; 3], perspective: bool) -> anyhow::Result<Model> {
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([(
        "bolt".into(),
        Part::new(vec![all_dimensions("sk")]),
    )]))));
    m.update(Message::Open("bolt".into()))?;
    m.update(Message::SetTab(crate::Tab::Annotate))?;
    m.viewport.size = SIZE;
    m.viewport.camera.distance = 60.0;
    m.viewport.camera.orthographic = !perspective;
    m.update(Message::Camera(CameraMove::LookFrom(back)))?;
    m.update(Message::Tick(10.0))?;
    Ok(m)
}

#[test]
fn sketch_dimensions_are_in_their_plane_and_bounded_from_every_camera() -> anyhow::Result<()> {
    // Square on, edge-on (along an axis, along the diagonal, with the
    // plane a hair off), exactly horizontal, from behind.
    let cameras = [
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [1.0, 0.3, 0.0],
        [1.0, 0.2, 1e-4],
        [0.0, 1.0, -1e-6],
        [1.0, 1.0, 1.0],
        [0.3, -1.0, -0.2],
    ];
    for perspective in [false, true] {
        for back in cameras {
            let m = dimensioned_from(back, perspective)?;
            let vp = m.viewport.camera.view_proj(SIZE[0] / SIZE[1]);
            // How far from the middle of the view the sketch reaches.
            let reach = [(-5.0, -5.0), (-5.0, 5.0), (5.0, -5.0), (5.0, 5.0)]
                .iter()
                .map(|&(x, y)| {
                    let c = vp.project_point3(Vec3::new(x, y, 0.0));
                    c.x.abs().max(c.y.abs())
                })
                .fold(0.05f32, f32::max);
            let notes = View::new(&m).viewport.notes;
            assert_eq!(notes.len(), 8, "{back:?}");
            for note in notes {
                let points: Vec<Vec3> = note
                    .strokes
                    .iter()
                    .flat_map(|(a, b)| [*a, *b])
                    .chain(note.fills.iter().flatten().copied())
                    .chain(note.texts.iter().flat_map(|t| [t.at, t.towards]))
                    .chain(note.grip)
                    .collect();
                assert!(!note.strokes.is_empty() || !note.texts.is_empty());
                for p in points {
                    let who = format!("{} from {back:?} (perspective {perspective})", note.name);
                    assert!(
                        p.is_finite() && p.z.abs() < 1e-4,
                        "{who} leaves the plane: {p:?}"
                    );
                    let c = vp.project_point3(p);
                    // (Some room for what is a few pixels long.)
                    assert!(
                        c.is_finite() && c.x.abs().max(c.y.abs()) < reach * 3.0 + 0.2,
                        "{who} reaches {c:?}, the sketch {reach}"
                    );
                }
                // (Dragged, it moves in its sketch.)
                assert!(note.movable);
            }
        }
    }
    Ok(())
}

#[test]
fn a_sketch_dimension_in_3d_is_the_sketchers_layout_set_in_the_plane() -> anyhow::Result<()> {
    use workpiece_core::handles::{CanvasShape, CanvasView, Tone};
    use workpiece_core::math::{Point2, Point3};
    let m = dimensioned_from([0.4, -1.0, 1.2], false)?;
    let world = &m.viewport.shown.world;
    let camera = m.viewport.camera;
    let notes = View::new(&m).viewport.notes;
    let mut diameters = 0;
    for (name, note) in &world.annotations {
        let of = note.sketch.as_ref().expect("a sketch's");
        let args = of
            .geometry
            .get::<workpiece_ops_sketch::SketchArgs>()
            .expect("its sketch");
        let c = &args.constraints[&of.constraint];
        let label = Point2::new(
            (note.at - of.origin).dot(of.x),
            (note.at - of.origin).dot(of.y),
        );
        let pixel = m.pixel(note.at);
        let view = CanvasView::through(
            of.x,
            of.y,
            camera.right().as_dvec3(),
            camera.up().as_dvec3(),
            pixel,
            label,
        );
        let wanted = workpiece_ops_sketch::layout::dimension(args, c, &view, Tone::Dimension);
        let place = |p: Point2| (of.origin + of.x * p.x + of.y * p.y).as_vec3();
        let strokes: Vec<(Vec3, Vec3)> = wanted
            .iter()
            .filter_map(|s| match s {
                CanvasShape::Polyline { points, .. } => Some(points),
                _ => None,
            })
            .flat_map(|p| p.windows(2).map(|w| (place(w[0]), place(w[1]))))
            .collect();
        let shown = notes.iter().find(|n| &n.name == name).expect("drawn");
        assert_eq!(shown.strokes, strokes, "{name}");
        assert_eq!(
            shown.fills.len(),
            wanted
                .iter()
                .filter(|s| matches!(s, CanvasShape::Arrowhead { .. }))
                .count(),
            "{name}"
        );
        assert_eq!(shown.texts.len(), 1, "{name}");
        // A diameter about an axis is the whole of it: the line across
        // and the two lines to it from what is measured.
        if matches!(c.kind, workpiece_ops_sketch::Kind::PointLine { .. })
            && c.dimension.as_ref().is_some_and(|d| d.diameter)
        {
            diameters += 1;
            assert_eq!(
                shown.strokes.len(),
                3,
                "{name}: two extension lines and the line across"
            );
            let _: Point3 = of.origin;
        }
    }
    assert_eq!(diameters, 1);
    Ok(())
}

#[test]
fn what_is_behind_the_camera_is_cut_and_what_is_edge_on_stays_flat() {
    use crate::view::{clip_polygon, project};
    let camera = crate::model::Camera {
        orthographic: false,
        distance: 10.0,
        ..Default::default()
    };
    let vp = camera.view_proj(1.5);
    let eye = camera.eye();
    let behind = eye + camera.back() * 5.0;
    let front = camera.target;
    // A line from in front to behind the eye ends where the near plane
    // is, finite; one wholly behind it is gone.
    let cut = clip_polygon(vp, &[front, behind]);
    assert_eq!(cut.len(), 2);
    assert!(
        cut.iter()
            .all(|p| p.is_finite() && p.abs().max_element() < 400.0),
        "{cut:?}"
    );
    assert!(clip_polygon(vp, &[behind, behind + camera.back()]).is_empty());
    assert!(project(vp, behind).is_none() && project(vp, front).is_some());
    // A triangle through the eye's plane is cut to a polygon.
    let tri = clip_polygon(vp, &[front, behind, front + camera.right() * 3.0]);
    assert!(
        tri.len() >= 3 && tri.iter().all(|p| p.is_finite()),
        "{tri:?}"
    );
    // A triangle seen edge-on has no area, and no point of it is lost
    // or thrown out.
    let edge = [Vec3::ZERO, camera.right() * 2.0, camera.right() * 1.0];
    let flat = clip_polygon(vp, &edge);
    assert_eq!(flat.len(), 3);
    assert!(flat.iter().all(|p| p.y.abs() < 1e-5));
}

#[test]
fn what_is_selected_in_a_sketch_shows_in_its_panel_and_its_keys_win() -> anyhow::Result<()> {
    let mut m = sketching()?;
    m.update(Message::Tick(1.0))?;
    // Nothing selected: no panel; X is what the tools draw next.
    let view = View::new(&m);
    assert!(
        view.edit_dialog
            .as_ref()
            .expect("a ribbon")
            .inspector()
            .is_none()
    );
    press_key(&mut m, workpiece_core::Hotkey::key('R'))?;
    click_at(&mut m, 0.5, 0.5)?;
    click_at(&mut m, 1.5, 1.0)?;
    // What is drawn is not selected: still no panel.
    let selection = |m: &Model| {
        m.edit
            .as_ref()
            .and_then(|e| e.state.as_ref())
            .and_then(|s| s.downcast_ref::<workpiece_ops_sketch::SketchState>())
            .map(|s| s.selection.clone())
            .unwrap_or_default()
    };
    assert!(selection(&m).is_empty());
    let inspector = |m: &Model| {
        View::new(m)
            .edit_dialog
            .and_then(|d| d.inspector().map(|_| ()))
            .is_some()
    };
    assert!(!inspector(&m));
    // A line of it selected: its panel, with a Construction mark whose
    // X switches the line, not the tools' mode.
    press_key(
        &mut m,
        workpiece_core::Hotkey::named(workpiece_core::Key::Escape),
    )?;
    click_at(&mut m, 1.0, 0.5)?;
    assert_eq!(selection(&m).len(), 1);
    let view = View::new(&m);
    let panel = view
        .edit_dialog
        .as_ref()
        .and_then(|d| d.inspector())
        .expect("a panel");
    let mut marks = Vec::new();
    panel.visit(&mut |w| {
        if let workpiece_core::Widget::Check(c) = w {
            marks.push(c.label.clone());
        }
    });
    assert!(marks.contains(&"Construction".to_owned()), "{marks:?}");
    press_key(&mut m, workpiece_core::Hotkey::key('X'))?;
    let drawn: Vec<bool> = sketch(&m)
        .entities
        .iter()
        .filter(|(e, _)| sketch(&m).is_line(**e) && !sketch(&m).is_axis(**e))
        .map(|(_, e)| e.construction)
        .collect();
    assert_eq!(drawn.iter().filter(|c| **c).count(), 1, "{drawn:?}");
    // D with something selected: the dimension tool, from nothing.
    assert_eq!(selection(&m).len(), 1);
    press_key(&mut m, workpiece_core::Hotkey::key('D'))?;
    assert!(selection(&m).is_empty());
    Ok(())
}

#[test]
fn a_sketch_dimension_dragged_on_the_annotate_tab_moves_in_its_sketch() -> anyhow::Result<()> {
    use workpiece_core::math::Point2;
    // The sketch's dimensions show on the Annotate tab, and are dragged
    // there as well: where their text stands is the sketch's own.
    let mut m = dimensioned_from([0.0, 0.0, 1.0], false)?;
    let notes = View::new(&m).viewport.notes;
    let first = notes
        .iter()
        .find(|n| n.name.starts_with("sk/"))
        .expect("one");
    assert!(first.movable);
    let name = first.name.clone();
    // (Dropped a little off the sketch's plane: it lands in it.)
    m.update(Message::MoveNote {
        name: name.clone(),
        at: [2.5, -2.25, 0.3],
        settled: true,
    })?;
    let part = &m.workspace.parts["bolt"];
    let sketch = part
        .operation("sk")
        .and_then(|op| op.downcast_ref::<workpiece_ops_sketch::Sketch>())
        .expect("the sketch");
    let labels: Vec<Point2> = sketch
        .args
        .constraints
        .values()
        .filter_map(|c| c.dimension.as_ref().map(|d| d.label))
        .collect();
    assert!(
        labels
            .iter()
            .any(|l| l.distance(Point2::new(2.5, -2.25)) < 1e-9),
        "{labels:?}"
    );
    assert!(!part.note_places.contains_key(&name));
    // The view shows it there: drawn by the sketch, rebuilt.
    let notes = View::new(&m).viewport.notes;
    let moved = notes.iter().find(|n| n.name == name).expect("it");
    assert!(
        moved.at.distance(glam::Vec3::new(2.5, -2.25, 0.0)) < 1e-4,
        "{}",
        moved.at
    );
    // Undone in one step.
    m.update(Message::Undo)?;
    let part = &m.workspace.parts["bolt"];
    let sketch = part
        .operation("sk")
        .and_then(|op| op.downcast_ref::<workpiece_ops_sketch::Sketch>())
        .expect("the sketch");
    assert!(
        sketch
            .args
            .constraints
            .values()
            .filter_map(|c| c.dimension.as_ref())
            .all(|d| d.label.distance(Point2::new(2.5, -2.25)) > 1e-9)
    );
    Ok(())
}

#[test]
fn a_sketch_dimension_being_dragged_builds_nothing_till_it_is_dropped() -> anyhow::Result<()> {
    // Where a sketch's dimension stands is its sketch's: moving it builds
    // the sketch and every step after it again. While it is dragged only
    // its text moves, as the pointer has it; dropped, the part is built
    // again, once (in the background, where builds run beside the
    // interface): a drag never waits for builds, nor queues them.
    let mut m = dimensioned_from([0.0, 0.0, 1.0], false)?;
    let name = View::new(&m)
        .viewport
        .notes
        .iter()
        .find(|n| n.name.starts_with("sk/"))
        .expect("one")
        .name
        .clone();
    let (workspace, applied) = (m.workspace.clone(), m.engine.applied());
    for k in 0..20 {
        let x = 1.0 + 0.1 * f64::from(k);
        m.update(Message::MoveNote {
            name: name.clone(),
            at: [x, -2.0, 0.0],
            settled: false,
        })?;
        // (Shown where the pointer has it, at once.)
        let notes = View::new(&m).viewport.notes;
        let moved = notes.iter().find(|n| n.name == name).expect("it");
        assert!(
            moved.at.distance(glam::Vec3::new(x as f32, -2.0, 0.0)) < 1e-4,
            "{}",
            moved.at
        );
    }
    assert_eq!(
        m.workspace, workspace,
        "nothing changes while it is dragged"
    );
    assert_eq!(
        m.engine.applied(),
        applied,
        "nothing is built while it is dragged"
    );
    assert!(!m.is_building());
    m.update(Message::MoveNote {
        name: name.clone(),
        at: [3.0, -2.0, 0.0],
        settled: true,
    })?;
    assert_ne!(m.workspace, workspace);
    let notes = View::new(&m).viewport.notes;
    let moved = notes.iter().find(|n| n.name == name).expect("it");
    assert!(moved.at.distance(glam::Vec3::new(3.0, -2.0, 0.0)) < 1e-4);
    // One undo step takes it back.
    m.update(Message::Undo)?;
    assert_eq!(m.workspace, workspace);
    Ok(())
}

#[test]
fn a_mode_that_brings_up_a_picker_picks_into_it_at_once() -> anyhow::Result<()> {
    let mut m = with_box()?;
    // A curve through points opens picking its points.
    click(&mut m, "Curve through points")?;
    let points = m.picking().cloned().clone().expect("picking the points");
    let field = |m: &Model, path: &[usize]| -> Option<String> {
        let view = View::new(m);
        match view.edit_dialog.as_ref()?.fields().at(path)? {
            Widget::ReferenceInput(input) => Some(input.label.clone()),
            Widget::ReferenceList(list) => Some(list.label.clone()),
            _ => None,
        }
    };
    let choose = |m: &mut Model, end: &str, option: usize| -> anyhow::Result<()> {
        let view = View::new(m);
        let mut message = None;
        view.edit_dialog
            .as_ref()
            .expect("the dialog")
            .fields()
            .visit(&mut |w| {
                if let Widget::Choice(c) = w
                    && c.label.starts_with(end)
                {
                    message = c.set(option);
                }
            });
        m.update(message.expect("the end's way"))
    };
    // Its start made tangent: picking goes to what it is tangent to.
    choose(&mut m, "Start", 1)?;
    let picking = m.picking().cloned().clone().expect("picking");
    assert_ne!(picking, points);
    assert_eq!(field(&m, &picking).as_deref(), Some("Edge or axis"));
    // Picked, the focus goes on as it does (back to nothing left to
    // pick, here: the points' box does not have to be filled first).
    select(&mut m, Vec3::new(0.5, 0.0, 0.5), false)?;
    let curve = m.workspace.parts["bolt"].program[2]
        .downcast_ref::<workpiece_ops_surface::CurveThrough>()
        .expect("the curve")
        .clone();
    assert!(curve.args.start.to.is_some(), "the edge picked");
    // The end made tangent too, with the start's picker filled: the
    // end's picker is the one picked into.
    choose(&mut m, "End", 1)?;
    let picking = m.picking().cloned().clone().expect("picking");
    assert_eq!(field(&m, &picking).as_deref(), Some("Edge or axis"));
    let start = View::new(&m);
    let mut inputs = Vec::new();
    start
        .edit_dialog
        .as_ref()
        .expect("dialog")
        .fields()
        .visit(&mut |w| {
            if let Widget::ReferenceInput(i) = w {
                inputs.push(i.value.is_some());
            }
        });
    assert_eq!(inputs, [true, false]);
    Ok(())
}

/// Drags the point of the mesh being edited at `from` (in the mode of
/// points) to where `to` shows; what it snapped to.
fn drag_point(
    m: &mut Model,
    from: Vec3,
    to: Vec3,
) -> anyhow::Result<Option<workpiece_core::handles::Snap>> {
    hover(m, from)?;
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(m, to)?;
    let snapped = m.viewport.snapped;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    Ok(snapped)
}

#[test]
fn a_dragged_point_snaps_to_points_middles_and_the_grid() -> anyhow::Result<()> {
    use workpiece_core::handles::{SnapKind, SnapKinds};
    let mut m = with_box()?;
    click(&mut m, "SubD")?;
    // The mesh's corner onto a corner of the box: there, exactly.
    let corner = Point3::new(1.0, -1.0, 1.0);
    let at = |m: &Model, p: Point3| {
        let (args, _) = mesh(m);
        args.mesh.points.iter().position(|q| q.distance(p) < 1e-9)
    };
    let v = at(&m, corner).expect("the corner");
    let target = Point3::new(0.5, -0.5, 0.5);
    let snapped = drag_point(&mut m, corner.as_vec3(), target.as_vec3())?;
    assert_eq!(snapped.map(|s| s.kind), Some(SnapKind::Point));
    assert!(mesh(&m).0.mesh.points[v].distance(target) < 1e-9);
    // On to the middle of an edge of the box.
    let middle = Point3::new(0.5, 0.0, 0.5);
    let snapped = drag_point(&mut m, target.as_vec3(), middle.as_vec3())?;
    assert_eq!(snapped.map(|s| s.kind), Some(SnapKind::Middle));
    assert!(mesh(&m).0.mesh.points[v].distance(middle) < 1e-9);
    // With the middles off, not to the middle: onto the edge there.
    let kinds = SnapKinds::default().with(SnapKind::Middle, false);
    m.update(Message::SetSnaps(kinds))?;
    let back = Point3::new(0.0, -0.5, 0.5);
    let snapped = drag_point(&mut m, middle.as_vec3(), back.as_vec3())?;
    assert_eq!(snapped.map(|s| s.kind), Some(SnapKind::Edge));
    // The gizmo's arrow, with only the grid on: the point goes up to a
    // whole step of z.
    let grid = SnapKinds {
        on: true,
        kinds: [false; 8],
    }
    .with(SnapKind::Grid, true);
    m.update(Message::SetSnaps(grid))?;
    let was = mesh(&m).0.mesh.points[v];
    hover(&mut m, was.as_vec3())?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(mesh(&m).1.picked, [workpiece_ops_mesh::Item::Vertex(v)]);
    let arrow = was.as_vec3() + Vec3::Z * 0.2;
    hover(&mut m, arrow)?;
    assert!(matches!(
        m.viewport.hovered(),
        Some(Candidate::Handle {
            part: Some(workpiece_core::handles::GizmoPart::Translate(Axis::Z)),
            ..
        })
    ));
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, arrow + Vec3::Z * 0.37)?;
    let snapped = m.viewport.snapped;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    assert_eq!(snapped.map(|s| s.kind), Some(SnapKind::Grid));
    let now = mesh(&m).0.mesh.points[v];
    let step = workpiece_core::handles::snap::grid_step(m.pixel(now) * crate::snap::DRAGGED_GRID);
    assert!((now.x - was.x).abs() < 1e-9 && (now.y - was.y).abs() < 1e-9);
    let steps = now.z / step;
    assert!(
        (steps - steps.round()).abs() < 1e-6,
        "{} in steps of {step}",
        now.z
    );
    assert!(now.z > was.z + 0.2);
    Ok(())
}

#[test]
fn a_subd_looks_like_one_surface_but_for_its_creases() -> anyhow::Result<()> {
    use workpiece_ops_faces::{Shell, ShellArgs};
    use workpiece_ops_mesh::{Item, Mesh, MeshArgs, ops};
    // How many edges show, of the part with a step or two.
    let shown = |crease: f64, hollow: bool| -> anyhow::Result<usize> {
        let mut m = model();
        m.update(Message::Open("bolt".into()))?;
        let mut subd: Mesh = MeshArgs::starting("subd1", 2.0, true);
        let mesh = &subd.args.mesh;
        let up = (0..mesh.faces.len()).max_by(|&f, &g| {
            let high = |f: usize| mesh.center(f).z;
            high(f).total_cmp(&high(g))
        });
        let down = (0..mesh.faces.len()).find(|&f| mesh.center(f).z < -0.9);
        let ring = mesh.faces[up.expect("a face")].clone();
        let edge = Item::Edge(ring[0].min(ring[1]), ring[0].max(ring[1]));
        subd.args.mesh = ops::crease_by(mesh, &[edge], crease);
        let mut steps: Vec<AnyOperation> = vec![subd.into()];
        if hollow {
            let open = format!("subd1/f{}", down.expect("a face"));
            let faces = vec![workpiece_core::Reference::topology(open)];
            let thickness = workpiece_core::Measure::new(0.02);
            let args = ShellArgs { faces, thickness };
            let id = "shell1".into();
            steps.push(Shell { id, args }.into());
        }
        for op in steps {
            let part = "bolt".into();
            m.update(Message::AddOperation { part, op })?;
        }
        assert!(m.error().is_none(), "{:?}", m.error());
        let world = &m.viewport.shown.world;
        let all = workpiece_core::world::visibility::Visibility::ALL;
        Ok(
            workpiece_core::world::visibility::shown_topology(world, &all)
                .edges
                .len(),
        )
    };
    // None of the seams; along a crease, what there is of it.
    assert_eq!(shown(0.0, false)?, 0);
    let soft = shown(0.5, false)?;
    assert!(soft > 0 && soft <= 4, "{soft}");
    // Hollowed — open at a face of the mesh, whatever it was cut into —
    // the rim shows besides, and the crease still.
    let (plain, creased) = (shown(0.0, true)?, shown(0.5, true)?);
    assert!(plain > 0 && creased >= plain + soft, "{plain}, {creased}");
    Ok(())
}

#[test]
fn what_is_picked_is_moved_turned_and_scaled_from_the_keyboard() -> anyhow::Result<()> {
    use crate::Transform;
    use workpiece_core::Hotkey;
    use workpiece_core::handles::GizmoKind;
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    click(&mut m, "Mesh")?;
    // (With nothing picked there is nothing to move.)
    press_key(&mut m, Hotkey::ctrl('A'))?;
    press_key(&mut m, Hotkey::ctrl('A'))?;
    assert!(View::new(&m).viewport.gizmo.is_none());
    hover(&mut m, Vec3::new(0.2, 0.1, 1.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    let (start, picked) = mesh(&m);
    let [workpiece_ops_mesh::Item::Face(top)] = picked.picked[..] else {
        anyhow::bail!("expected the top picked");
    };
    let key = |m: &mut Model, key: Transform| m.update(Message::Transform(key));
    let type_in = |m: &mut Model, text: &str| -> anyhow::Result<()> {
        text.chars()
            .try_for_each(|c| m.update(Message::Transform(Transform::Type(c))))
    };
    let middle = |m: &Model| mesh(m).0.mesh.center(top);
    // G, Z, a number, Enter: that far up, in one change.
    press_key(&mut m, Hotkey::key('G'))?;
    assert!(View::new(&m).viewport.transforming);
    key(&mut m, Transform::Along(Axis::Z))?;
    type_in(&mut m, "2.5")?;
    // (What it does shows in place of the gizmo.)
    let scene = m.handle_scene();
    assert!(scene.labels.iter().any(|l| l.text == "Z 2.5"));
    assert!(scene.picks().is_empty());
    key(&mut m, Transform::Confirm)?;
    assert!((middle(&m) - Point3::new(0.0, 0.0, 3.5)).length() < 1e-9);
    assert!(!View::new(&m).viewport.transforming);
    // Changed over to another axis, and another kind, it starts from
    // where it was; given up, all is as it was.
    let was = mesh(&m).0;
    press_key(&mut m, Hotkey::key('G'))?;
    type_in(&mut m, "-4")?;
    assert!((middle(&m).x + 4.0).abs() < 1e-9);
    key(&mut m, Transform::Across(Axis::X))?;
    assert!((middle(&m) - Point3::new(0.0, -4.0, 3.5)).length() < 1e-9);
    key(&mut m, Transform::Begin(GizmoKind::Rotate))?;
    assert!((middle(&m) - Point3::new(0.0, 0.0, 3.5)).length() < 1e-9);
    key(&mut m, Transform::Along(Axis::X))?;
    type_in(&mut m, "90")?;
    let normal = mesh(&m).0.mesh.normal(top);
    assert!((normal + Point3::Y).length() < 1e-9, "{normal}");
    key(&mut m, Transform::Cancel)?;
    assert_eq!(mesh(&m).0, was);
    // Scaled flat along x and back up, and the right button gives up too.
    press_key(&mut m, Hotkey::key('S'))?;
    key(&mut m, Transform::Along(Axis::X))?;
    let wide = |m: &Model| {
        let args = mesh(m).0;
        let xs = args.mesh.faces[top].iter().map(|&v| args.mesh.points[v]);
        xs.map(|p| (p.x.abs(), p.y.abs()))
            .fold((0.0_f64, 0.0_f64), |a, b| (a.0.max(b.0), a.1.max(b.1)))
    };
    type_in(&mut m, "0")?;
    assert_eq!(wide(&m), (0.0, 1.0));
    type_in(&mut m, ".-5")?;
    let (x, y) = wide(&m);
    assert!((x - 0.5).abs() < 1e-6 && (y - 1.0).abs() < 1e-9, "{x} {y}");
    m.update(Message::Pointer(Pointer::Cycle))?;
    assert_eq!(mesh(&m).0, was);
    // It follows the pointer with no button down; the click that keeps it
    // picks nothing.
    m.update(Message::SuspendSnaps(true))?;
    hover(&mut m, Vec3::new(0.5, 0.5, 3.5))?;
    press_key(&mut m, Hotkey::key('G'))?;
    key(&mut m, Transform::Along(Axis::Y))?;
    hover(&mut m, Vec3::new(0.5, 1.25, 3.5))?;
    assert!((middle(&m).y - 0.75).abs() < 0.01, "{}", middle(&m));
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(mesh(&m).1.picked, picked.picked);
    assert!((middle(&m).y - 0.75).abs() < 0.01);
    // Dragged by an arrow, Escape puts it back too, the button still down.
    let was = mesh(&m).0;
    let at = m.gizmo_pose().expect("a gizmo").translation().as_vec3();
    let up = |m: &Model, far: f32| at + Vec3::Z * far * m.pixel(at.as_dvec3()) as f32;
    let (near, far) = (up(&m, 60.0), up(&m, 120.0));
    hover(&mut m, near)?;
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, far)?;
    assert!(mesh(&m).0 != was && View::new(&m).viewport.transforming);
    key(&mut m, Transform::Cancel)?;
    assert_eq!(mesh(&m).0, was);
    hover(&mut m, near)?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    assert_eq!(mesh(&m).0, was);
    // Each that was kept is a change to undo.
    m.update(Message::Undo)?;
    m.update(Message::Undo)?;
    assert_eq!(mesh(&m).0, start);
    Ok(())
}

#[test]
fn a_gizmo_goes_with_the_pointer_and_stands_where_what_it_moved_is() -> anyhow::Result<()> {
    use workpiece_core::handles::{GizmoKind, GizmoPart};
    // (A box round the mesh: plenty to snap to, and snapping is on.)
    let mut m = with_box()?;
    click(&mut m, "SubD")?;
    let corner = Point3::new(1.0, -1.0, 1.0);
    hover(&mut m, corner.as_vec3())?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    let v = match mesh(&m).1.picked[..] {
        [workpiece_ops_mesh::Item::Vertex(v)] => v,
        _ => anyhow::bail!("expected a point picked"),
    };
    let place = |m: &Model| mesh(m).0.mesh.points[v];
    let to = |p: [f32; 2]| {
        Message::Pointer(Pointer::Moved {
            position: p,
            size: SIZE,
        })
    };
    // Dragged by the middle a few pixels at a time, it goes with the
    // pointer: snapping pulls it the last bit onto what it comes to, no
    // farther; and with Alt held it is under the pointer all along.
    let [x, y] = screen(&m, corner.as_vec3());
    m.update(to([x, y]))?;
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    let mut snapped = 0;
    for k in 1..=60 {
        m.update(Message::SuspendSnaps(k > 30))?;
        let wanted = [x - 3.0 * k as f32, y + 2.0 * k as f32];
        m.update(to(wanted))?;
        let now = screen(&m, place(&m).as_vec3());
        let off = (now[0] - wanted[0]).hypot(now[1] - wanted[1]);
        let most = if k > 30 { 0.5 } else { 11.0 };
        assert!(off < most, "{off} pixels off after {k}");
        snapped += usize::from(m.viewport.snapped.is_some());
    }
    assert_eq!(snapped, 30, "all along, but with Alt held");
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let stands = |m: &Model| m.gizmo_pose().expect("a gizmo");
    assert!((stands(&m).translation() - place(&m)).length() < 1e-9);
    // Undone, the gizmo is back with it.
    m.update(Message::Undo)?;
    assert!((place(&m) - corner).length() < 1e-9);
    assert!((stands(&m).translation() - corner).length() < 1e-9);
    // Turned (rolled by the middle), bit by bit; let go of, the gizmo
    // stands along the axes again.
    m.update(Message::SetGizmo(GizmoKind::Rotate))?;
    m.update(to([x, y]))?;
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    let mut was = 0.0;
    for k in 1..=30 {
        m.update(to([x + 3.0 * k as f32, y]))?;
        let angle = m.viewport.gizmo_drag().map_or(0.0, |d| d.angle);
        let step = (angle - was).to_degrees();
        assert!((1.0..4.0).contains(&step), "{step}° at {k}");
        was = angle;
    }
    assert!(matches!(
        m.viewport.dragging(),
        Some(Candidate::Handle {
            part: Some(GizmoPart::Roll),
            ..
        })
    ));
    m.update(Message::Pointer(Pointer::DragEnd))?;
    assert_eq!(stands(&m).rotation(), Pose::IDENTITY.rotation());
    Ok(())
}

#[test]
fn the_gizmo_scales_all_at_once_by_its_middle() -> anyhow::Result<()> {
    use workpiece_core::handles::{GizmoKind, GizmoPart};
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    click(&mut m, "SubD")?;
    hover(&mut m, Vec3::new(0.2, 0.1, 1.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    let (args, state) = mesh(&m);
    let [workpiece_ops_mesh::Item::Face(top)] = state.picked[..] else {
        anyhow::bail!("expected the top picked");
    };
    let middle = args.mesh.center(top);
    let reach = |a: &workpiece_ops_mesh::MeshArgs| {
        let p = a.mesh.faces[top][0];
        a.mesh.points[p].distance(middle)
    };
    // The middle: twice as large for each length of
    // the gizmo the pointer goes to the right.
    let [x, y] = screen(&m, middle.as_vec3());
    let at = |r: f32| Pointer::Moved {
        position: [x + r, y],
        size: SIZE,
    };
    m.update(Message::SetGizmo(GizmoKind::Scale))?;
    // (Free of the whole steps it goes by.)
    m.update(Message::SuspendSnaps(true))?;
    m.update(Message::Pointer(at(0.0)))?;
    assert!(matches!(
        m.viewport.hovered(),
        Some(Candidate::Handle {
            part: Some(GizmoPart::Scale),
            ..
        })
    ));
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    m.update(Message::Pointer(at(45.0)))?;
    let factor = m.viewport.gizmo_drag().map(|d| d.factors.x);
    m.update(Message::Pointer(Pointer::DragEnd))?;
    let wanted = f64::from(2.0_f32.sqrt());
    assert!(
        factor.is_some_and(|f| (f - wanted).abs() < 0.01),
        "{factor:?}"
    );
    let (scaled, state) = mesh(&m);
    let by = reach(&scaled) / reach(&args);
    assert!((by - wanted).abs() < 0.01, "{by}");
    // It can be typed on: the factor of all three axes.
    let last = state.last.expect("the scale, to type");
    assert!((last.by.x - wanted).abs() < 0.01 && (last.by.z - wanted).abs() < 0.01);
    Ok(())
}

#[test]
fn a_subd_line_is_a_curve_later_steps_take() -> anyhow::Result<()> {
    use workpiece_core::{Measure, Reference};
    use workpiece_ops_mesh::{Mesh, MeshArgs, Poly};
    use workpiece_ops_sweep::{Extrude, ExtrudeArgs};
    let mut b = workpiece_core::Standalone::new();
    // Four points, three lines: one smooth curve.
    let mut mesh = Poly::default();
    for p in [
        [0.0, 0.0, 0.0],
        [3.0, 0.0, 0.0],
        [3.0, 3.0, 0.0],
        [6.0, 3.0, 0.0],
    ] {
        mesh.points.push(Point3::from_array(p));
    }
    mesh.lines = [(0, 1), (1, 2), (2, 3)].into();
    Mesh {
        id: "subd1".into(),
        args: MeshArgs {
            mesh,
            smooth: true,
            ..MeshArgs::default()
        },
    }
    .apply(&mut b)?;
    // Swept up into a surface by a later step.
    Extrude {
        id: "wall".into(),
        args: ExtrudeArgs {
            curves: vec![Reference::topology("subd1/curves/e0")],
            direction: Some(Reference::frame_axis("origin", Axis::Z)),
            distance: Measure::new(2.0),
            surface: true,
            ..ExtrudeArgs::default()
        },
    }
    .apply(&mut b)?;
    let topo = &b.world.topo;
    let wall = topo.body_called("wall").expect("the swept surface");
    assert!(!topo.body_faces(wall).unwrap_or_default().is_empty());
    Ok(())
}

/// `hinged.wpc` with its arm held by a revolute mate of the step that
/// places it (as a standard part's screw is), not by a joint step;
/// `top.wpc` places it, free, and is open.
fn mated_in_a_sub_assembly() -> anyhow::Result<Model> {
    use workpiece_core::world::JointKind;
    use workpiece_ops_instances::Anchor;
    use workpiece_ops_instances::connector::Snap;
    let mut m = hinged()?;
    m.update(Message::RemoveOperation(vec!["hinge".into()]))?;
    let origin = |instance: Vec<String>| Anchor {
        instance,
        source: Source::Datum(workpiece_core::world::ORIGIN.into()),
        snap: Snap::Datum,
    };
    let part = m.workspace.part_mut("hinged.wpc")?;
    let Some(add) = part.program[1].downcast_mut::<AddPart>() else {
        anyhow::bail!("expected the arm's step");
    };
    add.args.hold = workpiece_ops_instances::Hold::joint(
        JointKind::Revolute,
        origin(vec!["base".into()]),
        origin(Vec::new()),
    );
    m.update(Message::Load {
        parts: BTreeMap::from([(
            "top.wpc".to_owned(),
            Part::new(vec![place("sub", "hinged.wpc"), frame("f", 0.0)]),
        )]),
        open: Some("top.wpc".into()),
    })?;
    m.update(Message::Tick(1.0))?;
    Ok(m)
}

/// Drags from `from` to `to` with the left button.
fn drag(m: &mut Model, from: Point3, to: Point3) -> anyhow::Result<()> {
    drag_with(m, from, to, false)
}

/// Drags from `from` to `to` with the left button, `outer` with Shift.
fn drag_with(m: &mut Model, from: Point3, to: Point3, outer: bool) -> anyhow::Result<()> {
    hover(m, from.as_vec3())?;
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer }))?;
    for step in 1..=10 {
        hover(m, from.lerp(to, f64::from(step) / 10.0).as_vec3())?;
    }
    m.update(Message::Pointer(Pointer::DragEnd))
}

#[test]
fn a_part_held_by_its_mate_in_a_sub_assembly_turns_where_it_is_dragged() -> anyhow::Result<()> {
    let mut m = mated_in_a_sub_assembly()?;
    let arm = |m: &Model| m.viewport.shown.world.instances["sub"].world.instances["arm"].pose;
    assert_eq!(arm(&m), Pose::IDENTITY);
    // Nothing edited: the arm turns about its mate, in the assembly that
    // places it, and shows so in the one that is open.
    drag(
        &mut m,
        Point3::new(2.7, 0.0, 0.3),
        Point3::new(0.0, 2.7, 0.3),
    )?;
    let turned = arm(&m).axis(Axis::X);
    assert!(turned.y > 0.5, "the arm did not turn: {turned}");
    assert!(arm(&m).translation().length() < 1e-6);
    // Where it went is kept by the part that places it, with its joint
    // made: built again, it stays there.
    m.update(Message::Open("hinged.wpc".into()))?;
    let there = m.viewport.shown.world.instances["arm"].pose.axis(Axis::X);
    assert!(there.abs_diff_eq(turned, 1e-6), "{there} {turned}");
    m.update(Message::Open("top.wpc".into()))?;
    assert!(arm(&m).axis(Axis::X).abs_diff_eq(turned, 1e-6));
    // While another step is edited, it drags as well.
    m.update(Message::Edit(vec!["f".into()]))?;
    assert_eq!(m.editing(), ["f"]);
    let from = turned * 2.7 + Point3::new(0.0, 0.0, 0.3);
    drag(&mut m, from, Point3::new(-2.7, 0.0, 0.3))?;
    let again = arm(&m).axis(Axis::X);
    assert!(again.dot(turned) < 0.99, "the arm did not turn on: {again}");
    assert_eq!(m.editing(), ["f"]);
    // It turns about itself (its middle stays): the user is told that
    // Shift moves what it is in, and with Shift that moves.
    let said = View::new(&m).viewport.notice.unwrap_or_default();
    assert!(said.contains("Shift"), "{said}");
    let from = again * 2.7 + Point3::new(0.0, 0.0, 0.3);
    drag_with(&mut m, from, from + Point3::new(0.0, 0.0, 1.0), true)?;
    let sub = m.viewport.shown.world.instances["sub"].pose;
    assert!(sub.translation().length() > 0.3, "{sub:?}");
    assert!(arm(&m).axis(Axis::X).abs_diff_eq(again, 1e-6));
    Ok(())
}

#[test]
fn a_part_its_mates_hold_drags_its_assembly_and_a_fixed_one_says_so() -> anyhow::Result<()> {
    use workpiece_core::world::JointKind;
    let mut m = mated_in_a_sub_assembly()?;
    // Fastened: the arm has nothing to move, so its sub-assembly moves
    // as a whole.
    let part = m.workspace.part_mut("hinged.wpc")?;
    if let Some(add) = part.program[1].downcast_mut::<AddPart>() {
        add.args.hold.mates[0].kind = JointKind::Fastened;
    }
    m.update(Message::Open("top.wpc".into()))?;
    let grab = Point3::new(2.7, 0.0, 0.3);
    drag(&mut m, grab, grab + Point3::new(0.0, 1.0, 0.0))?;
    let sub = m.viewport.shown.world.instances["sub"].pose;
    assert!(sub.translation().length() > 0.5, "{sub:?}");
    m.update(Message::Undo)?;
    // The sub-assembly fixed too: nothing moves, and the user is told why.
    let part = m.workspace.part_mut("top.wpc")?;
    if let Some(add) = part.program[0].downcast_mut::<AddPart>() {
        add.args.hold = workpiece_ops_instances::Hold::fixed();
    }
    m.update(Message::Open("top.wpc".into()))?;
    drag(&mut m, grab, grab + Point3::new(0.0, 1.0, 0.0))?;
    assert_eq!(m.viewport.shown.world.instances["sub"].pose, Pose::IDENTITY);
    let said = View::new(&m).viewport.notice.unwrap_or_default();
    assert!(said.contains("held by its mates"), "{said}");
    Ok(())
}

/// A section of an assembly keeps cutting while one of its parts is
/// edited: the part, and the assembly around it, drawn cut by the same
/// plane, seen from the part's own frame.
#[test]
fn an_assemblys_section_cuts_the_part_edited_in_it() -> anyhow::Result<()> {
    use workpiece_ops_drawing::{Along, Section, SectionArgs};
    let cube = |id: &str, long: f64| block(id, "origin", [long, 2.0, 2.0]);
    // A long bar, a plate placed 5 along x, and a section of the
    // assembly across x at 5.5: through both.
    let section: AnyOperation = Section {
        id: "across".into(),
        args: SectionArgs {
            along: Along::Plane,
            plane: Some(workpiece_core::Reference::frame_axis("origin", Axis::X)),
            offset: workpiece_core::Measure::new(5.5),
            ..SectionArgs::default()
        },
    }
    .into();
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([
        (
            "asm".into(),
            Part::new([cube("bar", 20.0), vec![place("plate1", "plate"), section]].concat())
                .placing("plate1", &along(5.0)),
        ),
        (
            "plate".into(),
            Part {
                program: cube("slab", 2.0),
                ..Default::default()
            },
        ),
    ]))));
    m.update(Message::Open("asm".into()))?;
    m.update(Message::SetDisplay(Display {
        cut: Some("across".into()),
        ..Display::default()
    }))?;
    let at_top = m.viewport.shown.cut.clone().expect("cut at the top");
    // Into the plate: the same cut, where it is in the plate's frame.
    m.update(Message::Focus(vec!["plate1".into()]))?;
    let shown = &m.viewport.shown;
    let inside = shown.cut.clone().expect("still cut, editing the plate");
    let back = inside.moved(shown.pose);
    assert!(
        back.origin.distance(at_top.origin) < 1e-9,
        "{back:?} {at_top:?}"
    );
    assert!(back.y.distance(at_top.y) < 1e-9);
    assert_eq!(m.display.cut.as_deref(), Some("across"), "the choice stays");
    // Drawn cut: the plate, and the assembly round it, reach less far
    // along x than whole.
    let reach = |d: &workpiece_rasterize::Drawing| {
        let xs = d.items.iter().flat_map(|item| {
            let pose = item.pose;
            item.scene
                .triangles
                .triangles
                .iter()
                .flat_map(move |t| t.positions.map(|p| pose.transform_point(p.as_dvec3()).x))
        });
        xs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
            (lo.min(x), hi.max(x))
        })
    };
    let (cut_scene, cut_ghosts) = (reach(&shown.scene), reach(&shown.ghosts));
    m.update(Message::SetDisplay(Display::default()))?;
    let shown = &m.viewport.shown;
    assert!(shown.cut.is_none());
    let (whole_scene, whole_ghosts) = (reach(&shown.scene), reach(&shown.ghosts));
    let span = |r: (f64, f64)| r.1 - r.0;
    assert!(
        span(cut_scene) < span(whole_scene) - 0.4,
        "{cut_scene:?} {whole_scene:?}"
    );
    assert!(
        span(cut_ghosts) < span(whole_ghosts) - 0.4,
        "{cut_ghosts:?} {whole_ghosts:?}"
    );
    Ok(())
}

#[test]
fn the_timeline_marks_what_the_selection_comes_from_and_its_hovered_step_shows()
-> anyhow::Result<()> {
    // `bolt` places `nut`, which is a box.
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([
        (
            "bolt".into(),
            Part::new(vec![frame("f", 0.0), place("nut1", "nut")]).placing("nut1", &along(5.0)),
        ),
        (
            "nut".into(),
            Part {
                program: block("box", "origin", [1.0; 3]),
                ..Default::default()
            },
        ),
    ]))));
    m.update(Message::Open("bolt".into()))?;
    m.selection = vec![Candidate::Reference {
        instance: vec!["nut1".into()],
        source: Source::Topology(side("box", "top")),
    }];
    // Collapsed: the step that places the nut.
    let lit = |m: &Model| {
        fn walk(steps: &[ProgramStep], out: &mut Vec<Vec<String>>) {
            for s in steps {
                if s.lit {
                    out.push(s.path.clone());
                }
                walk(s.children.as_deref().unwrap_or_default(), out);
            }
        }
        let mut out = Vec::new();
        walk(&View::new(m).timeline.steps, &mut out);
        out
    };
    assert_eq!(lit(&m), [vec!["nut1".to_owned()]]);
    // Expanded: the nut's step that made the face.
    m.update(Message::Toggle(vec!["nut1".into()]))?;
    assert_eq!(lit(&m), [vec!["nut1".to_owned(), "box".to_owned()]]);

    // Pointing at the step that places the nut shows its body; at the
    // frame, nothing of the parts; at the nut's own box (focused in it),
    // the box.
    m.update(Message::HoverStep(Some(vec!["nut1".into()])))?;
    let shown = m.made_by_hovered_step();
    assert!(!shown.is_empty());
    assert!(
        shown
            .iter()
            .all(|(instance, _)| instance == &["nut1".to_owned()])
    );
    m.update(Message::HoverStep(Some(vec!["f".into()])))?;
    assert!(m.made_by_hovered_step().is_empty());
    m.update(Message::Focus(vec!["nut1".into()]))?;
    m.update(Message::HoverStep(Some(vec!["nut1".into(), "box".into()])))?;
    let shown = m.made_by_hovered_step();
    assert!(!shown.is_empty());
    assert!(
        shown
            .iter()
            .all(|(instance, s)| instance.is_empty() && s.made_by("box"))
    );
    m.update(Message::HoverStep(None))?;
    assert!(m.made_by_hovered_step().is_empty());
    Ok(())
}

/// Measuring: a click adds to what is measured (the last two kept), and
/// the view says what they measure.
#[test]
fn measuring_says_what_the_picked_things_measure() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    m.update(Message::Camera(CameraMove::LookFrom([0.3, -0.2, 1.0])))?;
    m.update(Message::Tick(1.0))?;
    add_box(&mut m)?;
    m.update(Message::FinishEdit)?;
    let on = Display {
        measure: true,
        ..m.display.clone()
    };
    m.update(Message::SetDisplay(on))?;
    let said = |m: &Model| View::new(m).viewport.measured.clone();
    assert!(matches!(said(&m), Some(Err(_))), "nothing picked yet");
    let face = |which: &str| Candidate::Reference {
        instance: Vec::new(),
        source: Source::Topology(side("box1", which)),
    };
    hover(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    assert_eq!(m.viewport.hovered(), Some(&face("top")));
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    // (The bottom, as a second click would add it.)
    m.selection.push(face("bottom"));
    let text = said(&m).expect("measuring").expect("a distance");
    assert!(text.starts_with("Distance "), "{text}");
    // A third click drops the first.
    hover(&mut m, Vec3::new(0.2, 0.15, 0.5))?;
    m.selection.retain(|c| *c != face("top"));
    m.selection.insert(0, face("left"));
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(m.selection, [face("bottom"), face("top")]);
    // Off, nothing is measured.
    let off = Display {
        measure: false,
        ..m.display.clone()
    };
    m.update(Message::SetDisplay(off))?;
    assert_eq!(said(&m), None);
    Ok(())
}

/// Scrubbed back with a section shown, the ghost of what the later steps add is cut by the same
/// plane as what shows.
#[test]
fn the_ghost_of_later_steps_is_cut_open_too() -> anyhow::Result<()> {
    use workpiece_ops_drawing::{Along, Section, SectionArgs};
    let section: AnyOperation = Section {
        id: "across".into(),
        args: SectionArgs {
            along: Along::Plane,
            plane: Some(workpiece_core::Reference::frame_axis("origin", Axis::X)),
            offset: workpiece_core::Measure::new(0.0),
            ..SectionArgs::default()
        },
    }
    .into();
    // A small block, then a long bar the scrubber leaves for later.
    let program = [
        block("small", "origin", [2.0, 2.0, 2.0]),
        block("long", "origin", [20.0, 2.0, 2.0]),
        vec![section],
    ]
    .concat();
    let small_steps = block("small", "origin", [2.0, 2.0, 2.0]).len();
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([(
        "p".into(),
        Part::new(program),
    )]))));
    m.update(Message::Open("p".into()))?;
    m.update(Message::Scrub(Some(small_steps)))?;
    let reach = |d: &workpiece_rasterize::Drawing| {
        let xs = d.items.iter().flat_map(|item| {
            let pose = item.pose;
            item.scene
                .triangles
                .triangles
                .iter()
                .flat_map(move |t| t.positions.map(|p| pose.transform_point(p.as_dvec3()).x))
        });
        xs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| {
            (lo.min(x), hi.max(x))
        })
    };
    let whole = reach(&m.viewport.shown.ghosts);
    assert!(whole.1 - whole.0 > 15.0, "the bar's ghost: {whole:?}");
    m.update(Message::SetDisplay(Display {
        cut: Some("across".into()),
        ..Display::default()
    }))?;
    let cut = reach(&m.viewport.shown.ghosts);
    assert!(
        cut.1 - cut.0 < whole.1 - whole.0 - 5.0,
        "cut {cut:?}, whole {whole:?}"
    );
    Ok(())
}

#[test]
fn a_curve_from_two_views_picks_its_second_view_after_its_first() -> anyhow::Result<()> {
    let mut m = with_box()?;
    click(&mut m, "Curve from two views")?;
    let label = |m: &Model| -> Option<String> {
        let path = m.picking()?.clone();
        let view = View::new(m);
        match view.edit_dialog.as_ref()?.fields().at(&path)? {
            Widget::ReferenceList(list) => Some(list.label.clone()),
            _ => None,
        }
    };
    assert_eq!(label(&m).as_deref(), Some("First view"));
    // An edge of the box picked: the second view is picked next.
    select(&mut m, Vec3::new(0.5, 0.0, 0.5), false)?;
    let views = |m: &Model| {
        m.workspace.parts["bolt"]
            .program
            .last()
            .and_then(|op| op.downcast_ref::<workpiece_ops_surface::CurveFromViews>())
            .expect("the curve")
            .args
            .clone()
    };
    assert_eq!(views(&m).first.len(), 1, "{:?}", m.error());
    assert_eq!(label(&m).as_deref(), Some("Second view"));
    Ok(())
}

#[test]
fn sections_go_after_the_row_selected_and_first_with_the_box_selected() -> anyhow::Result<()> {
    let mut m = with_box()?;
    click(&mut m, "Loft")?;
    let field = m.picking().cloned().expect("picking the sections");
    let sections = |m: &Model| -> Vec<String> {
        m.workspace.parts["bolt"]
            .program
            .last()
            .and_then(|op| op.downcast_ref::<workpiece_ops_sweep::Loft>())
            .expect("the loft")
            .args
            .sections
            .iter()
            .map(|s| s.of.name().to_owned())
            .collect()
    };
    // Three of the box's top edges, picked one after the other: in that
    // order, each after the one before (the row just put in selected).
    let edges = [
        Vec3::new(0.5, 0.0, 0.5),
        Vec3::new(-0.5, 0.0, 0.5),
        Vec3::new(0.0, 0.5, 0.5),
    ];
    select(&mut m, edges[0], false)?;
    assert_eq!(m.picking_row(), Some(0));
    select(&mut m, edges[1], false)?;
    assert_eq!(m.picking_row(), Some(1));
    let two = sections(&m);
    assert_eq!(two.len(), 2, "{two:?}");
    // The box whole selected: the next goes first.
    m.update(Message::PickRow(field.clone(), None))?;
    select(&mut m, edges[2], false)?;
    let three = sections(&m);
    assert_eq!(three.len(), 3, "{three:?}");
    assert_eq!(three[1..], two[..]);
    assert_eq!(m.picking_row(), Some(0));
    // The first row selected, Shift held: into it.
    select(&mut m, edges[1], false)?;
    assert_eq!(sections(&m).len(), 2, "picked again, it comes out");
    m.update(Message::PickRow(field, Some(1)))?;
    select(&mut m, edges[1], true)?;
    let sweep = m.workspace.parts["bolt"]
        .program
        .last()
        .and_then(|op| op.downcast_ref::<workpiece_ops_sweep::Loft>())
        .expect("the loft")
        .args
        .clone();
    assert_eq!(sweep.sections.len(), 2);
    assert_eq!(sweep.sections[1].also.len(), 1, "{:?}", sweep.sections);
    Ok(())
}

#[test]
fn a_flat_pattern_is_hidden_once_a_step_comes_after_it() -> anyhow::Result<()> {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/sheet_metal_cover/sheet_metal_cover.wpc"
    );
    let part = Part::from_text(&std::fs::read_to_string(file)?)?;
    let after = part.program.iter().position(|op| op.id() == "flat");
    let mut m = Model::default();
    m.update(Message::Load {
        parts: BTreeMap::from([("cover.wpc".into(), part)]),
        open: Some("cover.wpc".into()),
    })?;
    let hidden = |m: &Model| m.hidden("cover.wpc", "flat", &m.used_datums("cover.wpc"));
    assert_eq!(hidden(&m), (true, true));
    // Its row in the tree shows it.
    m.user_shown.insert(("cover.wpc".into(), "flat".into()));
    assert_eq!(hidden(&m), (false, false));
    m.user_shown.clear();
    // Gone back to where it was just made, it shows.
    m.scrub = after.map(|i| i + 1);
    assert_eq!(hidden(&m), (false, false));
    Ok(())
}

#[test]
fn while_a_step_is_edited_those_after_it_wait() -> anyhow::Result<()> {
    let mut m = model();
    m.update(Message::Open("bolt".into()))?;
    for (id, x) in [("f", 0.0), ("g", 1.0), ("h", 2.0)] {
        let op = frame(id, x);
        let part = "bolt".into();
        m.update(Message::AddOperation { part, op })?;
        m.update(Message::FinishEdit)?;
    }
    let whole = |m: &Model| {
        let (_, world) = m.viewport.shown.whole_part.clone().expect("the part");
        world.expect("built")
    };
    let was = whole(&m);
    assert!(was.datums.contains_key("h"));
    m.update(Message::Edit(vec!["f".into()]))?;
    // The step edited is built, the part whole is what it was: there as
    // ghosts.
    let part = "bolt".into();
    let op = frame("f", 7.0);
    m.update(Message::ReplaceOperation { part, op })?;
    let at = |world: &workpiece_core::World| match &world.datums["f"] {
        workpiece_core::world::Datum::Frame(frame) => frame.origin().x,
        _ => f64::NAN,
    };
    assert!((at(&m.viewport.shown.world) - 7.0).abs() < 1e-12);
    assert!(!m.viewport.shown.world.datums.contains_key("g"));
    assert!(std::sync::Arc::ptr_eq(&whole(&m), &was));
    assert!(!m.viewport.shown.ghosts.is_empty());
    // Done, all of it is.
    m.update(Message::FinishEdit)?;
    assert!((at(&whole(&m)) - 7.0).abs() < 1e-12);
    assert!(m.viewport.shown.world.datums.contains_key("h"));
    Ok(())
}

/// Two plates placed one on the other in `asm.wpc`, which is open, with a
/// sketch `drill-sketch` of a round hole beside their middle.
fn plates() -> anyhow::Result<Model> {
    let plate = |size| Part::new(block("body", "origin", size));
    let fixed = |id: &str, part: &str| -> AnyOperation {
        let mut op = place(id, part);
        if let Some(add) = op.downcast_mut::<AddPart>() {
            add.args.hold.fixed = true;
        }
        op
    };
    let origin = workpiece_core::Reference::frame_axis("origin", Axis::Z);
    let sketch =
        workpiece_ops_testing::sketch_step("drill-sketch", origin, None, &[([0.5, 0.0], 0.25)]);
    let steps = vec![
        fixed("base", "base.wpc"),
        fixed("cover", "cover.wpc"),
        sketch.into(),
    ];
    let up = Pose::from_translation(Point3::new(0.0, 0.0, 0.75));
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([
        ("asm.wpc".into(), Part::new(steps).placing("cover", &up)),
        ("base.wpc".into(), plate([3.0, 3.0, 1.0])),
        ("cover.wpc".into(), plate([3.0, 3.0, 0.5])),
    ]))));
    for (path, part) in m.workspace.parts.clone() {
        m.saved.insert(path, part);
    }
    m.update(Message::Open("asm.wpc".into()))?;
    Ok(m)
}

#[test]
fn a_fastener_goes_where_a_face_is_clicked_through_what_is_there() -> anyhow::Result<()> {
    let plate = |size| Part::new(block("body", "origin", size));
    let up = Pose::from_translation(Point3::new(0.0, 0.0, 5.0));
    let mut steps = vec![place("base", "base.wpc"), place("cover", "cover.wpc")];
    for step in &mut steps {
        if let Some(add) = step.downcast_mut::<AddPart>() {
            add.args.hold.fixed = true;
        }
    }
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([
        ("asm.wpc".into(), Part::new(steps).placing("cover", &up)),
        ("base.wpc".into(), plate([40.0, 40.0, 6.0])),
        ("cover.wpc".into(), plate([40.0, 40.0, 4.0])),
    ]))));
    m.update(Message::Open("asm.wpc".into()))?;
    let fasten = workpiece_ops_fasten::Fasten {
        id: "fasten1".into(),
        args: Default::default(),
    };
    m.update(Message::AddOperation {
        part: "asm.wpc".into(),
        op: fasten.into(),
    })?;
    let session = m.session().expect("its dialog");
    let face = |w: &Widget<Message>| matches!(w, Widget::ReferenceInput(r) if r.label == "Or on");
    let field = crate::edit::find(&session.visualization.dialog, &face).expect("the face");
    m.update(Message::Pick(Some(field)))?;
    hover(&mut m, Vec3::new(8.0, -4.0, 7.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    // Both plates are found, and have their step at once; the screw and
    // its nut are where the face was clicked.
    for path in ["base.wpc", "cover.wpc"] {
        assert_eq!(ids(&m, path), ["body-sketch", "body", "fasten1"]);
    }
    assert!(m.error().is_none(), "{:?}", m.error());
    let shown = &m.viewport.shown.world;
    assert!(shown.warnings.is_empty(), "{:?}", shown.warnings);
    let at = |name: &str| shown.instances[name].pose.transform_point(Point3::ZERO);
    let screw = at("fasten1/1/screw");
    assert!(
        (screw - Point3::new(8.0, -4.0, 7.0)).length() < 0.2,
        "{screw}"
    );
    assert!((at("fasten1/1/nut").z + 3.0).abs() < 1e-6);
    m.update(Message::FinishEdit)?;
    assert!(m.error().is_none(), "{:?}", m.error());
    let full = 1600.0 * 4.0;
    let hole = full - plate_volume(&m, "cover.wpc")?;
    assert!((hole - std::f64::consts::PI * 2.75_f64.powi(2) * 4.0).abs() < 1e-6);
    Ok(())
}

/// Adds the cut `drill` through what is above and below the sketch, its
/// dialog open and its target picked in.
fn drill(m: &mut Model) -> anyhow::Result<()> {
    let mut cut =
        workpiece_ops_sweep::ExtrudeArgs::of("drill", Some("drill-sketch".to_owned()), false);
    cut.args.extent = workpiece_ops_sweep::Extent::ThroughBoth;
    cut.args.combine = workpiece_shape::bodies::Combine::Cut;
    m.update(Message::AddOperation {
        part: "asm.wpc".into(),
        op: cut.into(),
    })?;
    let session = m.session().expect("its dialog");
    let targets = |w: &Widget<Message>| matches!(w, Widget::ReferenceList(l) if l.placed);
    let field = crate::edit::find(&session.visualization.dialog, &targets).expect("the target");
    m.update(Message::Pick(Some(field)))
}

fn ids(m: &Model, path: &str) -> Vec<String> {
    let program = &m.workspace.parts[path].program;
    program.iter().map(|op| op.id().to_owned()).collect()
}

/// The volume of the body of the plate at `path`, built by itself.
fn plate_volume(m: &Model, path: &str) -> anyhow::Result<f64> {
    let ws = std::sync::Arc::new(m.workspace.clone());
    let cancel = workpiece_part::Cancel::new();
    let world = m.engine.build(&ws, path, None, &|_| true, &cancel)?.world;
    let body = world.topo.resolve("body").expect("the plate");
    Ok(workpiece_boolean::measure(&workpiece_boolean::read(&world.topo, body)?).volume)
}

const DRILLED: f64 = std::f64::consts::PI / 16.0;

#[test]
fn a_cut_in_an_assembly_edits_the_parts_picked_for_it() -> anyhow::Result<()> {
    let mut m = plates()?;
    drill(&mut m)?;
    // Nothing picked: the bodies of the assembly itself, of which it has
    // none.
    assert_eq!(ids(&m, "base.wpc"), ["body-sketch", "body"]);
    // The body of a placed part under the pointer is offered.
    hover(&mut m, Vec3::new(-1.0, 0.3, 1.0))?;
    let cover = Candidate::Reference {
        instance: vec!["cover".into()],
        source: Source::Topology("body".into()),
    };
    assert_eq!(m.viewport.hovered(), Some(&cover));
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    // Picked, the part has the step, and shows with the hole at once.
    assert_eq!(ids(&m, "cover.wpc"), ["body-sketch", "body", "drill"]);
    assert_eq!(ids(&m, "base.wpc"), ["body-sketch", "body"]);
    assert!(m.error().is_none(), "{:?}", m.error());
    let shown = &m.viewport.shown.world.instances["cover"].world.topo;
    assert!(shown.names().with_prefix("drill/side/").next().is_some());
    assert_eq!(m.picking_holds(), vec![cover]);
    // Picked again it is taken out, and the step goes from the part.
    hover(&mut m, Vec3::new(-1.0, 0.3, 1.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(ids(&m, "cover.wpc"), ["body-sketch", "body"]);
    hover(&mut m, Vec3::new(-1.0, 0.3, 1.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(ids(&m, "cover.wpc"), ["body-sketch", "body", "drill"]);
    m.update(Message::FinishEdit)?;
    assert!((plate_volume(&m, "cover.wpc")? - 0.5 * (9.0 - DRILLED)).abs() < 1e-6);
    // Both files are to be saved, whichever of them is.
    for path in ["asm.wpc", "cover.wpc"] {
        let mut unsaved = m.unsaved(path);
        unsaved.sort();
        assert_eq!(unsaved, ["asm.wpc", "cover.wpc"], "{path}");
    }
    // Deleted, its step in the part goes too; one undo brings both back.
    m.update(Message::RemoveOperation(vec!["drill".into()]))?;
    assert_eq!(ids(&m, "cover.wpc"), ["body-sketch", "body"]);
    m.update(Message::Undo)?;
    assert_eq!(ids(&m, "cover.wpc"), ["body-sketch", "body", "drill"]);
    assert!(m.error().is_none(), "{:?}", m.error());
    // Renamed, they stay together.
    m.update(Message::RenameOperation {
        path: vec!["drill".into()],
        name: "bore".into(),
    })?;
    assert!(m.error().is_none(), "{:?}", m.error());
    Ok(())
}

#[test]
fn cancelling_an_assembly_feature_leaves_the_parts_as_they_were() -> anyhow::Result<()> {
    let mut m = plates()?;
    let before = m.workspace.clone();
    drill(&mut m)?;
    hover(&mut m, Vec3::new(-1.0, 0.3, 1.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    m.update(Message::CancelEdit)?;
    assert_eq!(ids(&m, "cover.wpc"), ["body-sketch", "body"]);
    assert_eq!(ids(&m, "asm.wpc"), step_names(&before, "asm.wpc"));
    Ok(())
}

fn step_names(ws: &Workspace, path: &str) -> Vec<String> {
    let program = &ws.parts[path].program;
    program.iter().map(|op| op.id().to_owned()).collect()
}

/// [`plates`], drilled through both by `drill`.
fn drilled() -> anyhow::Result<Model> {
    let mut m = plates()?;
    drill(&mut m)?;
    for instance in ["base", "cover"] {
        let body = Source::placed(&[instance.to_owned()], Source::Topology("body".into()));
        m.update(Message::PickNamed(body))?;
    }
    m.update(Message::FinishEdit)?;
    assert!(m.error().is_none(), "{:?}", m.error());
    Ok(m)
}

#[test]
fn an_assembly_feature_opened_from_a_part_is_edited_in_its_assembly() -> anyhow::Result<()> {
    let mut m = drilled()?;
    // The part alone, open by itself: editing its step opens the assembly.
    m.update(Message::Close)?;
    assert!(m.active_part.is_none());
    let mut m = small(Model::new(drilled()?.workspace));
    m.update(Message::Open("base.wpc".into()))?;
    assert!(m.error().is_none(), "{:?}", m.error());
    m.update(Message::Edit(vec!["drill".into()]))?;
    assert_eq!(m.active_part.as_deref(), Some("asm.wpc"));
    assert_eq!(m.editing(), ["drill"]);
    assert!(m.viewport.shown.world.instances.contains_key("cover"));
    let kind = m.session().map(|s| s.op.kind().to_owned());
    assert_eq!(kind.as_deref(), Some("Extrude"));
    // Done, the part shows again as it was open, with what changed.
    let op = m.workspace.parts["asm.wpc"].operation("drill");
    let mut op = op.cloned().expect("the feature");
    let args = &mut op
        .downcast_mut::<workpiece_ops_sweep::Extrude>()
        .expect("an extrusion")
        .args;
    args.extent = workpiece_ops_sweep::Extent::Symmetric;
    args.distance = 0.5.into();
    m.update(Message::ReplaceOperation {
        part: "asm.wpc".into(),
        op,
    })?;
    m.update(Message::FinishEdit)?;
    assert_eq!(m.active_part.as_deref(), Some("base.wpc"));
    assert_eq!(m.tabs, ["base.wpc"]);
    assert!(m.editing().is_empty());
    assert!((plate_volume(&m, "base.wpc")? - (9.0 - DRILLED * 0.5)).abs() < 1e-6);
    // Within the assembly, in the part's own timeline: edited around it,
    // and back to the part.
    m.update(Message::Open("asm.wpc".into()))?;
    m.update(Message::Focus(vec!["base".into()]))?;
    m.update(Message::Edit(vec!["base".into(), "drill".into()]))?;
    assert_eq!((m.focus.len(), m.editing()), (0, &["drill".to_owned()][..]));
    m.update(Message::CancelEdit)?;
    assert_eq!(m.focus, ["base"]);
    // The part's step is not deleted by itself.
    let refused = m.update(Message::RemoveOperation(vec![
        "base".into(),
        "drill".into(),
    ]));
    let why = refused.expect_err("refused").to_string();
    assert!(why.contains("drill of the assembly asm.wpc"), "{why}");
    Ok(())
}

#[test]
fn a_change_that_makes_features_wait_for_each_other_is_refused() -> anyhow::Result<()> {
    let m = drilled()?;
    // Another assembly of the same parts, with a feature of its own.
    let asm = m.workspace.parts["asm.wpc"].clone();
    let mut parts = m.workspace.parts.clone();
    parts.insert("other.wpc".into(), asm);
    let mut ws = Workspace::new(parts);
    ws.rename_step("other.wpc", "drill", "second")?;
    ws.follow("other.wpc", None);
    let mut m = small(Model::new(ws));
    m.update(Message::Open("base.wpc".into()))?;
    let steps = ["body-sketch", "body", "drill", "second"];
    assert_eq!(ids(&m, "base.wpc"), steps);
    assert!(m.error().is_none(), "{:?}", m.error());
    // The other way round in one of the parts: refused, by name.
    let refused = m.update(Message::MoveOperation {
        path: vec!["second".into()],
        to: 2,
    });
    let why = format!("{:#}", refused.expect_err("a circle"));
    for name in [
        "drill of asm.wpc",
        "second of other.wpc",
        "base.wpc",
        "cover.wpc",
    ] {
        assert!(why.contains(name), "{why}");
    }
    assert_eq!(ids(&m, "base.wpc"), steps);
    // Two features of one assembly put the other way round there are so in
    // the parts too.
    let mut m = drilled()?;
    let mut again = m.workspace.parts["asm.wpc"]
        .operation("drill")
        .cloned()
        .expect("it");
    again.set_id("again");
    m.update(Message::AddOperation {
        part: "asm.wpc".into(),
        op: again,
    })?;
    m.update(Message::FinishEdit)?;
    assert_eq!(ids(&m, "base.wpc")[2..], ["drill", "again"]);
    m.update(Message::MoveOperation {
        path: vec!["again".into()],
        to: 3,
    })?;
    assert_eq!(ids(&m, "base.wpc")[2..], ["again", "drill"]);
    assert!(m.error().is_none(), "{:?}", m.error());
    Ok(())
}

#[test]
fn an_assembly_saved_as_another_file_keeps_its_features() -> anyhow::Result<()> {
    let mut m = drilled()?;
    m.update(Message::SaveAs("new/asm.wpc".into()))?;
    let stands = |m: &Model, path: &str| {
        let step = m.workspace.parts[path].operation("drill")?;
        workpiece_part::features::stands_for(step).map(|s| s.assembly.clone())
    };
    assert_eq!(stands(&m, "base.wpc").as_deref(), Some("new/asm.wpc"));
    m.update(Message::Focus(Vec::new()))?;
    assert!(m.error().is_none(), "{:?}", m.error());
    assert!((plate_volume(&m, "base.wpc")? - (9.0 - DRILLED)).abs() < 1e-6);
    // A part of it with a tab of its own closes alone.
    m.update(Message::Open("base.wpc".into()))?;
    m.update(Message::Close)?;
    assert_eq!(m.workspace.parts.len(), 3);
    assert_eq!(m.active_part.as_deref(), Some("new/asm.wpc"));
    Ok(())
}

#[test]
fn a_part_whose_features_go_round_in_a_circle_says_so_on_its_step() -> anyhow::Result<()> {
    let m = drilled()?;
    let mut ws = m.workspace.clone();
    let before = ws.parts["asm.wpc"].clone();
    let mut second = before.operation("drill").cloned().expect("the feature");
    second.set_id("second");
    ws.parts
        .get_mut("asm.wpc")
        .expect("it")
        .program
        .push(second);
    ws.follow("asm.wpc", Some(&before));
    // Swapped in one of the parts, as a merge leaves them.
    let cover = ws.parts.get_mut("cover.wpc").expect("the cover");
    cover.program.swap(2, 3);
    for (path, step) in [("base.wpc", "drill"), ("cover.wpc", "second")] {
        let mut m = small(Model::new(ws.clone()));
        m.update(Message::Open(path.into()))?;
        let said = m.error().expect("an error");
        assert!(said.contains("in a circle"), "{said}");
        let failed = m.viewport.shown.failed.clone();
        assert_eq!(failed.map(|f| f.0).as_deref(), Some(step), "{path}");
        let shown = View::new(&m);
        let rows = &shown.timeline.steps;
        let row = rows.iter().find(|r| r.title == step).expect("its row");
        assert!(row.warnings.iter().any(|w| w.contains("in a circle")));
    }
    Ok(())
}

mod mates;
mod wiring;
