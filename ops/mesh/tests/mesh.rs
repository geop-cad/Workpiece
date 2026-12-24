//! What is done to meshes, and the bodies they make.

use std::collections::BTreeSet;
use workpiece_ops_mesh::MeshArgs;

use workpiece_core::math::Point3;
use workpiece_ops_mesh::poly::{Item, Poly, edge};
use workpiece_ops_mesh::{Primitive, body, ops, subd};

fn cube() -> Poly {
    Primitive::Box.mesh(2.0, 1, Point3::ZERO)
}

/// How many edges of `mesh` are not between exactly two faces that
/// walk them opposite ways.
fn open(mesh: &Poly) -> usize {
    let mut bad = 0;
    for ((a, b), sides) in mesh.edges() {
        let ways: Vec<bool> = sides
            .iter()
            .map(|s| mesh.faces[s.face][s.corner] == a)
            .collect();
        let _ = b;
        if ways.len() != 2 || ways[0] == ways[1] {
            bad += 1;
        }
    }
    bad
}

/// The volume a closed mesh encloses.
fn volume(mesh: &Poly) -> f64 {
    let mut sum = 0.0;
    for ring in &mesh.faces {
        for k in 1..ring.len() - 1 {
            let [a, b, c] = [ring[0], ring[k], ring[k + 1]].map(|v| mesh.points[v]);
            sum += a.dot(b.cross(c));
        }
    }
    sum / 6.0
}

fn top(mesh: &Poly) -> usize {
    (0..mesh.faces.len())
        .find(|&f| mesh.normal(f).z > 0.9)
        .expect("a face up")
}

fn close(got: f64, wanted: f64) {
    assert!((got - wanted).abs() < 1e-9, "{got} is not {wanted}");
}

#[test]
fn faces_are_extruded_inset_and_bevelled() {
    let cube = cube();
    let up = [Item::Face(top(&cube))];
    let (taller, picked) = ops::extrude(&cube, &up, 1.0).unwrap();
    assert_eq!(open(&taller), 0);
    close(volume(&taller), 12.0);
    assert_eq!(taller.faces.len(), 10);
    assert!(matches!(picked[..], [Item::Face(_)]));

    // A rim set in, and what is inside pushed down: a pocket.
    let (pocket, _) = ops::inset(&cube, &up, 0.5, -1.0, false).unwrap();
    assert_eq!(open(&pocket), 0);
    close(volume(&pocket), 8.0 - 7.0 / 3.0);

    // An edge cut away: a prism with legs of the width goes.
    let along = cube
        .edges()
        .into_keys()
        .find(|&(a, b)| cube.points[a].z > 0.0 && cube.points[b].z > 0.0)
        .unwrap();
    let (cut, faces) = ops::bevel(&cube, &[Item::Edge(along.0, along.1)], 0.5).unwrap();
    assert_eq!(open(&cut), 0, "{cut:?}");
    close(volume(&cut), 8.0 - 0.5 * 0.5 * 0.5 * 2.0);
    assert_eq!(faces.len(), 1);

    // All twelve: a face for each edge and one at each corner.
    let all: Vec<Item> = cube
        .edges()
        .into_keys()
        .map(|(a, b)| Item::Edge(a, b))
        .collect();
    let (round, faces) = ops::bevel(&cube, &all, 0.25).unwrap();
    assert_eq!(open(&round), 0);
    assert_eq!(faces.len(), 12 + 8);
    assert_eq!(round.faces.len(), 6 + 12 + 8);
    assert!(volume(&round) < 8.0 && volume(&round) > 7.0);
}

#[test]
fn loops_are_cut_and_found() {
    let cube = cube();
    let upright = cube
        .edges()
        .into_keys()
        .find(|&(a, b)| (cube.points[a].z - cube.points[b].z).abs() > 1.0)
        .unwrap();
    let (cut, picked) = ops::loop_cut(&cube, upright, 2, 0.0).unwrap();
    assert_eq!(open(&cut), 0);
    assert_eq!(cut.faces.len(), 6 + 4 * 2);
    assert_eq!(picked.len(), 8);
    close(volume(&cut), 8.0);
    // The new loops are found from any of their edges.
    let Item::Edge(a, b) = picked[0] else {
        panic!()
    };
    assert_eq!(ops::edge_loop(&cut, edge(a, b)).len(), 4);

    // A knife's cut: a point on each of two edges of a face, joined.
    let ring = cube.faces[0].clone();
    let cuts = [
        (edge(ring[0], ring[1]), vec![0.5]),
        (edge(ring[2], ring[3]), vec![0.5]),
    ];
    let (mut split, new) = ops::split_edges(&cube, &cuts.into_iter().collect());
    let ends: Vec<usize> = new.values().flatten().copied().collect();
    assert!(ops::connect(&mut split, ends[0], ends[1]));
    assert_eq!(open(&split), 0);
    assert_eq!(split.faces.len(), 7);
}

#[test]
fn holes_are_made_and_closed_again() {
    let cube = cube();
    let up = top(&cube);
    let (holed, _) = ops::delete(&cube, &[Item::Face(up)]).unwrap();
    assert_eq!(holed.faces.len(), 5);
    assert_eq!(holed.points.len(), 8);
    let rim: Vec<Item> = holed
        .edges()
        .into_iter()
        .filter(|(_, s)| s.len() == 1)
        .map(|((a, b), _)| Item::Edge(a, b))
        .collect();
    assert_eq!(rim.len(), 4);
    let (closed, _) = ops::fill(&holed, &rim).unwrap();
    assert_eq!(open(&closed), 0);
    close(volume(&closed), 8.0);

    // Two holes facing each other are bridged: a tunnel.
    let grid = Primitive::Box.mesh(3.0, 3, Point3::ZERO);
    let middle = |z: f64| {
        (0..grid.faces.len())
            .find(|&f| grid.center(f).distance(Point3::new(0.0, 0.0, z)) < 1e-9)
            .unwrap()
    };
    let (tunnel, walls) =
        ops::bridge(&grid, &[Item::Face(middle(1.5)), Item::Face(middle(-1.5))]).unwrap();
    assert_eq!(open(&tunnel), 0);
    assert_eq!(walls.len(), 4);
    close(volume(&tunnel), 27.0 - 3.0);
}

#[test]
fn what_is_dissolved_leaves_no_hole() {
    let grid = Primitive::Box.mesh(2.0, 2, Point3::ZERO);
    assert_eq!(grid.faces.len(), 24);
    // The point in the middle of a side: its four faces become one.
    let middle = grid
        .points
        .iter()
        .position(|p| p.distance(Point3::Z) < 1e-9)
        .unwrap();
    let (fewer, _) = ops::dissolve(&grid, &[Item::Vertex(middle)]).unwrap();
    assert_eq!(fewer.faces.len(), 21);
    assert_eq!(open(&fewer), 0);
    close(volume(&fewer), 8.0);
    // An edge: the faces on both sides of it become one.
    let (a, b) = grid
        .edges()
        .into_keys()
        .find(|&(a, b)| a == middle || b == middle)
        .unwrap();
    let (fewer, _) = ops::dissolve(&grid, &[Item::Edge(a, b)]).unwrap();
    assert_eq!(fewer.faces.len(), 23);
    assert_eq!(open(&fewer), 0);
    // Merged points: an edge collapsed takes its faces' corner.
    let (merged, picked) = ops::merge(&grid, &[Item::Edge(a, b)], false).unwrap();
    assert_eq!(merged.points.len(), grid.points.len() - 1);
    assert_eq!(picked.len(), 1);
    assert_eq!(open(&merged), 0);
    // Subdividing and welding back.
    let (finer, _) = ops::subdivide(&grid, &[Item::Face(0)]).unwrap();
    assert_eq!(finer.faces.len(), 27);
    assert_eq!(open(&finer), 0);
    let (tris, _) = ops::triangulate(&grid, &[], false).unwrap();
    assert_eq!(tris.faces.len(), 48);
    let (quads, _) = ops::quads(&tris, &[]).unwrap();
    assert_eq!(quads.faces.len(), 24);
    assert_eq!(open(&quads), 0);
}

#[test]
fn a_mirrored_half_makes_a_whole() {
    let cube = cube();
    // The half with x ≥ 0: the box cut by a loop, the far side gone.
    let across = cube
        .edges()
        .into_keys()
        .find(|&(a, b)| (cube.points[a].x - cube.points[b].x).abs() > 1.0)
        .unwrap();
    let (cut, _) = ops::loop_cut(&cube, across, 1, 0.0).unwrap();
    let far: Vec<Item> = (0..cut.points.len())
        .filter(|&v| cut.points[v].x < -0.5)
        .map(Item::Vertex)
        .collect();
    let (half, _) = ops::delete(&cut, &far).unwrap();
    assert_eq!(open(&half), 4);
    let whole = ops::mirrored(&half, [true, false, false], 1e-9);
    assert_eq!(open(&whole), 0);
    close(volume(&whole), 8.0);
    // Thickened, an open skin is closed.
    let grid = Primitive::Plane.mesh(2.0, 2, Point3::ZERO);
    let (slab, _) = ops::solidify(&grid, &[], 0.5).unwrap();
    assert_eq!(open(&slab), 0);
    close(volume(&slab), 2.0);
}

#[test]
fn meshes_make_sound_bodies() -> anyhow::Result<()> {
    // Flat: the box itself.
    let pieces = body::bodies(&cube(), false, 0, "m")?;
    assert_eq!(pieces.len(), 1);
    assert!(pieces[0].closed);
    let (v, a) = workpiece_ops_testing::sound(&pieces[0].solid)?;
    workpiece_ops_testing::close(v, 8.0, 1e-9);
    workpiece_ops_testing::close(a, 24.0, 1e-9);

    // Smooth: something round inside the box, a face for each quad.
    let pieces = body::bodies(&cube(), true, 0, "m")?;
    assert!(pieces[0].closed);
    assert_eq!(pieces[0].solid.faces.len(), 24);
    let (v, _) = workpiece_ops_testing::sound(&pieces[0].solid)?;
    // (What the mesh goes to, subdivided again and again.)
    let mut fine = cube();
    for _ in 0..6 {
        fine = subd::refined(&fine);
    }
    assert!(
        (v - volume(&fine)).abs() < 0.003 * v,
        "{v} and {}",
        volume(&fine)
    );
    // Where four quads meet at every corner of a face, the face is
    // one face of the body, and the very surface: only those at the
    // eight corners of a finer box are in four.
    let finer = Primitive::Box.mesh(2.0, 3, Point3::ZERO);
    let pieces = body::bodies(&finer, true, 0, "m")?;
    assert_eq!(pieces[0].solid.faces.len(), 54 - 24 + 4 * 24);
    workpiece_ops_testing::sound(&pieces[0].solid)?;

    // Creased all around its top, the surface ends there in an edge:
    // more of the box is kept.
    let mut creased = cube();
    let up = top(&creased);
    let ring = creased.faces[up].clone();
    for k in 0..4 {
        creased
            .creases
            .insert(edge(ring[k], ring[(k + 1) % 4]), 1.0);
    }
    let sharp = body::bodies(&creased, true, 0, "m")?;
    let (u, _) = workpiece_ops_testing::sound(&sharp[0].solid)?;
    assert!(u > v, "{u} and {v}");

    // Other faces than quads: a cone, flat and smooth.
    let cone = Primitive::Cone.mesh(2.0, 8, Point3::ZERO);
    let flat = body::bodies(&cone, false, 0, "m")?;
    let (v, _) = workpiece_ops_testing::sound(&flat[0].solid)?;
    workpiece_ops_testing::close(v, volume(&cone), 1e-9);
    let round = body::bodies(&cone, true, 0, "m")?;
    workpiece_ops_testing::sound(&round[0].solid)?;

    // An open mesh makes a sheet.
    let grid = Primitive::Plane.mesh(2.0, 3, Point3::ZERO);
    let sheet = body::bodies(&grid, true, 0, "m")?;
    assert!(!sheet[0].closed);
    assert!(sheet[0].solid.faces.len() >= 9);
    let mut topo = workpiece_core::world::topo::Topo::new();
    workpiece_boolean::io::write_sheet(&mut topo, &sheet[0].solid, "it")?;
    assert_eq!(topo.validate(), Ok(()));

    // The surface is where the rules of subdivision say: a point of
    // the mesh subdivided again and again goes to the patch's corner.
    let mut mesh = cube();
    for _ in 0..5 {
        mesh = subd::refined(&mesh);
    }
    let limit = subd::patches(&cube()).corners[0];
    assert!(
        mesh.points[0].distance(limit) < 2e-3,
        "{:?} {limit:?}",
        mesh.points[0]
    );
    Ok(())
}

#[test]
fn a_mirror_takes_the_upper_half() {
    // A box about the origin, mirrored across x: its half, cut along
    // the plane — and whole again with its image.
    let half = ops::upper_half(&cube(), 0, 1e-9);
    assert!(half.points.iter().all(|p| p.x >= 0.0));
    assert_eq!(open(&half), 4);
    let whole = ops::mirrored(&half, [true, false, false], 1e-9);
    assert_eq!(open(&whole), 0);
    close(volume(&whole), 8.0);
    // Faces split off move by themselves; blown up, a box is larger.
    let (loose, picked) = ops::detach(&cube(), &[Item::Face(0)]).unwrap();
    assert_eq!(loose.points.len(), 12);
    assert_eq!(picked, [Item::Face(0)]);
    let (larger, _) = ops::inflate(&cube(), &[], 0.1).unwrap();
    assert!(volume(&larger) > 8.0);
}

#[test]
fn a_mesh_step_is_written_read_and_built() -> anyhow::Result<()> {
    use workpiece_ops_mesh::Mesh;
    let mut step = MeshArgs::starting("subd1", 2.0, true);
    step.args.mesh.creases.insert((0, 1), 1.0);
    step.args.mesh.creases.insert((1, 2), 0.4);
    step.args.mirror = [true, false, false];
    let text = serde_json::to_string(&step)?;
    let read: Mesh = serde_json::from_str(&text)?;
    assert_eq!(read, step);
    // Built: a solid called after the step, or — with a face gone — a
    // sheet.
    let mut b = workpiece_ops_testing::Standalone::new();
    let whole = MeshArgs::starting("subd1", 2.0, true);
    whole.apply(&mut b)?;
    workpiece_ops_testing::check(&b);
    assert!(b.world.topo.lookup("subd1").is_some());
    let mut open = MeshArgs::starting("mesh1", 2.0, false);
    open.args.mesh.faces.pop();
    open.apply(&mut b)?;
    workpiece_ops_testing::check(&b);
    assert!(b.world.topo.lookup("mesh1/f0").is_some());
    // A finer mesh is still quick to make a surface of.
    let fine = Primitive::Box.mesh(2.0, 8, Point3::ZERO);
    let started = std::time::Instant::now();
    let pieces = body::bodies(&fine, true, 0, "m")?;
    let mut topo = workpiece_core::world::topo::Topo::new();
    workpiece_boolean::write(&mut topo, &pieces[0].solid, "it")?;
    eprintln!(
        "{} faces in {:?}",
        pieces[0].solid.faces.len(),
        started.elapsed()
    );
    assert!(started.elapsed().as_secs_f64() < 5.0);
    Ok(())
}

#[test]
fn points_are_extruded_into_lines_that_make_curves() -> anyhow::Result<()> {
    use workpiece_ops_mesh::{Mesh, lines};
    // A point by itself, extruded: one more point and a line to it.
    let mut poly = Poly::default();
    poly.points.push(Point3::ZERO);
    let (one, now) = ops::extrude(&poly, &[Item::Vertex(0)], 2.0).unwrap();
    assert_eq!(one.points.len(), 2);
    assert_eq!(one.lines, BTreeSet::from([edge(0, 1)]));
    assert_eq!(now, vec![Item::Vertex(1)]);
    // Again from its end: on along the line.
    let (two, now) = ops::extrude(&one, &now, 2.0).unwrap();
    assert_eq!(two.lines.len(), 2);
    assert!(two.points[2].abs_diff_eq(Point3::new(0.0, 0.0, 4.0), 1e-12));
    assert_eq!(now, vec![Item::Vertex(2)]);
    // A line extruded is a face, and a line no more.
    let (face, _) = ops::extrude(&one, &[Item::Edge(0, 1)], 1.0).unwrap();
    assert_eq!((face.faces.len(), face.lines.len()), (1, 0));
    // Lines are dissolved and deleted.
    let (shorter, _) = ops::dissolve(&two, &[Item::Vertex(1)]).unwrap();
    assert_eq!(shorter.lines, BTreeSet::from([edge(0, 1)]));
    let (none, _) = ops::delete(&two, &[Item::Edge(0, 1), Item::Edge(1, 2)]).unwrap();
    assert!(none.lines.is_empty() && none.points.is_empty());

    // Four points in a run: one smooth curve, a wire body whose edge
    // later steps refer to.
    let mut step = MeshArgs::starting("subd1", 2.0, true);
    let base = step.args.mesh.points.len();
    for p in [
        [5.0, 0.0, 0.0],
        [8.0, 0.0, 0.0],
        [8.0, 3.0, 0.0],
        [11.0, 3.0, 2.0],
    ] {
        step.args.mesh.points.push(Point3::from_array(p));
    }
    for k in 0..3 {
        step.args.mesh.lines.insert(edge(base + k, base + k + 1));
    }
    assert_eq!(lines::runs(&step.args.mesh).len(), 1);
    let text = serde_json::to_string(&step)?;
    assert_eq!(serde_json::from_str::<Mesh>(&text)?, step);
    let mut b = workpiece_ops_testing::Standalone::new();
    step.apply(&mut b)?;
    workpiece_ops_testing::check(&b);
    assert!(b.world.topo.lookup("subd1").is_some(), "the faces' body");
    let found = b.world.topo.lookup("subd1/curves/e0");
    assert!(
        matches!(found, Some(workpiece_core::world::topo::EntityId::Edge(_))),
        "the curve is an edge to refer to: {found:?}"
    );
    // A corner in the middle: two curves.
    step.args.mesh.corners.insert(base + 1);
    assert_eq!(lines::runs(&step.args.mesh).len(), 2);
    Ok(())
}

/// A ray straight down at `x`, `y`, with a pick radius.
fn down(x: f64, y: f64, radius: f64) -> workpiece_core::Ray {
    workpiece_core::Ray::new(
        Point3::new(x, y, 10.0),
        -Point3::Z,
        workpiece_core::Projection::Orthographic { radius },
    )
    .expect("a ray")
}

#[test]
fn points_edges_and_faces_are_found_in_the_order_they_are_picked_in() {
    let mesh = cube();
    let kinds = |x: f64, y: f64, radius: f64| -> Vec<(char, usize)> {
        workpiece_ops_mesh::session::under(&mesh, &down(x, y, radius))
            .iter()
            .map(|u| match u.item {
                Item::Vertex(_) => ('v', u.behind),
                Item::Edge(..) => ('e', u.behind),
                Item::Face(_) => ('f', u.behind),
            })
            .collect()
    };
    // In the middle, the face on top, then the one below.
    assert_eq!(kinds(0.1, 0.2, 0.1), [('f', 0), ('f', 1)]);
    // By an edge: it first, and the same again below. (The upright face
    // is seen edge on.)
    assert_eq!(
        kinds(0.95, 0.2, 0.1),
        [('e', 0), ('f', 0), ('e', 1), ('f', 1)]
    );
    let corner = kinds(0.95, 0.96, 0.1);
    assert_eq!(corner[0], ('v', 0));
    assert!(corner.iter().filter(|k| **k == ('v', 1)).count() == 1);
    assert!(corner.is_sorted_by_key(|k| k.1));
    // However small the mesh shows (here the whole of it within the
    // radius), all three are there to be picked.
    assert_eq!(kinds(0.1, 0.2, 2.0)[0], ('f', 0));
    assert_eq!(kinds(0.95, 0.2, 2.0)[0], ('e', 0));
    assert_eq!(kinds(0.95, 0.9, 2.0)[0], ('v', 0));
}

#[test]
fn what_a_frame_takes_in_is_picked_whole_and_once() {
    let mut mesh = cube();
    let face = mesh.faces[top(&mesh)].clone();
    mesh.points.push(Point3::new(5.0, 0.0, 0.0));
    let mut points: BTreeSet<usize> = face.into_iter().collect();
    // The face on top, and a point below it: the edge down to that.
    let below = (0..8).find(|v| !points.contains(v)).expect("a point below");
    points.extend([below, 8]);
    let all = ops::all_on(&mesh, &points);
    assert!(
        matches!(all[..], [Item::Face(_), Item::Edge(..), Item::Vertex(8)]),
        "{all:?}"
    );
    assert_eq!(mesh.points_of(&all), points);
}

#[test]
fn a_face_keeps_its_name_whatever_is_done_to_the_others() -> anyhow::Result<()> {
    use std::collections::BTreeMap;
    use workpiece_ops_mesh::MeshArgs;
    // Where the middle of each face is, by its name in the body.
    let faces = |args: &MeshArgs| -> anyhow::Result<BTreeMap<String, Point3>> {
        let mut named = BTreeMap::new();
        for piece in body::bodies(&args.whole(), true, 0, "m")? {
            for face in &piece.solid.faces {
                let name = face.name.clone().expect("a name");
                named.insert(name, face.surface.point_at(0.5, 0.5));
            }
        }
        Ok(named)
    };
    let mut args = MeshArgs::starting("m", 2.0, true).args;
    args.mesh = Primitive::Box.mesh(2.0, 4, Point3::Y * 3.0).with_names();
    args.mirror = [false, true, false];
    let before = faces(&args)?;
    // (Those at the corners of the box are in quarters.)
    let whole = |name: &str| name.split('.').next().map(str::to_owned);
    let named: BTreeSet<_> = before.keys().filter_map(|n| whole(n)).collect();
    assert_eq!(named.len(), 2 * 96);
    assert!(named.contains("m/f95y") && !named.contains("m/f96"));
    // The images are the images.
    for (name, at) in before.iter().filter(|(name, _)| !name.contains(['y', '.'])) {
        let image = before[&format!("{name}y")];
        assert!(
            image.distance(Point3::new(at.x, -at.y, at.z)) < 1e-9,
            "{name}"
        );
    }
    // A face extruded goes on, and so do all others, images too; the new
    // ones have new names.
    let count = args.mesh.faces.len();
    args.mesh = ops::extrude(&args.mesh, &[Item::Face(17)], 0.1)
        .unwrap()
        .0
        .with_names();
    let raised = faces(&args)?;
    assert_eq!(args.mesh.faces.len(), count + 4);
    let still: BTreeSet<_> = raised.keys().filter_map(|n| whole(n)).collect();
    assert!(named.is_subset(&still));
    assert!(raised.keys().any(|n| n.starts_with("m/f99y")));
    let far = |name: &str| before[name].distance(raised[name]);
    assert!(far("m/f85") < 1e-9 && far("m/f85y") < 1e-9);
    // One gone, those after it are called what they were; and its name is
    // given to no other.
    args.mesh = ops::delete(&args.mesh, &[Item::Face(3)])
        .unwrap()
        .0
        .with_names();
    args.mesh = ops::subdivide(&args.mesh, &[Item::Face(40)])
        .unwrap()
        .0
        .with_names();
    let less = faces(&args)?;
    let gone = |n: &String| n.starts_with("m/f3.") || n == "m/f3" || n.starts_with("m/f3y");
    assert!(!less.keys().any(gone));
    // (All in quarters now: some of the faces have five corners.)
    let at = (0..4).map(|k| less[&format!("m/f85y.{k}")]).sum::<Point3>() / 4.0;
    assert!(before["m/f85y"].distance(at) < 0.05);
    // Written and read, it is the same mesh.
    let text = serde_json::to_string(&args.mesh)?;
    assert_eq!(serde_json::from_str::<Poly>(&text)?, args.mesh);
    Ok(())
}

#[test]
fn a_mesh_of_an_older_program_says_what_its_faces_were_called() -> anyhow::Result<()> {
    let mut args = workpiece_ops_mesh::MeshArgs::starting("m", 2.0, true).args;
    args.mesh = Primitive::Box.mesh(2.0, 1, Point3::Y * 3.0);
    args.mirror = [false, true, false];
    assert_eq!(args.mesh.named, 0);
    let names = args.name_faces();
    assert_eq!(names.len(), 6);
    assert_eq!(names[2], ("f8".to_owned(), "f2y".to_owned()));
    assert!(args.name_faces().is_empty());
    Ok(())
}
