//! What built worlds look like: boxes, cylinders and their instances,
//! sketched and extruded or revolved as an editor makes them.

use workpiece_core::Pose;
use workpiece_core::math::{Axis, Point3};
use workpiece_core::world::{Instance, Visibility, World};
use workpiece_ops_testing::{ORIGIN, Source, Standalone, block, block_face, cone, cylinder};
use workpiece_rasterize::palette::MODEL;
use workpiece_rasterize::world::world;
use workpiece_rasterize::{Pick, Scene, Style, Triangle};

/// A world with a unit box `box` centred on the origin.
fn boxed() -> anyhow::Result<World> {
    let mut b = Standalone::new();
    block(&mut b, "box", ORIGIN, [1.0; 3])?;
    Ok(b.world)
}

#[test]
fn a_box_is_written_as_a_mesh_of_its_corners() -> anyhow::Result<()> {
    let file =
        workpiece_rasterize::tessellate::three_mf(&boxed()?.topo, workpiece_core::Unit::Millimetre);
    if let Ok(to) = std::env::var("WORKPIECE_3MF") {
        std::fs::write(to, &file)?;
    }
    let text = String::from_utf8_lossy(&file);
    assert_eq!(text.matches("<vertex ").count(), 8);
    assert_eq!(text.matches("<triangle ").count(), 12);
    Ok(())
}

fn entity(source: Source) -> Pick {
    Pick::Entity {
        instance: Vec::new(),
        source,
    }
}

#[test]
fn boxes_show_faces_edges_and_vertices() -> anyhow::Result<()> {
    let mut scene = Scene::default();
    world(
        &mut scene,
        &boxed()?,
        Pose::IDENTITY,
        Style::Normal,
        &Visibility::ALL,
    );
    // Each face is one bilinear cell: two triangles. Plus the origin
    // frame's three inset planes.
    let faces = scene
        .triangles
        .triangles
        .iter()
        .filter(|t| t.color == MODEL)
        .count();
    assert_eq!(faces, 12);
    let top = scene.index_of(&entity(Source::Topology(block_face("box", "top"))));
    assert!(top.is_some());
    // An edge of the top and a corner of the bottom.
    assert!(
        scene
            .index_of(&entity(Source::Topology("box/end/e14".into())))
            .is_some()
    );
    assert!(
        scene
            .index_of(&entity(Source::Topology("box/start/p7".into())))
            .is_some()
    );
    let x = Source::FrameAxis {
        frame: ORIGIN.into(),
        axis: Axis::X,
    };
    assert!(scene.index_of(&entity(x)).is_some());
    Ok(())
}

#[test]
fn instances_are_placed_and_ghosts_not_picked() -> anyhow::Result<()> {
    let mut outer = World::new();
    outer.instances.insert(
        "b1".into(),
        Instance {
            pose: Pose::from_translation(Point3::new(10.0, 0.0, 0.0)),
            world: std::sync::Arc::new(boxed()?),
            fixed: false,
            assembling: Default::default(),
        },
    );
    let mut scene = Scene::default();
    world(
        &mut scene,
        &outer,
        Pose::IDENTITY,
        Style::Normal,
        &Visibility::ALL,
    );
    let top = Pick::Entity {
        instance: vec!["b1".into()],
        source: Source::Topology(block_face("box", "top")),
    };
    let id = scene.index_of(&top);
    assert!(id.is_some());
    let moved = scene
        .triangles
        .triangles
        .iter()
        .filter(|t| t.pick == id)
        .all(|t| t.positions.iter().all(|p| p.x > 9.0));
    assert!(moved);

    let mut ghosts = Scene::default();
    world(
        &mut ghosts,
        &outer,
        Pose::IDENTITY,
        Style::Ghost,
        &Visibility::ALL,
    );
    assert!(ghosts.picks().is_empty());
    assert!(!ghosts.is_empty());
    Ok(())
}

fn world_of(scene: &mut Scene, w: &World) {
    world(scene, w, Pose::IDENTITY, Style::Normal, &Visibility::ALL);
}

/// A cylinder's rims are closed edges and its seams hidden: no vertex
/// is a corner, so none shows — extruded, or revolved with a pole at
/// the middle of each end. A box shows its eight corners.
#[test]
fn only_corners_show_as_vertices() -> anyhow::Result<()> {
    // (Of the body alone: not the origin, nor the sketch it was made
    // from.)
    let vertices = |world: &mut World| {
        world.datums.clear();
        world.profiles.clear();
        let mut scene = Scene::default();
        world_of(&mut scene, world);
        scene.vertices.vertices.len()
    };
    let mut b = Standalone::new();
    cylinder(&mut b, "pin", ORIGIN, 0.5, 1.0)?;
    assert_eq!(vertices(&mut b.world), 0);

    let mut b = Standalone::new();
    cone(&mut b, "pin", ORIGIN, 0.5, 0.5, 1.0)?;
    assert_eq!(vertices(&mut b.world), 0);

    let mut b = Standalone::new();
    block(&mut b, "box", ORIGIN, [1.0; 3])?;
    assert_eq!(vertices(&mut b.world), 8);
    Ok(())
}

/// A cap placed off the origin: at its centre (a pole) rounding noise
/// once made random normals. (A cylinder revolved, as [`cone`] makes
/// it with its top as wide as its foot, has a pole there.)
#[test]
fn caps_are_flat_away_from_the_origin() -> anyhow::Result<()> {
    let mut b = Standalone::new();
    let frame = workpiece_ops_testing::frame_at(&mut b, "top", [0.5, 0.0, 0.15]);
    cone(&mut b, "pin", &frame, 0.25, 0.25, 1.0)?;
    let mut scene = Scene::default();
    world(
        &mut scene,
        &b.world,
        Pose::IDENTITY,
        Style::Normal,
        &Visibility::ALL,
    );
    let on_cap = |t: &&Triangle| t.positions.iter().all(|p| (p.z - 1.15).abs() < 1e-3);
    let caps: Vec<_> = scene.triangles.triangles.iter().filter(on_cap).collect();
    assert!(!caps.is_empty());
    assert!(
        caps.iter()
            .flat_map(|t| t.normals)
            .all(|n| n.z.abs() > 0.99)
    );
    Ok(())
}
