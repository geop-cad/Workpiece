use workpiece_boolean::measure;
use workpiece_core::Standalone;

use crate::{ImportStep, ImportStepArgs, import};

/// A rod of radius 1 and height 2, in inches: two circles and no seam,
/// as most systems write a cylinder.
const ROD: &str = include_str!("rod.step");

const PI: f64 = std::f64::consts::PI;

#[test]
fn a_cylinder_without_a_seam_is_cut_open_and_measured_in_millimetres() -> anyhow::Result<()> {
    let found = import(ROD.as_bytes())?;
    assert!(found.refused.is_empty(), "{:?}", found.refused);
    assert_eq!(found.bodies.len(), 1);
    let body = &found.bodies[0];
    assert_eq!(body.name, "rod");
    assert_eq!(body.solid.faces.len(), 3);
    // The side is one loop: both circles and the seam twice.
    let side = &body.solid.faces[2];
    assert_eq!(side.loops.len(), 1);
    assert_eq!(side.loops[0].len(), 4);
    let m = measure(&body.solid);
    let inch = 25.4_f64;
    let (volume, area) = (2.0 * PI * inch.powi(3), 6.0 * PI * inch.powi(2));
    assert!((m.volume / volume - 1.0).abs() < 1e-9, "{}", m.volume);
    assert!((m.area / area - 1.0).abs() < 1e-9, "{}", m.area);
    Ok(())
}

#[test]
fn the_operation_adds_a_files_solids_as_bodies() -> anyhow::Result<()> {
    let path =
        std::env::temp_dir().join(format!("workpiece-step-test-{}.step", std::process::id()));
    std::fs::write(&path, ROD)?;
    let mut b = Standalone::new();
    let op = ImportStep {
        id: "rod".into(),
        args: ImportStepArgs {
            path: path.to_string_lossy().into_owned(),
        },
    };
    let done = op.apply(&mut b);
    std::fs::remove_file(&path)?;
    done?;
    let topo = &b.world.topo;
    assert_eq!(topo.validate(), Ok(()));
    let body = topo
        .resolve::<workpiece_core::world::topo::BodyId>("rod")
        .expect("the body");
    assert_eq!(topo.body_faces(body).map(|f| f.len()), Some(3));
    // No file, no body; and it says so.
    let missing = ImportStep {
        id: "none".into(),
        args: ImportStepArgs {
            path: "/nonexistent/none.step".into(),
        },
    };
    let error = missing.apply(&mut b).expect_err("no such file");
    assert!(format!("{error:#}").contains("none.step"), "{error:#}");
    // What is not a solid of faces is refused, not guessed at.
    let broken = ROD.replace(
        "#33=CLOSED_SHELL('',(#24,#27,#32));",
        "#33=CLOSED_SHELL('',(#24,#32));",
    );
    let found = import(broken.as_bytes())?;
    assert!(found.bodies.is_empty());
    assert!(
        found.refused[0].contains("do not join two faces"),
        "{:?}",
        found.refused
    );
    // As a step: a file with nothing that can be read is refused, saying
    // why.
    let file = std::env::temp_dir().join(format!("workpiece-broken-{}.step", std::process::id()));
    std::fs::write(&file, &broken)?;
    let op = ImportStep {
        id: "broken".into(),
        args: ImportStepArgs {
            path: file.to_string_lossy().into_owned(),
        },
    };
    let refused = op
        .apply(&mut Standalone::new())
        .expect_err("a broken solid");
    std::fs::remove_file(&file)?;
    assert!(
        format!("{refused:#}").contains("do not join two faces"),
        "{refused:#}"
    );
    Ok(())
}

/// What places [`ROD`] twice in an assembly: shifted by 10 along x, and
/// laid along x from (0, 5, 0).
const PLACED_TWICE: &str = "#50=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#4,#34),#45);
#51=SHAPE_REPRESENTATION('',(#4,#60,#63),#45);
#52=PRODUCT_DEFINITION('','',$,$);
#53=PRODUCT_DEFINITION('','',$,$);
#54=PRODUCT_DEFINITION_SHAPE('','',#52);
#55=SHAPE_DEFINITION_REPRESENTATION(#54,#50);
#56=PRODUCT_DEFINITION_SHAPE('','',#53);
#57=SHAPE_DEFINITION_REPRESENTATION(#56,#51);
#58=CARTESIAN_POINT('',(10.,0.,0.));
#60=AXIS2_PLACEMENT_3D('',#58,#2,#3);
#61=CARTESIAN_POINT('',(0.,5.,0.));
#62=DIRECTION('',(1.,0.,0.));
#64=DIRECTION('',(0.,0.,-1.));
#63=AXIS2_PLACEMENT_3D('',#61,#62,#64);
#65=NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','','',#53,#52,$);
#66=PRODUCT_DEFINITION_SHAPE('','',#65);
#67=ITEM_DEFINED_TRANSFORMATION('','',#4,#60);
#68=(REPRESENTATION_RELATIONSHIP('','',#50,#51)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#67)SHAPE_REPRESENTATION_RELATIONSHIP());
#69=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#68,#66);
#70=NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','','',#53,#52,$);
#71=PRODUCT_DEFINITION_SHAPE('','',#70);
#72=ITEM_DEFINED_TRANSFORMATION('','',#4,#63);
#73=(REPRESENTATION_RELATIONSHIP('','',#50,#51)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#72)SHAPE_REPRESENTATION_RELATIONSHIP());
#74=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#73,#71);
";

#[test]
fn a_part_of_an_assembly_is_at_every_place_it_is_used() -> anyhow::Result<()> {
    let text = ROD.replace("#40=", &format!("{PLACED_TWICE}#40="));
    let found = import(text.as_bytes())?;
    assert!(found.refused.is_empty(), "{:?}", found.refused);
    assert_eq!(found.bodies.len(), 2);
    let inch = 25.4_f64;
    let volume = 2.0 * PI * inch.powi(3);
    let boxes = [
        ([9.0, -1.0, 0.0], [11.0, 1.0, 2.0]),
        ([0.0, 4.0, -1.0], [2.0, 6.0, 1.0]),
    ];
    for (body, (lo, hi)) in found.bodies.iter().zip(boxes) {
        let m = measure(&body.solid);
        assert!((m.volume / volume - 1.0).abs() < 1e-9, "{}", m.volume);
        let (from, to) = body.solid.extent();
        for k in 0..3 {
            assert!((from[k] / inch - lo[k]).abs() < 1e-6, "{from:?}");
            assert!((to[k] / inch - hi[k]).abs() < 1e-6, "{to:?}");
        }
    }
    Ok(())
}

#[test]
fn what_is_written_reads_back_as_it_was() -> anyhow::Result<()> {
    use workpiece_boolean::{Op, combine, read};
    use workpiece_core::world::ORIGIN;
    use workpiece_ops_testing as shapes;
    // A block with a hole through it and a hollow ball inside; and a
    // rod beside it.
    let mut b = Standalone::new();
    shapes::block(&mut b, "block", ORIGIN, [6.0, 4.0, 3.0])?;
    shapes::cylinder(&mut b, "rod", ORIGIN, 0.5, 4.0)?;
    shapes::sphere(&mut b, "ball", ORIGIN, 0.4)?;
    let topo = &b.world.topo;
    let solid = |name: &str| read(topo, topo.resolve(name).expect("a body"));
    let (block, rod, ball) = (solid("block")?, solid("rod")?, solid("ball")?);
    let ball = ball.moved(&|p| p + workpiece_core::math::Point3::new(2.0, 0.0, 0.0))?;
    let drilled = combine(Op::Cut, &combine(Op::Cut, &block, &rod)?.solid, &ball)?.solid;
    let far = rod.moved(&|p| p + workpiece_core::math::Point3::new(10.0, 0.0, 0.0))?;
    let bodies = [("drilled".to_owned(), drilled), ("rod".to_owned(), far)];
    let text = crate::export("part", &bodies, workpiece_core::Unit::Millimetre)?;
    assert!(text.contains("BREP_WITH_VOIDS('drilled'"));
    let back = import(text.as_bytes())?;
    assert!(back.refused.is_empty(), "{:?}", back.refused);
    assert_eq!(back.bodies.len(), 2);
    for (name, was) in &bodies {
        let body = back
            .bodies
            .iter()
            .find(|b| &b.name == name)
            .expect("the body");
        let (a, b) = (measure(was), measure(&body.solid));
        assert!(
            (a.volume - b.volume).abs() < 1e-9 * a.volume,
            "{} {}",
            a.volume,
            b.volume
        );
        assert!(
            (a.area - b.area).abs() < 1e-9 * a.area,
            "{} {}",
            a.area,
            b.area
        );
        assert_eq!(was.faces.len(), body.solid.faces.len());
    }
    // Written in inches, it is read back 25.4 times the size.
    let text = crate::export("part", &bodies, workpiece_core::Unit::Inch)?;
    let back = import(text.as_bytes())?;
    assert!(back.refused.is_empty(), "{:?}", back.refused);
    let (was, is) = (measure(&bodies[1].1), measure(&back.bodies[1].solid));
    let grown = is.volume / was.volume;
    assert!((grown - 25.4_f64.powi(3)).abs() < 1e-6 * grown, "{grown}");
    Ok(())
}

#[test]
fn a_closed_mesh_is_read_as_the_solid_it_bounds() -> anyhow::Result<()> {
    // A tetrahedron, as text and as a binary file: a solid of four
    // faces, a sixth of the cube around it.
    let corners = [
        [0.0, 0.0, 0.0],
        [3.0, 0.0, 0.0],
        [0.0, 3.0, 0.0],
        [0.0, 0.0, 3.0],
    ];
    let faces = [[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]];
    let mut text = String::from("solid t\n");
    let mut binary = vec![0_u8; 80];
    binary.extend(4_u32.to_le_bytes());
    for face in faces {
        text.push_str("facet normal 0 0 0\n outer loop\n");
        binary.extend([0_u8; 12]);
        for corner in face {
            let [x, y, z]: [f64; 3] = corners[corner];
            text.push_str(&format!("  vertex {x} {y} {z}\n"));
            for number in [x, y, z] {
                binary.extend((number as f32).to_le_bytes());
            }
        }
        text.push_str(" endloop\nendfacet\n");
        binary.extend([0_u8; 2]);
    }
    text.push_str("endsolid t\n");
    for file in [text.as_bytes(), &binary[..]] {
        let solid = crate::import_stl(file, "mesh")?;
        assert_eq!(solid.faces.len(), 4);
        let volume = measure(&solid).volume;
        assert!((volume - 4.5).abs() < 1e-9, "{volume}");
    }
    assert!(crate::import_stl(&binary[..binary.len() - 50], "mesh").is_err());
    // A mesh with a face missing, one there twice and one inside out is
    // mended: a block of 2 x 2 x 2 from ten of its twelve triangles.
    let p: Vec<workpiece_core::math::Point3> = (0..8)
        .map(|i| {
            workpiece_core::math::Point3::new(
                f64::from(i & 1),
                f64::from(i >> 1 & 1),
                f64::from(i >> 2),
            ) * 2.0
        })
        .collect();
    let quads = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let mut broken: Vec<[usize; 3]> = quads
        .iter()
        .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
        .collect();
    broken.truncate(10);
    broken[3].swap(0, 1);
    broken.push(broken[5]);
    assert!(workpiece_boolean::faceted("m", &p, &broken).is_err());
    let whole = workpiece_boolean::faceted("m", &p, &crate::mended(&p, &broken))?;
    assert_eq!(whole.faces.len(), 6);
    assert!((measure(&whole).volume - 8.0).abs() < 1e-9);
    Ok(())
}

#[test]
#[ignore = "reads the file WORKPIECE_STL names: to try a mesh by hand"]
fn a_mesh_file_by_hand() -> anyhow::Result<()> {
    let path = std::env::var("WORKPIECE_STL")?;
    let started = std::time::Instant::now();
    let solid = crate::import_stl(&std::fs::read(path)?, "mesh")?;
    let mut topo = workpiece_core::world::Topo::new();
    workpiece_boolean::write(&mut topo, &solid, "mesh")?;
    assert_eq!(topo.validate(), Ok(()));
    let m = measure(&solid);
    println!(
        "{} faces, volume {}, area {}, {:?}",
        solid.faces.len(),
        m.volume,
        m.area,
        started.elapsed()
    );
    Ok(())
}

#[test]
#[ignore = "reads the 3MF file WORKPIECE_3MF names: to try one by hand"]
fn a_3mf_file_by_hand() -> anyhow::Result<()> {
    let path = std::env::var("WORKPIECE_3MF")?;
    for solid in crate::import_3mf(&std::fs::read(path)?, "mesh")? {
        let m = measure(&solid);
        println!(
            "{} faces, volume {}, area {}",
            solid.faces.len(),
            m.volume,
            m.area
        );
    }
    Ok(())
}

#[test]
fn bodies_written_as_iges_read_back_as_they_were() -> anyhow::Result<()> {
    use workpiece_boolean::{Op, combine, read};
    use workpiece_core::math::Point3;
    use workpiece_core::world::ORIGIN;
    use workpiece_ops_testing as shapes;
    // A block with a hole drilled through it, and a ball (whose face
    // comes to a point at each pole): written as trimmed surfaces and
    // read back, sewn into solids of the same size.
    let mut b = Standalone::new();
    shapes::block(&mut b, "block", ORIGIN, [4.0, 3.0, 2.0])?;
    shapes::cylinder(&mut b, "rod", ORIGIN, 0.5, 4.0)?;
    shapes::sphere(&mut b, "ball", ORIGIN, 1.5)?;
    let topo = &b.world.topo;
    let solid = |name: &str| read(topo, topo.resolve(name).expect("a body"));
    let rod = solid("rod")?.moved(&|p| p - Point3::Z)?;
    let drilled = combine(Op::Cut, &solid("block")?, &rod)?.solid;
    for (name, was) in [("drilled", drilled), ("ball", solid("ball")?)] {
        let text = crate::export_iges(
            name,
            &[(name.to_owned(), was.clone())],
            workpiece_core::Unit::Millimetre,
        )?;
        assert!(text.lines().all(|l| l.len() == 80), "lines are 80 long");
        if let Ok(dir) = std::env::var("WORKPIECE_IGES_OUT") {
            std::fs::write(format!("{dir}/{name}.igs"), &text)?;
        }
        let back = crate::import_iges(text.as_bytes(), name)?;
        assert!(back.refused.is_empty(), "{:?}", back.refused);
        let [(body, closed)] = &back.bodies[..] else {
            panic!("one body");
        };
        assert!(closed, "{name} closes");
        let mut topo = workpiece_core::world::Topo::new();
        workpiece_boolean::write(&mut topo, body, name)?;
        assert_eq!(topo.validate(), Ok(()));
        let (a, b) = (measure(&was), measure(body));
        assert!(
            (a.volume - b.volume).abs() < 1e-6 * a.volume,
            "{name}: {} {}",
            a.volume,
            b.volume
        );
        assert!(
            (a.area - b.area).abs() < 1e-6 * a.area,
            "{name}: {} {}",
            a.area,
            b.area
        );
    }
    Ok(())
}

#[test]
#[ignore = "reads the IGES file WORKPIECE_IGES names: to try one by hand"]
fn an_iges_file_by_hand() -> anyhow::Result<()> {
    let path = std::env::var("WORKPIECE_IGES")?;
    let found = crate::import_iges(&std::fs::read(path)?, "iges")?;
    for why in &found.refused {
        println!("refused: {why}");
    }
    for (body, closed) in &found.bodies {
        let m = measure(body);
        println!(
            "{} faces, closed {closed}, volume {}, area {}",
            body.faces.len(),
            m.volume,
            m.area
        );
    }
    Ok(())
}

/// A ring's one face is closed both ways: bounded by the circle around
/// its tube and the circle around its axis, each walked there and back.
/// Written as it is here (a B-spline surface), whole and cut in half
/// through its axis, it reads back as it was.
#[test]
fn a_ring_closed_both_ways_reads_back_as_it_was() -> anyhow::Result<()> {
    use workpiece_boolean::{Op, combine, read};
    use workpiece_core::world::ORIGIN;
    use workpiece_ops_testing as shapes;
    let mut b = Standalone::new();
    shapes::torus(&mut b, "ring", ORIGIN, 10.0, 2.0)?;
    shapes::block(&mut b, "block", ORIGIN, [30.0, 30.0, 30.0])?;
    let topo = &b.world.topo;
    let solid = |name: &str| read(topo, topo.resolve(name).expect("a body"));
    let (ring, block) = (solid("ring")?, solid("block")?);
    let volume = 2.0 * PI * PI * 10.0 * 4.0;
    assert!((measure(&ring).volume / volume - 1.0).abs() < 1e-9);
    // Half of it, and a quarter with a bite out of the tube's side.
    let half = block.moved(&|p| p + workpiece_core::math::Point3::new(0.0, 15.0, 0.0))?;
    let bite = block.moved(&|p| p + workpiece_core::math::Point3::new(26.0, 15.0, 15.0))?;
    let halved = combine(Op::Cut, &ring, &half)?.solid;
    let bitten = combine(Op::Cut, &ring, &bite)?.solid;
    for (name, was) in [("ring", ring), ("halved", halved), ("bitten", bitten)] {
        let bodies = [(name.to_owned(), was)];
        let text = crate::export(name, &bodies, workpiece_core::Unit::Millimetre)?;
        let back = import(text.as_bytes())?;
        assert!(back.refused.is_empty(), "{name}: {:?}", back.refused);
        assert_eq!(back.bodies.len(), 1, "{name}");
        let (a, b) = (measure(&bodies[0].1), measure(&back.bodies[0].solid));
        assert!(
            (a.volume - b.volume).abs() < 1e-9 * a.volume,
            "{name}: {} {}",
            a.volume,
            b.volume
        );
        assert!((a.area - b.area).abs() < 1e-9 * a.area, "{name}");
    }
    Ok(())
}

/// A whole ring as other systems write it: a `TOROIDAL_SURFACE` with
/// its two seams as edges, each used twice by the one loop.
const RING: &str = "ISO-10303-21;
HEADER;
FILE_DESCRIPTION((''),'2;1');
FILE_NAME('ring.step','',(''),(''),'','','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));
ENDSEC;
DATA;
#1=CARTESIAN_POINT('',(0.,0.,0.));
#2=DIRECTION('',(0.,0.,1.));
#3=DIRECTION('',(1.,0.,0.));
#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);
#5=CARTESIAN_POINT('',(10.,0.,0.));
#6=DIRECTION('',(0.,-1.,0.));
#7=AXIS2_PLACEMENT_3D('',#5,#6,#3);
#8=TOROIDAL_SURFACE('',#4,10.,2.);
#9=CIRCLE('',#4,12.);
#10=CIRCLE('',#7,2.);
#11=CARTESIAN_POINT('',(12.,0.,0.));
#12=VERTEX_POINT('',#11);
#13=EDGE_CURVE('',#12,#12,#9,.T.);
#14=EDGE_CURVE('',#12,#12,#10,.T.);
#15=ORIENTED_EDGE('',*,*,#13,.T.);
#16=ORIENTED_EDGE('',*,*,#14,.T.);
#17=ORIENTED_EDGE('',*,*,#13,.F.);
#18=ORIENTED_EDGE('',*,*,#14,.F.);
#19=EDGE_LOOP('',(#15,#16,#17,#18));
#20=FACE_OUTER_BOUND('',#19,.T.);
#21=ADVANCED_FACE('',(#20),#8,.T.);
#22=CLOSED_SHELL('',(#21));
#23=MANIFOLD_SOLID_BREP('ring',#22);
ENDSEC;
END-ISO-10303-21;
";

#[test]
fn a_whole_torus_with_its_seams_as_edges_is_read() -> anyhow::Result<()> {
    // As it is, and with its loop started at its other edge.
    let other = RING.replace("(#15,#16,#17,#18)", "(#16,#17,#18,#15)");
    for text in [RING, &other] {
        let found = import(text.as_bytes())?;
        assert!(found.refused.is_empty(), "{:?}", found.refused);
        assert_eq!(found.bodies.len(), 1);
        let m = measure(&found.bodies[0].solid);
        let (volume, area) = (2.0 * PI * PI * 10.0 * 4.0, 4.0 * PI * PI * 10.0 * 2.0);
        assert!((m.volume / volume - 1.0).abs() < 1e-9, "{}", m.volume);
        assert!((m.area / area - 1.0).abs() < 1e-9, "{}", m.area);
    }
    Ok(())
}

/// A ball stretched to an egg is no sphere any more: it is written as
/// the B-spline surface it is, which closes around and comes to a point
/// at both ends, with its seam from point to point as its one edge. The
/// seam is walked up at one side of the surface and down at the other.
#[test]
fn a_spline_surface_with_poles_and_a_seam_reads_back_as_it_was() -> anyhow::Result<()> {
    use workpiece_boolean::read;
    use workpiece_core::math::Point3;
    use workpiece_core::world::ORIGIN;
    use workpiece_ops_testing as shapes;
    let mut b = Standalone::new();
    shapes::sphere(&mut b, "ball", ORIGIN, 2.0)?;
    let topo = &b.world.topo;
    let ball = read(topo, topo.resolve("ball").expect("a body"))?;
    for stretch in [Point3::new(1.0, 1.0, 1.5), Point3::new(1.5, 1.0, 0.5)] {
        let egg = ball.sheared(&|p| p * stretch, false, 1.5)?;
        let bodies = [("egg".to_owned(), egg)];
        let text = crate::export("egg", &bodies, workpiece_core::Unit::Millimetre)?;
        assert!(!text.contains("SPHERICAL_SURFACE"));
        let back = import(text.as_bytes())?;
        assert!(back.refused.is_empty(), "{:?}", back.refused);
        let (a, b) = (measure(&bodies[0].1), measure(&back.bodies[0].solid));
        let volume = 4.0 / 3.0 * PI * 8.0 * stretch.x * stretch.y * stretch.z;
        assert!((a.volume / volume - 1.0).abs() < 1e-9, "{}", a.volume);
        assert!((b.volume / volume - 1.0).abs() < 1e-9, "{}", b.volume);
        assert!((a.area - b.area).abs() < 1e-9 * a.area);
    }
    Ok(())
}

/// A sphere's patch may come to its points at the ends of its first
/// parameter and close around its second, and lie any way in space. It
/// is written as a sphere about the axis through those points, so that
/// its seam, from point to point, is a seam of the sphere read back.
#[test]
fn a_ball_with_its_poles_along_the_first_parameter_reads_back() -> anyhow::Result<()> {
    use std::sync::Arc;
    use workpiece_boolean::read;
    use workpiece_core::math::{Point2, Point3};
    use workpiece_core::world::ORIGIN;
    use workpiece_core::world::topo::Curve2;
    use workpiece_ops_testing as shapes;
    let mut b = Standalone::new();
    shapes::sphere(&mut b, "ball", ORIGIN, 2.0)?;
    let topo = &b.world.topo;
    let ball = read(topo, topo.resolve("ball").expect("a body"))?;
    // Turned, so that its poles are on no axis of the world; and its
    // surface's two parameters swapped, the face turned over with them.
    let (x, y, z) = (
        Point3::new(2.0, 1.0, 2.0) / 3.0,
        Point3::new(1.0, 2.0, -2.0) / 3.0,
        Point3::new(-2.0, 2.0, 1.0) / 3.0,
    );
    let mut ball = ball.moved(&|p| x * p.x + y * p.y + z * p.z + Point3::new(5.0, 0.0, 0.0))?;
    for face in &mut ball.faces {
        face.surface = Arc::new(crate::geometry::swapped(&face.surface)?);
        face.outward = !face.outward;
        for step in face.loops.iter_mut().flatten() {
            let c = &step.pcurve;
            step.pcurve = Arc::new(Curve2::new(
                c.degree(),
                c.knots().to_vec(),
                c.control_points()
                    .iter()
                    .map(|q| Point2::new(q.y, q.x))
                    .collect(),
                Some(c.weights().to_vec()),
            )?);
        }
        for lp in &mut face.loops {
            lp.reverse();
            for step in lp.iter_mut() {
                match &mut step.walk {
                    workpiece_boolean::model::Walk::Edge { reversed, .. } => *reversed = !*reversed,
                    workpiece_boolean::model::Walk::Pole { .. } => {
                        step.pcurve = Arc::new(step.pcurve.reversed());
                    }
                }
            }
        }
    }
    let volume = 4.0 / 3.0 * PI * 8.0;
    assert!((measure(&ball).volume / volume - 1.0).abs() < 1e-9);
    let text = crate::export(
        "ball",
        &[("ball".to_owned(), ball)],
        workpiece_core::Unit::Millimetre,
    )?;
    assert!(text.contains("SPHERICAL_SURFACE"));
    let back = import(text.as_bytes())?;
    assert!(back.refused.is_empty(), "{:?}", back.refused);
    let m = measure(&back.bodies[0].solid);
    assert!((m.volume / volume - 1.0).abs() < 1e-9, "{}", m.volume);
    Ok(())
}

/// A cone that opens by next to nothing has its tip far beyond the
/// body: it is read where the body is, as exactly as a cylinder. And a
/// surface that widens by less than surfaces are told apart by is
/// written as the cylinder it is, not as such a cone.
#[test]
fn a_cone_that_hardly_opens_is_read_and_written_as_a_cylinder() -> anyhow::Result<()> {
    use workpiece_boolean::read;
    use workpiece_core::world::ORIGIN;
    use workpiece_ops_testing as shapes;
    let text = ROD.replace(
        "#7=CYLINDRICAL_SURFACE('',#4,1.);",
        "#7=CONICAL_SURFACE('',#4,1.,1.E-11);",
    );
    assert!(text.contains("CONICAL_SURFACE"));
    let found = import(text.as_bytes())?;
    assert!(found.refused.is_empty(), "{:?}", found.refused);
    let inch = 25.4_f64;
    let volume = measure(&found.bodies[0].solid).volume;
    assert!(
        (volume / (2.0 * PI * inch.powi(3)) - 1.0).abs() < 1e-9,
        "{volume}"
    );
    // A cone to its point, with no vertex there: only its base's circle
    // says where the body is, and the profile still starts at the tip.
    let pointed = "ISO-10303-21;
HEADER;
FILE_DESCRIPTION((''),'2;1');
FILE_NAME('cone.step','',(''),(''),'','','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));
ENDSEC;
DATA;
#1=CARTESIAN_POINT('',(0.,0.,0.));
#2=DIRECTION('',(0.,0.,1.));
#3=DIRECTION('',(1.,0.,0.));
#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);
#5=DIRECTION('',(0.,0.,-1.));
#6=AXIS2_PLACEMENT_3D('',#1,#5,#3);
#7=CONICAL_SURFACE('',#6,1.,0.4636476090008061);
#8=PLANE('',#4);
#10=CIRCLE('',#4,1.);
#12=CARTESIAN_POINT('',(1.,0.,0.));
#14=VERTEX_POINT('',#12);
#16=EDGE_CURVE('',#14,#14,#10,.T.);
#18=ORIENTED_EDGE('',*,*,#16,.T.);
#19=ORIENTED_EDGE('',*,*,#16,.F.);
#22=EDGE_LOOP('',(#19));
#23=FACE_OUTER_BOUND('',#22,.T.);
#24=ADVANCED_FACE('',(#23),#8,.F.);
#28=EDGE_LOOP('',(#18));
#30=FACE_OUTER_BOUND('',#28,.T.);
#32=ADVANCED_FACE('',(#30),#7,.T.);
#33=CLOSED_SHELL('',(#24,#32));
#34=MANIFOLD_SOLID_BREP('cone',#33);
ENDSEC;
END-ISO-10303-21;
";
    let found = import(pointed.as_bytes())?;
    assert!(found.refused.is_empty(), "{:?}", found.refused);
    let volume = measure(&found.bodies[0].solid).volume;
    assert!((volume / (2.0 * PI / 3.0) - 1.0).abs() < 1e-9, "{volume}");
    let mut b = Standalone::new();
    shapes::cone(&mut b, "rod", ORIGIN, 1.0, 1.0 + 2e-10, 2.0)?;
    let topo = &b.world.topo;
    let rod = read(topo, topo.resolve("rod").expect("a body"))?;
    let text = crate::export(
        "rod",
        &[("rod".to_owned(), rod)],
        workpiece_core::Unit::Millimetre,
    )?;
    assert!(text.contains("CYLINDRICAL_SURFACE") && !text.contains("CONICAL_SURFACE"));
    let back = import(text.as_bytes())?;
    assert!(back.refused.is_empty(), "{:?}", back.refused);
    let volume = measure(&back.bodies[0].solid).volume;
    assert!((volume / (2.0 * PI) - 1.0).abs() < 1e-9, "{volume}");
    Ok(())
}

/// A file says how near two of its points are one. An edge's end that
/// near to its curve is on it, however short the curve: a body with
/// faces a hair apart has edges a thousandth of a millimetre long whose
/// vertices are a tenth of that off them.
#[test]
fn an_end_as_near_its_curve_as_the_file_says_is_on_it() -> anyhow::Result<()> {
    use crate::geometry::{CurveKind, Reader, edge_curve};
    use workpiece_core::math::Point3;
    use workpiece_core::world::topo::Curve3;
    let text = ROD.replace(
        "#45=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#42,#44))",
        "#46=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-6),#42,'distance_accuracy_value','');
#45=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#46))GLOBAL_UNIT_ASSIGNED_CONTEXT((#42,#44))",
    );
    let file = crate::part21::File::new(text.as_bytes())?;
    let reader = Reader::new(&file);
    assert!(
        (reader.closeness - 25.4e-6).abs() < 1e-15,
        "{}",
        reader.closeness
    );
    let file = crate::part21::File::new(ROD.as_bytes())?;
    assert_eq!(Reader::new(&file).closeness, 0.0);
    // A curve of a thousandth of a millimetre, and a vertex a little
    // more than a ten thousandth off its start.
    let (a, b) = (Point3::new(5.0, 0.0, 0.0), Point3::new(5.000_001, 0.0, 0.0));
    let kind = CurveKind::Spline(Curve3::line(a, b)?);
    let from = a + Point3::new(0.0, 1.1e-7, 0.0);
    assert!(edge_curve(&kind, from, b, false, true, 1e-7).is_err());
    let (_, range) = edge_curve(&kind, from, b, false, true, 1e-6)?;
    assert_eq!(range, (0.0, 1.0));
    Ok(())
}

/// An AP242 file with no exact solid, only its triangles: a wedge of
/// 3 x 4 x 2 centimetres as a tessellated solid, its ends two triangles,
/// its sides a strip and a fan over the face's own numbering of the
/// points; and the same triangles as a shell that is left open.
#[test]
fn a_tessellated_solid_is_read_as_the_solid_its_triangles_bound() -> anyhow::Result<()> {
    let text = "ISO-10303-21;
HEADER;
FILE_DESCRIPTION((''),'2;1');
FILE_NAME('wedge.stp','',(''),(''),'','','');
FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF { 1 0 10303 442 1 1 4 }'));
ENDSEC;
DATA;
#1=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.CENTI.,.METRE.));
#2=(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.));
#3=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#1,#2))REPRESENTATION_CONTEXT('',''));
#4=COORDINATES_LIST('',6,((0.,0.,0.),(3.,0.,0.),(0.,4.,0.),(0.,0.,2.),(3.,0.,2.),(0.,4.,2.)));
#5=TRIANGULATED_FACE('',#4,0,(),$,(),((1,3,2),(4,5,6)));
#6=COMPLEX_TRIANGULATED_FACE('',#4,0,(),$,(1,2,4,5,3,6),((1,2,3,4),(2,5,4,6)),((5,1,3,6)));
#7=TESSELLATED_SOLID('wedge',(#5,#6),$);
#8=TESSELLATED_SHAPE_REPRESENTATION('',(#7),#3);
ENDSEC;
END-ISO-10303-21;
";
    let found = import(text.as_bytes())?;
    assert!(found.refused.is_empty(), "{:?}", found.refused);
    assert_eq!(found.bodies.len(), 1);
    let body = &found.bodies[0];
    assert_eq!(body.name, "wedge");
    assert_eq!(body.solid.faces.len(), 5);
    let m = measure(&body.solid);
    assert!((m.volume - 12_000.0).abs() < 1e-6, "{}", m.volume);
    assert!((m.area - 3_600.0).abs() < 1e-6, "{}", m.area);
    // Triangles that do not close, as a shell: a surface, which is no
    // solid and is not read as one.
    let open = text.replace(
        "#7=TESSELLATED_SOLID('wedge',(#5,#6),$)",
        "#7=TESSELLATED_SHELL('wedge',(#6),$)",
    );
    let found = import(open.as_bytes())?;
    assert!(found.bodies.is_empty() && found.refused.is_empty());
    Ok(())
}

#[test]
#[ignore = "reads the STEP file WORKPIECE_STEP names: to try one by hand"]
fn a_step_file_by_hand() -> anyhow::Result<()> {
    let path = std::env::var("WORKPIECE_STEP")?;
    let found = import(&std::fs::read(&path)?)?;
    for why in &found.refused {
        println!("refused: {why}");
    }
    for body in &found.bodies {
        let m = measure(&body.solid);
        println!(
            "{:?}: {} faces, volume {}, area {}",
            body.name,
            body.solid.faces.len(),
            m.volume,
            m.area
        );
        for (f, face) in body.solid.faces.iter().enumerate() {
            let steps: Vec<usize> = face.loops.iter().map(Vec::len).collect();
            println!("  face {f}: loops of {steps:?} steps");
        }
    }
    Ok(())
}

/// A napkin ring whose ball has its poles on the ring's rims: a ball of
/// radius 5 turned so that its axis runs to (3, 0, 4), bored through
/// along z by a cylinder of radius 3. Its sphere is written with poles
/// off every edge of its face (the face's loops would run through them,
/// and a reader following them on the sphere's parameters is lost
/// there), and the file reads back as the ring.
#[test]
fn a_sphere_is_written_with_its_poles_off_its_edges() -> anyhow::Result<()> {
    use workpiece_boolean::{Op, combine, read};
    use workpiece_core::Pose;
    use workpiece_core::math::{Point3, rotation_y};
    use workpiece_core::world::{Datum, DatumFrame};
    use workpiece_ops_testing as shapes;
    let mut b = Standalone::new();
    let mut frame = |name: &str, pose: Pose| -> anyhow::Result<_> {
        b.world
            .datums
            .insert(name.to_owned(), Datum::Frame(DatumFrame::from_pose(pose)?));
        Ok(name.to_owned())
    };
    // (Turned about y so that z goes to (0.6, 0, 0.8).)
    let turn = rotation_y(libm::atan2(0.6, 0.8));
    let ball_at = frame(
        "ball-frame",
        Pose::from_rotation_translation(turn, Point3::ZERO),
    )?;
    let bore_at = frame(
        "bore-frame",
        Pose::from_rotation_translation(rotation_y(0.0), Point3::new(0.0, 0.0, -6.0)),
    )?;
    shapes::sphere(&mut b, "ball", &ball_at, 5.0)?;
    shapes::cylinder(&mut b, "bore", &bore_at, 3.0, 12.0)?;
    let topo = &b.world.topo;
    let solid = |name: &str| read(topo, topo.resolve(name).expect("a body"));
    let ring = combine(Op::Cut, &solid("ball")?, &solid("bore")?)?.solid;
    // A napkin ring of height 8: πh³/6.
    let volume = PI * 512.0 / 6.0;
    assert!((measure(&ring).volume / volume - 1.0).abs() < 1e-9);
    let bodies = [("ring".to_owned(), ring)];
    let text = crate::export("ring", &bodies, workpiece_core::Unit::Millimetre)?;
    // The instances of the file, by number.
    let line = |n: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("{n}=")))
            .unwrap_or_else(|| panic!("no {n}"))
            .to_owned()
    };
    let numbers = |l: &str| -> Vec<f64> {
        let inner = &l[l.rfind('(').expect("a list") + 1..l.find(')').expect("a list")];
        inner
            .split(',')
            .map(|x| x.parse().expect("a number"))
            .collect()
    };
    let refs = |l: &str| -> Vec<String> {
        l.split([',', ')', '('])
            .filter(|x| x.starts_with('#'))
            .map(str::to_owned)
            .collect()
    };
    let sphere = text
        .lines()
        .find(|l| l.contains("SPHERICAL_SURFACE"))
        .expect("a sphere");
    let placed = line(&refs(sphere)[1]);
    let [at, axis, _] = &refs(&placed)[..] else {
        panic!("{placed}");
    };
    let centre = Point3::from_slice(&numbers(&line(at)));
    let axis = Point3::from_slice(&numbers(&line(axis)));
    let vertices: Vec<Point3> = text
        .lines()
        .filter(|l| l.contains("VERTEX_POINT"))
        .map(|l| Point3::from_slice(&numbers(&line(refs(l).last().expect("a point")))))
        .collect();
    assert!(!vertices.is_empty());
    for pole in [centre + axis * 5.0, centre - axis * 5.0] {
        for v in &vertices {
            assert!(v.distance(pole) > 0.1, "a pole {pole} at the vertex {v}");
        }
    }
    let back = import(text.as_bytes())?;
    assert!(back.refused.is_empty(), "{:?}", back.refused);
    let m = measure(&back.bodies[0].solid);
    assert!((m.volume / volume - 1.0).abs() < 1e-9, "{}", m.volume);
    Ok(())
}

/// A zip file of `files`, stored as they are (the sums left out: the
/// reader here does not look at them).
fn stored_zip(files: &[(&str, &str)]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut directory: Vec<u8> = Vec::new();
    for (name, text) in files {
        let (at, size) = (out.len() as u32, text.len() as u32);
        let mut about: Vec<u8> = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0, 0, 0, 0, 0];
        about.extend(size.to_le_bytes());
        about.extend(size.to_le_bytes());
        about.extend((name.len() as u16).to_le_bytes());
        about.extend(0_u16.to_le_bytes());
        out.extend(b"PK\x03\x04");
        out.extend(&about);
        out.extend(name.as_bytes());
        out.extend(text.as_bytes());
        directory.extend(b"PK\x01\x02\x14\x00");
        directory.extend(&about);
        directory.extend([0; 10]);
        directory.extend(at.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let (at, size, count) = (out.len() as u32, directory.len() as u32, files.len() as u16);
    out.extend(directory);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0_u16.to_le_bytes());
    out
}

#[test]
fn a_3mf_file_is_what_it_says_to_build() -> anyhow::Result<()> {
    // A tetrahedron of a centimetre along each axis, in another model
    // file; put into an object twice (once moved), which is built twice
    // (once moved): four of it, in millimetres. An object nothing builds
    // and the vertices of a slice are passed over.
    let tetrahedron = r#"<model unit="centimeter"><resources><object id="1"><mesh><vertices>
        <vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/><vertex x="0" y="0" z="1"/>
        </vertices><triangles><triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/>
        <triangle v1="1" v2="2" v3="3"/><triangle v1="0" v2="3" v3="2"/></triangles></mesh></object></resources></model>"#;
    let model = r#"<model unit="centimeter" xmlns:p="p" xmlns:s="s"><resources>
        <s:slicestack id="9"><s:slice ztop="1"><s:vertices><s:vertex x="0" y="0"/></s:vertices></s:slice></s:slicestack>
        <object id="2"><components>
          <component p:path="/3D/other.model" objectid="1"/>
          <component p:path="/3D/other.model" objectid="1" transform="1 0 0 0 1 0 0 0 1 5 0 0"/>
        </components></object>
        <object id="3"><mesh><vertices><vertex x="0" y="0" z="0"/><vertex x="9" y="0" z="0"/><vertex x="0" y="9" z="0"/></vertices>
          <triangles><triangle v1="0" v2="1" v3="2"/></triangles></mesh></object>
        </resources><build><item objectid="2"/><item objectid="2" transform="1 0 0 0 1 0 0 0 1 0 0 7"/></build></model>"#;
    let file = stored_zip(&[("3D/3dmodel.model", model), ("3D/other.model", tetrahedron)]);
    let meshes = crate::read_3mf(&file)?;
    assert_eq!(meshes.len(), 2);
    for (points, triangles) in &meshes {
        assert_eq!((points.len(), triangles.len()), (8, 8));
    }
    let reach = |mesh: &(Vec<workpiece_core::math::Point3>, Vec<[usize; 3]>)| {
        mesh.0
            .iter()
            .fold(workpiece_core::math::Point3::splat(f64::MIN), |high, p| {
                high.max(*p)
            })
    };
    // (Ten millimetres to the centimetre; the second tetrahedron 50 mm
    // along x, the second item 70 mm up.)
    assert!(
        (reach(&meshes[0]) - workpiece_core::math::Point3::new(60.0, 10.0, 10.0)).length() < 1e-9
    );
    assert!(
        (reach(&meshes[1]) - workpiece_core::math::Point3::new(60.0, 10.0, 80.0)).length() < 1e-9
    );
    // And each is a solid: two tetrahedra of a sixth of a cubic centimetre.
    let solids = crate::import_3mf(&file, "mesh")?;
    assert_eq!(solids.len(), 2);
    Ok(())
}

#[test]
fn a_loop_or_a_face_the_wrong_way_around_is_told_by_the_others() -> anyhow::Result<()> {
    let right = measure(&import(ROD.as_bytes())?.bodies[0].solid);
    let swaps = [
        // The top's side of its plane.
        ("#26),#9,.T.);", "#26),#9,.F.);"),
        // The upper circle as the side goes along it: both go the same
        // way around then.
        (
            "#21=ORIENTED_EDGE('',*,*,#17,.F.);",
            "#21=ORIENTED_EDGE('',*,*,#17,.T.);",
        ),
    ];
    for (is, was) in swaps {
        let found = import(ROD.replace(is, was).as_bytes())?;
        assert!(found.refused.is_empty(), "{was}: {:?}", found.refused);
        let m = measure(&found.bodies[0].solid);
        assert!(
            (m.volume - right.volume).abs() < 1e-6,
            "{was}: {}",
            m.volume
        );
    }
    Ok(())
}

#[test]
fn a_bore_across_a_rod_is_read_from_a_few_points_of_its_rims() -> anyhow::Result<()> {
    // The rod with a radius of 5 and a height of 10, and a bore of
    // radius 1 along x through its middle: one of its mouths is where
    // the rod's surface starts and ends. The rims are said by the
    // corners of a polyline, as some systems write what two surfaces
    // have in common.
    const N: usize = 24;
    let mut more = String::new();
    for (k, side) in [1.0_f64, -1.0].into_iter().enumerate() {
        let at = 100 + 100 * k;
        for i in 0..=N {
            let (z, y) = libm::sincos(std::f64::consts::TAU * i as f64 / N as f64);
            let x = side * (25.0 - y * y).sqrt();
            more += &format!(
                "#{}=CARTESIAN_POINT('',({x:?},{y:?},{:?}));\n",
                at + i,
                5.0 + z
            );
        }
        let points: Vec<String> = (0..=N).map(|i| format!("#{}", at + i)).collect();
        let knots: Vec<String> = (0..=N).map(|i| format!("{i}.")).collect();
        let times: Vec<&str> = (0..=N)
            .map(|i| if i % N == 0 { "2" } else { "1" })
            .collect();
        let (on_rod, on_bore) = if side > 0.0 {
            (".F.", ".T.")
        } else {
            (".T.", ".F.")
        };
        more += &format!(
            "#{c}=B_SPLINE_CURVE_WITH_KNOTS('',1,({}),.UNSPECIFIED.,.F.,.F.,({}),({}),.UNSPECIFIED.);
#{v}=VERTEX_POINT('',#{at});
#{e}=EDGE_CURVE('',#{v},#{v},#{c},.T.);
#{a}=ORIENTED_EDGE('',*,*,#{e},{on_rod});
#{b}=ORIENTED_EDGE('',*,*,#{e},{on_bore});
#{la}=EDGE_LOOP('',(#{a}));
#{lb}=EDGE_LOOP('',(#{b}));
#{fa}=FACE_BOUND('',#{la},.T.);
#{fb}=FACE_BOUND('',#{lb},.T.);
",
            points.join(","),
            times.join(","),
            knots.join(","),
            c = at + 50,
            v = at + 51,
            e = at + 52,
            a = at + 53,
            b = at + 54,
            la = at + 55,
            lb = at + 56,
            fa = at + 57,
            fb = at + 58,
        );
    }
    more += "#300=CARTESIAN_POINT('',(0.,0.,5.));
#301=AXIS2_PLACEMENT_3D('',#300,#3,#2);
#302=CYLINDRICAL_SURFACE('',#301,1.);
#303=ADVANCED_FACE('',(#158,#258),#302,.F.);
#40=";
    let text = ROD
        .replace("#4,1.)", "#4,5.)")
        .replace("#6,1.)", "#6,5.)")
        .replace("(1.,0.,0.));\n#13", "(5.,0.,0.));\n#13")
        .replace("(1.,0.,2.)", "(5.,0.,10.)")
        .replace("(0.,0.,2.)", "(0.,0.,10.)")
        .replace("(#30,#31)", "(#30,#31,#157,#257)")
        .replace("#27,#32)", "#27,#32,#303)")
        .replace("LENGTH_MEASURE(25.4)", "LENGTH_MEASURE(1.)")
        .replace("#40=", &more);
    let found = import(text.as_bytes())?;
    assert!(found.refused.is_empty(), "{:?}", found.refused);
    let solid = &found.bodies[0].solid;
    // What the bore takes away: its chords, over its width.
    let steps = 20_000;
    let bored: f64 = (0..steps)
        .map(|i| {
            let a = PI * (i as f64 + 0.5) / steps as f64;
            let (sin, cos) = libm::sincos(a);
            // (Across it by the angle, where nothing is steep.)
            2.0 * (25.0 - cos * cos).sqrt() * 2.0 * sin * sin * PI / steps as f64
        })
        .sum();
    let want = 250.0 * PI - bored;
    let volume = measure(solid).volume;
    // (Of the corners alone it would be off by a hundredth of the bore.)
    assert!((volume - want).abs() < 1e-4 * bored, "{volume}, not {want}");
    Ok(())
}
