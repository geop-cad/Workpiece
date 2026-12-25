//! Where the points of a route are: on a face at the distances said,
//! through the centre of a round edge, and with the part as it changes.

use workpiece_core::math::Point3;
use workpiece_core::world::topo::{EdgeId, FaceId};
use workpiece_core::world::{ORIGIN, World};
use workpiece_core::{Measure, Source, Standalone};
use workpiece_ops_cable::{Off, Via};

/// A block `size` in its corner at the origin.
fn block(size: [f64; 3]) -> anyhow::Result<World> {
    let mut b = Standalone::new();
    let middle = workpiece_ops_testing::frame_at(&mut b, "middle", size.map(|s| s / 2.0));
    workpiece_ops_testing::block(&mut b, "box", &middle, size)?;
    Ok(b.world)
}

/// The face of `world` that is at `at`, by the middle of its corners.
fn face(world: &World, at: [f64; 3]) -> String {
    let topo = &world.topo;
    let near = topo
        .faces()
        .iter()
        .min_by(|(a, _), (b, _)| {
            let d = |f: FaceId| {
                let points: Vec<Point3> = topo
                    .face(f)
                    .into_iter()
                    .flat_map(|f| f.loops.iter())
                    .filter_map(|l| topo.loop_vertices(*l))
                    .flatten()
                    .filter_map(|v| topo.vertex(v).map(|v| v.point))
                    .collect();
                (points.iter().sum::<Point3>() / points.len() as f64)
                    .distance(Point3::from_array(at))
            };
            d(*a).total_cmp(&d(*b))
        })
        .expect("a face");
    topo.name_of(near.0).expect("its name").to_owned()
}

/// The straight edge of `world` whose middle is nearest `at`.
fn edge(world: &World, at: [f64; 3]) -> String {
    let topo = &world.topo;
    let middle = |e: EdgeId| {
        let e = topo.edge(e).expect("the edge");
        let p = |v| topo.vertex(v).expect("its end").point;
        (p(e.start) + p(e.end)) / 2.0
    };
    let near = topo
        .edges()
        .iter()
        .min_by(|(a, _), (b, _)| {
            let d = |e| middle(e).distance(Point3::from_array(at));
            d(*a).total_cmp(&d(*b))
        })
        .expect("an edge");
    topo.name_of(near.0).expect("its name").to_owned()
}

fn value(m: &Measure) -> anyhow::Result<f64> {
    Ok(m.value)
}

fn off(from: String, distance: f64) -> Off {
    Off {
        from: Some(Source::Topology(from)),
        distance: Measure::new(distance),
    }
}

#[test]
fn a_point_is_at_the_distances_said_and_follows_the_part() -> anyhow::Result<()> {
    let small = block([40.0, 30.0, 10.0])?;
    let large = block([80.0, 60.0, 25.0])?;
    let mut via = Via {
        face: face(&small, [20.0, 15.0, 10.0]),
        at: [20.0, 12.0, 10.0],
        axis: [0.0, 0.0, 1.0],
        held: true,
        ..Via::default()
    };
    // Held to its face: with that, it goes up.
    let (at, n) = via.placed(&large, &value)?;
    assert!(at.abs_diff_eq(Point3::new(20.0, 12.0, 25.0), 1e-9), "{at}");
    assert!(n.abs_diff_eq(Point3::Z, 1e-9));
    // From a side of the part, into it; the other way free: as it was.
    let right = face(&small, [40.0, 15.0, 5.0]);
    via.off = vec![off(right, 7.0)];
    let (at, _) = via.placed(&small, &value)?;
    assert!(at.abs_diff_eq(Point3::new(33.0, 12.0, 10.0), 1e-6), "{at}");
    let (at, _) = via.placed(&large, &value)?;
    assert!(at.abs_diff_eq(Point3::new(73.0, 12.0, 25.0), 1e-6), "{at}");
    // And from an edge, towards the middle of the face.
    via.off.push(off(edge(&small, [20.0, 30.0, 10.0]), 4.0));
    let (at, _) = via.placed(&small, &value)?;
    assert!(at.abs_diff_eq(Point3::new(33.0, 26.0, 10.0), 1e-6), "{at}");
    let (at, _) = via.placed(&large, &value)?;
    assert!(at.abs_diff_eq(Point3::new(73.0, 56.0, 25.0), 1e-6), "{at}");
    Ok(())
}

#[test]
fn distances_that_say_no_point_are_refused() -> anyhow::Result<()> {
    let world = block([40.0, 30.0, 10.0])?;
    let (left, right) = (
        face(&world, [0.0, 15.0, 5.0]),
        face(&world, [40.0, 15.0, 5.0]),
    );
    let said = |offs: Vec<Off>| {
        let via = Via {
            face: face(&world, [20.0, 15.0, 10.0]),
            at: [20.0, 12.0, 10.0],
            held: true,
            off: offs,
            ..Via::default()
        };
        via.placed(&world, &value)
            .map_or_else(|e| e.to_string(), |(p, _)| format!("at {p}"))
    };
    // Two that are parallel, one the face is parallel to, one past the
    // edge.
    let text = said(vec![off(left.clone(), 5.0), off(right, 5.0)]);
    assert!(text.contains("along the same way"), "{text}");
    let text = said(vec![off(face(&world, [20.0, 15.0, 0.0]), 5.0)]);
    assert!(text.contains("parallel"), "{text}");
    let text = said(vec![off(left, 55.0)]);
    assert!(text.contains("past the edge"), "{text}");
    // A face that is gone.
    let via = Via {
        face: "gone".into(),
        held: true,
        ..Via::default()
    };
    assert!(via.placed(&world, &value).is_err());
    Ok(())
}

#[test]
fn on_a_round_face_a_point_is_at_its_distances_too() -> anyhow::Result<()> {
    let mut b = Standalone::new();
    workpiece_ops_testing::cylinder(&mut b, "rod", ORIGIN, 10.0, 50.0)?;
    let world = b.world;
    let topo = &world.topo;
    let around = topo
        .faces()
        .iter()
        .filter_map(|(f, _)| topo.name_of(f))
        .find(|name| {
            let f = topo.resolve::<FaceId>(name).expect("the face");
            let (_, n) = workpiece_ops_instances::connector::on_surface(
                topo,
                f,
                Point3::new(9.0, 1.0, 20.0),
            )
            .expect("a surface");
            n.z.abs() < 0.5
        })
        .expect("the round face")
        .to_owned();
    let top = face(&world, [0.0, 0.0, 50.0]);
    let via = Via {
        face: around,
        at: [6.0, 8.0, 20.0],
        held: true,
        off: vec![off(top, 12.0)],
        ..Via::default()
    };
    let (at, n) = via.placed(&world, &value)?;
    assert!(at.abs_diff_eq(Point3::new(6.0, 8.0, 38.0), 1e-5), "{at}");
    assert!(n.abs_diff_eq(Point3::new(0.6, 0.8, 0.0), 1e-5), "{n}");
    Ok(())
}
