//! How placed parts go in: the way their step says (or one found), what
//! they go through on it, and how the 3D view plays it.

use std::sync::Arc;

use workpiece_core::Standalone;
use workpiece_core::math::Point3;
use workpiece_core::operation::Facts;
use workpiece_core::world::{Approach, Assembling, Instance, World};
use workpiece_ops_testing::*;

/// An assembly: a wall 20 × 20 × 1 at z 5, of its own, and a cube 2 × 2
/// × 2 placed at the origin under it, going in as `assembling` says.
fn under_a_wall(assembling: Assembling) -> anyhow::Result<World> {
    let mut b = Standalone::new();
    let high = frame_at(&mut b, "high", [0.0, 0.0, 5.0]);
    block(&mut b, "wall", &high, [20.0, 20.0, 1.0])?;
    let mut cube = Standalone::new();
    block(&mut cube, "cube", ORIGIN, [2.0; 3])?;
    b.world.instances.insert(
        "cube".into(),
        Instance {
            pose: workpiece_core::Pose::IDENTITY,
            world: Arc::new(cube.world),
            fixed: false,
            assembling,
        },
    );
    Ok(b.world)
}

fn facts() -> Facts {
    Facts {
        steps: vec![("AddPart", "cube".to_owned())],
        ..Facts::default()
    }
}

fn way(way: Approach) -> Assembling {
    Assembling {
        way,
        ..Assembling::default()
    }
}

#[test]
fn a_part_that_goes_in_through_something_is_said_to_and_one_that_goes_round_it_is_not()
-> anyhow::Result<()> {
    // From above, through the wall: a collision of its step.
    let world = under_a_wall(way(Approach::Toward(Point3::Z)))?;
    let said = workpiece_ops_drawing::collisions(&world, &facts());
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(said[0].0, "cube");
    assert!(said[0].1.contains("goes through wall"), "{}", said[0].1);
    // From the side: nothing in its way.
    let world = under_a_wall(way(Approach::Toward(Point3::X)))?;
    assert!(workpiece_ops_drawing::collisions(&world, &facts()).is_empty());
    // Along a mate's axis either way: the way from below is clear.
    let world = under_a_wall(way(Approach::Own {
        points: vec![Point3::Z],
        either: true,
    }))?;
    assert!(workpiece_ops_drawing::collisions(&world, &facts()).is_empty());
    // A path, its end nearest the part where it goes: from the side, or
    // down through the wall.
    let world = under_a_wall(way(Approach::Path(vec![
        Point3::new(30.0, 0.0, 0.0),
        Point3::new(10.0, 0.0, 0.0),
        Point3::ZERO,
    ])))?;
    assert!(workpiece_ops_drawing::collisions(&world, &facts()).is_empty());
    let world = under_a_wall(way(Approach::Path(vec![
        Point3::ZERO,
        Point3::new(0.0, 0.0, 30.0),
    ])))?;
    assert_eq!(workpiece_ops_drawing::collisions(&world, &facts()).len(), 1);
    // Stretched on its way, it gives way: no collision.
    let world = under_a_wall(Assembling {
        stretch: true,
        ..way(Approach::Toward(Point3::Z))
    })?;
    assert!(workpiece_ops_drawing::collisions(&world, &facts()).is_empty());
    Ok(())
}

#[test]
fn a_part_going_in_is_played_along_its_way_and_stretched_across_it() -> anyhow::Result<()> {
    let world = under_a_wall(Assembling {
        stretch: true,
        text: "Push it up under the wall".into(),
        ..way(Approach::Toward(Point3::X))
    })?;
    let shot = workpiece_ops_drawing::video::inserting(&world, "cube").expect("its going in");
    assert_eq!(shot.notes, ["Push it up under the wall"]);
    let mover = &shot.movers[0];
    assert_eq!(mover.instance, "cube");
    // It starts out along +x, clear of the wall, and ends in its place.
    let start = mover.offset(1.0);
    assert!(
        start.x > 10.0 && start.y.abs() < 1e-9 && start.z.abs() < 1e-9,
        "{start:?}"
    );
    assert!(mover.offset(0.0).length() < 1e-9);
    // Stretched across the way it goes, back to its size in its place.
    let (_, axis, by) = mover.stretch.expect("stretched");
    assert!(axis.dot(Point3::X).abs() > 0.99 && by > 1.0);
    assert!(mover.stretched(1.0) > 1.0 && (mover.stretched(0.0) - 1.0).abs() < 1e-12);
    assert!(mover.through.is_empty());
    Ok(())
}
