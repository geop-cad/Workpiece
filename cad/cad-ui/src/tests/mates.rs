//! A part placed by clicking its mates one after the other: what each
//! further pair makes of those before it, and the handles that set how
//! far off and how turned they hold it.

use super::*;
use workpiece_core::handles::Handle;
use workpiece_core::world::JointKind;
use workpiece_ops_instances::{Hold, Mating};

/// A block 2 by 2 and 0.5 high with a round post 0.6 across and 1 high
/// standing on its middle, fixed; and beside it, being placed, a lid 1 by
/// 0.8 and 0.4 high with a stub 0.3 across and 0.5 high on its middle.
fn placing() -> anyhow::Result<Model> {
    let part = |size: [f64; 3], radius: f64, height: f64| {
        let foot = Pose::from_translation(Point3::new(0.0, 0.0, size[2] / 2.0));
        let (circle, post) = workpiece_ops_testing::cylinder_steps("post", "foot", radius, height);
        let mut steps = block("body", workpiece_core::world::ORIGIN, size);
        steps.push(AddFrameArgs::at("foot", foot).into());
        steps.push(circle.into());
        steps.push(post.into());
        Part::new(steps)
    };
    let base = AddPart {
        id: "base".into(),
        args: AddPartArgs {
            part: "base.wpc".into(),
            hold: Hold::fixed(),
            ..AddPartArgs::default()
        },
    };
    let mut m = small(Model::new(Workspace::new(BTreeMap::from([
        ("base.wpc".into(), part([2.0, 2.0, 0.5], 0.3, 1.0)),
        ("lid.wpc".into(), part([1.0, 0.8, 0.4], 0.15, 0.5)),
        ("all.wpc".into(), Part::new(vec![base.into()])),
    ]))));
    m.update(Message::Open("all.wpc".into()))?;
    m.update(Message::Tick(1.0))?;
    m.update(Message::AddOperation {
        part: "all.wpc".into(),
        op: AddPart {
            id: "lid".into(),
            args: AddPartArgs {
                part: "lid.wpc".into(),
                hold: Hold::to_pick(),
                ..AddPartArgs::default()
            },
        }
        .into(),
    })?;
    // (Beside the base, turned a little, as it was dragged there.)
    let beside =
        Pose::from_translation(Point3::new(2.0, -0.4, 0.1)).with_euler_degrees([0.0, 0.0, 20.0]);
    m.update(Message::Keep {
        part: "all.wpc".into(),
        id: "lid".into(),
        kept: workpiece_ops_instances::assembly::kept(&beside),
    })?;
    Ok(m)
}

fn mates(m: &Model) -> Vec<Mating> {
    let op = m.workspace.parts["all.wpc"].operation("lid");
    let op = op.expect("the step");
    op.downcast_ref::<AddPart>()
        .expect("a part")
        .args
        .hold
        .mates
        .clone()
}

fn kinds(m: &Model) -> Vec<JointKind> {
    mates(m).iter().map(|mate| mate.kind).collect()
}

fn lid(m: &Model) -> Pose {
    m.viewport.shown.world.instances["lid"].pose
}

/// Clicks `source` of the placed part `on`, the pointer at `at` in that
/// part's coordinates (past what lies before it, if anything does).
fn click_on(m: &mut Model, on: &str, source: &str, at: [f64; 3]) -> anyhow::Result<()> {
    let pose = m.viewport.shown.world.instances[on].pose;
    hover(m, pose.transform_point(Point3::from_array(at)).as_vec3())?;
    let wanted = Candidate::Reference {
        instance: vec![on.to_owned()],
        source: Source::Topology(source.to_owned()),
    };
    for _ in 0..m.viewport.candidates.len() {
        if m.viewport.hovered() == Some(&wanted) {
            return m.update(Message::Pointer(Pointer::Click { add: false }));
        }
        m.update(Message::Pointer(Pointer::Cycle))?;
    }
    anyhow::bail!("no {source} of {on} here: {:?}", m.viewport.candidates)
}

/// Presses the button that turns over the reference `label` ("Onto" or
/// "With") of the mate `k`.
fn flip(m: &mut Model, k: usize, label: &str) -> anyhow::Result<()> {
    let view = View::new(m);
    let mut message = None;
    let mut last = false;
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    dialog.fields().visit(&mut |w| match w {
        Widget::ConnectorInput(c) => last = c.pair == k && c.label == label,
        Widget::ToolButton(b) if b.icon == "mate-flip" && last => {
            message = b.click();
            last = false;
        }
        _ => {}
    });
    m.update(message.ok_or_else(|| anyhow::anyhow!("no flip of {label} {k}"))?)
}

/// Drags the handle called `name` from where it can be grabbed at `from`
/// to `to`.
fn pull(m: &mut Model, name: &str, from: Point3, to: Point3) -> anyhow::Result<()> {
    hover(m, from.as_vec3())?;
    let found = m.viewport.hovered().cloned();
    anyhow::ensure!(
        matches!(&found, Some(Candidate::Handle { name: n, .. }) if n == name),
        "{name} is not at {from}: {found:?}"
    );
    m.update(Message::Pointer(Pointer::Press))?;
    m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
    hover(m, to.as_vec3())?;
    m.update(Message::Pointer(Pointer::DragEnd))
}

/// The tip of the arrow called `name`, and the way it points.
fn arrow(m: &Model, name: &str) -> (Point3, Point3) {
    let session = m.session().expect("an edit");
    match session.visualization.handles.get(name) {
        Some(Handle::Linear(h)) => (h.tip(), h.direction),
        _ => panic!("{name} is no arrow"),
    }
}

#[test]
fn faces_fasten_then_lie_on_their_planes_each_with_its_offset() -> anyhow::Result<()> {
    let mut m = placing()?;
    let face = |which: &str| side("body", which);
    // The first pair fastens it: a gizmo sets the offset.
    click_on(&mut m, "base", &face("top"), [0.7, -0.7, 0.25])?;
    click_on(&mut m, "lid", &face("top"), [0.35, -0.3, 0.2])?;
    assert_eq!(kinds(&m), [JointKind::Fastened]);
    assert!(
        (lid(&m).axis(Axis::Z) + Point3::Z).length() < 1e-6,
        "against"
    );
    let at = match m
        .session()
        .expect("an edit")
        .visualization
        .handles
        .get("mate1")
    {
        Some(Handle::Gizmo(g)) => g.origin(),
        _ => anyhow::bail!("no gizmo"),
    };
    assert!(at.abs_diff_eq(Point3::new(0.0, 0.0, 0.25), 1e-6), "{at}");
    pull(&mut m, "mate1", at, at + Point3::new(0.4, 0.2, 0.0))?;
    let offset = mates(&m)[0].offset;
    assert!(offset[0].abs() + offset[1].abs() > 0.1, "{offset:?}");
    let now = lid(&m).translation();
    // (Its origin is half its height over the base's top.)
    let [u, v, w] = offset;
    assert!(
        now.abs_diff_eq(Point3::new(u, v, 0.45 + w), 1e-6),
        "{now} {offset:?}"
    );
    // Turned by its angles too, it is held so.
    assert!(mates(&m)[0].turn.iter().all(|a| a.abs() < 1e-6));

    // A click on, and another: the first lies on its plane from now on,
    // its offset kept, and so does the second.
    click_on(&mut m, "base", &face("front"), [1.0, -0.6, 0.1])?;
    assert_eq!(mates(&m).len(), 2, "a click started the next");
    assert_eq!(kinds(&m)[0], JointKind::Fastened, "till the pair is there");
    assert!(m.joint_preview().is_empty());
    let own = [0.5, 0.1, 0.0];
    let there = lid(&m).transform_point(Point3::from_array(own));
    hover(&mut m, there.as_vec3())?;
    click_on(&mut m, "lid", &face("front"), own)?;
    assert_eq!(m.error(), None);
    assert_eq!(kinds(&m), [JointKind::Planar, JointKind::Planar]);
    assert!((mates(&m)[0].offset[2] - w).abs() < 1e-9);
    let right = lid(&m).transform_point(Point3::new(0.5, 0.0, 0.0));
    assert!((right.x - 1.0).abs() < 1e-6, "on the base's side: {right}");
    let (tip, way) = arrow(&m, "mate2");
    assert!(way.abs_diff_eq(Point3::X, 1e-6), "{way}");
    pull(&mut m, "mate2", tip, tip - way * 0.3)?;
    let off = mates(&m)[1].offset[2];
    assert!(off < -0.1, "{off}");
    let right = lid(&m).transform_point(Point3::new(0.5, 0.0, 0.0));
    assert!((right.x - 1.0 - off).abs() < 1e-6, "{right} {off}");

    // The third holds what is left; nothing more is asked for.
    click_on(&mut m, "base", &face("left"), [-0.8, -1.0, 0.0])?;
    click_on(&mut m, "lid", &face("left"), [0.1, -0.4, 0.0])?;
    assert_eq!(kinds(&m), [JointKind::Planar; 3]);
    assert_eq!(m.picking().cloned(), None, "it is held");
    let front = lid(&m).transform_point(Point3::new(0.0, -0.4, 0.0));
    assert!((front.y.abs() - 1.0).abs() < 1e-6, "{front}");
    let (tip, way) = arrow(&m, "mate3");
    pull(&mut m, "mate3", tip, tip + way * 0.3)?;
    let off = mates(&m)[2].offset[2];
    assert!(off > 0.1);
    let front = lid(&m).transform_point(Point3::new(0.0, -0.4, 0.0));
    assert!((front.y + 1.0 + off).abs() < 1e-6, "{front} {off}");
    for name in ["mate1", "mate2", "mate3"] {
        arrow(&m, name);
    }
    // Any of them turned over, the part is held still: another one goes
    // over with it.
    for k in 0..3 {
        for label in ["Onto", "With"] {
            let before = lid(&m);
            flip(&mut m, k, label)?;
            assert_eq!(m.error(), None, "{label} {k}");
            let flips: Vec<_> = mates(&m)
                .iter()
                .map(|m| (m.flip_onto, m.flip_with))
                .collect();
            let shown = &m.viewport.shown.error;
            assert!(
                lid(&m).rotation().dot(before.rotation()).abs() < 0.1,
                "{label} {k}: {flips:?} {before:?} {:?} {shown:?}",
                lid(&m)
            );
            flip(&mut m, k, label)?;
            assert_eq!(m.error(), None, "{label} {k} back");
        }
    }
    m.update(Message::FinishEdit)?;
    assert_eq!(m.error(), None);

    // Undone one by one, each pair takes the last away again.
    let held = m.workspace.parts["all.wpc"].operation("lid").cloned();
    let held = held.expect("the step");
    let hold = &held.downcast_ref::<AddPart>().expect("a part").args.hold;
    let one = hold.without(2).without(1);
    assert_eq!(one.mates[0].kind, JointKind::Fastened);
    assert_eq!(one.mates[0].offset[..2], offset[..2], "where it was");
    Ok(())
}

#[test]
fn an_axis_stays_one_then_takes_an_offset_along_it_and_an_angle() -> anyhow::Result<()> {
    let mut m = placing()?;
    let face = |which: &str| side("body", which);
    let wall = workpiece_ops_testing::cylinder_wall("post");
    // Post to stub: concentric, turning, an arrow along the axis.
    let around = |r: f64, z: f64| {
        let a = (-60.0_f64).to_radians();
        [r * libm::cos(a), r * libm::sin(a), z]
    };
    click_on(&mut m, "base", &wall, around(0.3, 0.8))?;
    click_on(&mut m, "lid", &wall, around(0.15, 0.45))?;
    assert_eq!(kinds(&m), [JointKind::Revolute]);
    let on_axis = |m: &Model| {
        let pose = lid(m);
        let z = pose.axis(Axis::Z);
        let t = pose.translation();
        assert!(
            t.truncate().length() < 1e-6 && z.truncate().length() < 1e-6,
            "{pose:?}"
        );
    };
    on_axis(&m);
    let before = lid(&m).translation().z;
    let (tip, way) = arrow(&m, "mate1");
    assert!(way.z.abs() > 1.0 - 1e-9);
    pull(&mut m, "mate1", tip, tip + way * 0.5)?;
    let off = mates(&m)[0].offset[2];
    assert!(off > 0.2, "{off}");
    assert!((lid(&m).translation().z - before - off * way.z).abs() < 1e-6);
    on_axis(&m);

    // A face across the axis: still revolute, and where along it is the
    // second's offset.
    click_on(&mut m, "base", &face("top"), [0.8, -0.8, 0.25])?;
    click_on(&mut m, "lid", &face("top"), [0.35, -0.3, 0.2])?;
    assert_eq!(kinds(&m), [JointKind::Revolute, JointKind::Planar]);
    assert_eq!(m.error(), None);
    on_axis(&m);
    let top = lid(&m).transform_point(Point3::new(0.0, 0.0, 0.2));
    assert!((top.z - 0.25).abs() < 1e-6, "{top}");
    assert!(
        !m.session()
            .expect("an edit")
            .visualization
            .handles
            .contains_key("mate1"),
        "one arrow along the axis, not two"
    );
    let (tip, way) = arrow(&m, "mate2");
    pull(&mut m, "mate2", tip, tip + way * 0.4)?;
    let off = mates(&m)[1].offset[2];
    assert!(off > 0.1);
    let top = lid(&m).transform_point(Point3::new(0.0, 0.0, 0.2));
    assert!((top.z - 0.25 - off).abs() < 1e-6, "{top} {off}");

    // Turned over by its axis, the face goes along, and back.
    let up = lid(&m).axis(Axis::Z).z;
    flip(&mut m, 0, "With")?;
    assert_eq!(m.error(), None);
    on_axis(&m);
    assert!((lid(&m).axis(Axis::Z).z + up).abs() < 1e-6, "turned over");
    flip(&mut m, 1, "With")?;
    assert_eq!(m.error(), None);
    assert!((lid(&m).axis(Axis::Z).z - up).abs() < 1e-6, "and back");

    // A face along the axis: how it is turned, by a ring.
    click_on(&mut m, "base", &face("left"), [-0.8, -1.0, 0.0])?;
    click_on(&mut m, "lid", &face("left"), [0.2, -0.4, 0.0])?;
    assert_eq!(
        kinds(&m),
        [JointKind::Revolute, JointKind::Planar, JointKind::Angular]
    );
    assert_eq!(m.error(), None);
    on_axis(&m);
    // How far the lid's front is turned from the base's, or its back.
    let looks = |m: &Model| {
        let y = lid(m).axis(Axis::Y);
        let y = if mates(m)[2].flip_with { -y } else { y };
        libm::atan2(y.y, y.x).to_degrees() - 90.0
    };
    let near = |a: f64, b: f64| ((a - b + 540.0).rem_euclid(360.0) - 180.0).abs() < 1e-5;
    assert!(near(looks(&m), 0.0), "{}", looks(&m));
    assert!(matches!(
        m.session()
            .expect("an edit")
            .visualization
            .handles
            .get("mate3"),
        Some(Handle::Angular(_))
    ));
    // Typed, any angle: also past a quarter and half a turn.
    for angle in [30.0, 135.0, -100.0, 180.0] {
        let mut message = None;
        let view = View::new(&m);
        let dialog = view.edit_dialog.as_ref().expect("the dialog");
        dialog.fields().visit(&mut |w| {
            if let Widget::NumericInput(n) = w
                && n.label == "Angle (°)"
            {
                message = n.set(angle);
            }
        });
        m.update(message.expect("the angle's field"))?;
        assert_eq!(m.error(), None);
        on_axis(&m);
        let axis = arrow(&m, "mate1".replace('1', "2").as_str()).1;
        assert!(
            near(looks(&m) * axis.z.signum(), angle),
            "{angle}: {}",
            looks(&m)
        );
    }
    m.update(Message::FinishEdit)?;
    let joints = &m.viewport.shown.world.joints;
    let made: Vec<_> = joints.iter().map(|j| j.kind).collect();
    assert_eq!(
        made,
        [
            JointKind::Cylindrical,
            JointKind::Planar,
            JointKind::Angular
        ]
    );
    Ok(())
}

#[test]
fn the_joint_run_along_its_travel_is_clicked_in_the_view() -> anyhow::Result<()> {
    let mut m = hinged()?;
    // (Its limits: what makes it one to run.)
    let mut hinge = m.workspace.parts["hinged.wpc"]
        .operation("hinge")
        .and_then(|op| op.downcast_ref::<workpiece_ops_instances::Mate>())
        .cloned()
        .expect("the hinge");
    hinge.args.angle = Some([0.0, 60.0]);
    m.update(Message::ReplaceOperation {
        part: "hinged.wpc".into(),
        op: hinge.into(),
    })?;
    let display = |m: &Model| m.display.clone();
    let at = Vec3::ZERO;
    hover(&mut m, at)?;
    assert!(!matches!(
        m.viewport.hovered(),
        Some(Candidate::Joint { .. })
    ));
    m.update(Message::SetDisplay(Display {
        pointing: true,
        ..display(&m)
    }))?;
    hover(&mut m, at)?;
    assert!(
        matches!(m.viewport.hovered(), Some(Candidate::Joint { name, .. }) if name == "hinge"),
        "{:?}",
        m.viewport.hovered()
    );
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(display(&m).motion, Some((0, 0.5)));
    assert!(!display(&m).pointing, "one was asked for");
    // Beside them all: as it was.
    m.update(Message::SetDisplay(Display {
        pointing: true,
        ..display(&m)
    }))?;
    hover(&mut m, Vec3::new(-2.0, 2.0, 0.0))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(display(&m).motion, Some((0, 0.5)));
    assert!(!display(&m).pointing);
    Ok(())
}

#[test]
fn a_cutting_line_shows_in_the_view_clicked_on_the_sheet() -> anyhow::Result<()> {
    use workpiece_core::handles::{CanvasEvent, CanvasEventKind, CanvasView};
    use workpiece_core::math::Point2;
    use workpiece_ops_drawing::bench::{Selected, Tool};
    use workpiece_ops_drawing::sheet::ViewKind;
    let mut m = with_box()?;
    m.update(Message::AddOperation {
        part: "bolt".into(),
        op: workpiece_ops_drawing::Section {
            id: "cut".into(),
            args: workpiece_ops_drawing::SectionArgs {
                along: workpiece_ops_drawing::Along::Plane,
                plane: Some(workpiece_core::Reference::frame_axis("origin", Axis::X)),
                ..workpiece_ops_drawing::SectionArgs::default()
            },
        }
        .into(),
    })?;
    m.update(Message::FinishEdit)?;
    new_drawing(&mut m, "ISO A3, three views")?;
    let shown = sheet_shown(&m).expect("the sheet");
    let mut sheet = shown.sheet.clone();
    let mut view = sheet.view("front").expect("it").clone();
    view.id = "s".into();
    view.at = [330.0, 90.0];
    view.kind = ViewKind::Section {
        of: None,
        section: "cut".into(),
        letter: "A".into(),
        turn: 0.0,
    };
    sheet.views.push(view);
    m.update(shown.set(sheet))?;
    let shown = sheet_shown(&m).expect("the sheet");
    m.update(shown.state(|state| state.selected = Some(Selected::View("s".into()))))?;
    let pick = |m: &mut Model| -> anyhow::Result<()> {
        let view = View::new(m);
        let dialog = view.edit_dialog.as_ref().expect("the dialog");
        let mut message = None;
        dialog
            .inspector()
            .expect("the panel")
            .visit(&mut |w| match w {
                Widget::Button(b) if b.label == "Pick the view on the sheet" => {
                    message = Some(b.click());
                }
                Widget::Choice(c) => assert_ne!(c.label, "Cutting line in"),
                _ => {}
            });
        m.update(message.expect("the button"))
    };
    let click_at = |m: &mut Model, at: Point2| {
        m.update(Message::Board(CanvasEvent {
            kind: CanvasEventKind::Click,
            at,
            add: false,
            free: false,
            view: CanvasView {
                pixel: 0.5,
                ..CanvasView::default()
            },
        }))
    };
    let shows_in = |m: &Model| {
        let shown = sheet_shown(m).expect("the sheet");
        assert_eq!(shown.state.tool, Tool::Select);
        match &shown.sheet.view("s").expect("it").kind {
            ViewKind::Section { of, .. } => of.clone(),
            _ => panic!("no section"),
        }
    };
    let shown = sheet_shown(&m).expect("the sheet");
    let laid = |id: &str| shown.laid.views.iter().find(|v| v.id == id).expect("it");
    let able = laid("s").cut_shows_in.clone();
    let view = laid(able.first().expect("one sees the cut edge on")).centre;
    pick(&mut m)?;
    click_at(&mut m, view)?;
    assert_eq!(shows_in(&m), able.first().cloned());
    // Beside them: in none.
    pick(&mut m)?;
    click_at(&mut m, Point2::new(3.0, 3.0))?;
    assert_eq!(shows_in(&m), None);
    Ok(())
}
