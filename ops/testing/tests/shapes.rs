//! The shapes to start from are what they are said to be.
use workpiece_ops_testing::*;

#[test]
fn shapes_are_named_and_measure_as_said() -> anyhow::Result<()> {
    let mut b = Standalone::new();
    base(&mut b)?;
    let f = frame_at(&mut b, "f", [10.0, 0.0, 0.0]);
    cylinder(&mut b, "cyl", &f, 1.0, 2.0)?;
    let g = frame_at(&mut b, "g", [20.0, 0.0, 0.0]);
    cone(&mut b, "cone", &g, 2.0, 1.0, 3.0)?;
    let h = frame_at(&mut b, "h", [0.0, 20.0, 0.0]);
    sphere(&mut b, "ball", &h, 2.0)?;
    let t = frame_at(&mut b, "t", [0.0, -20.0, 0.0]);
    torus(&mut b, "ring", &t, 3.0, 1.0)?;
    check(&b);
    let topo = &b.world.topo;
    close(volume(topo, body(&b, "base")), 32.0, 1e-9);
    close(volume(topo, body(&b, "cyl")), 2.0 * PI, 0.02);
    close(volume(topo, body(&b, "cone")), PI * 3.0 / 3.0 * 7.0, 0.05);
    close(volume(topo, body(&b, "ball")), 4.0 / 3.0 * PI * 8.0, 0.1);
    close(volume(topo, body(&b, "ring")), 2.0 * PI * PI * 3.0, 0.15);
    // Each face of a box is where it is said to be.
    let solid = workpiece_boolean::read(topo, body(&b, "base"))?;
    for (which, out) in [
        ("top", [0.0, 0.0, 1.0]),
        ("bottom", [0.0, 0.0, -1.0]),
        ("front", [2.0, 0.0, 0.0]),
        ("back", [-2.0, 0.0, 0.0]),
        ("right", [0.0, 2.0, 0.0]),
        ("left", [0.0, -2.0, 0.0]),
    ] {
        let name = block_face("base", which);
        let face = solid
            .faces
            .iter()
            .position(|f| f.name.as_deref() == Some(name.as_str()))
            .expect(&name);
        let out = workpiece_core::math::Point3::from_array(out);
        // Every corner of it is in the plane it is said to be in.
        for walk in &solid.faces[face].loops[0] {
            let workpiece_boolean::model::Walk::Edge { edge, .. } = walk.walk else {
                panic!("a box's face has edges all round");
            };
            for v in solid.edges[edge].ends {
                close((solid.vertices[v].point - out).dot(out), 0.0, 1e-9);
            }
        }
    }
    let wall = cylinder_wall("cyl");
    assert!(topo.lookup(&wall).is_some(), "{wall}");
    Ok(())
}
