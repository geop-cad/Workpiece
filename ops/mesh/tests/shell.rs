//! Smooth subdivision bodies shelled and offset: the faces moved off a
//! network of patches stay one smooth closed wall.

use workpiece_boolean::Solid;
use workpiece_boolean::model::Walk;
use workpiece_core::math::Point3;
use workpiece_ops_mesh::poly::{Item, Poly};
use workpiece_ops_mesh::{Primitive, body, ops};
use workpiece_ops_testing::sound;
use workpiece_shape::thick;

/// A body with a spike, a five-sided face and so points where three
/// and five faces meet, mirrored across y = 0: about 4 × 10 × 2.
fn spiked() -> Poly {
    let points = [
        [-1.0, 1.0, 1.0],
        [-1.0, 1.0, -1.0],
        [1.0, 1.0, -1.0],
        [1.0, 5.06, 1.0],
        [3.0, 1.0, -1.0],
        [3.0, 1.0, 1.0],
        [-1.0, 0.0, 1.0],
        [-1.0, 0.0, -1.0],
        [1.0, 0.0, -1.0],
        [3.0, 0.0, -1.0],
        [3.0, 0.0, 1.0],
    ];
    let half = Poly {
        points: points.iter().map(|p| Point3::from_array(*p)).collect(),
        faces: vec![
            vec![6, 0, 1, 7],
            vec![9, 4, 5, 10],
            vec![1, 0, 3, 2],
            vec![8, 2, 4, 9],
            vec![2, 3, 5, 4],
            vec![10, 5, 3, 0, 6],
            vec![7, 1, 2, 8],
        ]
        .into_iter()
        .map(Into::into)
        .collect(),
        ..Poly::default()
    };
    ops::mirrored(&half, [false, true, false], half.size() * 1e-6)
}

fn smooth(poly: &Poly) -> Solid {
    let mut made = body::bodies(poly, true, 0, "subd").unwrap();
    assert_eq!(made.len(), 1);
    let piece = made.remove(0);
    assert!(piece.closed);
    piece.solid
}

fn face(solid: &Solid, name: &str) -> usize {
    solid
        .faces
        .iter()
        .position(|f| f.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no face {name}"))
}

/// The largest angle (radians) between the outward normals of two
/// faces of `solid` meeting at an edge, of the faces `which` picks.
fn worst_seam(solid: &Solid, which: &dyn Fn(&str) -> bool) -> f64 {
    let mut worst: f64 = 0.0;
    for (e, edge) in solid.edges.iter().enumerate() {
        let mut normals: Vec<Vec<Point3>> = Vec::new();
        for f in &solid.faces {
            if !which(f.name.as_deref().unwrap_or("")) {
                continue;
            }
            for step in f.loops.iter().flatten() {
                if matches!(step.walk, Walk::Edge { edge: w, .. } if w == e) {
                    let (a, b) = edge.range;
                    let ns = (0..9).map(|k| {
                        let uv = step
                            .pcurve
                            .point_at(a + (b - a) * (f64::from(k) + 0.5) / 9.0);
                        let n = f.surface.normal_at(uv);
                        if f.outward { n } else { -n }
                    });
                    normals.push(ns.collect());
                }
            }
        }
        if let [a, b] = &normals[..] {
            for (x, y) in a.iter().zip(b) {
                worst = worst.max(libm::acos(x.dot(*y).clamp(-1.0, 1.0)));
            }
        }
    }
    worst
}

/// The area of the faces of `solid` that `which` picks, all whole
/// patches.
fn area(solid: &Solid, which: &dyn Fn(&str) -> bool) -> f64 {
    let n = 24;
    let mut sum = 0.0;
    for f in solid
        .faces
        .iter()
        .filter(|f| which(f.name.as_deref().unwrap_or("")))
    {
        let s = &f.surface;
        let ((u0, u1), (v0, v1)) = s.domain();
        let (hu, hv) = ((u1 - u0) / f64::from(n), (v1 - v0) / f64::from(n));
        for i in 0..n {
            for j in 0..n {
                let (u, v) = (
                    u0 + hu * (f64::from(i) + 0.5),
                    v0 + hv * (f64::from(j) + 0.5),
                );
                let (_, du, dv) = s.derivatives_at(u, v);
                sum += du.cross(dv).length() * hu * hv;
            }
        }
    }
    sum
}

/// A wall `t` thick between `outer` and `inner` of area: its volume, to
/// within what goes with the cube of `t` (and the rims' share).
fn wall(outer: f64, inner: f64, t: f64) -> f64 {
    t * (outer + inner) / 2.0
}

#[test]
fn a_subdivision_body_is_shelled() {
    let solid = smooth(&spiked());
    let open = face(&solid, "subd/f1.3");
    let t = 0.05;
    let hollow = thick::shelled(&solid, t, &[open]).unwrap();
    let (volume, _) = sound(&hollow).unwrap();
    let outer = area(&hollow, &|n| n.starts_with("subd/"));
    let inner = area(&hollow, &|n| n.ends_with("/far"));
    let wanted = wall(outer, inner, t);
    assert!(
        (volume - wanted).abs() < wanted * 2e-3,
        "{volume} is not {wanted}"
    );
    // (The outer faces less the opening, and the wall about as much
    // less again inside as it is curved.)
    assert!(inner < outer && inner > outer * 0.9, "{inner} of {outer}");
    // As smooth inside as out: the patches meet at a slight angle about
    // the points where not four meet, and the faces moved in off them
    // at the angle the faces moved in off two such ever more bent
    // patches do (as much more as the wall is thick for how round they
    // are there: half as much again).
    let outside = worst_seam(&solid, &|_| true);
    let inside = worst_seam(&hollow, &|n| n.ends_with("/far"));
    assert!(inside < outside * 1.6, "{inside} inside, {outside} out");

    // Its mirror image: the mirror image of the shell.
    let flip = |p: Point3| Point3::new(p.x, -p.y, p.z);
    let mirrored = solid.mapped(&flip, true, 1.0).unwrap();
    let other = thick::shelled(&mirrored, t, &[open]).unwrap();
    let (again, _) = sound(&other).unwrap();
    assert!(
        (again - volume).abs() < volume * 1e-9,
        "{again} is not {volume}"
    );
    for v in &other.vertices {
        let seen = hollow
            .vertices
            .iter()
            .any(|w| flip(w.point).distance(v.point) < 1e-6);
        assert!(seen, "{v:?} is in no mirror image");
    }

    // Thicker than it is round at the spike, too.
    let (_, thicker) = shelled(&solid, 0.2, &[open]);
    assert!(thicker > volume * 3.0, "{thicker}, {volume} at {t}");
}

#[test]
fn a_subdivision_cube_is_shelled_and_offset() {
    let cube = smooth(&Primitive::Box.mesh(2.0, 1, Point3::ZERO));
    let (whole, _) = sound(&cube).unwrap();
    let t = 0.1;
    let open = 0;
    let hollow = thick::shelled(&cube, t, &[open]).unwrap();
    let (volume, _) = sound(&hollow).unwrap();
    let outer = area(&hollow, &|n| n.starts_with("subd/"));
    let inner = area(&hollow, &|n| n.ends_with("/far"));
    let wanted = wall(outer, inner, t);
    assert!(
        (volume - wanted).abs() < wanted * 2e-3,
        "{volume} is not {wanted}"
    );
    let outside = worst_seam(&cube, &|_| true);
    let inside = worst_seam(&hollow, &|n| n.ends_with("/far"));
    assert!(inside < outside * 1.6, "{inside} inside, {outside} out");

    // Offset all over: the body grown by that much.
    let all: Vec<usize> = (0..cube.faces.len()).collect();
    let grown = thick::faces_offset(&cube, &all, t).unwrap();
    let (volume, _) = sound(&grown).unwrap();
    let wanted = whole + wall(area(&cube, &|_| true), area(&grown, &|_| true), t);
    assert!(
        (volume - wanted).abs() < (wanted - whole) * 2e-3,
        "{volume} is not {wanted}"
    );
}

/// Walls thicker than the body is round: a cube 100 across comes out round
/// to a radius of 14 at its corners, a tower on one to 7 at its foot.
#[test]
fn walls_are_thicker_than_the_body_is_round() {
    let cube = Primitive::Box.mesh(100.0, 1, Point3::ZERO);
    let top = (0..6)
        .max_by(|&a, &b| cube.center(a).z.total_cmp(&cube.center(b).z))
        .unwrap();
    let picked = [Item::Face(top)];
    let (tower, _) = ops::inset(&cube, &picked, 25.0, 0.0, false).unwrap();
    let (tower, _) = ops::extrude(&tower, &picked, 60.0).unwrap();
    for (mesh, t, opened) in [
        (&cube, 20.0, false),
        (&cube, 20.0, true),
        (&tower, 12.0, false),
    ] {
        let solid = smooth(&mesh.clone().with_names());
        let open: Vec<usize> = (0..solid.faces.len())
            .filter(|&f| {
                let name = solid.faces[f].name.as_deref().unwrap();
                opened && name.starts_with(&format!("subd/f{top}."))
            })
            .collect();
        assert_eq!(open.len(), if opened { 4 } else { 0 });
        let (whole, _) = sound(&solid).unwrap();
        let hollow = thick::shelled(&solid, t, &open).unwrap();
        let (volume, _) = sound(&hollow).unwrap();
        assert!(volume > 0.0 && volume < whole, "{volume} of {whole}");
        let inner = corners_inside(&solid, &hollow, t, &open);
        assert!(inner >= 8, "{inner} corners inside");
    }
}

/// The faces of `solid` that come from the face `f` of its mesh.
fn patches(solid: &Solid, f: usize) -> Vec<usize> {
    let own = format!("subd/f{f}");
    (0..solid.faces.len())
        .filter(|&k| {
            let name = solid.faces[k].name.as_deref().unwrap();
            name == own || name.starts_with(&format!("{own}."))
        })
        .collect()
}

/// How many corners the inside of `hollow` has: none nearer to a wall of
/// `solid` than `t`, and none farther off.
fn corners_inside(solid: &Solid, hollow: &Solid, t: f64, open: &[usize]) -> usize {
    let walls: Vec<Point3> = (0..solid.faces.len())
        .filter(|f| !open.contains(f))
        .flat_map(|f| {
            let s = &solid.faces[f].surface;
            let ((u0, u1), (v0, v1)) = s.domain();
            (0..=60 * 61 + 60).map(move |k| {
                let share = |k: i32| f64::from(k) / 60.0;
                let (i, j) = (share(k / 61), share(k % 61));
                s.point_at(u0 + (u1 - u0) * i, v0 + (v1 - v0) * j)
            })
        })
        .collect();
    let far = hollow.vertices.iter().map(|v| {
        let all = walls.iter().map(|w| w.distance(v.point));
        (v.point, all.min_by(f64::total_cmp).unwrap())
    });
    let inside: Vec<(Point3, f64)> = far.filter(|(_, far)| *far > t * 0.5).collect();
    for (p, far) in &inside {
        assert!((far - t).abs() < t * 0.01, "{far} at {p:?}");
    }
    inside.len()
}

/// `solid` shelled, sound, and with every corner inside as far off the walls
/// as those are thick: its volume.
fn shelled(solid: &Solid, t: f64, open: &[usize]) -> (Solid, f64) {
    let (whole, _) = sound(solid).unwrap();
    let hollow = thick::shelled(solid, t, open).unwrap();
    let (volume, _) = sound(&hollow).unwrap();
    assert!(volume > 0.0 && volume < whole, "{volume} of {whole}");
    assert!(corners_inside(solid, &hollow, t, open) >= 4);
    (hollow, volume)
}

/// Openings that touch at a corner only: the walls between them come to
/// nothing there, and each opening has ends of its own around it.
#[test]
fn openings_touch_at_one_corner() {
    let mesh = Primitive::Box.mesh(100.0, 2, Point3::ZERO).with_names();
    let mut top: Vec<usize> = (0..mesh.faces.len())
        .filter(|&f| mesh.center(f).z > 49.0)
        .collect();
    assert_eq!(top.len(), 4);
    let first = top.remove(0);
    let c = mesh.center(first);
    let other = top
        .into_iter()
        .max_by(|&a, &b| {
            c.distance(mesh.center(a))
                .total_cmp(&c.distance(mesh.center(b)))
        })
        .unwrap();
    let solid = smooth(&mesh);
    let mut before = 0.0;
    for t in [3.0, 8.0, 15.0] {
        let open = [patches(&solid, first), patches(&solid, other)].concat();
        let (hollow, volume) = shelled(&solid, t, &open);
        assert!(volume > before, "{volume} at {t}, {before} thinner");
        before = volume;
        for f in open {
            let name = solid.faces[f].name.as_deref();
            assert!(hollow.faces.iter().all(|h| h.name.as_deref() != name));
        }
    }
}

/// Walls thicker than a small opening is wide, and than the body is round:
/// each ends square to itself there, and both openings stay open.
#[test]
fn openings_are_narrower_than_the_wall_is_thick() {
    let cube = Primitive::Box.mesh(100.0, 1, Point3::ZERO).with_names();
    let height = |f: &usize| cube.center(*f).z;
    let by = |a: &usize, b: &usize| height(a).total_cmp(&height(b));
    let (up, down) = ((0..6).max_by(by).unwrap(), (0..6).min_by(by).unwrap());
    for inset in [38.0, 45.0] {
        let (mesh, _) = ops::inset(&cube, &[Item::Face(up)], inset, 0.0, false).unwrap();
        let solid = smooth(&mesh.with_names());
        let (small, large) = (patches(&solid, up), patches(&solid, down));
        let open = [small, large.clone()].concat();
        let mut before = 0.0;
        // (At 20 and at 24 both feet of a crease come to an edge at once.)
        for t in [4.0, 12.0, 20.0, 24.0] {
            let (hollow, volume) = shelled(&solid, t, &open);
            assert!(volume > before, "{volume} at {t}, {before} thinner");
            before = volume;
            for &f in &open {
                let name = solid.faces[f].name.as_deref();
                assert!(hollow.faces.iter().all(|h| h.name.as_deref() != name));
            }
            let (_, alone) = shelled(&solid, t, &large);
            assert!(alone > volume, "{alone} with one opening, {volume}");
        }
    }
}

/// A cube with its edges rounded much more tightly, by a loop of faces near
/// each end of two of its ways.
fn tight() -> Poly {
    let mut mesh = Primitive::Box.mesh(100.0, 1, Point3::ZERO).with_names();
    for way in [Point3::Z, -Point3::Z, Point3::X, -Point3::X] {
        let face = toward(&mesh, way);
        let (made, _) = ops::inset(&mesh, &[Item::Face(face)], 8.0, 0.0, false).unwrap();
        mesh = made.with_names();
    }
    mesh
}

/// A cube with a tower half as wide on it.
fn tower() -> Poly {
    let cube = Primitive::Box.mesh(100.0, 1, Point3::ZERO).with_names();
    let top = Item::Face(toward(&cube, Point3::Z));
    let (mesh, _) = ops::inset(&cube, &[top], 25.0, 0.0, false).unwrap();
    let (mesh, _) = ops::extrude(&mesh, &[top], 60.0).unwrap();
    mesh.with_names()
}

/// The face of `mesh` farthest `way`.
fn toward(mesh: &Poly, way: Point3) -> usize {
    let far = |f: &usize| mesh.center(*f).dot(way);
    (0..mesh.faces.len())
        .max_by(|a, b| far(a).total_cmp(&far(b)))
        .unwrap()
}

/// Walls much thicker than the edges are round, all the way to where hardly
/// a hollow is left: the walls they make fold over, cross and end in points.
#[test]
fn walls_are_far_thicker_than_the_body_is_round() {
    for (mesh, all) in [(tight(), [12.0, 16.0, 20.0]), (tower(), [8.0, 12.0, 16.0])] {
        let solid = smooth(&mesh);
        let side = patches(&solid, toward(&mesh, Point3::Y));
        let mut before = 0.0;
        for t in all {
            let (_, closed) = shelled(&solid, t, &[]);
            let (_, open) = shelled(&solid, t, &side);
            assert!(closed > before && open < closed, "{closed}, {open} at {t}");
            before = closed;
        }
    }
}

/// A sharp crease around the base, whose corners are none in the base
/// itself; and along one edge alone, that starts as an inside edge.
#[test]
fn creased_bodies_are_shelled() {
    let cube = Primitive::Box.mesh(100.0, 1, Point3::ZERO).with_names();
    let ring = cube.faces[toward(&cube, -Point3::Z)].clone();
    let edges: Vec<Item> = (0..4)
        .map(|k| (ring[k], ring[(k + 1) % 4]))
        .map(|(a, b)| Item::Edge(a.min(b), a.max(b)))
        .collect();
    for creased in [&edges[..], &edges[..1]] {
        let mesh = ops::crease_by(&cube, creased, 1.0);
        let solid = smooth(&mesh);
        for way in [Point3::Y, Point3::Z] {
            let open = patches(&solid, toward(&mesh, way));
            let mut before = 0.0;
            for t in [6.0, 12.0, 20.0] {
                let (_, volume) = shelled(&solid, t, &open);
                assert!(volume > before, "{volume} at {t}, {before} thinner");
                before = volume;
            }
        }
    }
}

/// The walls of a tower meet behind an opening in its top: that is said.
#[test]
fn walls_that_leave_nothing_open_are_refused() {
    let mesh = tower();
    let solid = smooth(&mesh);
    let open = patches(&solid, toward(&mesh, Point3::Z));
    let refused = thick::shelled(&solid, 21.0, &open).unwrap_err().to_string();
    assert!(refused.contains("nothing would be open"), "{refused}");
}
