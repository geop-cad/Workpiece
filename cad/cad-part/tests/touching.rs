//! What a placed part touches where it stands, as the mates that hold it.

use std::collections::BTreeMap;
use std::sync::Arc;

use workpiece_core::math::Point3;
use workpiece_core::world::{JointKind, ORIGIN};
use workpiece_core::{Pose, World};
use workpiece_ops_instances::{AddPart, AddPartArgs, Hold, Relating, joined, touching};
use workpiece_ops_sweep::{Extent, ExtrudeArgs};
use workpiece_ops_testing::{block_steps, close, cylinder_steps, sketch_step, xy};
use workpiece_part::{AnyOperation, Cancel, Engine, Part, Workspace};
use workpiece_shape::bodies::Combine;

/// A plate 4 thick about its origin, with a hole of radius 2 at (5, 0).
fn plate() -> Part {
    let (sketch, extrude) = block_steps("body", ORIGIN, [20.0, 20.0, 4.0]);
    let hole = sketch_step("hole-sketch", xy(), None, &[([5.0, 0.0], 2.0)]);
    let mut bore = ExtrudeArgs::of("hole", Some("hole-sketch".into()), false);
    bore.args.extent = Extent::ThroughBoth;
    bore.args.combine = Combine::Cut;
    Part::new(vec![
        sketch.into(),
        extrude.into(),
        hole.into(),
        bore.into(),
    ])
}

/// A peg of radius 2, 10 long, up from its origin.
fn peg() -> Part {
    let (sketch, extrude) = cylinder_steps("peg", ORIGIN, 2.0, 10.0);
    Part::new(vec![sketch.into(), extrude.into()])
}

fn place(id: &str, part: &str) -> AnyOperation {
    let hold = Hold {
        fixed: true,
        ..Hold::default()
    };
    AddPart {
        id: id.into(),
        args: AddPartArgs {
            part: part.into(),
            hold,
            ..AddPartArgs::default()
        },
    }
    .into()
}

/// The plate with the peg at `at`, or the two of them in a part `inner` of
/// an assembly, and there a second peg.
fn world(at: Point3, within: bool) -> anyhow::Result<Arc<World>> {
    let at = Pose::from_translation(at);
    let pair = Part::new(vec![
        place("plate", "p/plate.wpc"),
        place("peg", "p/peg.wpc"),
    ]);
    let outer = Part::new(vec![
        place("inner", "p/pair.wpc"),
        place("other", "p/peg.wpc"),
    ]);
    let mut ws = Workspace::new(BTreeMap::from([
        ("p/pair.wpc".to_owned(), pair.placing("peg", &at)),
        ("p/outer.wpc".to_owned(), outer.placing("other", &at)),
        ("p/plate.wpc".to_owned(), plate()),
        ("p/peg.wpc".to_owned(), peg()),
    ]));
    let path = if within { "p/outer.wpc" } else { "p/pair.wpc" };
    ws.follow(path, None);
    let built = Engine::inline().build(&Arc::new(ws), path, None, &|_| true, &Cancel::new())?;
    Ok(built.world)
}

#[test]
fn a_peg_is_held_by_its_hole_and_what_it_is_flush_with() -> anyhow::Result<()> {
    let onto = ["plate".to_owned()];
    let world = world(Point3::new(5.0, 0.0, -2.0), false)?;
    let held = touching(&world, "peg", &onto, 1, &[]);
    let kinds: Vec<_> = held.mates.iter().map(|m| m.relation).collect();
    assert_eq!(held.free, 1, "it can still turn: {kinds:?}");
    assert!(kinds.contains(&Some(Relating::Concentric)), "{kinds:?}");
    assert!(kinds.contains(&Some(Relating::Coincident)), "{kinds:?}");
    assert_eq!(kinds.len(), 2);

    // Of one kind only: it slides in the hole, too.
    let held = touching(&world, "peg", &onto, 2, &[Relating::Concentric]);
    assert_eq!((held.free, held.mates.len()), (2, 1));
    Ok(())
}

#[test]
fn a_joint_sits_on_two_rims() -> anyhow::Result<()> {
    let onto = ["plate".to_owned()];
    // Three over the plate's underside, on the hole's axis.
    let raised = world(Point3::new(5.0, 0.0, 1.0), false)?;
    let (hinge, _) = joined(&raised, "peg", &onto, JointKind::Revolute).expect("a hinge");
    close(hinge.offset[2].abs(), 1.0, 1e-6);
    // (A ball's two middles are to meet, which none does here.)
    assert!(joined(&raised, "peg", &onto, JointKind::Ball).is_none());
    // Beside the hole there is no axis for the two.
    let beside = world(Point3::new(-5.0, 0.0, 2.0), false)?;
    assert!(joined(&beside, "peg", &onto, JointKind::Revolute).is_none());

    let met = world(Point3::new(5.0, 0.01, 2.0), false)?;
    let (ball, _) = joined(&met, "peg", &onto, JointKind::Ball).expect("a ball");
    assert_eq!(ball.offset, [0.0; 3]);
    Ok(())
}

#[test]
fn a_part_of_an_assembly_that_is_placed_is_told_by_its_way() -> anyhow::Result<()> {
    let world = world(Point3::new(5.0, 0.0, -2.0), true)?;
    let onto = ["inner/plate".to_owned()];
    let held = touching(&world, "other", &onto, 1, &[]);
    assert_eq!(held.free, 1);
    for mate in &held.mates {
        let onto = mate.onto.as_ref().expect("what it is mated onto");
        assert_eq!(onto.instance, ["inner", "plate"]);
    }
    Ok(())
}

#[test]
fn what_is_renamed_stays_mated() -> anyhow::Result<()> {
    use workpiece_ops_instances::connector::{EdgeAt, Snap};
    use workpiece_ops_instances::{Anchor, Mating};
    use workpiece_ops_standard::{StandardKind, StandardPart, StandardPartArgs};
    let on = |instance: &[&str], name: &str| Anchor {
        instance: instance.iter().map(|&i| i.to_owned()).collect(),
        source: workpiece_core::Source::Topology(name.to_owned()),
        // (At its rim, which is called after the same step.)
        snap: Snap::FaceEdge {
            edge: format!("{name}/e1"),
            at: EdgeAt::Centre,
        },
    };
    let mates = |onto, with| Hold {
        mates: vec![Mating::new(JointKind::Fastened, onto, with)],
        ..Hold::default()
    };
    // A pin on the plate, by a face of its own, which is called after its
    // step; and a peg on the pin.
    let mut pin = StandardPartArgs::new("pin");
    pin.args.kind = StandardKind::DowelPin;
    pin.args.hold = mates(on(&["plate"], "plate/end"), on(&[], "pin/start"));
    let mut peg = AddPart {
        id: "peg".into(),
        args: AddPartArgs {
            part: "p/peg.wpc".into(),
            ..AddPartArgs::default()
        },
    };
    peg.args.hold = mates(on(&["pin"], "pin/end"), on(&[], "peg/start"));
    let mut part = Part::new(vec![place("plate", "p/plate.wpc"), pin.into(), peg.into()]);
    for (from, to) in [("plate", "table"), ("pin", "post"), ("peg", "stick")] {
        part.rename_operation(from, to)?;
    }
    let hold = |id: &str| {
        let op = part.operation(id).expect("the step");
        let library = op.downcast_ref::<StandardPart>().map(|op| &op.args.hold);
        let placed = op.downcast_ref::<AddPart>().map(|op| &op.args.hold);
        library.or(placed).expect("it is held").clone()
    };
    // (A face of a part of a file is called as it is there, whatever that is
    // placed as.)
    assert_eq!(
        hold("post"),
        mates(on(&["table"], "plate/end"), on(&[], "post/start"))
    );
    assert_eq!(
        hold("stick"),
        mates(on(&["post"], "post/end"), on(&[], "peg/start"))
    );
    Ok(())
}
