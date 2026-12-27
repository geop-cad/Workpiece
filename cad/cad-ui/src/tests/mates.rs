//! A part placed by clicking: by one pair, a joint with the handles that
//! set how far off and how turned it holds the part; or the classic way,
//! by several, each holding one thing between two vertices, edges or
//! faces.

use super::*;
use workpiece_core::handles::Handle;
use workpiece_core::world::JointKind;
use workpiece_ops_instances::{Hold, Mating, Relating};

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

/// Chooses the option `option` of the choice `label` in the dialog (the
/// `nth` of that label).
fn choose(m: &mut Model, label: &str, nth: usize, option: &str) -> anyhow::Result<()> {
    let view = View::new(m);
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    let (mut seen, mut message, mut offered) = (0, None, Vec::new());
    dialog.fields().visit(&mut |w| {
        if let Widget::Choice(c) = w
            && c.label == label
            && c.options.iter().any(|o| o == option)
        {
            if seen == nth {
                let at = c.options.iter().position(|o| o == option);
                message = at.and_then(|i| c.set(i));
            }
            seen += 1;
        }
        if let Widget::Choice(c) = w {
            offered.push(c.options.clone());
        }
    });
    m.update(message.ok_or_else(|| anyhow::anyhow!("no {option}: {offered:?}"))?)
}

/// Types `value` into the number `label`.
fn enter(m: &mut Model, label: &str, value: f64) -> anyhow::Result<()> {
    let view = View::new(m);
    let mut message = None;
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    dialog.fields().visit(&mut |w| {
        if let Widget::NumericInput(n) = w
            && n.label == label
        {
            message = n.set(value);
        }
    });
    m.update(message.ok_or_else(|| anyhow::anyhow!("no field {label}"))?)
}

fn relations(m: &Model) -> Vec<Option<Relating>> {
    mates(m).iter().map(|mate| mate.relation).collect()
}

/// What the dialog says is wrong.
fn conflict(m: &Model) -> bool {
    let view = View::new(m);
    let mut said = false;
    let dialog = view.edit_dialog.as_ref().expect("the dialog");
    dialog.fields().visit(&mut |w| {
        said |= matches!(w, Widget::Label(l) if l.text.contains("cannot all hold"));
    });
    said
}

#[test]
fn by_its_mates_one_pair_is_a_joint_and_no_more_is_asked_for() -> anyhow::Result<()> {
    let mut m = placing()?;
    let face = |which: &str| side("body", which);
    // The pair fastens it: a gizmo sets the offset.
    click_on(&mut m, "base", &face("top"), [0.7, -0.7, 0.25])?;
    click_on(&mut m, "lid", &face("top"), [0.35, -0.3, 0.2])?;
    let made = mates(&m);
    assert_eq!((made.len(), made[0].kind), (1, JointKind::Fastened));
    assert_eq!(made[0].relation, None);
    assert!(
        (lid(&m).axis(Axis::Z) + Point3::Z).length() < 1e-6,
        "against"
    );
    assert_eq!(m.picking().cloned(), None, "one pair is all");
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
    let [u, v, w] = mates(&m)[0].offset;
    assert!(u.abs() + v.abs() > 0.1);
    let now = lid(&m).translation();
    // (Its origin is half its height over the base's top.)
    assert!(now.abs_diff_eq(Point3::new(u, v, 0.45 + w), 1e-6), "{now}");
    // A click on something else is no mate.
    hover(&mut m, Vec3::new(1.0, -0.6, 0.1))?;
    m.update(Message::Pointer(Pointer::Click { add: false }))?;
    assert_eq!(mates(&m).len(), 1);
    // There is one table for classic mates, none here.
    let tables = |m: &Model| {
        let view = View::new(m);
        let mut tables = Vec::new();
        let dialog = view.edit_dialog.as_ref().expect("the dialog");
        dialog.fields().visit(&mut |w| {
            if let Widget::Table(t) = w {
                tables.push(t.columns.clone());
            }
        });
        tables.iter().filter(|c| c[0] == "Onto").count()
    };
    assert_eq!(tables(&m), 0);
    // Held the classic way the pair holds only the planes; back again,
    // it is the joint it was.
    choose(&mut m, "", 0, "Classic")?;
    assert_eq!(relations(&m), [Some(Relating::Coincident)]);
    assert_eq!(tables(&m), 1);
    assert!(m.picking().is_some(), "the next is asked for");
    choose(&mut m, "", 0, "By its mates")?;
    assert_eq!(mates(&m), {
        let mut was = made.clone();
        was[0].offset = [u, v, w];
        was
    });
    Ok(())
}

#[test]
fn classic_mates_hold_faces_together_one_after_the_other() -> anyhow::Result<()> {
    let mut m = placing()?;
    let face = |which: &str| side("body", which);
    choose(&mut m, "", 0, "Classic")?;
    // Near a corner of the face, it is the face that is picked.
    click_on(&mut m, "base", &face("top"), [0.97, -0.97, 0.25])?;
    click_on(&mut m, "lid", &face("bottom"), [0.35, -0.3, -0.2])?;
    assert_eq!(relations(&m), [Some(Relating::Coincident)]);
    assert_eq!(
        mates(&m)[0].onto.as_ref().map(|a| a.snap.clone()),
        Some(workpiece_ops_instances::connector::Snap::FaceCentre)
    );
    // On the plane, and no further than it had to go.
    let lies = |m: &Model| {
        let pose = lid(m);
        assert!((pose.axis(Axis::Z) - Point3::Z).length() < 1e-6, "{pose:?}");
        assert!((pose.translation().z - 0.45).abs() < 1e-6, "{pose:?}");
    };
    lies(&m);
    assert!(
        (lid(&m).translation().x - 2.0).abs() < 1e-6,
        "{:?}",
        lid(&m)
    );

    // The second: the nearer way round, so flush here.
    click_on(&mut m, "base", &face("front"), [1.0, -0.6, 0.1])?;
    assert_eq!(mates(&m).len(), 2, "a click started the next");
    let own = [0.5, 0.1, 0.0];
    let there = lid(&m).transform_point(Point3::from_array(own));
    hover(&mut m, there.as_vec3())?;
    assert!(!m.joint_preview().is_empty(), "where it would go");
    click_on(&mut m, "lid", &face("front"), own)?;
    assert_eq!(m.error(), None);
    assert_eq!(relations(&m), [Some(Relating::Coincident); 2]);
    lies(&m);
    let right = |m: &Model| lid(m).transform_point(Point3::new(0.5, 0.0, 0.0));
    assert!((right(&m).x - 1.0).abs() < 1e-6, "flush: {}", right(&m));

    // Made a distance, it is as far as it is, then as far as is typed,
    // or as the arrow is dragged.
    choose(&mut m, "Mate", 1, "Distance")?;
    assert!(mates(&m)[1].value.abs() < 1e-3);
    enter(&mut m, "Distance of mate 2", 0.3)?;
    assert!((right(&m).x - 1.3).abs() < 1e-6, "{}", right(&m));
    let (tip, way) = arrow(&m, "mate2");
    pull(&mut m, "mate2", tip, tip - way * 0.5)?;
    let off = mates(&m)[1].value;
    assert!(off < 0.0, "{off}");
    assert!((right(&m).x - 1.0 - off).abs() < 1e-6);
    lies(&m);

    // The third holds what is left; no click starts a fourth.
    click_on(&mut m, "base", &face("left"), [-0.8, -1.0, 0.0])?;
    click_on(&mut m, "lid", &face("left"), [0.1, -0.4, 0.0])?;
    assert_eq!(relations(&m)[2], Some(Relating::Coincident));
    assert_eq!(m.picking().cloned(), None, "it is held");
    let side = lid(&m).transform_point(Point3::new(0.0, -0.4, 0.0));
    assert!((side.y + 1.0).abs() < 1e-6, "{side}");
    assert!(!conflict(&m));
    // Turned over, another goes over with it: it is held still.
    for k in 0..3 {
        let before = lid(&m);
        flip(&mut m, k, "With")?;
        assert!(!conflict(&m), "{k}");
        assert!(lid(&m).rotation().dot(before.rotation()).abs() < 0.1, "{k}");
        flip(&mut m, k, "With")?;
        assert!(!conflict(&m), "{k} back");
    }

    // A fourth by the button; one that cannot hold beside them says so,
    // and is deleted by its cross.
    let press = |m: &mut Model, icon: &str| -> anyhow::Result<()> {
        let view = View::new(m);
        let mut message = None;
        let dialog = view.edit_dialog.as_ref().expect("the dialog");
        dialog.fields().visit(&mut |w| {
            if let Widget::ToolButton(b) = w
                && b.icon == icon
            {
                message = b.click();
            }
        });
        m.update(message.ok_or_else(|| anyhow::anyhow!("no {icon}"))?)
    };
    press(&mut m, "mate-add")?;
    click_on(&mut m, "base", &face("back"), [-1.0, -0.6, 0.1])?;
    let own = lid(&m).transform_point(Point3::new(-0.5, 0.1, 0.0));
    let _ = own;
    click_on(&mut m, "lid", &face("back"), [-0.5, 0.1, 0.0])?;
    assert_eq!(mates(&m).len(), 4);
    assert!(conflict(&m));
    press(&mut m, "mate-remove")?;
    assert_eq!(mates(&m).len(), 3);
    assert!(!conflict(&m));
    m.update(Message::FinishEdit)?;
    assert_eq!(m.error(), None);
    Ok(())
}

#[test]
fn classic_mates_hold_axes_angles_edges_and_corners() -> anyhow::Result<()> {
    let mut m = placing()?;
    let face = |which: &str| side("body", which);
    let wall = workpiece_ops_testing::cylinder_wall("post");
    choose(&mut m, "", 0, "Classic")?;
    let around = |r: f64, z: f64| {
        let a = (-60.0_f64).to_radians();
        [r * libm::cos(a), r * libm::sin(a), z]
    };
    // Post to stub: concentric, sliding along the axis still.
    click_on(&mut m, "base", &wall, around(0.3, 0.8))?;
    click_on(&mut m, "lid", &wall, around(0.15, 0.45))?;
    assert_eq!(relations(&m), [Some(Relating::Concentric)]);
    let on_axis = |m: &Model| {
        let pose = lid(m);
        let (z, t) = (pose.axis(Axis::Z), pose.translation());
        assert!(
            t.truncate().length() < 1e-6 && z.truncate().length() < 1e-6,
            "{pose:?}"
        );
    };
    on_axis(&m);
    assert!((lid(&m).translation().z - 0.1).abs() < 1e-6, "as high");
    // On the base, square to nothing yet.
    click_on(&mut m, "base", &face("top"), [0.8, -0.8, 0.25])?;
    click_on(&mut m, "lid", &face("top"), [0.35, -0.3, 0.2])?;
    on_axis(&m);
    let top = lid(&m).transform_point(Point3::new(0.0, 0.0, 0.2));
    assert!((top.z - 0.25).abs() < 1e-6, "{top}");
    // Two sides: at an angle, any typed.
    click_on(&mut m, "base", &face("left"), [-0.8, -1.0, 0.0])?;
    click_on(&mut m, "lid", &face("left"), [0.2, -0.4, 0.0])?;
    // (Coincident, they would have to be as far off the axis.)
    assert!(conflict(&m));
    choose(&mut m, "Mate", 2, "Parallel")?;
    assert!(!conflict(&m));
    let between = |m: &Model| {
        let y = lid(m).axis(Axis::Y) * if mates(m)[2].flip_with { -1.0 } else { 1.0 };
        libm::acos(y.dot(Point3::Y).clamp(-1.0, 1.0)).to_degrees()
    };
    assert!(between(&m).abs() < 1e-4, "{}", between(&m));
    choose(&mut m, "Mate", 2, "Perpendicular")?;
    assert!((between(&m) - 90.0).abs() < 1e-4, "{}", between(&m));
    choose(&mut m, "Mate", 2, "Angle")?;
    assert!((mates(&m)[2].value - 90.0).abs() < 1e-2);
    for angle in [30.0, 135.0, 0.0, 60.0, 180.0, 45.0] {
        enter(&mut m, "Angle of mate 3 (°)", angle)?;
        assert!(!conflict(&m), "{angle}");
        assert!(
            (between(&m) - angle).abs() < 1e-3,
            "{angle}: {}",
            between(&m)
        );
        on_axis(&m);
    }
    assert!(matches!(
        m.session()
            .expect("an edit")
            .visualization
            .handles
            .get("mate3"),
        Some(Handle::Angular(_))
    ));
    let kinds: Vec<_> = {
        m.update(Message::FinishEdit)?;
        let joints = &m.viewport.shown.world.joints;
        joints.iter().map(|j| j.kind).collect()
    };
    use workpiece_core::world::Holds::{Line, Plane};
    assert_eq!(
        kinds,
        [
            JointKind::Apart(Line, Line),
            JointKind::Apart(Plane, Plane),
            JointKind::Angled
        ]
    );
    Ok(())
}

#[test]
fn a_round_face_is_tangent_to_a_flat_and_to_a_round_one() -> anyhow::Result<()> {
    let wall = workpiece_ops_testing::cylinder_wall("post");
    let around = |r: f64, z: f64| {
        let a = (-60.0_f64).to_radians();
        [r * libm::cos(a), r * libm::sin(a), z]
    };
    // How far the stub's axis is from the post's, and from a plane.
    let mut m = placing()?;
    choose(&mut m, "", 0, "Classic")?;
    click_on(&mut m, "base", &wall, around(0.3, 0.8))?;
    click_on(&mut m, "lid", &wall, around(0.15, 0.45))?;
    choose(&mut m, "Mate", 0, "Tangent")?;
    assert_eq!(m.error(), None);
    let off = |m: &Model| lid(m).translation().truncate().length();
    assert!((off(&m) - 0.45).abs() < 1e-6, "beside it: {}", off(&m));
    flip(&mut m, 0, "With")?;
    assert!((off(&m) - 0.15).abs() < 1e-6, "in it: {}", off(&m));

    let mut m = placing()?;
    choose(&mut m, "", 0, "Classic")?;
    click_on(&mut m, "base", &side("body", "front"), [1.0, -0.6, 0.1])?;
    click_on(&mut m, "lid", &wall, around(0.15, 0.45))?;
    assert_eq!(relations(&m), [Some(Relating::Tangent)]);
    let pose = lid(&m);
    assert!((pose.translation().x - 1.15).abs() < 1e-6, "{pose:?}");
    assert!(pose.axis(Axis::Z).x.abs() < 1e-6, "{pose:?}");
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

#[test]
fn where_a_part_stands_that_can_still_turn_is_typed() -> anyhow::Result<()> {
    let mut m = placing()?;
    choose(&mut m, "", 0, "Classic")?;
    let wall = workpiece_ops_testing::cylinder_wall("post");
    let around = |r: f64, z: f64| {
        let a = (-60.0_f64).to_radians();
        [r * libm::cos(a), r * libm::sin(a), z]
    };
    let turned = |m: &Model| lid(m).euler_degrees()[2];
    // In line with the post it turns about it, and slides along it.
    click_on(&mut m, "base", &wall, around(0.3, 0.8))?;
    click_on(&mut m, "lid", &wall, around(0.15, 0.45))?;
    assert_eq!(relations(&m), [Some(Relating::Concentric)]);
    let (was, high) = (turned(&m), lid(&m).translation().z);
    enter(&mut m, "Turned to (°)", 40.0)?;
    enter(&mut m, "Along", 0.8)?;
    let (now, up) = (turned(&m), lid(&m).translation().z);
    assert!((now - was).abs() > 1.0 && (up - high).abs() > 0.01);
    enter(&mut m, "Turned to (°)", 65.0)?;
    enter(&mut m, "Along", 1.1)?;
    let by = (turned(&m) - now + 360.0) % 360.0;
    assert!((by - 25.0).abs() < 1e-6, "{by}");
    assert!((lid(&m).translation().z - up - 0.3).abs() < 1e-6);
    // Lying on the base it only turns.
    let face = |which: &str| side("body", which);
    click_on(&mut m, "base", &face("top"), [0.7, -0.7, 0.25])?;
    click_on(&mut m, "lid", &face("top"), [0.35, -0.3, 0.2])?;
    enter(&mut m, "Turned to (°)", 10.0)?;
    assert!(enter(&mut m, "Along", 0.0).is_err());
    Ok(())
}

#[test]
fn two_round_edges_are_held_centre_on_centre() -> anyhow::Result<()> {
    let mut m = placing()?;
    choose(&mut m, "", 0, "Classic")?;
    let rim = "post/end/e8";
    let around = |r: f64, z: f64| {
        let a = (-60.0_f64).to_radians();
        [r * libm::cos(a), r * libm::sin(a), z]
    };
    click_on(&mut m, "base", rim, around(0.3, 1.25))?;
    click_on(&mut m, "lid", rim, around(0.15, 0.7))?;
    assert_eq!(relations(&m), [Some(Relating::Concentric)]);
    choose(&mut m, "Mate", 0, "Centred")?;
    let centre = |m: &Model| lid(m).transform_point(Point3::new(0.0, 0.0, 0.7));
    let top = Point3::new(0.0, 0.0, 1.25);
    assert!(centre(&m).abs_diff_eq(top, 1e-6), "{}", centre(&m));
    // It turns every way about that: laid over, it stays there.
    let over = lid(&m).with_euler_degrees([50.0, 20.0, 0.0]);
    m.update(Message::Keep {
        part: "all.wpc".into(),
        id: "lid".into(),
        kept: workpiece_ops_instances::assembly::kept(&over),
    })?;
    assert!(centre(&m).abs_diff_eq(top, 1e-6), "{}", centre(&m));
    assert!(lid(&m).axis(Axis::Z).z < 0.95, "laid over");
    Ok(())
}

#[test]
fn an_angle_typed_a_key_at_a_time_is_where_it_ends_up() -> anyhow::Result<()> {
    let mut m = placing()?;
    choose(&mut m, "Constraint", 0, "Revolute: concentric, coincident")?;
    let rim = "post/end/e8";
    let around = |r: f64, z: f64| {
        let a = (-60.0_f64).to_radians();
        [r * libm::cos(a), r * libm::sin(a), z]
    };
    choose(&mut m, "Angle", 0, "Limited")?;
    enter(&mut m, "from", -135.0)?;
    enter(&mut m, "to", -45.0)?;
    click_on(&mut m, "base", rim, around(0.3, 1.25))?;
    click_on(&mut m, "lid", rim, around(0.15, 0.7))?;
    let stands = |m: &Model| {
        let view = View::new(m);
        let mut at = None;
        view.edit_dialog
            .as_ref()
            .expect("it")
            .fields()
            .visit(&mut |w| {
                if let Widget::NumericInput(n) = w
                    && n.label == "Turned to (°)"
                {
                    at = Some(n.value);
                }
            });
        at.expect("the field")
    };
    m.engine = workpiece_part::Engine::threaded(2);
    m.background = true;
    let wait = |m: &mut Model| {
        while m.poll() {
            std::thread::yield_now();
        }
    };
    // Whichever of the keys its build is waited for after.
    for waited in 0..64 {
        enter(&mut m, "Turned to (°)", -60.0)?;
        wait(&mut m);
        for (k, v) in [-9.0, -90.0, -90.0008].into_iter().enumerate() {
            enter(&mut m, "Turned to (°)", v)?;
            if waited >> k & 1 == 1 {
                wait(&mut m);
            }
            if waited >> (k + 3) & 1 == 1 {
                m.poll();
            }
        }
        wait(&mut m);
        m.update(Message::EndEdit)?;
        wait(&mut m);
        assert!(
            (stands(&m) + 90.0008).abs() < 1e-6,
            "{waited}: {}",
            stands(&m)
        );
    }
    Ok(())
}
