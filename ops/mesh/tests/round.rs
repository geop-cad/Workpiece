//! Edges of smooth subdivision bodies rounded: where a body shelled open
//! at one of its patches is rounded along the rim of the opening.

use workpiece_boolean::Solid;
use workpiece_core::math::Point3;
use workpiece_core::world::topo::Topo;
use workpiece_ops_mesh::body;
use workpiece_ops_mesh::poly::Poly;
use workpiece_shape::{BlendShape, By, Section, thick};

/// A box 10 × 24 × 10, made smooth: its patches meet smoothly at their
/// seams but around the box's corners, where three faces of the mesh
/// meet and the patches only come close to meeting so.
fn long_box() -> Poly {
    let points = [
        [-5.0, -5.0, 5.0],
        [-5.0, 19.0, 5.0],
        [-5.0, 19.0, -5.0],
        [-5.0, -5.0, -5.0],
        [5.0, -5.0, -5.0],
        [5.0, 19.0, -5.0],
        [5.0, 19.0, 5.0],
        [5.0, -5.0, 5.0],
    ];
    Poly {
        points: points.iter().map(|p| Point3::from_array(*p)).collect(),
        faces: vec![
            vec![0, 1, 2, 3],
            vec![4, 5, 6, 7],
            vec![4, 7, 0, 3],
            vec![2, 1, 6, 5],
            vec![2, 5, 4, 3],
            vec![0, 7, 6, 1],
        ],
        ..Poly::default()
    }
}

/// `solid` as a step leaves it: written into the world as `name` and
/// read back (where what it made gets its names).
fn stepped(solid: &Solid, name: &str) -> Solid {
    let mut topo = Topo::new();
    let body = workpiece_boolean::write(&mut topo, solid, name).expect("written");
    workpiece_boolean::read(&topo, body).expect("read")
}

/// [`long_box`] shelled 1 thick, open at its patch `subd1/f3.2`, as a
/// part's steps make it.
fn opened() -> Solid {
    let mut made = body::bodies(&long_box(), true, 0, "subd1").unwrap();
    let solid = stepped(&made.remove(0).solid, "subd1");
    let open = solid
        .faces
        .iter()
        .position(|f| f.name.as_deref() == Some("subd1/f3.2"))
        .expect("the patch to open");
    stepped(
        &thick::shelled(&solid, 1.0, &[open]).expect("shelled"),
        "subd1",
    )
}

fn edge(solid: &Solid, name: &str) -> usize {
    solid
        .edges
        .iter()
        .position(|e| e.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no edge {name}"))
}

fn round(size: f64) -> BlendShape {
    BlendShape::Fillet {
        by: By::Radius,
        size,
        until: None,
        section: Section::Circular,
        rho: 0.5,
        second: None,
    }
}

#[test]
fn a_round_of_the_rim_that_cannot_end_says_where_and_why() {
    // The rim's edge along one side of the opening, and the seam it runs
    // on into smoothly at one end (as a tangent chain takes it): at the
    // other end, where the rim turns, four faces meet.
    let hollow = opened();
    let edges = [
        edge(&hollow, "subd1/edge[f1.2+f3.2]"),
        edge(&hollow, "subd1/edge[f1.1+f3.3]"),
    ];
    let refused = workpiece_shape::blend_solid(&hollow, "fillet1", &edges, &round(0.47), true)
        .expect_err("not made yet");
    let said = format!("{refused:#}");
    assert!(
        said.contains("cannot end at the corner at (2.500, 13.000, 2.500), where 4 faces meet"),
        "{said}"
    );
}
