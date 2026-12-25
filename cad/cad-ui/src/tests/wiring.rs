//! A wire harness from its diagram to the wires in the assembly, through
//! the interface: components put on the sheet, wired, placed out of it or
//! designated, and the wires routed by dragging them.

use super::*;
use workpiece_core::handles::{CanvasEvent, CanvasEventKind, CanvasView};
use workpiece_core::math::Point2;
use workpiece_core::world::Through;
use workpiece_core::world::harness::Gravity;
use workpiece_ops_cable::{HarnessDiagram, HarnessWire};
use workpiece_ops_standard::{StandardKind, StandardPart, StandardPartArgs};

/// `rover` places a plate 200 by 120 and 10 thick, its top at 0, with a
/// round post 5 high on it at (0, 45), and is open.
fn rover() -> anyhow::Result<Model> {
    let at_post = Pose::from_translation(Point3::new(0.0, 45.0, 0.0));
    let (circle, post) = workpiece_ops_testing::cylinder_steps("post", "foot", 6.0, 5.0);
    let plate = Part::new(
        [
            vec![
                AddFrameArgs::at("low", Pose::from_translation(Point3::new(0.0, 0.0, -5.0))).into(),
            ],
            block("plate", "low", [200.0, 120.0, 10.0]),
            vec![
                AddFrameArgs::at("foot", at_post).into(),
                circle.into(),
                post.into(),
            ],
        ]
        .concat(),
    );
    let mut m = Model::new(Workspace::new(BTreeMap::from([
        ("plate".into(), plate),
        ("rover".into(), Part::new(vec![place("base", "plate")])),
    ])));
    m.viewport.camera.distance = 420.0;
    m.update(Message::Open("rover".into()))?;
    Ok(m)
}

/// The first widget of what is being edited (its dialog, then its panel
/// at the side) that `find` makes a message of, pressed.
fn press(
    m: &mut Model,
    what: &str,
    find: impl Fn(&Widget<Message>) -> Option<Message>,
) -> anyhow::Result<()> {
    let view = View::new(m);
    let dialog = view
        .edit_dialog
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("no dialog"))?;
    let mut message = None;
    for root in [Some(dialog.fields()), dialog.inspector()]
        .into_iter()
        .flatten()
    {
        root.visit(&mut |w| {
            if message.is_none() {
                message = find(w);
            }
        });
    }
    let message = message.ok_or_else(|| anyhow::anyhow!("there is no {what:?} to press"))?;
    m.update(message)
}

fn button(m: &mut Model, label: &str) -> anyhow::Result<()> {
    press(m, label, |w| match w {
        Widget::ToolButton(b) if b.label == label => b.click(),
        Widget::Button(b) if b.label == label => Some(b.click()),
        _ => None,
    })
}

/// Chooses the first option of the choice `label` that has `option` in
/// it.
fn pick(m: &mut Model, label: &str, option: &str) -> anyhow::Result<()> {
    press(m, option, |w| match w {
        Widget::Choice(c) if c.label == label => {
            c.set(c.options.iter().position(|o| o.contains(option))?)
        }
        _ => None,
    })
}

fn on_board(m: &mut Model, kind: CanvasEventKind, at: Point2) -> anyhow::Result<()> {
    m.update(Message::Board(CanvasEvent {
        kind,
        at,
        add: false,
        free: false,
        view: CanvasView {
            pixel: 0.3,
            ..CanvasView::default()
        },
    }))
}

/// Where what is called `name` is on the diagram that shows.
fn spot(m: &Model, name: &str) -> Point2 {
    let view = View::new(m);
    let dialog = view.edit_dialog.as_ref().expect("a dialog");
    let named = &dialog.board().expect("a diagram").named;
    named
        .iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| {
            let names: Vec<&String> = named.iter().map(|(n, _)| n).collect();
            panic!("no {name:?} among {names:?}")
        })
        .1
}

fn drag(m: &mut Model, from: Point2, to: Point2) -> anyhow::Result<()> {
    on_board(m, CanvasEventKind::Press, from)?;
    on_board(m, CanvasEventKind::Drag, (from + to) / 2.0)?;
    on_board(m, CanvasEventKind::Drag, to)?;
    on_board(m, CanvasEventKind::Release, to)
}

fn harness(m: &Model) -> workpiece_core::world::Harness {
    m.workspace.parts["rover"]
        .program
        .iter()
        .find_map(|op| op.downcast_ref::<HarnessDiagram>())
        .expect("the harness")
        .args
        .harness
        .clone()
}

fn failed(m: &Model) -> Option<String> {
    m.viewport.shown.error.as_ref().map(ToString::to_string)
}

/// The harness of a controller board and a distance sensor, wired.
fn said(m: &mut Model) -> anyhow::Result<()> {
    click(m, "Harness")?;
    button(m, "Component")?;
    pick(m, "", "Arduino Nano")?;
    pick(m, "", "Ultrasonic HC-SR04")?;
    let names: Vec<String> = harness(m)
        .components
        .iter()
        .map(|c| c.name.clone())
        .collect();
    assert_eq!(names, ["Controller board", "Sensor board"]);
    let port = harness(m).components[1].ports[0].name.clone();
    let from = spot(m, &format!("Sensor board › {port}"));
    let to = harness(m).components[0]
        .ports
        .iter()
        .max_by_key(|p| p.pins.iter().filter(|p| p.name.contains("5V")).count())
        .map(|p| p.name.clone())
        .expect("a port");
    let to = spot(m, &format!("Controller board › {to}"));
    drag(m, from, to)
}

#[test]
fn a_harness_is_drawn_placed_and_routed() -> anyhow::Result<()> {
    let mut m = rover()?;
    said(&mut m)?;
    let dialog = View::new(&m).edit_dialog.expect("the workbench");
    assert_eq!(dialog.placement, workpiece_core::Placement::Workbench);
    let h = harness(&m);
    assert_eq!(h.wires.len(), 1, "{h:?}");
    let kind = h.kind(&h.wires[0].kind).expect("its type");
    assert_eq!(kind.conductors.len(), 4, "a conductor for each pin");
    // Drawn as one change: undone, there is no wire.
    m.update(Message::Undo)?;
    assert!(harness(&m).wires.is_empty());
    m.update(Message::Redo)?;
    // A component is dragged where it reads better; that is one, too.
    let was = harness(&m).components[1].at;
    let at = spot(&m, "Sensor board");
    drag(&mut m, at, at + Point2::new(31.0, -12.0))?;
    let now = harness(&m).components[1].at;
    assert_eq!([now[0] - was[0], now[1] - was[1]], [31.0, 12.0]);
    m.update(Message::Undo)?;
    assert_eq!(harness(&m).components[1].at, was);
    m.update(Message::FinishEdit)?;

    // The board, out of the diagram.
    click(&mut m, "Place component")?;
    assert!(View::new(&m).edit_dialog.expect("it").board().is_some());
    let at = spot(&m, "Controller board");
    on_board(&mut m, CanvasEventKind::Click, at)?;
    assert!(View::new(&m).edit_dialog.expect("it").board().is_none());
    assert_eq!(failed(&m), None);
    let shown = m.viewport.shown.world.clone();
    assert_eq!(shown.designated["harness1/c1"], ["component1"]);
    m.update(Message::Keep {
        part: "rover".into(),
        id: "component1".into(),
        kept: workpiece_ops_instances::assembly::kept(&along(-60.0)),
    })?;
    m.update(Message::FinishEdit)?;

    // It cannot be placed again; the sensor is there already, and said
    // to be the harness's by pointing at it.
    m.update(Message::AddOperation {
        part: "rover".into(),
        op: StandardPart {
            id: "sonar".into(),
            args: StandardPartArgs {
                kind: StandardKind::SensorBoard,
                size: "Ultrasonic HC-SR04".into(),
                ..StandardPartArgs::default()
            },
        }
        .into(),
    })?;
    m.update(Message::Keep {
        part: "rover".into(),
        id: "sonar".into(),
        kept: workpiece_ops_instances::assembly::kept(&along(60.0)),
    })?;
    assert_eq!(failed(&m), None);
    m.update(Message::FinishEdit)?;
    click(&mut m, "Designate")?;
    // (The part is what is picked first.)
    assert!(m.picking().is_some());
    let on = m.viewport.shown.world.instances["sonar"].world.clone();
    let (lo, hi) = on.extent().expect("a body");
    let top = Vec3::new(60.0, 0.0, 0.0) + ((lo + hi) / 2.0).as_vec3() * Vec3::new(1.0, 1.0, 0.0);
    hover(&mut m, top + Vec3::Z * hi.z as f32)?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(failed(&m), None);
    let shown = m.viewport.shown.world.clone();
    assert_eq!(shown.designated["harness1/c2"], ["sonar"]);
    m.update(Message::FinishEdit)?;

    // The wire, clicked in the diagram: it goes from port to port.
    click(&mut m, "Place wire")?;
    let at = spot(&m, "W1");
    on_board(&mut m, CanvasEventKind::Click, at)?;
    assert_eq!(failed(&m), None);
    let shown = m.viewport.shown.world.clone();
    let cable = &shown.cables["wire1"];
    assert_eq!(cable.points.len(), 2);
    assert_eq!(cable.wired.as_ref().map(|w| w.conductors.len()), Some(4));
    // Dragged down onto the plate, it lies there, off it by its radius.
    let laid = cable.laid(&shown).expect("it lies");
    let middle = laid.line[laid.line.len() / 2].as_vec3();
    m.update(Message::Pointer(Pointer::Moved {
        position: screen(&m, middle),
        size: SIZE,
    }))?;
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, Vec3::new(0.0, -30.0, 0.0))?;
    hover(&mut m, Vec3::new(0.0, -40.0, 0.0))?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    assert_eq!(failed(&m), None);
    let shown = m.viewport.shown.world.clone();
    let cable = &shown.cables["wire1"];
    assert_eq!(cable.points.len(), 3, "{:?}", cable.points);
    assert_eq!(cable.points[1].instance, ["base"]);
    assert!(matches!(cable.points[1].through, Through::Surface { normal } if normal.z > 0.999));
    let at = cable.points_in(&shown).expect("its points")[1].at;
    assert!(
        at.abs_diff_eq(Point3::new(0.0, -40.0, cable.diameter / 2.0), 0.5),
        "{at}"
    );
    // One drag, one change.
    m.update(Message::Undo)?;
    assert_eq!(m.viewport.shown.world.cables["wire1"].points.len(), 2);
    m.update(Message::Redo)?;

    // Set by a distance from the plate's side, as a hole is.
    button(&mut m, "Set a distance")?;
    assert!(m.picking().is_some(), "what it is from is picked next");
    hover(&mut m, Vec3::new(20.0, -60.0, 0.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(failed(&m), None);
    let route = |m: &Model| {
        m.workspace.parts["rover"]
            .operation("wire1")
            .and_then(|op| op.downcast_ref::<HarnessWire>())
            .expect("the wire")
            .args
            .via
            .clone()
    };
    let off = route(&m)[0].off.clone();
    assert_eq!(off.len(), 1);
    assert!((off[0].distance.value - 20.0).abs() < 0.5, "{off:?}");
    press(&mut m, "Distance", |w| match w {
        Widget::NumericInput(n) if n.label == "Distance" => n.set(5.0),
        _ => None,
    })?;
    let shown = m.viewport.shown.world.clone();
    let at = shown.cables["wire1"].points_in(&shown).expect("its points")[1].at;
    assert!((at.y + 55.0).abs() < 1e-6, "{at}");

    // The point dragged on, onto the round edge of the post: through its
    // centre, along its axis.
    m.update(Message::Pointer(Pointer::Moved {
        position: screen(&m, at.as_vec3()),
        size: SIZE,
    }))?;
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(&mut m, Vec3::new(0.0, 20.0, 0.0))?;
    hover(&mut m, Vec3::new(6.0, 45.0, 5.0))?;
    m.update(Message::Pointer(Pointer::DragEnd))?;
    assert_eq!(failed(&m), None);
    let shown = m.viewport.shown.world.clone();
    let cable = &shown.cables["wire1"];
    assert_eq!(cable.points.len(), 3);
    assert!(
        matches!(cable.points[1].through, Through::Centre { axis } if axis.z.abs() > 0.999),
        "{:?}",
        cable.points[1]
    );
    let at = cable.points_in(&shown).expect("its points")[1].at;
    assert!(at.abs_diff_eq(Point3::new(0.0, 45.0, 5.0), 1e-6), "{at}");
    // Taken away, the wire goes as it did.
    button(&mut m, "Remove this point")?;
    assert_eq!(m.viewport.shown.world.cables["wire1"].points.len(), 2);
    m.update(Message::Undo)?;
    assert_eq!(m.viewport.shown.world.cables["wire1"].points.len(), 3);
    m.update(Message::FinishEdit)?;

    // The diagram shows all of it done; the wire's length with it.
    m.update(Message::Edit(vec!["harness1".into()]))?;
    let view = View::new(&m);
    let dialog = view.edit_dialog.as_ref().expect("the diagram");
    let mut labels = Vec::new();
    dialog.inspector().expect("its panel").visit(&mut |w| {
        if let Widget::Label(l) = w {
            labels.push((l.label.clone(), l.text.clone()));
        }
    });
    let has = |label: &str, text: &str| labels.iter().any(|(l, t)| l == label && t == text);
    assert!(
        has("Placed", "2 of 2") && has("Routed", "1 of 1"),
        "{labels:?}"
    );
    let list = &dialog.board().expect("the diagram").exports[0];
    let list = String::from_utf8((list.write)()?)?;
    let row = list.lines().nth(1).expect("the wire's row");
    let length: f64 = row.split(',').nth(3).expect("its length").parse()?;
    assert!(length > 60.0 && length < 400.0, "{list}");
    m.update(Message::FinishEdit)?;

    // Renamed, the steps still find each other.
    for (from, to) in [
        ("harness1", "loom"),
        ("component1", "brain"),
        ("sonar", "ears"),
    ] {
        m.update(Message::RenameOperation {
            path: vec![from.into()],
            name: to.into(),
        })?;
        assert_eq!(failed(&m), None, "{from} renamed {to}");
    }
    let shown = m.viewport.shown.world.clone();
    assert_eq!(shown.designated["loom/c1"], ["brain"]);
    assert_eq!(shown.designated["loom/c2"], ["ears"]);
    assert!(shown.cables["wire1"].laid(&shown).is_some());

    // Saved and opened again: the same.
    let part = m.workspace.parts["rover"].clone();
    let text = part.to_file("rover")?;
    let again = Part::from_file("rover", &text)?;
    assert_eq!(again.program, part.program);
    Ok(())
}

/// A step that places the library's `kind` of `size`, called `id`.
fn library(id: &str, kind: StandardKind, size: &str) -> AnyOperation {
    StandardPart {
        id: id.into(),
        args: StandardPartArgs {
            kind,
            size: size.into(),
            ..StandardPartArgs::default()
        },
    }
    .into()
}

/// A step that says `instance` is the component `component` of the
/// harness.
fn designate(id: &str, component: &str, instance: &str) -> AnyOperation {
    workpiece_ops_cable::Designate {
        id: id.into(),
        args: workpiece_ops_cable::DesignateArgs {
            harness: "harness1".into(),
            component: component.into(),
            instance: vec![instance.into()],
        },
    }
    .into()
}

#[test]
fn a_part_that_is_another_is_not_designated_and_says_why() -> anyhow::Result<()> {
    let mut m = rover()?;
    said(&mut m)?;
    m.update(Message::FinishEdit)?;
    let mut part = m.workspace.parts["rover"].clone();
    part.program.extend([
        library("sonar", StandardKind::SensorBoard, "Ultrasonic HC-SR04"),
        library("other", StandardKind::SensorBoard, "Ultrasonic HC-SR04"),
        library(
            "imu",
            StandardKind::SensorBoard,
            "Accelerometer and gyro GY-521",
        ),
    ]);
    let built = |steps: Vec<AnyOperation>| {
        let mut part = part.clone();
        part.program.extend(steps);
        let mut all = m.workspace.parts.clone();
        all.insert("rover".into(), part);
        Workspace::new(all).build("rover")
    };
    let why = |steps: Vec<AnyOperation>| format!("{:#}", built(steps).expect_err("refused"));
    // Another part.
    let said = why(vec![designate("d", "c2", "imu")]);
    assert!(
        said.contains("Sensor board is a") && said.contains("HC-SR04"),
        "{said}"
    );
    // One with no ports.
    let said = why(vec![designate("d", "c2", "base")]);
    assert!(said.contains("none of the library's"), "{said}");
    // The same component twice; the same part as two.
    let said = why(vec![
        designate("d", "c2", "sonar"),
        designate("e", "c2", "other"),
    ]);
    assert!(said.contains("already"), "{said}");
    // A wire whose ends are not placed yet.
    let wire = |id: &str| -> AnyOperation {
        HarnessWire {
            id: id.into(),
            args: workpiece_ops_cable::HarnessWireArgs {
                harness: "harness1".into(),
                wire: "w1".into(),
                ..Default::default()
            },
        }
        .into()
    };
    let said = why(vec![designate("d", "c2", "sonar"), wire("w")]);
    assert!(said.contains("is not placed"), "{said}");
    // And the same wire twice.
    let both = || {
        vec![
            library("nano", StandardKind::ControllerBoard, "Arduino Nano"),
            designate("d", "c2", "sonar"),
            designate("e", "c1", "nano"),
            wire("w"),
        ]
    };
    built(both())?;
    let said = why([both(), vec![wire("x")]].concat());
    assert!(said.contains("routed already, by w"), "{said}");
    Ok(())
}

#[test]
fn what_is_wrong_with_a_harness_is_said() -> anyhow::Result<()> {
    let mut m = rover()?;
    click(&mut m, "Harness")?;
    button(&mut m, "Component")?;
    // A pack's lead does not go into a screw terminal: the wire is one
    // more, plugged onto the lead, and bare at its other end.
    pick(&mut m, "", "6S 1300 mAh")?;
    pick(&mut m, "", "L298N dual H-bridge")?;
    let h = harness(&m);
    let from = spot(&m, &format!("{} › power", h.components[0].name));
    let port = h.components[1]
        .ports
        .iter()
        .find(|p| p.pins.iter().any(|p| p.name.starts_with('V')))
        .expect("where power goes in")
        .name
        .clone();
    let to = spot(&m, &format!("{} › {port}", h.components[1].name));
    drag(&mut m, from, to)?;
    let h = harness(&m);
    assert_eq!(h.wires.len(), 1);
    assert_eq!(h.problems(), [], "{h:?}");
    let plugs = [0, 1].map(|which| h.plug(&h.wires[0], which));
    assert_eq!(plugs[0].as_deref(), Some("XT60 male"));
    assert!(
        plugs[1]
            .as_deref()
            .is_some_and(|p| p.starts_with("Wire end"))
    );
    assert_eq!(h.onto_leads(&h.wires[0]), 100.0);
    // Its poles the wrong way round: that does harm, and is said.
    let mut wrong = h.clone();
    let pins = &mut wrong.wires[0].ends[1].pins;
    pins.reverse();
    let said = wrong.problems();
    assert!(said.iter().any(|p| p.gravity == Gravity::Error), "{said:?}");
    Ok(())
}

#[test]
fn cables_of_old_files_are_as_they_were_cut() -> anyhow::Result<()> {
    // As files say them: nothing of a cable is written anew, and what it
    // was cut to still holds.
    let examples = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    for name in ["rc_plane", "espresso_machine"] {
        let path = format!("{examples}/{name}/{name}.wpc");
        let parts = workpiece_part::file_set::read(&path, &|_| false)?;
        for (path, part) in &parts {
            let steps = |text: &str| -> anyhow::Result<Vec<serde_json::Value>> {
                let file: serde_json::Value = serde_json::from_str(text)?;
                let steps = file["program"].as_array().cloned().unwrap_or_default();
                let of_cables = |s: &serde_json::Value| s.get("Cable").or(s.get("Port")).is_some();
                Ok(steps.into_iter().filter(of_cables).collect())
            };
            let was = steps(&std::fs::read_to_string(path)?)?;
            assert_eq!(steps(&part.to_file(path)?)?, was, "{path}");
        }
        let cache = parts[&path].cache.clone();
        let world = Workspace::new(parts).build(&path)?;
        assert!(world.cables.len() >= 8, "{name}");
        for (id, cable) in &world.cables {
            let kept = workpiece_ops_instances::assembly::cut_lengths(id, cable, &cache);
            assert_eq!(kept.as_ref(), Some(&cable.lengths), "{name}: {id}");
        }
    }
    Ok(())
}
