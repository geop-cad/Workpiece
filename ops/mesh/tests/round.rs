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
        ]
        .into_iter()
        .map(Into::into)
        .collect(),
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
    rounded_as(size, Section::Circular)
}

/// A round to the radius `size`, its section `section` (a conic's or a
/// centred curve's `rho` a half).
fn rounded_as(size: f64, section: Section) -> BlendShape {
    BlendShape::Fillet {
        by: By::Radius,
        size,
        until: None,
        section,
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
    (taken, straightly(&hollow, &edges))
}

/// How much a round to 0.47 of each of `edges` of `hollow` along a
/// straight edge as long as its chord and the reach past both its ends
/// would take, all told.
fn straightly(hollow: &Solid, edges: &[usize]) -> f64 {
    edges
        .iter()
        .map(|&e| {
            let rim = &hollow.edges[e];
            let chord = rim.point(rim.range.0).distance(rim.point(rim.range.1));
            (1.0 - std::f64::consts::FRAC_PI_4) * 0.47 * 0.47 * (chord + 2.0 * 0.47)
        })
        .sum()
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

#[test]
fn a_corner_of_the_opening_is_rounded_set_back_with_its_rims() {
    // The two rims inside the shell at one corner of the opening and
    // the edge up the corner between them, at once: a seam between the
    // shell's inner patches goes off from the corner, and the rounds
    // end set back from it, a patch filled over between them.
    let hollow = opened();
    let names = ["thick/far/e21", "thick/far/e38", "thick/up/v15"];
    let edges: Vec<usize> = names.iter().map(|name| edge(&hollow, name)).collect();
    let made = workpiece_shape::blend_solid(&hollow, "fillet1", &edges, &round(0.47), true)
        .unwrap_or_else(|e| panic!("{e:#}"));
    let corners = made
        .faces
        .iter()
        .filter(|f| f.name.as_deref().is_some_and(|n| n.ends_with("/corner")))
        .count();
    assert_eq!(corners, 1);
    let taken =
        workpiece_boolean::measure(&hollow).volume - workpiece_boolean::measure(&made).volume;
    // (The two rims' rounds take off less than along straight edges as
    // long; the round up the corner gives some of it back.)
    let most = straightly(&hollow, &edges[..2]);
    assert!(taken > 0.0 && taken < most, "{taken} {most}");
}

/// All twelve edges of the opening rounded to 0.47 with the section
/// `section`: its eight rims and the four edges up its corners. What
/// that takes off; the eight corners where two rims and an edge up it
/// meet (a seam between patches going off) are each closed by a patch
/// over the rounds' ends, set back from it.
fn all_the_edges_of_the_opening(section: Section) -> f64 {
    let hollow = opened();
    let mut names = Vec::new();
    for e in ["e21", "e36", "e37", "e38"] {
        names.push(format!("thick/far/{e}"));
    }
    for e in ["f1.2+f3.2", "f3.1+f3.2", "f3.2+f3.3", "f3.2+f5.2"] {
        names.push(format!("subd1/edge[{e}]"));
    }
    for v in ["v14", "v15", "v21", "v23"] {
        names.push(format!("thick/up/{v}"));
    }
    let edges: Vec<usize> = names.iter().map(|name| edge(&hollow, name)).collect();
    let made =
        workpiece_shape::blend_solid(&hollow, "fillet1", &edges, &rounded_as(0.47, section), true)
            .unwrap_or_else(|e| panic!("{section:?}: {e:#}"));
    let corners = made
        .faces
        .iter()
        .filter(|f| f.name.as_deref().is_some_and(|n| n.ends_with("/corner")))
        .count();
    assert_eq!(corners, 8, "{section:?}");
    let taken =
        workpiece_boolean::measure(&hollow).volume - workpiece_boolean::measure(&made).volume;
    let most = straightly(&hollow, &edges[..8]);
    assert!(taken > 0.0 && taken < most, "{section:?}: {taken} {most}");
    taken
}

#[test]
fn all_the_edges_of_the_opening_are_rounded_at_once() {
    all_the_edges_of_the_opening(Section::Circular);
}

#[test]
fn all_the_edges_of_the_opening_are_rounded_at_once_as_conics() {
    // A conic of rho a half (a parabola) is fuller than the circle:
    // it takes off less.
    let circular = all_the_edges_of_the_opening(Section::Circular);
    let conic = all_the_edges_of_the_opening(Section::Conic);
    assert!(conic < circular, "{conic} {circular}");
}

#[test]
fn all_the_edges_of_the_opening_are_rounded_at_once_with_continuous_curvature() {
    // A round of continuous curvature takes off what the circle would.
    let circular = all_the_edges_of_the_opening(Section::Circular);
    let curvature = all_the_edges_of_the_opening(Section::Curvature);
    assert!(
        (curvature - circular).abs() < 0.05 * circular,
        "{curvature} {circular}"
    );
    all_the_edges_of_the_opening(Section::Centred);
}

#[test]
fn three_rims_inside_the_opening_meet_at_two_corners_each_as_it_takes() {
    // Of the rims inside the opening, one and the two it meets: at the
    // one corner the two rounds come together with their edges run on
    // straight past it, at the other rolled on over seams that bend
    // apart there too. Each corner is made as its two would be alone.
    let (taken, most) = rounded_together(&["thick/far/e21", "thick/far/e36", "thick/far/e38"]);
    assert!(taken > 0.0 && taken < most, "{taken} {most}");
}
