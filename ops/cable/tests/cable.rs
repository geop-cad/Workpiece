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
