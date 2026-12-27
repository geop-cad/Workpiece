//! A cable between two parts keeps its length as they move.

use std::sync::Arc;

use workpiece_core::math::Point3;
use workpiece_core::world::{Instance, World};
use workpiece_core::{Pose, Source, Standalone, Step};
use workpiece_ops_cable::{CableArgs, PortArgs, PortRef, Via};
use workpiece_ops_instances::Anchor;
use workpiece_ops_instances::assembly::{keep, settle};
use workpiece_ops_instances::connector::Snap;

/// A block 20 on a side with a port on its top, z up.
fn boxed() -> anyhow::Result<World> {
    let mut b = Standalone::new();
    workpiece_ops_testing::base(&mut b)?;
    let top = workpiece_ops_testing::frame_at(&mut b, "top", [10.0, 10.0, 20.0]);
    workpiece_ops_testing::block(&mut b, "box", "origin", [20.0, 20.0, 20.0])?;
    Step::with(
        "power",
        PortArgs {
            at: Some(Anchor {
                instance: Vec::new(),
                source: Source::Datum(top),
                snap: Snap::Datum,
            }),
            connector: "M12 4-pin".into(),
            lead: 15.0,
            ..PortArgs::default()
        },
    )
    .apply(&mut b)?;
    Ok(b.world)
}

#[test]
fn a_cable_runs_between_two_ports_keeps_its_length_and_bends_as_they_move() -> anyhow::Result<()> {
    let part = Arc::new(boxed()?);
    assert_eq!(part.ports["power"].connector, "M12 4-pin");
    let mut b = Standalone::new();
    for (name, x) in [("a", 0.0), ("b", 200.0)] {
        b.world.instances.insert(
            name.into(),
            Instance {
                pose: Pose::from_translation(Point3::new(x, 0.0, 0.0)),
                world: part.clone(),
                fixed: true,
                assembling: Default::default(),
            },
        );
    }
    let port = |of: &str| PortRef {
        instance: vec![of.into()],
        port: "power".into(),
    };
    let args = CableArgs {
        from: Some(port("a")),
        to: Some(port("b")),
        // Over a point 60 above the middle.
        via: vec![Via {
            instance: Vec::new(),
            face: String::new(),
            at: [110.0, 10.0, 80.0],
            centre: false,
            axis: [0.0, 0.0, 1.0],
            ..Via::default()
        }],
        diameter: 8.0,
        bend_radius: 40.0,
        ..CableArgs::default()
    };
    Step::with("supply", args).apply(&mut b)?;
    // (Where the parts are, as placing them keeps it.)
    keep(&mut b.cache, &b.world, &Default::default());
    settle(&mut b.world, &mut b.cache);
    let cable = &b.world.cables["supply"];
    assert_eq!(cable.lengths.len(), 2);
    let laid = cable.laid(&b.world).expect("laid");
    let cut: f64 = cable.lengths.iter().sum();
    assert!(
        (laid.length - cut).abs() < 0.02 * cut,
        "{} {cut}",
        laid.length
    );
    // It leaves each port straight up, for the connector's length.
    assert!(laid.line[1].abs_diff_eq(Point3::new(10.0, 10.0, 35.0), 1e-6));
    // The second box closer: the cable keeps its length, bowing out.
    b.world.instances.get_mut("b").expect("b").pose =
        Pose::from_translation(Point3::new(150.0, 0.0, 0.0));
    keep(&mut b.cache, &b.world, &Default::default());
    let moved = cable.laid(&b.world).expect("laid");
    assert!(
        (moved.length - cut).abs() < 0.02 * cut,
        "{} {cut}",
        moved.length
    );
    assert!(moved.stretched.is_empty());
    // Built again, it is cut as before, not again where it is now.
    let mut again = b.world.clone();
    settle(&mut again, &mut b.cache);
    assert_eq!(again.cables["supply"].lengths, cable.lengths);
    Ok(())
}

#[test]
fn a_cable_through_a_part_or_another_cable_is_said_and_one_against_them_is_not()
-> anyhow::Result<()> {
    use workpiece_ops_cable::{With, through};
    // Two boxes with ports on top, a third block between them that
    // reaches up as high as `top`.
    let of = |top: f64, twice: bool| -> anyhow::Result<World> {
        let part = Arc::new(boxed()?);
        let mut b = Standalone::new();
        workpiece_ops_testing::base(&mut b)?;
        workpiece_ops_testing::block(&mut b, "wall", "origin", [20.0, 40.0, top])?;
        let wall = Arc::new(std::mem::replace(&mut b, Standalone::new()).world);
        for (name, part, x) in [
            ("a", &part, 0.0),
            ("b", &part, 200.0),
            ("wall", &wall, 100.0),
        ] {
            b.world.instances.insert(
                name.into(),
                Instance {
                    pose: Pose::from_translation(Point3::new(x, 0.0, 0.0)),
                    world: part.clone(),
                    fixed: true,
                    assembling: Default::default(),
                },
            );
        }
        let port = |of: &str| PortRef {
            instance: vec![of.into()],
            port: "power".into(),
        };
        let args = CableArgs {
            from: Some(port("a")),
            to: Some(port("b")),
            via: vec![Via {
                at: [110.0, 10.0, 90.0],
                axis: [0.0, 0.0, 1.0],
                ..Via::default()
            }],
            diameter: 8.0,
            bend_radius: 20.0,
            ..CableArgs::default()
        };
        Step::with("supply", args.clone()).apply(&mut b)?;
        if twice {
            Step::with("again", args).apply(&mut b)?;
        }
        keep(&mut b.cache, &b.world, &Default::default());
        settle(&mut b.world, &mut b.cache);
        Ok(b.world)
    };
    assert_eq!(through(&of(50.0, false)?), []);
    let met = through(&of(200.0, false)?);
    let [one] = &met[..] else {
        panic!("{met:?}");
    };
    assert_eq!((one.cable.as_str(), one.plug), ("supply", false));
    assert!(matches!(&one.with, With::Body(part, _) if part == "wall"));
    assert!((15.0..40.0).contains(&one.length), "{met:?}");
    let met = through(&of(50.0, true)?);
    assert!(
        matches!(&met[..], [one] if matches!(one.with, With::Cable(_))),
        "{met:?}"
    );
    Ok(())
}

/// Two boxes with ports on top, 200 apart, and blocks — each from a corner,
/// so large — about them; and a cable from the one to the other, by nothing.
fn among(blocks: &[([f64; 3], [f64; 3])]) -> anyhow::Result<World> {
    let part = Arc::new(boxed()?);
    let mut placed = vec![
        ("a".to_owned(), [0.0; 3], part.clone()),
        ("b".to_owned(), [200.0, 0.0, 0.0], part),
    ];
    for (k, (at, size)) in blocks.iter().enumerate() {
        let mut b = Standalone::new();
        let middle = workpiece_ops_testing::frame_at(&mut b, "middle", size.map(|s| s / 2.0));
        workpiece_ops_testing::block(&mut b, "wall", &middle, *size)?;
        placed.push((format!("wall{k}"), *at, Arc::new(b.world)));
    }
    let mut b = Standalone::new();
    for (name, at, world) in placed {
        let placed = Instance {
            pose: Pose::from_translation(Point3::from_array(at)),
            world,
            fixed: true,
            assembling: Default::default(),
        };
        b.world.instances.insert(name, placed);
    }
    let port = |of: &str| PortRef {
        instance: vec![of.into()],
        port: "power".into(),
    };
    let args = CableArgs {
        from: Some(port("a")),
        to: Some(port("b")),
        diameter: 6.0,
        bend_radius: 15.0,
        ..CableArgs::default()
    };
    Step::with("supply", args).apply(&mut b)?;
    Ok(b.world)
}

#[test]
fn a_cable_finds_its_way_round_a_wall_and_goes_by_nothing_where_none_is() -> anyhow::Result<()> {
    use workpiece_core::world::{CablePoint, Through};
    use workpiece_ops_cable::{find, through};
    let clear = among(&[])?;
    assert_eq!(
        find(&clear, &clear.cables["supply"], "supply")?,
        Vec::<Point3>::new()
    );
    // (Wider to one side of the two than to the other.)
    let mut world = among(&[([100.0, -60.0, -50.0], [10.0, 200.0, 300.0])])?;
    assert_eq!(through(&world).len(), 1);
    let via = find(&world, &world.cables["supply"], "supply")?;
    assert!(!via.is_empty());
    let by = via.iter().map(|p| CablePoint {
        instance: Vec::new(),
        at: *p,
        through: Through::Surface {
            normal: Point3::ZERO,
        },
        pins: Vec::new(),
    });
    let cable = world.cables.get_mut("supply").expect("the cable");
    cable.points.splice(1..1, by);
    cable.lengths = Vec::new();
    assert_eq!(through(&world), []);
    let laid = world.cables["supply"].laid(&world).expect("laid");
    assert!(laid.tightest >= 15.0 * 0.99, "{}", laid.tightest);
    // Round the side it is nearer to.
    assert!(laid.line.iter().any(|p| p.y < -60.0));
    assert!(laid.length < 400.0, "{}", laid.length);
    Ok(())
}

#[test]
fn a_cable_that_has_no_way_is_refused_with_why() -> anyhow::Result<()> {
    // The one box shut in, all round, with a slit too narrow for it.
    let shut = [
        ([-60.0, -60.0, -50.0], [140.0, 140.0, 10.0]),
        ([-60.0, -60.0, 100.0], [140.0, 140.0, 10.0]),
        ([-60.0, -60.0, -40.0], [10.0, 140.0, 140.0]),
        ([70.0, -60.0, -40.0], [10.0, 140.0, 140.0]),
        ([-50.0, -60.0, -40.0], [120.0, 10.0, 140.0]),
        ([-50.0, 70.0, -40.0], [120.0, 10.0, 138.0]),
    ];
    let world = among(&shut)?;
    let why = workpiece_ops_cable::find(&world, &world.cables["supply"], "supply")
        .expect_err("there is no way")
        .to_string();
    assert!(why.contains("there is no way 6.0 wide"), "{why}");
    Ok(())
}

#[test]
fn a_wire_that_is_in_a_wall_by_a_hair_is_said_as_it_is_drawn() -> anyhow::Result<()> {
    use workpiece_core::world::cable::Wired;
    use workpiece_core::world::harness::Colouring;
    use workpiece_ops_cable::through;
    let free = among(&[])?;
    // One round, 6 thick; and one of three conductors in a row, 2 thick, over
    // a wall that is under the outermost of them only.
    for (flat, thick, aside) in [(false, 3.0, -20.0), (true, 1.0, 1.5)] {
        let wired = flat.then(|| Wired {
            harness: "harness".into(),
            wire: "w1".into(),
            conductors: vec![Colouring::plain([200, 0, 0]); 3],
            straight: true,
            jacket: None,
            lead: None,
        });
        let mut cable = free.cables["supply"].clone();
        cable.wired = wired;
        let laid = cable.laid(&free).expect("laid");
        let near = |p: &&Point3| (p.x - 100.0).abs();
        let top = laid
            .line
            .iter()
            .min_by(|a, b| near(a).total_cmp(&near(b)))
            .expect("its middle");
        for (deep, said) in [(-0.2, 0), (0.3, 1)] {
            let high = top.z - thick + deep;
            let mut world = among(&[([top.x - 1.0, aside, high - 20.0], [2.0, 40.0, 20.0])])?;
            world.cables.insert("supply".into(), cable.clone());
            let met = through(&world);
            assert_eq!(met.len(), said, "flat {flat}, {deep} in: {met:?}");
        }
    }
    Ok(())
}
