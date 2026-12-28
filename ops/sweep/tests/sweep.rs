//! What the operations of this crate make.

use workpiece_core::math::from_angle;
use workpiece_core::world::AreaPick;
use workpiece_ops_sketch::SketchArgs;
use workpiece_ops_sweep::ExtrudeArgs;
use workpiece_ops_sweep::RevolveArgs;
use workpiece_ops_sweep::{Extent, Extrude, Rail, Role, Section};
use workpiece_ops_testing::*;
use workpiece_shape::Combine;

#[test]
fn sketches_extrude_into_plates_with_holes() -> anyhow::Result<()> {
    let mut b = Standalone::new();
    let (lo, hi) = ([-2.0, -1.0], [2.0, 1.0]);
    sketch(&mut b, "s", xy(), Some((lo, hi)), &[([0.5, 0.0], 0.5)])?;
    let mut plate = ExtrudeArgs::of("plate", Some("s".into()), false);
    plate.args.distance = Measure::new(1.5);
    plate.apply(&mut b)?;
    check(&b);
    // Four sides, the hole's wall, and two ends; the circle inside the
    // rectangle is a hole.
    let topo = &b.world.topo;
    assert_eq!(topo.body_faces(body(&b, "plate")).map(|f| f.len()), Some(7));
    close(
        volume(topo, body(&b, "plate")),
        (8.0 - PI / 4.0) * 1.5,
        0.01,
    );
    assert!(topo.lookup("plate/start").is_some() && topo.lookup("plate/end").is_some());

    // Symmetric, and of the hole's area alone.
    let mut pin = ExtrudeArgs::of("pin", Some("s".into()), false);
    pin.args.combine = Combine::NewBody;
    let profile = &b.world.profiles["s"];
    let disk = (0..profile.regions.len())
        .min_by(|&x, &y| profile.regions[x].area.total_cmp(&profile.regions[y].area))
        .expect("an area");
    pin.args.areas = vec![AreaPick::Bounded(profile.anchors(disk))];
    pin.args.extent = Extent::Symmetric;
    pin.args.distance = Measure::new(4.0);
    pin.apply(&mut b)?;
    check(&b);
    // (As round as so small a rim is sampled: a facet two thousandths
    // off it at most.)
    close(volume(&b.world.topo, body(&b, "pin")), PI, 0.02);
    // A surface of it: the wall alone, or with its ends.
    for (id, caps, faces) in [("tube", false, 1), ("can", true, 3)] {
        let mut surface = ExtrudeArgs::of(id, Some("s".into()), true);
        surface.args.areas = vec![AreaPick::Bounded(b.world.profiles["s"].anchors(disk))];
        surface.args.caps = caps;
        surface.apply(&mut b)?;
        check(&b);
        let topo = &b.world.topo;
        assert_eq!(
            topo.body(body(&b, id)).map(|b| b.kind),
            Some(BodyKind::Sheet)
        );
        assert_eq!(topo.body_faces(body(&b, id)).map(|f| f.len()), Some(faces));
    }
    Ok(())
}

#[test]
fn extrusions_join_cut_and_stop_where_told() -> anyhow::Result<()> {
    let hole = |b: &mut Standalone, id: &str, set: &dyn Fn(&mut Extrude)| {
        base(b)?;
        // A circle on the top of the box (a face's sketch starts where
        // the world's origin falls on its plane, the world's x its x).
        let top = Reference::topology(block_face("base", "top"));
        sketch(b, "s", top, None, &[([0.5, 0.0], 0.5)])?;
        let mut op = ExtrudeArgs::of(id, Some("s".into()), false);
        op.args.distance = workpiece_core::Measure::new(1.0);
        set(&mut op);
        op.apply(b)?;
        check(b);
        anyhow::Ok(volume(&b.world.topo, body(b, "base")))
    };
    let disk = PI / 4.0;
    // A boss on it.
    let mut b = Standalone::new();
    let joined = hole(&mut b, "boss", &|op| op.args.combine = Combine::Join)?;
    close(joined, 32.0 + disk, 0.01);
    assert!(
        b.world.topo.lookup("boss").is_none(),
        "the boss is of the base now"
    );
    assert!(b.world.topo.lookup("boss/end").is_some());
    // A blind hole into it.
    let mut b = Standalone::new();
    let blind = hole(&mut b, "hole", &|op| {
        op.args.combine = Combine::Cut;
        op.args.flip = true;
    })?;
    close(blind, 32.0 - disk, 0.01);
    // Through all of it, and up to where it comes out: the same here.
    for extent in [Extent::ThroughAll, Extent::ToNext] {
        let mut b = Standalone::new();
        let through = hole(&mut b, "hole", &|op| {
            op.args.combine = Combine::Cut;
            op.args.flip = true;
            op.args.extent = extent;
        })?;
        close(through, 32.0 - 2.0 * disk, 0.01);
    }
    // Said the way that leads away from the box, a cut turns to go into
    // it: through all of it, or as deep as it is told.
    let mut b = Standalone::new();
    let turned = hole(&mut b, "hole", &|op| {
        op.args.combine = Combine::Cut;
        op.args.extent = Extent::ThroughAll;
    })?;
    close(turned, 32.0 - 2.0 * disk, 0.01);
    let mut b = Standalone::new();
    let turned = hole(&mut b, "hole", &|op| op.args.combine = Combine::Cut)?;
    close(turned, 32.0 - disk, 0.01);

    // With a tower standing on the box beside the hole, above the
    // sketch but not above the hole: through all still turns into the
    // box. And from a sketch in the middle of the box, through all goes
    // the way it is said (up: half the box), not both ways.
    let tower = |b: &mut Standalone| {
        let there = frame_at(b, "there", [-1.5, 0.0, 4.0]);
        block(b, "tower", &there, [1.0, 4.0, 6.0])
    };
    let mut b = Standalone::new();
    tower(&mut b)?;
    let turned = hole(&mut b, "hole", &|op| {
        op.args.combine = Combine::Cut;
        op.args.extent = Extent::ThroughAll;
    })?;
    close(turned, 32.0 - 2.0 * disk, 0.01);
    let mut b = Standalone::new();
    base(&mut b)?;
    sketch(&mut b, "mid", xy(), None, &[([0.5, 0.0], 0.5)])?;
    let mut through = ExtrudeArgs::of("through", Some("mid".into()), false);
    through.args.combine = Combine::Cut;
    through.args.extent = Extent::ThroughAll;
    through.apply(&mut b)?;
    close(volume(&b.world.topo, body(&b, "base")), 32.0 - disk, 0.01);

    // Half over the box's edge: half a hole, through the edge.
    let mut b = Standalone::new();
    base(&mut b)?;
    sketch(
        &mut b,
        "s",
        Reference::topology(block_face("base", "top")),
        None,
        &[([-1.5, -2.0], 0.5)],
    )?;
    let mut notch = ExtrudeArgs::of("notch", Some("s".into()), false);
    notch.args.flip = true;
    notch.args.distance = workpiece_core::Measure::new(1.0);
    notch.args.combine = Combine::Cut;
    notch.apply(&mut b)?;
    check(&b);
    close(
        volume(&b.world.topo, body(&b, "base")),
        32.0 - disk / 2.0,
        0.01,
    );
    Ok(())
}

#[test]
fn posts_reach_up_to_the_next_body() -> anyhow::Result<()> {
    for extent in [Extent::ToFace, Extent::ToNext] {
        let mut b = Standalone::new();
        base(&mut b)?;
        // A floor well below the box, and a post from it up to the box.
        let low = frame_at(&mut b, "low", [0.0, 0.0, -4.0]);
        block(&mut b, "floor", &low, [4.0, 4.0, 1.0])?;
        sketch(
            &mut b,
            "s",
            Reference::topology(block_face("floor", "top")),
            None,
            &[([0.5, 0.0], 0.5)],
        )?;
        let mut post = ExtrudeArgs::of("post", Some("s".into()), false);
        post.args.extent = extent;
        post.args.up_to = Some(Reference::topology(block_face("base", "bottom")));
        post.args.combine = Combine::Join;
        post.apply(&mut b)?;
        check(&b);
        // The floor, the post (from z = −3.5 to −1) and the box are one.
        let topo = &b.world.topo;
        assert!(topo.lookup("base").is_none() || topo.lookup("floor").is_none());
        let all: f64 = workpiece_core::world::topo::Topo::bodies(topo)
            .ids()
            .map(|id| volume(topo, id))
            .sum();
        close(all, 32.0 + 16.0 + 2.5 * PI / 4.0, 0.02);
        assert_eq!(topo.bodies().len(), 1);
    }
    Ok(())
}

#[test]
fn sketches_revolve_into_rings_and_combine() -> anyhow::Result<()> {
    let mut b = Standalone::new();
    // A rectangle beside the v axis, turned around it.
    sketch(&mut b, "s", xy(), Some(([1.0, 0.0], [2.0, 1.0])), &[])?;
    let mut ring = RevolveArgs::of("ring", Some("s".into()), false);
    ring.args.axis = Some(Reference::frame_axis(ORIGIN, Axis::Y));
    ring.apply(&mut b)?;
    check(&b);
    close(volume(&b.world.topo, body(&b, "ring")), 3.0 * PI, 0.05);
    // A quarter of it, either way and symmetric, with flat ends.
    for (id, flip, symmetric) in [
        ("q1", false, false),
        ("q2", true, false),
        ("q3", false, true),
    ] {
        let mut quarter = RevolveArgs::of(id, Some("s".into()), false);
        quarter.args.combine = Combine::NewBody;
        quarter.args.axis = Some(Reference::frame_axis(ORIGIN, Axis::Y));
        quarter.args.angle = Measure::new(90.0);
        quarter.args.flip = flip;
        quarter.args.symmetric = symmetric;
        quarter.apply(&mut b)?;
        check(&b);
        let topo = &b.world.topo;
        close(volume(topo, body(&b, id)), 0.75 * PI, 0.02);
        assert_eq!(topo.body_faces(body(&b, id)).map(|f| f.len()), Some(6));
    }
    // A groove turned into a block: planes and cylinders, so it cuts.
    let mut b = Standalone::new();
    block(&mut b, "block", ORIGIN, [6.0, 1.0, 6.0])?;
    sketch(&mut b, "s", xy(), Some(([1.0, 0.0], [2.0, 1.0])), &[])?;
    let mut groove = RevolveArgs::of("groove", Some("s".into()), false);
    groove.args.axis = Some(Reference::frame_axis(ORIGIN, Axis::Y));
    groove.args.combine = Combine::Cut;
    groove.apply(&mut b)?;
    check(&b);
    close(
        volume(&b.world.topo, body(&b, "block")),
        36.0 - 1.5 * PI,
        0.05,
    );
    Ok(())
}

#[test]
fn a_sketch_with_a_rotation_axis_is_turned_about_it() -> anyhow::Result<()> {
    use workpiece_core::math::Point2;
    use workpiece_core::{EditContext, Operation, Widget};
    let mut b = Standalone::new();
    // A rectangle from x = 1 to 2, and a rotation axis upright at x = 3:
    // a ring 1 to 2 off the axis, 1 high.
    let mut s = workpiece_ops_sketch::SketchArgs::new("s");
    s.args.plane = Some(xy());
    let corners = [[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0]]
        .map(|p| s.args.add_point(Point2::from_array(p)));
    for k in 0..4 {
        s.args.add_line(corners[k], corners[(k + 1) % 4]);
    }
    let through = s.args.add_point(Point2::new(3.0, 0.0));
    s.args.add_rotation_axis(through, Point2::Y);
    s.apply(&mut b)?;
    // Picked in its dialog, the sketch's one rotation axis is chosen.
    let picker = RevolveArgs::of("ring", None, false);
    let world = std::sync::Arc::new(b.world.clone());
    let cache = workpiece_core::Cache::default();
    let context = EditContext::standalone(&world, &cache);
    let mut picked = None;
    picker
        .args
        .visualize_edit(&context, &())
        .dialog
        .visit(&mut |w| {
            if let Widget::ReferenceInput(field) = w
                && field.label == "Sketch"
            {
                picked = Some(field.set(workpiece_core::Source::Profile("s".into())));
            }
        });
    let picked = picked.expect("a sketch field").args.expect("arguments");
    let drawn = workpiece_ops_sweep::drawn_axes(&b.world, "s");
    assert_eq!(drawn.len(), 1, "the sketch's one rotation axis is a datum");
    assert_eq!(
        picked.axis,
        Some(workpiece_core::Source::Datum(drawn[0].clone()).into())
    );
    let mut ring = picker;
    ring.args = picked;
    ring.apply(&mut b)?;
    check(&b);
    close(volume(&b.world.topo, body(&b, "ring")), 3.0 * PI, 0.05);
    Ok(())
}

#[test]
fn sketches_sweep_along_paths() -> anyhow::Result<()> {
    use workpiece_ops_sweep::{SweptLoft, SweptLoftArgs};
    let yz = || Reference::frame_axis(ORIGIN, Axis::X);
    // A square bar around a corner: as much as its centre line is long.
    let mut b = Standalone::new();
    sketch(
        &mut b,
        "section",
        yz(),
        Some(([-0.5, -0.5], [0.5, 0.5])),
        &[],
    )?;
    let mut path = SketchArgs::new("path");
    path.args.plane = Some(xy());
    let corners =
        [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0]].map(|p| path.args.add_point(Point2::from_array(p)));
    path.args.add_line(corners[0], corners[1]);
    path.args.add_line(corners[1], corners[2]);
    path.apply(&mut b)?;
    let sweep = |twist: f64| SweptLoft {
        id: "bar".into(),
        args: SweptLoftArgs {
            sections: vec![Section::of(Source::Profile("section".into()))],
            rails: vec![Rail {
                of: Source::Profile("path".into()).into(),
                also: Vec::new(),
                role: Role::Path,
            }],
            twist: Measure::new(twist),
            ..SweptLoftArgs::default()
        },
    };
    sweep(0.0).apply(&mut b)?;
    check(&b);
    close(volume(&b.world.topo, body(&b, "bar")), 7.0, 0.01);
    // As a surface: the four sides around the corner, no ends.
    let mut skin = sweep(0.0);
    skin.id = "skin".into();
    skin.args.surface = true;
    skin.apply(&mut b)?;
    check(&b);
    assert_eq!(
        b.world.topo.body(body(&b, "skin")).map(|b| b.kind),
        Some(BodyKind::Sheet)
    );
    let skin = workpiece_boolean::read_sheet(&b.world.topo, body(&b, "skin"))?;
    let area: f64 = (0..skin.faces.len())
        .map(|f| workpiece_boolean::face_area(&skin, f))
        .sum();
    close(area, 4.0 * 7.0, 1e-9);

    // A ring: a disk all the way around a circle through its middle.
    let mut b = Standalone::new();
    let xz = Reference::frame_axis(ORIGIN, Axis::Y);
    sketch(&mut b, "section", xz, None, &[([0.0, 0.0], 0.5)])?;
    sketch(&mut b, "path", xy(), None, &[([3.0, 0.0], 3.0)])?;
    sweep(0.0).apply(&mut b)?;
    check(&b);
    close(
        volume(&b.world.topo, body(&b, "bar")),
        2.0 * PI * 3.0 * PI * 0.25,
        0.1,
    );
    Ok(())
}

#[test]
fn sections_loft_into_solids() -> anyhow::Result<()> {
    use workpiece_core::math::Point3;
    use workpiece_core::world::topo::Curve3;
    use workpiece_shape::swept::{circle, polygon, through_sections};
    // The sides of an outline, at a height.
    let raised = |(sides, points): (
        workpiece_shape::swept::Sides,
        workpiece_shape::swept::Weighted,
    ),
                  z: f64| {
        let mut curves = Vec::new();
        let mut at = 0;
        for (degree, knots, count) in sides {
            let (p, w): (Vec<Point3>, Vec<f64>) = points[at..at + count]
                .iter()
                .map(|(p, w)| (Point3::new(p.x, p.y, z), *w))
                .unzip();
            curves.push(Curve3::new(degree, knots, p, Some(w))?);
            at += count;
        }
        anyhow::Ok(curves)
    };
    let square = |half: f64| {
        polygon(&[
            Point2::new(-half, -half),
            Point2::new(half, -half),
            Point2::new(half, half),
            Point2::new(-half, half),
        ])
    };
    let measured = |sections: &[Vec<Curve3>]| {
        let solid = through_sections("loft", sections, &Default::default())?;
        let mut topo = workpiece_core::world::Topo::new();
        let made = workpiece_boolean::write(&mut topo, &solid, "loft")?;
        assert_eq!(topo.validate(), Ok(()));
        anyhow::Ok(volume(&topo, made))
    };
    // A frustum of a pyramid, between two squares.
    let pyramid = measured(&[raised(square(2.0), 0.0)?, raised(square(1.0), 3.0)?])?;
    close(pyramid, 3.0 / 3.0 * (16.0 + 4.0 + 8.0), 0.01);
    // Square to round, and a pentagon to a square: their sides are not
    // of a kind, or not as many.
    let round = measured(&[
        raised(square(2.0), 0.0)?,
        raised(circle(Point2::ZERO, 1.0), 3.0)?,
    ])?;
    assert!(round > 3.0 * PI && round < pyramid + 4.0, "{round}");
    let five: Vec<Point2> = (0..5)
        .map(|k| from_angle(k as f64 * PI * 0.4) * 2.0)
        .collect();
    let mixed = measured(&[raised(polygon(&five), 0.0)?, raised(square(1.0), 3.0)?])?;
    assert!(mixed > 12.0 && mixed < 28.0, "{mixed}");
    // Smoothly through three: fuller than straight between them.
    let barrel = measured(&[
        raised(square(1.0), 0.0)?,
        raised(square(2.0), 2.0)?,
        raised(square(1.0), 4.0)?,
    ])?;
    let straight = 2.0 * 2.0 / 3.0 * (4.0 + 16.0 + 8.0);
    assert!(barrel > straight && barrel < 64.0, "{barrel}");
    Ok(())
}

#[test]
fn ribs_fill_in_to_the_body() -> anyhow::Result<()> {
    use workpiece_ops_sweep::{Rib, RibArgs};
    // An L of two boxes (a floor and a wall), and a line across its
    // corner in the plane y = 0: a triangular rib.
    let mut b = Standalone::new();
    for (id, at, size) in [
        ("floor", [0.0, 0.0, -0.5], [4.0, 2.0, 1.0]),
        ("wall", [-1.5, 0.0, 1.0], [1.0, 2.0, 2.0]),
    ] {
        let frame = frame_at(&mut b, &format!("{id}-frame"), at);
        block(&mut b, id, &frame, size)?;
    }
    // In the plane y = 0, from the wall's face (x = -1) at z = 1.5 to
    // the floor's top (z = 0) at x = 0.5.
    let world = &b.world;
    let plane = world.resolve(&Reference::<workpiece_core::world::DatumPlane>::frame_axis(
        ORIGIN,
        Axis::Y,
    ))?;
    let flat = |p: [f64; 3]| {
        let d = workpiece_core::math::Point3::from_array(p) - plane.origin();
        Point2::new(d.dot(plane.x_dir()), d.dot(plane.y_dir()))
    };
    let mut line = SketchArgs::new("line");
    line.args.plane = Some(Reference::frame_axis(ORIGIN, Axis::Y));
    let from = line.args.add_point(flat([-1.0, 0.0, 1.5]));
    let to = line.args.add_point(flat([0.5, 0.0, 0.0]));
    line.args.add_line(from, to);
    line.apply(&mut b)?;
    let before = 12.0;
    // (Whichever way it is told to grow, it grows towards the corner:
    // nothing stops it the other way.)
    let made = |flip: bool| -> anyhow::Result<Standalone> {
        let mut b = Standalone {
            world: b.world.clone(),
            ..Standalone::new()
        };
        Rib {
            id: "rib".into(),
            args: RibArgs {
                sketch: Some(Source::Profile("line".into()).into()),
                thickness: Measure::new(0.2),
                flip,
                target: workpiece_core::Targets::default(),
            },
        }
        .apply(&mut b)?;
        Ok(b)
    };
    made(true)?;
    let made = made(false)?;
    check(&made);
    // Its thickness is said across it.
    assert_eq!(made.world.annotations["rib/thickness"].text(), "0,2");
    close(
        volume(&made.world.topo, body(&made, "floor")) - before,
        0.5 * 1.5 * 1.5 * 0.2,
        1e-6,
    );
    Ok(())
}

#[test]
fn a_sketch_of_several_runs_makes_a_rib_to_each() -> anyhow::Result<()> {
    use workpiece_ops_sweep::{Rib, RibArgs};
    // A floor between two walls (x from -2 to -1 and from 1 to 2), the
    // floor's top at z = 0; lines in the plane y = 0 from one wall and
    // from the other down to the floor.
    let build = |lines: &[([f64; 2], [f64; 2])], steps: usize| -> anyhow::Result<f64> {
        let mut b = Standalone::new();
        for (id, at, size) in [
            ("floor", [0.0, 0.0, -0.5], [4.0, 2.0, 1.0]),
            ("left", [-1.5, 0.0, 1.0], [1.0, 2.0, 2.0]),
            ("right", [1.5, 0.0, 1.0], [1.0, 2.0, 2.0]),
        ] {
            let frame = frame_at(&mut b, &format!("{id}-frame"), at);
            block(&mut b, id, &frame, size)?;
        }
        let plane =
            b.world
                .resolve(&Reference::<workpiece_core::world::DatumPlane>::frame_axis(
                    ORIGIN,
                    Axis::Y,
                ))?;
        let flat = |p: [f64; 2]| {
            let d = workpiece_core::math::Point3::new(p[0], 0.0, p[1]) - plane.origin();
            Point2::new(d.dot(plane.x_dir()), d.dot(plane.y_dir()))
        };
        // One sketch of all the lines (one rib step), or one sketch to
        // each (one step each).
        let sketches: Vec<&[([f64; 2], [f64; 2])]> = if steps == 1 {
            vec![lines]
        } else {
            lines.chunks(1).collect()
        };
        for (k, group) in sketches.iter().enumerate() {
            let mut line = SketchArgs::new(format!("line{k}"));
            line.args.plane = Some(Reference::frame_axis(ORIGIN, Axis::Y));
            for (from, to) in *group {
                let (from, to) = (
                    line.args.add_point(flat(*from)),
                    line.args.add_point(flat(*to)),
                );
                line.args.add_line(from, to);
            }
            line.apply(&mut b)?;
            Rib {
                id: format!("rib{k}"),
                args: RibArgs {
                    sketch: Some(Source::Profile(format!("line{k}")).into()),
                    thickness: Measure::new(0.2),
                    flip: false,
                    target: workpiece_core::Targets::default(),
                },
            }
            .apply(&mut b)?;
        }
        check(&b);
        Ok(volume(&b.world.topo, body(&b, "floor")))
    };
    // Apart, and crossing each other (a web).
    for lines in [
        [([-1.0, 1.0], [-0.2, 0.0]), ([1.0, 1.0], [0.2, 0.0])],
        [([-1.0, 1.5], [0.5, 0.0]), ([1.0, 1.5], [-0.5, 0.0])],
    ] {
        let together = build(&lines, 1)?;
        let apart = build(&lines, 2)?;
        close(together, apart, 1e-6);
        assert!(together > 8.0 + 0.1, "the ribs are joined to the floor");
    }
    Ok(())
}

#[test]
fn a_bent_rib_fills_in_from_all_of_its_curves() -> anyhow::Result<()> {
    use workpiece_ops_sweep::{Rib, RibArgs};
    // A floor 4 × 2 × 1 (its top at z = 0), and on it in the plane
    // y = 0 a peak of two lines: from (-1, 0) up to (0, 3) and down to
    // (1, 0). The rib grows down from the peak to the floor: a triangle
    // 2 wide and 3 high, though the peak stands farther from the floor
    // than the lines' ends do.
    let mut b = Standalone::new();
    let frame = frame_at(&mut b, "floor-frame", [0.0, 0.0, -0.5]);
    block(&mut b, "floor", &frame, [4.0, 2.0, 1.0])?;
    let plane = b
        .world
        .resolve(&Reference::<workpiece_core::world::DatumPlane>::frame_axis(
            ORIGIN,
            Axis::Y,
        ))?;
    let flat = |p: [f64; 3]| {
        let d = workpiece_core::math::Point3::from_array(p) - plane.origin();
        Point2::new(d.dot(plane.x_dir()), d.dot(plane.y_dir()))
    };
    let mut peak = SketchArgs::new("peak");
    peak.args.plane = Some(Reference::frame_axis(ORIGIN, Axis::Y));
    let points =
        [[-1.0, 0.0, 0.0], [0.0, 0.0, 3.0], [1.0, 0.0, 0.0]].map(|p| peak.args.add_point(flat(p)));
    peak.args.add_line(points[0], points[1]);
    peak.args.add_line(points[1], points[2]);
    peak.apply(&mut b)?;
    let before = volume(&b.world.topo, body(&b, "floor"));
    Rib {
        id: "rib".into(),
        args: RibArgs {
            sketch: Some(Source::Profile("peak".into()).into()),
            thickness: Measure::new(0.2),
            flip: false,
            target: workpiece_core::Targets::default(),
        },
    }
    .apply(&mut b)?;
    check(&b);
    close(
        volume(&b.world.topo, body(&b, "floor")) - before,
        0.5 * 2.0 * 3.0 * 0.2,
        1e-6,
    );
    Ok(())
}

#[test]
fn sections_coil_around_an_axis() -> anyhow::Result<()> {
    use workpiece_ops_sweep::{SweptLoft, SweptLoftArgs};
    // A disk of radius 0.2 in the xz plane, 2 out along x, coiled three
    // turns about z with a pitch of 1: a spring.
    let mut b = Standalone::new();
    let side: Reference<workpiece_core::world::DatumPlane> = Reference::frame_axis(ORIGIN, Axis::Y);
    let plane = b.world.resolve(&side)?;
    let d = workpiece_core::math::Point3::new(2.0, 0.0, 0.0) - plane.origin();
    let at = [d.dot(plane.x_dir()), d.dot(plane.y_dir())];
    sketch(&mut b, "wire", side, None, &[(at, 0.2)])?;
    SweptLoft {
        id: "spring".into(),
        args: SweptLoftArgs {
            sections: vec![Section::of(Source::Profile("wire".into()))],
            coil: Some(Reference::frame_axis(ORIGIN, Axis::Z)),
            pitch: Measure::new(1.0),
            turns: Measure::new(3.0),
            ..SweptLoftArgs::default()
        },
    }
    .apply(&mut b)?;
    check(&b);
    let spring = workpiece_boolean::read(&b.world.topo, body(&b, "spring"))?;
    // The wire's section (seen along the helix: a little less than the
    // disk, which leans to it) along the helix's length.
    let turn = ((2.0 * PI * 2.0_f64).powi(2) + 1.0).sqrt();
    let lean = 2.0 * PI * 2.0 / turn;
    close(
        workpiece_boolean::measure(&spring).volume,
        PI * 0.04 * lean * 3.0 * turn,
        1e-3,
    );
    Ok(())
}

#[test]
fn surfaces_are_lofted_through_sketches_left_open() -> anyhow::Result<()> {
    use workpiece_core::math::Point3;
    use workpiece_ops_sweep::{SweptLoft, SweptLoftArgs};
    // An L of two lines (2 and 1 long), on the ground and again 3 up:
    // lofted as a surface, two walls 3 high — and nothing where the L
    // is open.
    let mut b = Standalone::new();
    let up = workpiece_core::Pose::from_translation(Point3::new(0.0, 0.0, 3.0));
    let frame = workpiece_core::world::DatumFrame::from_pose(up)?;
    b.world.datums.insert("up".into(), frame.into());
    for (id, plane) in [
        ("low", xy()),
        ("high", Reference::frame_axis("up", Axis::Z)),
    ] {
        let mut sketch = SketchArgs::new(id);
        sketch.args.plane = Some(plane);
        let args = &mut sketch.args;
        let corners =
            [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0]].map(|p| args.add_point(Point2::from_array(p)));
        args.add_line(corners[0], corners[1]);
        args.add_line(corners[1], corners[2]);
        sketch.apply(&mut b)?;
    }
    SweptLoft {
        id: "walls".into(),
        args: SweptLoftArgs {
            sections: vec![
                Section::of(Source::Profile("low".into())),
                Section::of(Source::Profile("high".into())),
            ],
            surface: true,
            ..SweptLoftArgs::default()
        },
    }
    .apply(&mut b)?;
    check(&b);
    let sheet = workpiece_boolean::read_sheet(&b.world.topo, body(&b, "walls"))?;
    assert_eq!(sheet.faces.len(), 2);
    let area: f64 = (0..2)
        .map(|f| workpiece_boolean::face_area(&sheet, f))
        .sum();
    close(area, 9.0, 1e-9);
    // Two splines that bend to different sides and run opposite ways:
    // the surface through them has each as an edge.
    for (id, plane, points) in [
        ("near", xy(), [[0.8, 1.8], [-0.3, 0.5], [0.1, -1.5]]),
        (
            "far",
            Reference::frame_axis("up", Axis::Z),
            [[-1.0, -1.4], [0.5, 0.5], [0.4, 2.2]],
        ),
    ] {
        let mut sketch = SketchArgs::new(id);
        sketch.args.plane = Some(plane);
        let control = points
            .map(|p| sketch.args.add_point(Point2::from_array(p)))
            .to_vec();
        sketch.args.add(Shape::Spline {
            control,
            degree: 3,
            knots: Vec::new(),
            weights: Vec::new(),
        });
        sketch.apply(&mut b)?;
    }
    SweptLoft {
        id: "wave".into(),
        args: SweptLoftArgs {
            sections: vec![
                Section::of(Source::Profile("near".into())),
                Section::of(Source::Profile("far".into())),
            ],
            surface: true,
            ..SweptLoftArgs::default()
        },
    }
    .apply(&mut b)?;
    check(&b);
    let sheet = workpiece_boolean::read_sheet(&b.world.topo, body(&b, "wave"))?;
    let mut on_edges = Vec::new();
    for edge in &sheet.edges {
        let (t0, t1) = edge.range;
        on_edges
            .extend((0..=200).map(|k| edge.curve.point_at(t0 + (t1 - t0) * f64::from(k) / 200.0)));
    }
    for (id, z) in [("near", 0.0), ("far", 3.0)] {
        let edge = &b.world.profiles[id].edges[0];
        for k in 0..=10 {
            let p = edge
                .curve
                .point_at(edge.t0 + (edge.t1 - edge.t0) * f64::from(k) / 10.0);
            let p = Point3::new(p.x, p.y, z);
            let off = on_edges
                .iter()
                .map(|q| q.distance(p))
                .fold(f64::INFINITY, f64::min);
            assert!(off < 0.03, "the surface is {off} off the curve of {id}");
        }
    }
    Ok(())
}

#[test]
fn solids_are_measured_with_their_centre_of_gravity() -> anyhow::Result<()> {
    // A cone on the origin: a third of its base times its height, and
    // balanced a quarter of the way up its axis.
    let mut b = Standalone::new();
    cone(&mut b, "cone", ORIGIN, 1.5, 0.0, 4.0)?;
    let m = workpiece_boolean::measure(&workpiece_boolean::read(&b.world.topo, body(&b, "cone"))?);
    close(m.volume, PI * 2.25 * 4.0 / 3.0, 1e-9);
    close(m.centre.x, 0.0, 1e-9);
    close(m.centre.y, 0.0, 1e-9);
    close(m.centre.z, 1.0, 1e-9);
    // The 4 × 4 × 2 box less a corner block: off centre by what is gone.
    let mut b = Standalone::new();
    base(&mut b)?;
    sketch(&mut b, "corner", xy(), Some(([0.0, 0.0], [2.0, 2.0])), &[])?;
    let mut cut = ExtrudeArgs::of("cut", Some("corner".into()), false);
    cut.args.extent = Extent::Symmetric;
    cut.args.distance = Measure::new(4.0);
    cut.args.combine = Combine::Cut;
    cut.apply(&mut b)?;
    let m = workpiece_boolean::measure(&workpiece_boolean::read(&b.world.topo, body(&b, "base"))?);
    close(m.volume, 24.0, 1e-9);
    close(m.centre.x, -8.0 / 24.0, 1e-9);
    close(m.centre.y, -8.0 / 24.0, 1e-9);
    close(m.centre.z, 0.0, 1e-9);
    Ok(())
}

#[test]
fn bodies_are_written_as_stl() -> anyhow::Result<()> {
    let mut b = Standalone::new();
    base(&mut b)?;
    let stl = workpiece_rasterize::tessellate::stl(&b.world.topo);
    let count = u32::from_le_bytes([stl[80], stl[81], stl[82], stl[83]]) as usize;
    assert_eq!((count, stl.len()), (12, 84 + 50 * 12));
    // Its triangles face out of the box: they enclose its volume.
    let number = |at: usize| {
        f64::from(f32::from_le_bytes([
            stl[at],
            stl[at + 1],
            stl[at + 2],
            stl[at + 3],
        ]))
    };
    let mut volume = 0.0;
    for k in 0..count {
        let corner = |c: usize| {
            let at = 84 + 50 * k + 12 * (c + 1);
            workpiece_core::math::Point3::new(number(at), number(at + 4), number(at + 8))
        };
        volume += corner(0).dot(corner(1).cross(corner(2))) / 6.0;
    }
    close(volume, 32.0, 1e-5);
    Ok(())
}

/// A sketch `id` on the plane of x and y: lines from point to point.
fn lines(b: &mut Standalone, id: &str, runs: &[&[[f64; 2]]]) -> anyhow::Result<()> {
    let mut sketch = workpiece_ops_sketch::SketchArgs::new(id);
    sketch.args.plane = Some(xy());
    for run in runs {
        // (A run that ends where it began closes.)
        let mut points = Vec::new();
        for (k, p) in run.iter().enumerate() {
            if k > 0 && *p == run[0] {
                points.push(points[0]);
            } else {
                points.push(sketch.args.add_point(Point2::from_array(*p)));
            }
        }
        for pair in points.windows(2) {
            sketch.args.add_line(pair[0], pair[1]);
        }
    }
    sketch.apply(b)
}

#[test]
fn curves_left_open_sweep_into_surfaces() -> anyhow::Result<()> {
    let mut b = Standalone::new();
    // A bent line; and a triangle with a line beside it.
    lines(&mut b, "bent", &[&[[1.0, 0.0], [2.0, 0.0], [2.0, 1.0]]])?;
    lines(
        &mut b,
        "both",
        &[
            &[[1.0, 0.0], [2.0, 0.0], [1.0, 1.0], [1.0, 0.0]],
            &[[3.0, 0.0], [3.0, 1.0]],
        ],
    )?;
    let faces = |b: &Standalone, id: &str| {
        let topo = &b.world.topo;
        assert_eq!(
            topo.body(body(b, id)).map(|b| b.kind),
            Some(BodyKind::Sheet)
        );
        topo.body_faces(body(b, id)).map(|f| f.len())
    };
    for (sketch, caps, wanted) in [("bent", false, 2), ("both", false, 4), ("both", true, 6)] {
        let id = format!("up-{sketch}-{caps}");
        let mut up = ExtrudeArgs::of(&*id, Some(sketch.into()), true);
        up.args.caps = caps;
        up.apply(&mut b)?;
        check(&b);
        assert_eq!(faces(&b, &id), Some(wanted), "{id}");
        let id = format!("around-{sketch}-{caps}");
        let mut around = RevolveArgs::of(&*id, Some(sketch.into()), true);
        around.args.axis = Some(Reference::frame_axis(ORIGIN, Axis::Y));
        around.args.angle = Measure::new(90.0);
        around.args.caps = caps;
        around.apply(&mut b)?;
        check(&b);
        assert_eq!(faces(&b, &id), Some(wanted), "{id}");
    }
    // A solid cannot be made of what does not close.
    assert!(
        ExtrudeArgs::of("no", Some("bent".into()), false)
            .apply(&mut b)
            .is_err()
    );
    Ok(())
}

#[test]
fn what_a_sweep_is_held_to_is_said_of_the_model_with_its_tolerance() -> anyhow::Result<()> {
    use workpiece_core::world::{Measured, Note};
    use workpiece_core::{Arguments, EditContext, Widget};
    use workpiece_notation::Tolerance;
    let mut b = Standalone::new();
    sketch(&mut b, "s", xy(), Some(([1.0, 0.0], [2.0, 1.0])), &[])?;
    // The distance is entered with its tolerance, in its field.
    let mut plate = ExtrudeArgs::of("plate", Some("s".into()), false);
    let (world, cache) = (std::sync::Arc::new(b.world.clone()), Default::default());
    let context = EditContext::standalone(&world, &cache);
    let mut entered = None;
    for field in plate.args.fields(&context) {
        field.visit(&mut |w| {
            if let Widget::NumericInput(input) = w
                && input.label == "Distance"
            {
                entered = input.enter("1.5 +0.2/-0.1");
            }
        });
    }
    plate.args = entered.expect("the distance's field");
    assert_eq!(plate.args.distance.to_string(), "1.5 +0.2/-0.1");
    plate.apply(&mut b)?;
    close(volume(&b.world.topo, body(&b, "plate")), 1.5, 0.01);
    // It is a dimension of the model: from the sketch as far up.
    let Note::Dimension {
        measured: Measured::Length { from, to, .. },
        value,
        tolerance,
        ..
    } = &b.world.annotations["plate/distance"].note
    else {
        anyhow::bail!("no length");
    };
    close(*value, 1.5, 1e-12);
    close((*to - *from).z, 1.5, 1e-12);
    let deviations = Tolerance::Deviations {
        upper: 0.2,
        lower: -0.1,
    };
    assert_eq!(*tolerance, deviations);
    // A part of a turn is one too; a whole turn is none.
    let mut ring = RevolveArgs::of("ring", Some("s".into()), false);
    ring.args.combine = Combine::NewBody;
    ring.args.axis = Some(Reference::frame_axis(ORIGIN, Axis::Y));
    ring.apply(&mut b)?;
    assert!(!b.world.annotations.contains_key("ring/angle"));
    let mut part = ring.clone();
    part.id = "part".into();
    part.args.angle = Measure::new(90.0).within(Tolerance::Symmetric(0.5));
    part.apply(&mut b)?;
    assert_eq!(b.world.annotations["part/angle"].text(), "90° ±0,5°");
    Ok(())
}

#[test]
fn a_round_topped_bar_is_cut_from_a_block_of_its_width() -> anyhow::Result<()> {
    use workpiece_core::math::Point2;
    // A block 2 × 1 × 3 on the plane of x and y, and through it along x
    // a bar as wide and as high, its top rounded: its flat sides and
    // its bottom lie in the block's, and its round top touches the
    // block's top along a line. What they share is the bar, 2 long —
    // the round top only touches that face; it does not lie on it.
    let mut b = Standalone::new();
    sketch(&mut b, "a", xy(), Some(([-1.0, -0.5], [1.0, 0.5])), &[])?;
    let mut block = ExtrudeArgs::of("block", Some("a".into()), false);
    block.args.combine = Combine::NewBody;
    block.args.distance = workpiece_core::Measure::new(3.0);
    block.apply(&mut b)?;
    let mut d = workpiece_ops_sketch::SketchArgs::new("d");
    d.args.plane = Some(Reference::frame_axis(ORIGIN, Axis::X));
    let at = |args: &mut workpiece_ops_sketch::SketchArgs, u: f64, v: f64| {
        args.add_point(Point2::new(u, v))
    };
    let (p0, p1) = (at(&mut d.args, -0.5, 0.0), at(&mut d.args, 0.5, 0.0));
    let (p2, p3) = (at(&mut d.args, 0.5, 2.5), at(&mut d.args, -0.5, 2.5));
    let centre = at(&mut d.args, 0.0, 2.5);
    d.args.add_line(p0, p1);
    d.args.add_line(p1, p2);
    d.args.add(workpiece_ops_sketch::Shape::Arc {
        center: centre,
        start: p2,
        end: p3,
    });
    d.args.add_line(p3, p0);
    d.apply(&mut b)?;
    let mut bar = ExtrudeArgs::of("bar", Some("d".into()), false);
    bar.args.combine = Combine::Intersect;
    bar.args.extent = Extent::Symmetric;
    bar.args.distance = workpiece_core::Measure::new(10.0);
    bar.apply(&mut b)?;
    check(&b);
    let solid = workpiece_boolean::read(&b.world.topo, body(&b, "block"))?;
    close(
        workpiece_boolean::measure(&solid).volume,
        2.0 * (2.5 + PI / 8.0),
        1e-9,
    );
    Ok(())
}

#[test]
fn cuts_to_the_next_face_take_all_of_the_wall_and_to_a_face_end_at_its_plane() -> anyhow::Result<()>
{
    // A ring (a box with a square hole through it), and across its top a
    // bar that reaches over both walls: cut to the next face, it takes
    // the bar's width out of both.
    let mut b = Standalone::new();
    base(&mut b)?;
    sketch(&mut b, "h", xy(), Some(([-1.0, -1.0], [1.0, 1.0])), &[])?;
    let mut hole = ExtrudeArgs::of("hole", Some("h".into()), false);
    hole.args.combine = Combine::Cut;
    hole.args.extent = Extent::ThroughBoth;
    hole.apply(&mut b)?;
    let ring = 32.0 - 8.0;
    close(volume(&b.world.topo, body(&b, "base")), ring, 1e-9);
    let top = Reference::topology(block_face("base", "top"));
    sketch(&mut b, "s", top, Some(([-3.0, -0.25], [3.0, 0.25])), &[])?;
    let mut slot = ExtrudeArgs::of("slot", Some("s".into()), false);
    slot.args.combine = Combine::Cut;
    slot.args.extent = Extent::ToNext;
    slot.apply(&mut b)?;
    check(&b);
    // (Each wall is 1 thick and 2 high, the bar half wide.)
    close(
        volume(&b.world.topo, body(&b, "base")),
        ring - 2.0 * 1.0,
        1e-9,
    );
    // From the bottom plane of a box up to its own top face: to that
    // plane, whichever way it is said.
    for flip in [false, true] {
        let mut b = Standalone::new();
        base(&mut b)?;
        let under = Reference::topology(block_face("base", "bottom"));
        sketch(&mut b, "s", under, None, &[([0.0, 0.0], 0.5)])?;
        let mut post = ExtrudeArgs::of("post", Some("s".into()), false);
        post.args.combine = Combine::NewBody;
        post.args.extent = Extent::ToFace;
        post.args.flip = flip;
        post.args.up_to = Some(Reference::topology(block_face("base", "top")));
        post.apply(&mut b)?;
        check(&b);
        close(
            volume(&b.world.topo, body(&b, "post")),
            PI * 0.25 * 2.0,
            0.01,
        );
    }
    Ok(())
}

#[test]
fn areas_are_picked_by_a_point_inside_them() -> anyhow::Result<()> {
    let mut b = Standalone::new();
    let (lo, hi) = ([-2.0, -1.0], [2.0, 1.0]);
    sketch(&mut b, "s", xy(), Some((lo, hi)), &[([0.5, 0.0], 0.5)])?;
    // The same, with a small circle drawn before the other: the curves'
    // ids shift.
    sketch(
        &mut b,
        "t",
        xy(),
        Some((lo, hi)),
        &[([-1.2, 0.0], 0.3), ([0.5, 0.0], 0.5)],
    )?;
    let disk = |b: &Standalone, s: &str| {
        let profile = &b.world.profiles[s];
        let around =
            workpiece_shape::sweep::region_at(profile, workpiece_core::math::Point2::new(0.5, 0.0));
        AreaPick::Bounded(profile.anchors(around.expect("the disk")))
    };
    let pin = |b: &mut Standalone, id: &str, s: &str, pick: AreaPick| {
        let mut pin = ExtrudeArgs::of(id, Some(s.into()), false);
        pin.args.combine = Combine::NewBody;
        pin.args.areas = vec![pick];
        pin.apply(b)?;
        check(b);
        anyhow::Ok(volume(&b.world.topo, body(b, id)))
    };
    let (big, small) = (PI * 0.25 * 10.0, PI * 0.09 * 10.0);
    // A point picks the disk around it in either sketch.
    close(
        pin(&mut b, "a", "s", AreaPick::inside(0.5, 0.0))?,
        big,
        0.05,
    );
    close(
        pin(&mut b, "b", "t", AreaPick::inside(0.5, 0.0))?,
        big,
        0.05,
    );
    // The boundary the disk had in the first names another curve in the
    // second: what a point is for.
    let by_boundary = disk(&b, "s");
    close(pin(&mut b, "c", "t", by_boundary)?, small, 0.05);
    // The plate around both holes, by a point in it.
    let plate = pin(&mut b, "d", "t", AreaPick::inside(1.5, 0.8))?;
    close(plate, (8.0 - PI * 0.25 - PI * 0.09) * 10.0, 0.1);
    // A point outside every area says so.
    let outside = pin(&mut b, "e", "s", AreaPick::inside(5.0, 5.0));
    let said = format!("{:#}", outside.expect_err("outside the sketch"));
    assert!(
        said.contains("no area of the sketch is around (5, 5)"),
        "{said}"
    );

    // Written as a point, or as anchors as before.
    let pick: AreaPick = serde_json::from_str(r#"{"inside": [0.5, 0.0]}"#)?;
    assert_eq!(pick, AreaPick::inside(0.5, 0.0));
    assert_eq!(serde_json::to_string(&pick)?, r#"{"inside":[0.5,0.0]}"#);
    let anchors: AreaPick = serde_json::from_str(r#"[{"entity": "e7", "left": true, "at": 0.5}]"#)?;
    assert!(matches!(anchors, AreaPick::Bounded(ref a) if a.len() == 1 && a[0].entity == "e7"));
    Ok(())
}

#[test]
fn surfaces_are_made_of_sketch_curves_picked_one_by_one() -> anyhow::Result<()> {
    use workpiece_core::{ReferenceKind, Source};
    let mut b = Standalone::new();
    // A triangle with a line beside it, at x = 3.
    lines(
        &mut b,
        "both",
        &[
            &[[1.0, 0.0], [2.0, 0.0], [1.0, 1.0], [1.0, 0.0]],
            &[[3.0, 0.0], [3.0, 1.0]],
        ],
    )?;
    let profile = &b.world.profiles["both"];
    let curve_at = |x: f64| {
        profile
            .edges
            .iter()
            .find(|e| {
                let (t0, t1) = (e.t0, e.t1);
                (e.curve.point_at(t0).x - x).abs() < 1e-9
                    && (e.curve.point_at(t1).x - x).abs() < 1e-9
            })
            .map(|e| Source::Profile(format!("both/{}", e.entity)))
            .expect("a curve there")
    };
    let (beside, upright) = (curve_at(3.0), curve_at(1.0));
    // Curves and points of a sketch are kinds of their own; the sketch
    // whole is not one of its curves.
    let world = &b.world;
    assert!(ReferenceKind::SketchCurve.accepts(world, &beside));
    assert!(!ReferenceKind::Profile.accepts(world, &beside));
    assert!(!ReferenceKind::SketchCurve.accepts(world, &Source::Profile("both".into())));
    let corner = Source::Profile(format!("both/{}", profile.vertices[0].name));
    assert!(ReferenceKind::SketchPoint.accepts(world, &corner));
    let faces = |b: &Standalone, id: &str| {
        let topo = &b.world.topo;
        topo.body_faces(body(b, id)).map(|f| f.len())
    };
    for (id, picked, wanted) in [
        ("one", vec![beside.clone()], 1),
        ("two", vec![beside.clone(), upright.clone()], 2),
    ] {
        let mut up = ExtrudeArgs::of(id, None, true);
        up.args.curves = picked.iter().cloned().map(Reference::new).collect();
        up.apply(&mut b)?;
        check(&b);
        assert_eq!(faces(&b, id), Some(wanted), "{id}");
        let turned = format!("{id}-turned");
        let mut around = RevolveArgs::of(&*turned, None, true);
        around.args.curves = picked.into_iter().map(Reference::new).collect();
        around.args.axis = Some(Reference::frame_axis(ORIGIN, Axis::Y));
        around.args.angle = Measure::new(90.0);
        around.apply(&mut b)?;
        check(&b);
        assert_eq!(faces(&b, &turned), Some(wanted), "{turned}");
    }
    // A point is no curve to sweep.
    let mut point = ExtrudeArgs::of("point", None, true);
    point.args.curves = vec![Reference::new(corner)];
    assert!(point.apply(&mut b).is_err());
    Ok(())
}

#[test]
fn sections_and_paths_are_sets_of_curves_picked_one_by_one() -> anyhow::Result<()> {
    use workpiece_ops_sweep::{SweptLoft, SweptLoftArgs};
    let yz = || Reference::frame_axis(ORIGIN, Axis::X);
    // The square bar around a corner, its section and its path each
    // picked as the sketches' curves one by one.
    let mut b = Standalone::new();
    sketch(
        &mut b,
        "section",
        yz(),
        Some(([-0.5, -0.5], [0.5, 0.5])),
        &[],
    )?;
    let mut path = SketchArgs::new("path");
    path.args.plane = Some(xy());
    let corners =
        [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0]].map(|p| path.args.add_point(Point2::from_array(p)));
    path.args.add_line(corners[0], corners[1]);
    path.args.add_line(corners[1], corners[2]);
    path.apply(&mut b)?;
    let curves = |b: &Standalone, sketch: &str| -> Vec<Reference<workpiece_core::Anything>> {
        let mut names: Vec<String> = b.world.profiles[sketch]
            .edges
            .iter()
            .map(|e| format!("{sketch}/{}", e.entity))
            .collect();
        names.dedup();
        names
            .into_iter()
            .map(|n| Source::Profile(n).into())
            .collect()
    };
    let (square, run) = (curves(&b, "section"), curves(&b, "path"));
    assert_eq!((square.len(), run.len()), (4, 2));
    let set = |all: &[Reference<workpiece_core::Anything>]| {
        let mut section = Section::of(all[0].source.clone());
        section.also = all[1..].to_vec();
        section
    };
    // (The path's curves picked in the other order: they are chained.)
    let along = Rail {
        of: run[1].clone(),
        also: vec![run[0].clone()],
        role: Role::Path,
    };
    SweptLoft {
        id: "bar".into(),
        args: SweptLoftArgs {
            sections: vec![set(&square)],
            rails: vec![along.clone()],
            ..SweptLoftArgs::default()
        },
    }
    .apply(&mut b)?;
    check(&b);
    close(volume(&b.world.topo, body(&b, "bar")), 7.0, 0.01);
    // Two sides of the square only, as a surface: those two swept, not
    // the sides that close them to sweep.
    SweptLoft {
        id: "half".into(),
        args: SweptLoftArgs {
            sections: vec![set(&square[..2])],
            rails: vec![along],
            surface: true,
            ..SweptLoftArgs::default()
        },
    }
    .apply(&mut b)?;
    check(&b);
    let half = workpiece_boolean::read_sheet(&b.world.topo, body(&b, "half"))?;
    let area: f64 = (0..half.faces.len())
        .map(|f| workpiece_boolean::face_area(&half, f))
        .sum();
    // (Two sides of the four; one round the outside of the corner is 8
    // long, one round its inside 6, one over or under it 7.)
    assert!(
        [13.0, 14.0, 15.0].iter().any(|a| (area - a).abs() < 0.05),
        "{area}"
    );
    // Curves that do not close make no solid.
    let open = SweptLoft {
        id: "open".into(),
        args: SweptLoftArgs {
            sections: vec![set(&square[..2])],
            rails: vec![Rail {
                of: run[0].clone(),
                also: vec![run[1].clone()],
                role: Role::Path,
            }],
            ..SweptLoftArgs::default()
        },
    };
    assert!(open.apply(&mut b).is_err());
    Ok(())
}

#[test]
fn sections_show_as_rows_that_are_taken_out_and_moved() -> anyhow::Result<()> {
    use workpiece_core::{EditContext, Operation, Widget};
    use workpiece_ops_sweep::{SweptLoft, SweptLoftArgs};
    let mut b = Standalone::new();
    sketch(&mut b, "a", xy(), Some(([0.0, 0.0], [1.0, 1.0])), &[])?;
    let curves: Vec<String> = {
        let mut names: Vec<String> = b.world.profiles["a"]
            .edges
            .iter()
            .map(|e| format!("a/{}", e.entity))
            .collect();
        names.dedup();
        names
    };
    // A sketch whole; three of its curves as one section; one curve.
    let mut set = Section::of(Source::Profile(curves[0].clone()));
    set.also = curves[1..3]
        .iter()
        .map(|c| Source::Profile(c.clone()).into())
        .collect();
    let args = SweptLoftArgs {
        sections: vec![
            Section::of(Source::Profile("a".into())),
            set,
            Section::of(Source::Profile(curves[3].clone())),
        ],
        ..SweptLoftArgs::default()
    };
    let world = std::sync::Arc::new(b.world.clone());
    let cache = workpiece_core::Cache::default();
    let context = EditContext::standalone(&world, &cache);
    let shown = SweptLoft {
        id: "s".into(),
        args: args.clone(),
    }
    .args
    .visualize_edit(&context, &());
    let mut list = None;
    shown.dialog.visit(&mut |w| {
        if let Widget::ReferenceList(l) = w
            && l.label.starts_with("Sections")
        {
            list = Some((l.set_captions.clone(), l.remove_set(1), l.move_set(2, 0)));
        }
    });
    let (captions, removed, moved) = list.expect("the sections' box");
    assert_eq!(captions, ["a", "3 edges", "1 edge"]);
    let removed = removed.expect("taken out").args.expect("args");
    assert_eq!(removed.sections.len(), 2);
    assert_eq!(
        removed.sections[1].of.source,
        Source::Profile(curves[3].clone())
    );
    let moved = moved.expect("moved").args.expect("args");
    assert_eq!(
        moved.sections[0].of.source,
        Source::Profile(curves[3].clone())
    );
    assert_eq!(moved.sections[1].of.source, Source::Profile("a".into()));
    Ok(())
}

/// How far `p` is from the faces of `solid`.
fn off_faces(solid: &workpiece_boolean::Solid, p: workpiece_core::math::Point3) -> f64 {
    solid
        .faces
        .iter()
        .map(|f| {
            let s = &f.surface;
            let ((u0, u1), (v0, v1)) = s.domain();
            let guess = workpiece_core::math::Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
            let mut best = f64::INFINITY;
            for gu in 0..=8 {
                for gv in 0..=8 {
                    let g = workpiece_core::math::Point2::new(
                        u0 + (u1 - u0) * f64::from(gu) / 8.0,
                        v0 + (v1 - v0) * f64::from(gv) / 8.0,
                    );
                    let (uv, _) = workpiece_boolean::geometry::foot(s, p, g);
                    best = best.min(s.point_at(uv.x, uv.y).distance(p));
                }
            }
            let _ = guess;
            best
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn guides_shape_lofts_through_closed_and_open_sections_smoothly() -> anyhow::Result<()> {
    use workpiece_core::math::Point3;
    use workpiece_core::world::topo::Curve3;
    use workpiece_shape::swept::{Shaping, circle, through_open_sections, through_sections};
    // Two circles of radius 1, at heights 0 and 3; two guides bulging out
    // to 1.5 from the axis halfway up, on either side.
    let raised = |z: f64| -> anyhow::Result<Vec<Curve3>> {
        let (sides, points) = circle(Point2::ZERO, 1.0);
        let mut curves = Vec::new();
        let mut at = 0;
        for (degree, knots, count) in sides {
            let (p, w): (Vec<Point3>, Vec<f64>) = points[at..at + count]
                .iter()
                .map(|(p, w)| (Point3::new(p.x, p.y, z), *w))
                .unzip();
            curves.push(Curve3::new(degree, knots, p, Some(w))?);
            at += count;
        }
        Ok(curves)
    };
    let bulge = |x: f64| {
        Curve3::new(
            2,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![
                Point3::new(x, 0.0, 0.0),
                Point3::new(2.0 * x, 0.0, 1.5),
                Point3::new(x, 0.0, 3.0),
            ],
            None,
        )
    };
    let how = Shaping {
        ends: [None, None],
        guides: vec![vec![bulge(1.0)?], vec![bulge(-1.0)?]],
    };
    let solid = through_sections("barrel", &[raised(0.0)?, raised(3.0)?], &how)?;
    let mut topo = workpiece_core::world::Topo::new();
    let made = workpiece_boolean::write(&mut topo, &solid, "barrel")?;
    assert_eq!(topo.validate(), Ok(()));
    // Through the guides, all along them.
    for g in [bulge(1.0)?, bulge(-1.0)?] {
        for k in 1..10 {
            let p = g.point_at(f64::from(k) / 10.0);
            let off = off_faces(&solid, p);
            assert!(off < 1e-5, "{p} is {off} off the loft");
        }
    }
    // Fuller than the cylinder between the circles.
    let v = volume(&topo, made);
    assert!(v > 3.0 * PI * 1.05 && v < 3.0 * PI * 2.25, "{v}");

    // Open: two straight sections, the guides along their ends arching
    // up — a Coons patch: through all four, and bent no more than they.
    let line = |a: Point3, b: Point3| Curve3::line(a, b);
    let arch = |x: f64, h: f64| {
        Curve3::new(
            2,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![
                Point3::new(x, 0.0, 0.0),
                Point3::new(x, 2.0, 2.0 * h),
                Point3::new(x, 4.0, 0.0),
            ],
            None,
        )
    };
    let runs = vec![
        (
            vec![line(Point3::ZERO, Point3::new(4.0, 0.0, 0.0))?],
            Point3::Z,
        ),
        (
            vec![line(
                Point3::new(0.0, 4.0, 0.0),
                Point3::new(4.0, 4.0, 0.0),
            )?],
            Point3::Z,
        ),
    ];
    let how = Shaping {
        ends: [None, None],
        guides: vec![vec![arch(0.0, 1.0)?], vec![arch(4.0, 2.0)?]],
    };
    let sheet = through_open_sections("patch", &runs, &how)?;
    for g in [arch(0.0, 1.0)?, arch(4.0, 2.0)?] {
        for k in 1..10 {
            let p = g.point_at(f64::from(k) / 10.0);
            assert!(off_faces(&sheet, p) < 1e-5, "{p}");
        }
    }
    // Across, halfway: as high as the two arches' middles blend there
    // (1 and 2: 1.5 in the middle), and straight between them.
    let s = &sheet.faces[0].surface;
    let mid = Point3::new(2.0, 2.0, 1.5);
    assert!(off_faces(&sheet, mid) < 1e-6, "the middle");
    let _ = s;
    Ok(())
}

/// A sketch of one line, in the XY plane.
fn line(b: &mut Standalone, id: &str, from: [f64; 2], to: [f64; 2]) -> anyhow::Result<()> {
    let mut s = SketchArgs::new(id);
    s.args.plane = Some(xy());
    let a = s.args.add_point(Point2::from_array(from));
    let c = s.args.add_point(Point2::from_array(to));
    s.args.add_line(a, c);
    s.apply(b)
}

#[test]
fn rails_turn_scale_and_reshape_the_section() -> anyhow::Result<()> {
    use workpiece_ops_sweep::{Sweep, SweepArgs};
    let yz = || Reference::frame_axis(ORIGIN, Axis::X);
    let mut b = Standalone::new();
    // A unit square with a corner on the path, which runs along X; the
    // first rail starts at the next corner and goes off to twice as far.
    sketch(&mut b, "section", yz(), Some(([0.0, 0.0], [1.0, 1.0])), &[])?;
    line(&mut b, "path", [0.0, 0.0], [4.0, 0.0])?;
    // (The sketch on the YZ plane has its x along Y.)
    let y = 1.0;
    line(&mut b, "rail", [0.0, y], [4.0, 2.0 * y])?;
    let sweep = |id: &str, stretch: bool, rails: &[&str]| Sweep {
        id: id.into(),
        args: SweepArgs {
            section: vec![Reference::new(Source::Profile("section".into()))],
            path: vec![Reference::new(Source::Profile("path".into()))],
            rails: rails
                .iter()
                .map(|r| Reference::new(Source::Profile((*r).into())))
                .collect(),
            stretch,
            combine: Combine::NewBody,
            ..SweepArgs::default()
        },
    };
    // Turning only: the square all along.
    sweep("turned", false, &["rail"]).apply(&mut b)?;
    check(&b);
    close(volume(&b.world.topo, body(&b, "turned")), 4.0, 0.02);
    // Turning and scaling: from one to two on a side.
    sweep("scaled", true, &["rail"]).apply(&mut b)?;
    check(&b);
    close(
        volume(&b.world.topo, body(&b, "scaled")),
        4.0 * 7.0 / 3.0,
        0.05,
    );
    Ok(())
}

#[test]
fn points_line_up_where_the_sections_go_to_each_other() -> anyhow::Result<()> {
    use workpiece_ops_sweep::{Loft, LoftArgs};
    let mut b = Standalone::new();
    // Two squares of 2, 3 apart: straight between them, a block.
    sketch(&mut b, "low", xy(), Some(([-1.0, -1.0], [1.0, 1.0])), &[])?;
    let up = frame_at(&mut b, "up", [0.0, 0.0, 3.0]);
    let high = Reference::frame_axis(&up, Axis::Z);
    sketch(&mut b, "high", high, Some(([-1.0, -1.0], [1.0, 1.0])), &[])?;
    let loft = |id: &str, points: Vec<Vec<f64>>| Loft {
        id: id.into(),
        args: LoftArgs {
            sections: ["low", "high"]
                .map(|s| Section::of(Source::Profile(s.into())))
                .to_vec(),
            points,
            combine: Combine::NewBody,
            ..LoftArgs::default()
        },
    };
    loft("block", Vec::new()).apply(&mut b)?;
    check(&b);
    let block = volume(&b.world.topo, body(&b, "block"));
    close(block, 12.0, 0.01);
    // A point from a corner below to the next corner above: a quarter
    // turn, which pulls it in at the waist.
    loft("twisted", vec![vec![0.0, 0.25]]).apply(&mut b)?;
    check(&b);
    let twisted = volume(&b.world.topo, body(&b, "twisted"));
    assert!(twisted > 6.0 && twisted < 11.9, "{twisted}");
    Ok(())
}

#[test]
fn a_loft_runs_on_from_a_face_to_the_third_derivative() -> anyhow::Result<()> {
    use workpiece_ops_sweep::{Loft, LoftArgs, SectionEnd};
    // A cylinder of radius 2, and a circle of 1 above it: a surface
    // lofted from the cylinder's top edge, held to its wall at G3, leaves
    // the wall straight up, as the wall goes.
    let mut b = Standalone::new();
    cylinder(&mut b, "can", ORIGIN, 2.0, 4.0)?;
    // (The rim: a circle sketched on the top, as large as the can.)
    let rim = frame_at(&mut b, "rim", [0.0, 0.0, 4.0]);
    sketch(
        &mut b,
        "top",
        Reference::frame_axis(&rim, Axis::Z),
        None,
        &[([0.0, 0.0], 2.0)],
    )?;
    let up = frame_at(&mut b, "up", [0.0, 0.0, 9.0]);
    sketch(
        &mut b,
        "small",
        Reference::frame_axis(&up, Axis::Z),
        None,
        &[([0.0, 0.0], 1.0)],
    )?;
    let mut from = Section::of(Source::Profile("top".into()));
    from.end = SectionEnd::Flow;
    from.face = Some(Source::Topology(cylinder_wall("can")).into());
    Loft {
        id: "neck".into(),
        args: LoftArgs {
            sections: vec![from, Section::of(Source::Profile("small".into()))],
            surface: true,
            joined: workpiece_shape::bodies::Joined::New,
            ..LoftArgs::default()
        },
    }
    .apply(&mut b)?;
    check(&b);
    let neck = workpiece_boolean::read_sheet(&b.world.topo, body(&b, "neck"))?;
    // Its surface: of degree four along at least (three derivatives held
    // at one end, as well as through the two sections), and leaving the
    // rim straight up all around.
    let face = neck
        .faces
        .iter()
        .find(|f| f.surface.degrees().0 >= 4 || f.surface.degrees().1 >= 4)
        .expect("a face of degree four along");
    let s = &face.surface;
    let ((u0, u1), (v0, v1)) = s.domain();
    let along_v = s.degrees().1 >= 4;
    for k in 0..8 {
        let a = f64::from(k) / 8.0;
        let (p, du, dv) = if along_v {
            s.derivatives_at(u0 + (u1 - u0) * a, v0)
        } else {
            s.derivatives_at(u0, v0 + (v1 - v0) * a)
        };
        let way = if along_v { dv } else { du }.normalize();
        assert!((p.z - 2.0).abs() < 1e-3 || (p.z - 4.0).abs() < 1e-3, "{p}");
        assert!(way.z.abs() > 0.999, "{way}");
    }
    Ok(())
}

#[test]
fn an_extrusion_starts_off_its_sketch_and_ends_where_it_is_said_from_there() -> anyhow::Result<()> {
    let mut b = Standalone::new();
    sketch(&mut b, "s", xy(), Some(([-2.0, -2.0], [2.0, 2.0])), &[])?;
    let volume = |b: &Standalone, id: &str| -> anyhow::Result<(f64, f64, f64)> {
        let solid = workpiece_boolean::read(&b.world.topo, body(b, id))?;
        let (lo, hi) = solid.extent();
        Ok((workpiece_boolean::measure(&solid).volume, lo.z, hi.z))
    };
    let near = |(v, lo, hi): (f64, f64, f64), want: (f64, f64, f64)| {
        let off = (v - want.0)
            .abs()
            .max((lo - want.1).abs())
            .max((hi - want.2).abs());
        assert!(off < 1e-6, "{:?}, not {want:?}", (v, lo, hi));
    };
    // One way more than the other.
    let mut both = ExtrudeArgs::of("both", Some("s".into()), false);
    both.args.start = Measure::new(-1.0);
    both.args.distance = Measure::new(4.0);
    both.args.combine = Combine::NewBody;
    both.apply(&mut b)?;
    near(volume(&b, "both")?, (64.0, -1.0, 3.0));
    // Off the sketch, against its normal: from there on.
    let mut off = ExtrudeArgs::of("off", Some("s".into()), false);
    off.args.start = Measure::new(5.0);
    off.args.distance = Measure::new(2.0);
    off.args.flip = true;
    off.args.combine = Combine::NewBody;
    off.apply(&mut b)?;
    near(volume(&b, "off")?, (32.0, -7.0, -5.0));
    // From between the two, up to the face of one.
    let mut up = ExtrudeArgs::of("up", Some("s".into()), false);
    up.args.start = Measure::new(4.0);
    up.args.extent = Extent::ToFace;
    up.args.up_to = Some(workpiece_core::Source::Topology("both/start".into()).into());
    up.args.flip = true;
    up.args.combine = Combine::NewBody;
    up.apply(&mut b)?;
    near(volume(&b, "up")?, (48.0, -4.0, -1.0));
    check(&b);
    // One that says nothing of it is written as before.
    let plain = ExtrudeArgs::of("plain", Some("s".into()), false);
    let text = serde_json::to_string(&plain)?;
    assert!(!text.contains("start"), "{text}");
    Ok(())
}

#[test]
fn a_flat_face_is_pulled_out_the_way_it_looks() -> anyhow::Result<()> {
    let mut b = Standalone::new();
    sketch(&mut b, "s", xy(), Some(([-2.0, -2.0], [2.0, 2.0])), &[])?;
    let mut block = ExtrudeArgs::of("block", Some("s".into()), false);
    block.args.distance = Measure::new(3.0);
    block.apply(&mut b)?;
    // The bottom, which looks down: joined on there.
    let pull = Extrude {
        id: "pull".into(),
        args: ExtrudeArgs {
            curves: vec![workpiece_core::Source::Topology("block/start".into()).into()],
            distance: Measure::new(2.0),
            ..ExtrudeArgs::default()
        },
    };
    pull.apply(&mut b)?;
    check(&b);
    let solid = workpiece_boolean::read(&b.world.topo, body(&b, "block"))?;
    let (lo, hi) = solid.extent();
    assert!((lo.z + 2.0).abs() < 1e-6 && (hi.z - 3.0).abs() < 1e-6);
    let volume = workpiece_boolean::measure(&solid).volume;
    assert!((volume - 80.0).abs() < 1e-9, "{volume}");
    Ok(())
}
