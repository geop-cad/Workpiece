//! Edges of smooth subdivision bodies rounded: where a body shelled open
//! at one of its patches is rounded along the rim of the opening.

use workpiece_boolean::Solid;
use workpiece_boolean::model::Walk;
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

/// The faces each edge of `solid` lies between, by name.
fn between(solid: &Solid, e: usize) -> Vec<String> {
    let mut names: Vec<String> = solid
        .faces
        .iter()
        .filter(|f| {
            f.loops
                .iter()
                .flatten()
                .any(|u| matches!(u.walk, Walk::Edge { edge, .. } if edge == e))
        })
        .filter_map(|f| f.name.clone())
        .collect();
    names.sort();
    names
}

#[test]
fn the_seams_between_patches_are_smooth_through_a_shell() {
    // Every edge of a smooth body runs on smoothly between its patches,
    // none of a flat-faced one, as the world has them.
    let mut made = body::bodies(&long_box(), true, 0, "subd1").unwrap();
    let smooth = stepped(&made.remove(0).solid, "subd1");
    assert!(smooth.edges.iter().all(|e| e.smooth));
    let mut made = body::bodies(&long_box(), false, 0, "box").unwrap();
    let flat = stepped(&made.remove(0).solid, "box");
    assert!(flat.edges.iter().all(|e| !e.smooth));
    // Offset all over, likewise.
    let all: Vec<usize> = (0..smooth.faces.len()).collect();
    let grown = stepped(&thick::faces_offset(&smooth, &all, 0.5).unwrap(), "subd1");
    assert!(grown.edges.iter().all(|e| e.smooth));

    // Shelled, the walls' seams stay so, outside and in; the rims of the
    // opening, where the walls end, and the edges across its side are
    // no seams.
    let hollow = opened();
    let (mut seams, mut rims) = (0, 0);
    for e in 0..hollow.edges.len() {
        let faces = between(&hollow, e);
        if faces.iter().any(|n| n.contains("/side")) {
            assert!(!hollow.edges[e].smooth, "{faces:?}");
            rims += 1;
        } else {
            assert!(hollow.edges[e].smooth, "{faces:?}");
            seams += 1;
        }
    }
    assert_eq!((seams, rims), (88, 12));

    // So a tangent chain of the rim's edge does not run on into the seam
    // its outer face runs on smoothly across.
    let rim = edge(&hollow, "subd1/edge[f1.2+f3.2]");
    assert_eq!(workpiece_shape::chain(&hollow, &[rim]), vec![rim]);
}

#[test]
fn a_round_of_the_rim_ends_at_a_corner_where_a_face_runs_on_from_its_own() {
    // The rim's edge along one side of the opening, which ends at a
    // corner of the box where four faces meet: its own two, the side of
    // the opening beyond, and the patch its outer face runs on into
    // smoothly across a seam. The round runs on into that patch, and
    // ends in the side of the opening beyond, which grows over its end.
    let hollow = opened();
    let edges = [edge(&hollow, "subd1/edge[f1.2+f3.2]")];
    let made =
        workpiece_shape::blend_solid(&hollow, "fillet1", &edges, &round(0.47), true).expect("made");
    let taken =
        workpiece_boolean::measure(&hollow).volume - workpiece_boolean::measure(&made).volume;
    // (Less than a round along a straight edge as long as the rim's
    // chord and the reach past its ends would take.)
    let rim = &hollow.edges[edges[0]];
    let chord = rim.point(rim.range.0).distance(rim.point(rim.range.1));
    let most = (1.0 - std::f64::consts::FRAC_PI_4) * 0.47 * 0.47 * (chord + 2.0 * 0.47);
    assert!(taken > 0.0 && taken < most, "{taken} {most}");
}

/// What rounding `names` of [`opened`] to 0.47 at once takes off, and
/// how much a round of each along a straight edge as long as its chord
/// and the reach past both its ends would take, all told.
fn rounded_together(names: &[&str]) -> (f64, f64) {
    let hollow = opened();
    let edges: Vec<usize> = names.iter().map(|name| edge(&hollow, name)).collect();
    let made = workpiece_shape::blend_solid(&hollow, "fillet1", &edges, &round(0.47), true)
        .unwrap_or_else(|e| panic!("{names:?}: {e:#}"));
    let taken =
        workpiece_boolean::measure(&hollow).volume - workpiece_boolean::measure(&made).volume;
    let most: f64 = edges
        .iter()
        .map(|&e| {
            let rim = &hollow.edges[e];
            let chord = rim.point(rim.range.0).distance(rim.point(rim.range.1));
            (1.0 - std::f64::consts::FRAC_PI_4) * 0.47 * 0.47 * (chord + 2.0 * 0.47)
        })
        .sum();
    (taken, most)
}

#[test]
fn two_rims_that_meet_at_a_sharp_corner_of_the_opening_are_rounded_together() {
    // The two rims of the opening's outside that meet at one of its
    // corners, where they come in some forty degrees apart: each round
    // runs on past the corner until it meets the other, over the patch
    // beyond and the side of the opening run on straight, its edge too
    // (both, run on as they themselves go on, soon curl away), and the
    // two are cut back to the plane halfway between them.
    let (taken, most) = rounded_together(&["subd1/edge[f1.2+f3.2]", "subd1/edge[f3.2+f5.2]"]);
    assert!(taken > 0.0 && taken < most, "{taken} {most}");
}

#[test]
fn two_rims_that_meet_at_a_sharp_corner_inside_the_opening_are_rounded_together() {
    // The same on the inside of the shell, where the edge up the corner
    // leaves the two rims' meeting.
    let (taken, most) = rounded_together(&["thick/far/e21", "thick/far/e38"]);
    assert!(taken > 0.0 && taken < most, "{taken} {most}");
}
