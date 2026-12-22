//! Quick checks of what is made here from solids alone. The thorough
//! ones are the conformance suite's (`bench/conformance`).

use workpiece_boolean::{Solid, block, measure};
use workpiece_core::math::Point3;

use crate::blend::Shape;

/// The edge of `solid` whose middle is at `p`.
fn edge_at(solid: &Solid, p: Point3) -> usize {
    let at = |e: &usize| solid.edges[*e].point(solid.edges[*e].middle()).distance(p);
    (0..solid.edges.len())
        .min_by(|a, b| at(a).total_cmp(&at(b)))
        .expect("an edge")
}

#[test]
fn chamfers_of_three_sizes_meet_at_a_corner() -> anyhow::Result<()> {
    let sides = [10.0, 12.0, 9.0];
    let solid = block(
        "box",
        Point3::ZERO,
        [Point3::X, Point3::Y, Point3::Z],
        sides,
    )?;
    let sizes = [1.0, 1.5, 2.0];
    let mut blends = Vec::new();
    for axis in 0..3 {
        let mut middle = Point3::from_array(sides);
        middle[axis] /= 2.0;
        let d = sizes[axis];
        let shape = Shape::chamfer(d, d);
        blends.push((edge_at(&solid, middle), shape));
    }
    let made = crate::blend_each(&solid, "chamfer", &blends)?;
    // Between what chamfers of the largest size leave, all three, and
    // what those of the smallest do.
    let all_at = |d: f64| {
        let along: f64 = sides.iter().map(|l| 0.5 * d * d * (l - d)).sum();
        sides.iter().product::<f64>() - along - 0.75 * d * d * d
    };
    let volume = measure(&made).volume;
    assert!(all_at(2.0) < volume && volume < all_at(1.0), "{volume}");
    // Away from the corner each edge is cut by its own size.
    let placer = workpiece_boolean::Placer::new(&made);
    let side = |p: [f64; 3]| placer.side(Point3::from_array(p), 1e-9);
    assert_eq!(side([5.0, 11.4, 8.4]), Some(workpiece_boolean::Side::In));
    assert_eq!(side([5.0, 11.6, 8.6]), Some(workpiece_boolean::Side::Out));
    assert_eq!(side([9.1, 11.1, 4.0]), Some(workpiece_boolean::Side::Out));
    // One too wide for its face is refused.
    blends[0].1 = Shape::chamfer(30.0, 30.0);
    assert!(crate::blend_each(&solid, "chamfer", &blends).is_err());
    Ok(())
}

#[test]
fn a_chamfer_by_a_distance_and_an_angle_meets_the_other_face_where_its_line_does()
-> anyhow::Result<()> {
    // A square edge, 1 across one face and at 60° to it: the line meets
    // the other face tan 60° from the edge, whichever face is taken.
    let solid = block(
        "box",
        Point3::ZERO,
        [Point3::X, Point3::Y, Point3::Z],
        [10.0, 10.0, 10.0],
    )?;
    let edge = edge_at(&solid, Point3::new(10.0, 10.0, 5.0));
    let along = 0.5 * libm::tan(60f64.to_radians()) * 10.0;
    for k in [0, 1] {
        let shape = Shape::Chamfer {
            first: 1.0,
            second: 1.0,
            angle: Some((60f64.to_radians(), k)),
            until: None,
        };
        let rolled = crate::roll::Rolled::of(&solid, edge, &shape)?;
        let station = rolled.middle()?;
        let reach = station.rails.map(|r| r.distance(station.at));
        assert!((reach[k] - 1.0).abs() < 1e-9, "{reach:?}");
        assert!(
            (reach[1 - k] - libm::tan(60f64.to_radians())).abs() < 1e-9,
            "{reach:?}"
        );
        let made = crate::blend_solid(&solid, "chamfer", &[edge], &shape, true)?;
        let volume = measure(&made).volume;
        assert!((volume - (1000.0 - along)).abs() < 1e-7, "{volume}");
    }
    Ok(())
}

#[test]
fn a_side_turned_about_its_lower_edge_leans() -> anyhow::Result<()> {
    let solid = block(
        "box",
        Point3::ZERO,
        [Point3::X, Point3::Y, Point3::Z],
        [4.0, 3.0, 2.0],
    )?;
    let side = (0..solid.faces.len())
        .find(|&f| workpiece_boolean::lies_on(&solid, f, Point3::new(4.0, 1.5, 1.0), 1e-9))
        .expect("the side");
    // About the edge along y through (4, 0, 0), its top inwards by one.
    let (sin, cos) = libm::sincos(libm::atan(0.5_f64));
    let turn = |p: Point3| {
        let (x, z) = (p.x - 4.0, p.z);
        Point3::new(4.0 + x * cos - z * sin, p.y, x * sin + z * cos)
    };
    let leant = crate::faces_placed(&solid, &[side], &turn)?;
    // A wedge 1 by 2 off the side, 3 long, is gone.
    let volume = measure(&leant).volume;
    assert!((volume - (24.0 - 3.0)).abs() < 1e-9, "{volume}");
    // Shifted only, it is moved as it is.
    let wider = crate::faces_placed(&solid, &[side], &|p| p + Point3::X)?;
    assert!((measure(&wider).volume - 30.0).abs() < 1e-9);
    Ok(())
}

#[test]
fn a_round_on_one_edge_is_made_where_it_is() -> anyhow::Result<()> {
    use crate::blend::{By, Section};
    use crate::roll::Rolled;
    // A 2 × 3 × 4 block, its edge along z at x = 2, y = 3 rounded by
    // half: no tool is cut from it, and it is what a tool leaves.
    let solid = block(
        "box",
        Point3::ZERO,
        [Point3::X, Point3::Y, Point3::Z],
        [2.0, 3.0, 4.0],
    )?;
    let edge = edge_at(&solid, Point3::new(2.0, 3.0, 2.0));
    let shape = Shape::Fillet {
        by: By::Radius,
        size: 0.5,
        until: None,
        section: Section::Circular,
        rho: 0.5,
        second: None,
    };
    let found = vec![(edge, Rolled::of(&solid, edge, &shape)?)];
    let made = crate::local::blended(
        &solid,
        "round",
        &found,
        &shape,
        (true, true),
        (0.05, 29.0_f64.sqrt()),
    )
    .expect("made where it is");
    assert_eq!(made.faces.len(), 7);
    let lost = 0.25 * (1.0 - std::f64::consts::FRAC_PI_4) * 4.0;
    assert!((measure(&made).volume - (24.0 - lost)).abs() < 1e-9);
    let whole = crate::blend_chains(&solid, "round", &[edge], &shape, true)?;
    assert!((measure(&whole).volume - (24.0 - lost)).abs() < 1e-9);
    // Three edges at a corner: closed by an eighth of a ball, laid
    // there as well.
    let more: Vec<_> = [
        Point3::new(2.0, 3.0, 2.0),
        Point3::new(2.0, 1.5, 4.0),
        Point3::new(1.0, 3.0, 4.0),
    ]
    .into_iter()
    .map(|p| edge_at(&solid, p))
    .map(|e| Rolled::of(&solid, e, &shape).map(|r| (e, r)))
    .collect::<anyhow::Result<_>>()?;
    let size = 29.0_f64.sqrt();
    let made = crate::local::blended(&solid, "round", &more, &shape, (true, true), (0.05, size))
        .expect("made");
    assert_eq!(made.faces.len(), 10);
    let lost = 0.25 * (1.0 - std::f64::consts::FRAC_PI_4) * (3.5 + 2.5 + 1.5)
        + 0.125 * (1.0 - std::f64::consts::FRAC_PI_6);
    let volume = measure(&made).volume;
    assert!((volume - (24.0 - lost)).abs() < 1e-9, "{volume}");
    Ok(())
}

#[test]
fn faces_move_and_walls_shell_where_they_are() -> anyhow::Result<()> {
    // A 2 × 3 × 4 box, turned so that nothing of it lies along an axis.
    let turned = |p: Point3| {
        let (s, c) = libm::sincos(0.7_f64);
        let q = Point3::new(p.x * c - p.y * s, p.x * s + p.y * c, p.z);
        Point3::new(q.x, q.y * c - q.z * s, q.y * s + q.z * c) + Point3::new(5.0, -3.0, 2.0)
    };
    let straight = block(
        "box",
        Point3::ZERO,
        [Point3::X, Point3::Y, Point3::Z],
        [2.0, 3.0, 4.0],
    )?;
    // (Its top: the face all at z = 4.)
    let top = (0..straight.faces.len())
        .find(|&f| {
            let mut steps = straight.faces[f].loops.iter().flatten();
            steps.all(|step| {
                let uv = straight.start(step);
                (straight.faces[f].surface.point_at(uv.x, uv.y).z - 4.0).abs() < 1e-12
            })
        })
        .expect("a top");
    for solid in [straight.clone(), straight.moved(&turned)?] {
        let size = 29.0_f64.sqrt();
        let name = solid.faces[top].name.clone();
        // Its top pushed out by a half: made up as it was, and larger
        // by the top's area times that; pushed in, smaller.
        let out = crate::tweak::faces_off_same(&solid, &[top], &|_| 0.5, size).expect("made");
        assert_eq!((out.faces.len(), out.edges.len()), (6, 12));
        assert!((measure(&out).volume - 27.0).abs() < 1e-9);
        assert_eq!(out.faces[top].name, name);
        let inward = crate::thick::faces_offset(&solid, &[top], -1.0)?;
        assert!((measure(&inward).volume - 18.0).abs() < 1e-9);
        // Pushed in through its bottom, it is not this body any more.
        assert!(crate::tweak::faces_off_same(&solid, &[top], &|_| -5.0, size).is_none());
        // Its shell a quarter thick, open at the top: the box less the
        // hollow, which reaches the top.
        let shell = crate::thick::thickened(&solid, -0.25, Some(&[top]), false)?;
        let hollow = 1.5 * 2.5 * 3.75;
        assert!((measure(&shell).volume - (24.0 - hollow)).abs() < 1e-9);
        assert_eq!(shell.faces.len(), 11);
        let made = crate::tweak::shrunk_same(&solid, 0.25, Some(&[top]), size).expect("made");
        assert!((measure(&made).volume - (24.0 - hollow)).abs() < 1e-9);
        // Closed all around, the hollow is a box of its own inside.
        let closed = crate::thick::thickened(&solid, -0.25, Some(&[]), false)?;
        assert!((measure(&closed).volume - (24.0 - 1.5 * 2.5 * 3.5)).abs() < 1e-9);
        assert_eq!(closed.shells().len(), 2);
        // Walls as thick as half the box leave nothing to hollow: not
        // made here (and refused by what it is left to).
        assert!(crate::tweak::shrunk_same(&solid, 1.0, Some(&[]), size).is_none());
    }
    Ok(())
}

#[test]
fn edges_that_lean_are_rounded_past_where_their_faces_end() -> anyhow::Result<()> {
    use crate::blend::{By, Section};
    // A 12 × 14 × 2 block, its four sides leant in by 10° about its
    // bottom: the edges between them lean, and a ball rolled along one
    // rests, at its ends, on the planes of the sides past where the
    // sides themselves end.
    let solid = block(
        "box",
        Point3::ZERO,
        [Point3::X, Point3::Y, Point3::Z],
        [12.0, 14.0, 2.0],
    )?;
    let sides: Vec<usize> = [
        Point3::new(0.0, 7.0, 1.0),
        Point3::new(12.0, 7.0, 1.0),
        Point3::new(6.0, 0.0, 1.0),
        Point3::new(6.0, 14.0, 1.0),
    ]
    .into_iter()
    .map(|p| {
        (0..solid.faces.len())
            .find(|&f| workpiece_boolean::lies_on(&solid, f, p, 1e-9))
            .expect("a side")
    })
    .collect();
    let lean = 10.0_f64.to_radians();
    let leant = crate::thick::drafted(&solid, &sides, Point3::Z, Point3::ZERO, lean, false)?;
    let before = measure(&leant).volume;
    assert!(before < 12.0 * 14.0 * 2.0 - 1.0, "{before}");
    let off = libm::tan(lean);
    let corners: Vec<usize> = [
        (off, off),
        (12.0 - off, off),
        (off, 14.0 - off),
        (12.0 - off, 14.0 - off),
    ]
    .into_iter()
    .map(|(x, y)| edge_at(&leant, Point3::new(x, y, 1.0)))
    .collect();
    let shape = Shape::Fillet {
        by: By::Radius,
        size: 2.0,
        until: None,
        section: Section::Circular,
        rho: 0.5,
        second: None,
    };
    let round = crate::blend_chains(&leant, "round", &corners, &shape, true)?;
    // About (1 − π/4) r² off each corner, along its 2 of height.
    let lost = before - measure(&round).volume;
    let about = 4.0 * (1.0 - std::f64::consts::FRAC_PI_4) * 4.0 * 2.0;
    assert!(
        lost > 0.85 * about && lost < 1.15 * about,
        "{lost} of {about}"
    );
    Ok(())
}

/// `surface`, bilinear, as the same surface of degree three each way
/// over `knots` (inner ones, the ends being `[0, 1]`'s): each control
/// point the surface's point at its Greville abscissae, which a spline
/// of a bilinear surface is exactly. The same places at the same
/// (u, v), told by other control points.
fn as_cubic(
    surface: &workpiece_core::world::topo::nurbs::NurbsSurface,
    inner: &[f64],
) -> anyhow::Result<workpiece_core::world::topo::nurbs::NurbsSurface> {
    let ((u0, u1), (v0, v1)) = surface.domain();
    let knots = |a: f64, b: f64| -> Vec<f64> {
        let mut k = vec![a; 4];
        k.extend(inner.iter().map(|x| a + (b - a) * x));
        k.extend([b; 4]);
        k
    };
    let (ku, kv) = (knots(u0, u1), knots(v0, v1));
    let greville = |k: &[f64]| -> Vec<f64> {
        (0..k.len() - 4)
            .map(|i| (k[i + 1] + k[i + 2] + k[i + 3]) / 3.0)
            .collect()
    };
    let (gu, gv) = (greville(&ku), greville(&kv));
    let points = gu
        .iter()
        .flat_map(|&u| gv.iter().map(move |&v| surface.point_at(u, v)))
        .collect();
    Ok(workpiece_core::world::topo::nurbs::NurbsSurface::new(
        3,
        3,
        ku,
        kv,
        gu.len(),
        gv.len(),
        points,
        None,
    )?)
}

#[test]
fn edges_that_lean_are_rounded_past_faces_that_end_in_a_short_span() -> anyhow::Result<()> {
    use crate::blend::{By, Section};
    // The leant block of the test above, its sides the same planes
    // but told by splines of degree three whose last span each way is
    // a sixty-fourth of the side: the ball rests past where the sides
    // end as far as before, farther than their last spans run on.
    let solid = block(
        "box",
        Point3::ZERO,
        [Point3::X, Point3::Y, Point3::Z],
        [12.0, 14.0, 2.0],
    )?;
    let at_side = |solid: &Solid, p: Point3| {
        (0..solid.faces.len())
            .find(|&f| workpiece_boolean::lies_on(solid, f, p, 1e-9))
            .expect("a side")
    };
    let middles = [
        Point3::new(0.0, 7.0, 1.0),
        Point3::new(12.0, 7.0, 1.0),
        Point3::new(6.0, 0.0, 1.0),
        Point3::new(6.0, 14.0, 1.0),
    ];
    let sides: Vec<usize> = middles.iter().map(|p| at_side(&solid, *p)).collect();
    let lean = 10.0_f64.to_radians();
    let leant = crate::thick::drafted(&solid, &sides, Point3::Z, Point3::ZERO, lean, false)?;
    let mut fine = leant.clone();
    for f in 0..fine.faces.len() {
        let ((u0, u1), (v0, v1)) = fine.faces[f].surface.domain();
        let middle = workpiece_core::math::Point2::new((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        // (The sides: not the top or the bottom.)
        if fine.faces[f].surface.normal_at(middle).z.abs() < 0.5 {
            let cubic = as_cubic(&fine.faces[f].surface, &[1.0 / 64.0, 0.5, 63.0 / 64.0])?;
            fine.faces[f].surface = std::sync::Arc::new(cubic);
        }
    }
    let off = libm::tan(lean);
    let corners = |solid: &Solid| -> Vec<usize> {
        [
            (off, off),
            (12.0 - off, off),
            (off, 14.0 - off),
            (12.0 - off, 14.0 - off),
        ]
        .into_iter()
        .map(|(x, y)| edge_at(solid, Point3::new(x, y, 1.0)))
        .collect()
    };
    let shape = Shape::Fillet {
        by: By::Radius,
        size: 2.0,
        until: None,
        section: Section::Circular,
        rho: 0.5,
        second: None,
    };
    let wanted = measure(&crate::blend_chains(
        &leant,
        "round",
        &corners(&leant),
        &shape,
        true,
    )?)
    .volume;
    let got = measure(&crate::blend_chains(
        &fine,
        "round",
        &corners(&fine),
        &shape,
        true,
    )?)
    .volume;
    assert!(
        (got - wanted).abs() <= wanted * 1e-6,
        "{got} against {wanted}"
    );
    Ok(())
}

#[test]
fn the_walls_of_a_shell_meet_sharply_inside_an_inside_edge() -> anyhow::Result<()> {
    use workpiece_boolean::{Op, combine};
    // A flange 6 × 5 × 1 with a house 4 × 3 × 2 on it, hollowed from
    // below to walls 3/8 thick: the hollow is two boxes, sharp where
    // the house's walls meet the flange's top from inside.
    let axes = [Point3::X, Point3::Y, Point3::Z];
    let flange = block(
        "flange",
        Point3::new(-3.0, -2.5, 0.0),
        axes,
        [6.0, 5.0, 1.0],
    )?;
    let house = block("house", Point3::new(-2.0, -1.5, 1.0), axes, [4.0, 3.0, 2.0])?;
    let solid = combine(Op::Union, &flange, &house)?.solid;
    let bottom = (0..solid.faces.len())
        .find(|&f| workpiece_boolean::lies_on(&solid, f, Point3::ZERO, 1e-9))
        .expect("the bottom");
    let t = 0.375;
    let hollow = crate::thick::shelled(&solid, t, &[bottom])?;
    let cavity =
        (6.0 - 2.0 * t) * (5.0 - 2.0 * t) * (1.0 - t) + (4.0 - 2.0 * t) * (3.0 - 2.0 * t) * 2.0;
    let volume = measure(&hollow).volume;
    assert!((volume - (54.0 - cavity)).abs() < 1e-9, "{volume}");
    Ok(())
}

#[test]
fn a_long_rod_with_a_blind_hole_at_its_far_end_is_shelled() -> anyhow::Result<()> {
    use std::f64::consts::PI;
    use workpiece_boolean::{Op, combine};
    // A rod 1 across and 1000 long, a hole 0.1 across and 0.4 deep in
    // its top end, closed in to walls 0.06 thick. The hole's floor, a
    // disk 1000 from the origin, moved down by the wall: a disk again,
    // fitted at once. (Its normal, from derivatives summed from the
    // origin, came out a little off at its centre, and the fit took
    // more and more knots there without ever coming close: the shell
    // never came to an end.)
    let rod = turned(
        "rod",
        (0.0, 0.0),
        &[
            ((0.5, 0.0), None),
            ((0.5, 1000.0), None),
            ((0.0, 1000.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let hole = turned(
        "hole",
        (0.0, 999.6),
        &[
            ((0.05, 999.6), None),
            ((0.05, 1000.0), None),
            ((0.0, 1000.0), None),
            ((0.0, 999.6), None),
        ],
    )?;
    let solid = combine(Op::Cut, &rod, &hole)?.solid;
    let t = 0.06;
    let shell = crate::thick::shelled(&solid, t, &[])?;
    assert!(faults(&shell).is_empty(), "{:?}", faults(&shell));
    // The hollow: the rod moved in by the wall, less the hole moved out
    // by it, which meets it sharply.
    let rod = PI * 0.25 * 1000.0 - PI * 0.05 * 0.05 * 0.4;
    let hollow = PI * 0.44 * 0.44 * (1000.0 - 2.0 * t) - PI * 0.11 * 0.11 * 0.4;
    let volume = measure(&shell).volume;
    assert!(near(volume, rod - hollow, 1e8), "{volume}");
    Ok(())
}

#[test]
fn a_rod_rounded_where_a_drum_cuts_it_off_is_shelled_where_it_is() -> anyhow::Result<()> {
    use std::f64::consts::PI;
    use workpiece_boolean::{Op, combine};
    // A rod 6.657 across along y, from -5 to 5, cut off by a drum 13.03
    // across it (along x, its axis 9.089 behind the rod's), rounded where
    // the two meet by 1.483 with a section whose curvature runs on: the
    // round is fitted to the faces beside it, and runs on into them only
    // as nearly as it is fitted. Hollowed from the rod's flat end to walls
    // 0.2 thick, every wall is moved in where it is, the round's rails
    // with it. (They are neither lines nor circles, and were refused:
    // the walls were then taken in one by one as slabs, which met too
    // closely to tell apart where the round's two halves meet — after
    // three minutes of trying.)
    let r = 6.657;
    let rod = turned(
        "rod",
        (0.0, 0.0),
        &[
            ((r, 0.0), None),
            ((r, 10.0), None),
            ((0.0, 10.0), None),
            ((0.0, 0.0), None),
        ],
    )?
    .moved(&|p: Point3| Point3::new(p.x, p.z - 5.0, -p.y))?;
    let drum = turned(
        "drum",
        (0.0, -10.0),
        &[
            ((13.03, -10.0), None),
            ((13.03, 10.0), None),
            ((0.0, 10.0), None),
            ((0.0, -10.0), None),
        ],
    )?
    .moved(&|p: Point3| Point3::new(p.z, p.x - 9.089, p.y))?;
    let cut = combine(Op::Intersect, &rod, &drum)?.solid;
    let rim = (0..cut.edges.len())
        .find(|&e| {
            cut.edges[e].curve.degree() > 1 && cut.edges[e].point(cut.edges[e].middle()).y > 0.0
        })
        .expect("where the drum cuts the rod");
    let round = Shape::Fillet {
        by: crate::blend::By::Radius,
        size: 1.483,
        until: None,
        section: crate::blend::Section::Curvature,
        rho: 0.5,
        second: None,
    };
    let solid = crate::blend_each(&cut, "round", &[(rim, round)])?;
    let end = (0..solid.faces.len())
        .find(|&f| workpiece_boolean::lies_on(&solid, f, Point3::new(0.0, -5.0, 0.0), 1e-9))
        .expect("the rod's flat end");
    let t = 0.2;
    let shell = crate::thick::shelled(&solid, t, &[end])?;
    assert_eq!(faults(&shell), Vec::<String>::new());
    // Each wall inside is the face it is of, moved in by the thickness.
    for face in &shell.faces {
        let Some(of) = face.name.as_deref().and_then(|n| {
            n.strip_prefix("thick/f")?
                .strip_suffix("/far")?
                .parse::<usize>()
                .ok()
        }) else {
            continue;
        };
        let was = &solid.faces[of].surface;
        let ((u0, u1), (v0, v1)) = face.surface.domain();
        for (i, j) in (0..=6).flat_map(|i| (0..=6).map(move |j| (i, j))) {
            let uv = workpiece_core::math::Point2::new(
                u0 + (u1 - u0) * f64::from(i) / 6.0,
                v0 + (v1 - v0) * f64::from(j) / 6.0,
            );
            let p = face.surface.point_at(uv.x, uv.y);
            let foot = workpiece_boolean::geometry::foot(was, p, uv).0;
            let d = was.point_at(foot.x, foot.y).distance(p);
            assert!((d - t).abs() < 1e-6, "{:?}: {d}", face.name);
        }
    }
    // As much as a wall that thick holds between the faces outside
    // (all but the end) and those inside (all but those and the ring
    // the end is left as).
    let outside = measure(&solid).area - PI * r * r;
    let inside = measure(&shell).area - outside - PI * (r * r - (r - t) * (r - t));
    let volume = measure(&shell).volume;
    assert!(near(volume, t * (outside + inside) / 2.0, 1e3), "{volume}");
    // The round runs on into the faces beside it only as nearly as it is
    // fitted: the walls moved off it part by as little, and its edges
    // and their ends inside are placed as near as that.
    let placed = shell.edges.iter().map(|e| e.tolerance);
    let placed = placed.chain(shell.vertices.iter().map(|v| v.tolerance));
    assert!(placed.fold(0.0, f64::max) < t * 1e-3);
    Ok(())
}

#[test]
fn a_shell_too_thick_to_hollow_is_the_body_as_it_was() -> anyhow::Result<()> {
    // A block 4 × 3 × 2 opened at its top, with walls 1.5 thick: the
    // sides alone take all of it across its width, and nothing is left
    // to hollow out. Every point is wall; the top is not opened.
    let axes = [Point3::X, Point3::Y, Point3::Z];
    let solid = block("block", Point3::ZERO, axes, [4.0, 3.0, 2.0])?;
    let top = (0..solid.faces.len())
        .find(|&f| workpiece_boolean::lies_on(&solid, f, Point3::new(2.0, 1.5, 2.0), 1e-9))
        .expect("the top");
    let shell = crate::thick::shelled(&solid, 1.5, &[top])?;
    assert_eq!(shell.faces.len(), solid.faces.len());
    let volume = measure(&shell).volume;
    assert!((volume - 24.0).abs() < 1e-9, "{volume}");
    Ok(())
}

#[test]
fn a_sweep_asks_for_no_section_past_its_ends() -> anyhow::Result<()> {
    // The mean of three knots all at the end comes to a hair past it for
    // some ends (1.6, 2.7, 62.9959390278628): a section asked for there is
    // past the end, where a blend runs on past its edge's end rather
    // than ends at it.
    let line = workpiece_core::world::topo::Curve3::line(Point3::ZERO, Point3::X)?;
    for to in [1.6, 2.7, 62.995_939_027_862_8] {
        let mut flat = |t: f64| -> anyhow::Result<Vec<[f64; 4]>> {
            anyhow::ensure!((0.0..=to).contains(&t), "asked for {t}, past {to}");
            Ok(vec![[t, 0.0, 0.0, 1.0], [t, 1.0, 0.0, 1.0]])
        };
        crate::sweep::along(&line, (0.0, to), 1e-9, to, &mut flat)?;
    }
    Ok(())
}

/// A wing standing on a plate: lofted from a root section below the
/// plate's top (z = 0) to a smaller tip section set back and up, each an
/// airfoil-ish outline of cubic pieces in its plane — the egg of four
/// quarters (`sharp` false: smooth all round, a tight round tail) or two
/// pieces that meet smoothly at the nose and at an angle at the tail —
/// and joined with the plate. The edges where the wing meets the plate.
fn wing_on_plate(sharp: bool) -> anyhow::Result<(workpiece_boolean::Solid, Vec<usize>)> {
    use workpiece_core::world::topo::Curve3;
    let cubic = |p: [Point3; 4]| {
        Curve3::new(
            3,
            vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            p.to_vec(),
            None,
        )
    };
    // In the plane z, the nose at x = at, `scale` times as large.
    let section = |z: f64, at: f64, scale: f64| -> anyhow::Result<Vec<Curve3>> {
        let p = |x: f64, y: f64| Point3::new(at + x * scale, y * scale, z);
        let (front, back, half) = (8.0, 24.0, 3.0);
        let k = 0.552_284_75;
        Ok(if sharp {
            vec![
                cubic([
                    p(0.0, 0.0),
                    p(0.0, half * 1.3),
                    p(back * 0.4, half * 1.3),
                    p(back, 0.0),
                ])?,
                cubic([
                    p(back, 0.0),
                    p(back * 0.4, -half * 1.1),
                    p(0.0, -half * 1.1),
                    p(0.0, 0.0),
                ])?,
            ]
        } else {
            // An egg about (front, 0): a short nose, a long tail.
            let c = |x: f64, y: f64| p(front + x, y);
            vec![
                cubic([
                    c(-front, 0.0),
                    c(-front, half * k),
                    c(-front * k, half),
                    c(0.0, half),
                ])?,
                cubic([
                    c(0.0, half),
                    c(back * k, half),
                    c(back, half * k),
                    c(back, 0.0),
                ])?,
                cubic([
                    c(back, 0.0),
                    c(back, -half * k),
                    c(back * k, -half),
                    c(0.0, -half),
                ])?,
                cubic([
                    c(0.0, -half),
                    c(-front * k, -half),
                    c(-front, -half * k),
                    c(-front, 0.0),
                ])?,
            ]
        })
    };
    let wing = crate::swept::through_sections(
        "wing",
        &[section(-2.0, 0.0, 1.0)?, section(30.0, 6.0, 0.7)?],
        &Default::default(),
    )?;
    let plate = block(
        "plate",
        Point3::new(-20.0, -20.0, -6.0),
        [Point3::X, Point3::Y, Point3::Z],
        [80.0, 40.0, 6.0],
    )?;
    let solid = workpiece_boolean::combine(workpiece_boolean::Op::Union, &plate, &wing)?.solid;
    // (On the plate's top, inside its rim.)
    let junction = (0..solid.edges.len())
        .filter(|&e| {
            let edge = &solid.edges[e];
            let (t0, t1) = edge.range;
            (0..=4).all(|k| {
                let p = edge.point(t0 + (t1 - t0) * f64::from(k) / 4.0);
                p.z.abs() < 1e-6 && p.x > -15.0 && p.x < 55.0 && p.y.abs() < 15.0
            })
        })
        .collect();
    Ok((solid, junction))
}

/// What a solid's checker finds wrong with it, written to a topology.
pub(crate) fn faults(solid: &workpiece_boolean::Solid) -> Vec<String> {
    let mut topo = workpiece_core::world::topo::Topo::new();
    if let Err(e) = workpiece_boolean::write(&mut topo, solid, "solid") {
        return vec![e.to_string()];
    }
    topo.validate()
        .err()
        .map(|all| all.iter().map(ToString::to_string).collect())
        .unwrap_or_default()
}

pub(crate) fn round(size: f64) -> Shape {
    Shape::Fillet {
        by: crate::blend::By::Radius,
        size,
        until: None,
        section: crate::blend::Section::Circular,
        rho: 0.5,
        second: None,
    }
}

#[test]
fn a_wing_is_rounded_where_it_meets_the_plate() -> anyhow::Result<()> {
    let (solid, junction) = wing_on_plate(false)?;
    // The egg's four pieces, each running on smoothly into the next.
    assert_eq!(junction.len(), 4);
    let before = measure(&solid).volume;
    // One of them alone: it ends square at the vertices where the next
    // one goes on (cut back to the plane through each, square to it).
    let one = crate::blend_solid(&solid, "fillet", &junction[..1], &round(1.0), true)?;
    assert_eq!(faults(&one), Vec::<String>::new());
    let added = measure(&one).volume - before;
    assert!(added > 0.0, "{added}");
    // All four: one round all the way round, made as one tool. What it
    // adds is about what a quarter round in a square corner holds,
    // (1 − π/4) r² — the wing's side stands up from the plate at a
    // slant — times the outline's length.
    let all = crate::blend_solid(&solid, "fillet", &junction, &round(1.0), true)?;
    assert_eq!(faults(&all), Vec::<String>::new());
    let length: f64 = junction
        .iter()
        .map(|&e| {
            let edge = &solid.edges[e];
            let (t0, t1) = edge.range;
            (0..64)
                .map(|k| {
                    let at = |k: usize| edge.point(t0 + (t1 - t0) * k as f64 / 64.0);
                    at(k).distance(at(k + 1))
                })
                .sum::<f64>()
        })
        .sum();
    let added = measure(&all).volume - before;
    let corner = (1.0 - std::f64::consts::FRAC_PI_4) * length;
    assert!(
        added > corner * 0.7 && added < corner * 1.5,
        "{added} {corner}"
    );
    // Mirrored, the same.
    let mirror = |p: Point3| Point3::new(p.x, -p.y, p.z);
    let mirrored = solid.mapped(&mirror, true, 1.0)?;
    let theirs = crate::blend_solid(&mirrored, "fillet", &junction, &round(1.0), true)?;
    let delta = measure(&theirs).volume - measure(&all).volume;
    assert!(delta.abs() < 1e-6 * before, "{delta}");
    Ok(())
}

#[test]
fn a_sharp_tailed_wing_is_rounded_all_round_and_its_tip_refused_when_too_large()
-> anyhow::Result<()> {
    let (solid, junction) = wing_on_plate(true)?;
    // Smooth at the nose, at an angle at the tail: the one round runs
    // from the tail round to the tail, and is cut back at the plane
    // halfway between its two ends there.
    assert!(junction.len() >= 2);
    let before = measure(&solid).volume;
    let made = crate::blend_solid(&solid, "fillet", &junction, &round(1.0), true)?;
    assert_eq!(faults(&made), Vec::<String>::new());
    assert!(measure(&made).volume > before);
    // The egg's tail bends tighter than 2 at the tip: a round of its top
    // edge that large would cut into itself there, and is refused,
    // saying where.
    let (egg, _) = wing_on_plate(false)?;
    let tip: Vec<usize> = (0..egg.edges.len())
        .filter(|&e| {
            let edge = &egg.edges[e];
            let middle = edge.point(edge.middle());
            (middle.z - 30.0).abs() < 1e-6
        })
        .collect();
    let tail = tip
        .iter()
        .copied()
        .max_by(|&a, &b| {
            let x = |e: usize| egg.edges[e].point(egg.edges[e].middle()).x;
            x(a).total_cmp(&x(b))
        })
        .expect("a tip edge");
    let why = crate::blend_solid(&egg, "fillet", &[tail], &round(2.0), true)
        .err()
        .map(|e| format!("{e:#}"))
        .unwrap_or_default();
    assert!(
        why.contains("bends more tightly") && why.contains("near ("),
        "{why}"
    );
    Ok(())
}

/// The unit circle about z as a rational quadratic: its nine control
/// points with their weights, on the knots `CIRCLE_KNOTS`.
fn circle() -> [(f64, f64, f64); 9] {
    let w = std::f64::consts::FRAC_1_SQRT_2;
    [
        (1.0, 0.0, 1.0),
        (1.0, 1.0, w),
        (0.0, 1.0, 1.0),
        (-1.0, 1.0, w),
        (-1.0, 0.0, 1.0),
        (-1.0, -1.0, w),
        (0.0, -1.0, 1.0),
        (1.0, -1.0, w),
        (1.0, 0.0, 1.0),
    ]
}

const CIRCLE_KNOTS: [f64; 12] = [
    0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0,
];

/// The whole of the biquadratic NURBS sphere — closed on its seam and
/// at its two poles — is one face that closes on itself: sewn, the ball.
#[test]
fn a_whole_sphere_surface_knits_into_its_ball() -> anyhow::Result<()> {
    use std::f64::consts::{FRAC_1_SQRT_2, PI};
    use workpiece_core::world::topo::NurbsSurface;
    let w = FRAC_1_SQRT_2;
    let meridian = [
        (0.0, -5.0, 1.0),
        (5.0, -5.0, w),
        (5.0, 0.0, 1.0),
        (5.0, 5.0, w),
        (0.0, 5.0, 1.0),
    ];
    let (mut points, mut weights) = (Vec::new(), Vec::new());
    for (cx, cy, wc) in circle() {
        for (rho, z, wm) in meridian {
            points.push(Point3::new(rho * cx, rho * cy, z));
            weights.push(wc * wm);
        }
    }
    let surface = NurbsSurface::new(
        2,
        2,
        CIRCLE_KNOTS.to_vec(),
        vec![0.0, 0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.0],
        9,
        5,
        points,
        Some(weights),
    )?;
    let face = crate::whole(&std::sync::Arc::new(surface), "ball")?;
    // One edge, the seam, and two vertices, the poles.
    assert_eq!((face.edges.len(), face.vertices.len()), (1, 2));
    let ball = crate::knitted(&[face], "ball")?;
    let m = measure(&ball);
    assert!(
        (m.volume / (4.0 / 3.0 * PI * 125.0) - 1.0).abs() < 1e-9,
        "{}",
        m.volume
    );
    assert!(
        (m.area / (4.0 * PI * 25.0) - 1.0).abs() < 1e-9,
        "{}",
        m.area
    );
    Ok(())
}

/// A cone's side as one NURBS face, closed on its seam and coming to a
/// point at its apex, and the flat disk over its one free edge, the
/// base circle, sew into the cone; the side alone does not close.
#[test]
fn a_cone_side_and_its_base_knit_into_the_cone() -> anyhow::Result<()> {
    use std::f64::consts::PI;
    use workpiece_core::world::topo::NurbsSurface;
    let apex = Point3::new(0.0, 0.0, 10.0);
    let (mut points, mut weights) = (Vec::new(), Vec::new());
    for (cx, cy, w) in circle() {
        points.extend([Point3::new(5.0 * cx, 5.0 * cy, 0.0), apex]);
        weights.extend([w, w]);
    }
    let surface = NurbsSurface::new(
        2,
        1,
        CIRCLE_KNOTS.to_vec(),
        vec![0.0, 0.0, 1.0, 1.0],
        9,
        2,
        points,
        Some(weights),
    )?;
    let side = crate::whole(&std::sync::Arc::new(surface), "side")?;
    // The seam and the base circle; the foot of the seam and the apex.
    assert_eq!((side.edges.len(), side.vertices.len()), (2, 2));
    assert!(crate::knitted(std::slice::from_ref(&side), "cone").is_err());
    let rim = side
        .edges
        .iter()
        .find(|e| e.ends[0] == e.ends[1])
        .expect("a closed edge");
    let base = crate::fill::Side {
        curve: rim.curve.clone(),
        range: rim.range,
        across: None,
        name: None,
    };
    let disk = crate::fill::flat_over(&[base], "base")?.expect("a flat circle");
    let cone = crate::knitted(&[side, disk], "cone")?;
    let m = measure(&cone);
    assert!(
        (m.volume / (PI * 25.0 * 10.0 / 3.0) - 1.0).abs() < 1e-9,
        "{}",
        m.volume
    );
    let area = PI * 25.0 + PI * 5.0 * 125f64.sqrt();
    assert!((m.area / area - 1.0).abs() < 1e-9, "{}", m.area);
    Ok(())
}

/// A surface with four sides of its own is still bounded by four edges.
#[test]
fn a_patch_has_four_edges() -> anyhow::Result<()> {
    use workpiece_core::world::topo::NurbsSurface;
    let patch = NurbsSurface::bilinear(
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(10.0, 0.0, 1.0),
        Point3::new(0.0, 10.0, 2.0),
        Point3::new(10.0, 10.0, 0.0),
    )?;
    let sheet = crate::whole(&std::sync::Arc::new(patch), "patch")?;
    assert_eq!((sheet.edges.len(), sheet.vertices.len()), (4, 4));
    assert!(crate::knitted(&[sheet], "patch").is_err());
    Ok(())
}

/// A piece of an outline in ρ and z: where it goes to, and the centre
/// of the arc it goes along, if it is not straight.
pub(crate) type Piece = ((f64, f64), Option<(f64, f64)>);

/// What the outline from `start` through `pieces` (in ρ and z, counter-
/// clockwise) sweeps turned all the way about the z axis: each piece a
/// line to its point, or, with a centre, an arc about that to it.
pub(crate) fn turned(id: &str, start: (f64, f64), pieces: &[Piece]) -> anyhow::Result<Solid> {
    turned_through(id, start, pieces, std::f64::consts::TAU)
}

/// [`turned`], through `angle` only, from the plane y = 0 toward +y.
pub(crate) fn turned_through(
    id: &str,
    start: (f64, f64),
    pieces: &[Piece],
    angle: f64,
) -> anyhow::Result<Solid> {
    use workpiece_core::math::Point2;
    use workpiece_core::world::topo::{Curve2, Topo};
    use workpiece_core::world::{DatumPlane, Profile, ProfileEdge, ProfileRegion, ProfileVertex};
    let plane = DatumPlane::new(Point3::ZERO, -Point3::Y, Point3::X)?;
    let mut profile = Profile::new(plane);
    let n = pieces.len();
    let point = |k: usize| {
        let (x, y) = if k == 0 { start } else { pieces[k - 1].0 };
        Point2::new(x, y)
    };
    for k in 0..n {
        profile.vertices.push(ProfileVertex {
            name: format!("v{k}"),
            point: point(k),
            tolerance: 1e-9,
        });
    }
    let mut area = 0.0;
    for (k, &(_, centre)) in pieces.iter().enumerate() {
        let (a, b) = (point(k), point((k + 1) % n));
        let curve = match centre {
            None => Curve2::line(a, b)?,
            Some((x, y)) => {
                let c = Point2::new(x, y);
                let from = libm::atan2(a.y - c.y, a.x - c.x);
                let mut turn = libm::atan2(b.y - c.y, b.x - c.x) - from;
                if turn <= 1e-12 {
                    turn += std::f64::consts::TAU;
                }
                let r = a.distance(c);
                let (points, knots) = crate::arcs::arc_form(turn);
                let (sin, cos) = libm::sincos(from);
                let (mut controls, weights): (Vec<Point2>, Vec<f64>) = points
                    .into_iter()
                    .map(|(p, w)| {
                        (
                            c + Point2::new(p.x * cos - p.y * sin, p.x * sin + p.y * cos) * r,
                            w,
                        )
                    })
                    .unzip();
                let last = controls.len() - 1;
                (controls[0], controls[last]) = (a, b);
                Curve2::new(2, knots, controls, Some(weights))?
            }
        };
        let (t0, t1) = curve.domain();
        for i in 0..64 {
            let (p, q) = (
                curve.point_at(t0 + (t1 - t0) * f64::from(i) / 64.0),
                curve.point_at(t0 + (t1 - t0) * f64::from(i + 1) / 64.0),
            );
            area += p.perp_dot(q) / 2.0;
        }
        profile.edges.push(ProfileEdge {
            name: format!("e{k}"),
            entity: format!("e{k}"),
            span: (0.0, 1.0),
            curve,
            t0,
            t1,
            start: k,
            end: (k + 1) % n,
            tolerance: 1e-9,
        });
    }
    let walk: Vec<(usize, bool)> = (0..n).map(|k| (k, false)).collect();
    profile.regions.push(ProfileRegion {
        outer: walk.clone(),
        holes: Vec::new(),
        area,
    });
    let mut scratch = Topo::new();
    let turn = crate::sweep::Turn {
        origin: Point3::ZERO,
        axis: Point3::Z,
    };
    let body = crate::sweep::revolve(
        &mut scratch,
        id,
        &profile,
        &[walk],
        true,
        turn,
        (0.0, angle),
        crate::sweep::Make::Solid,
    )?;
    Ok(workpiece_boolean::read(&scratch, body)?)
}

/// Whether `a` is `b` to within a part in `parts`.
fn near(a: f64, b: f64, parts: f64) -> bool {
    (a / b - 1.0).abs() < 1.0 / parts
}

#[test]
fn a_torus_grown_until_its_hole_closes_is_a_horn_torus() -> anyhow::Result<()> {
    use std::f64::consts::PI;
    let torus = turned("torus", (6.0, 0.0), &[((6.0, 0.0), Some((4.0, 0.0)))])?;
    let grown = crate::thick::thickened(&torus, 2.0, None, false)?;
    let m = measure(&grown);
    assert!(
        near(m.volume, 2.0 * PI * PI * 4.0 * 16.0, 1e9),
        "{}",
        m.volume
    );
    assert!(near(m.area, 4.0 * PI * PI * 4.0 * 4.0, 1e9), "{}", m.area);
    Ok(())
}

#[test]
fn a_ball_tipped_cone_shrunk_past_its_tip_is_a_sharp_cone() -> anyhow::Result<()> {
    use std::f64::consts::PI;
    // The cone of base radius 6 and height 12, its tip a ball of radius
    // 1 tangent to its side.
    let root5 = 5f64.sqrt();
    let cone = turned(
        "cone",
        (0.0, 0.0),
        &[
            ((6.0, 0.0), None),
            ((2.0 / root5, 12.0 - 4.0 / root5), None),
            ((0.0, 13.0 - root5), Some((0.0, 12.0 - root5))),
            ((0.0, 0.0), None),
        ],
    )?;
    // Shrunk by 1.5 and by 2, the ball's face is gone, and the side runs
    // on to a tip of its own.
    for d in [1.5, 2.0] {
        let shrunk = crate::thick::thickened(&cone, -d, None, false)?;
        let h = 12.0 - d * root5 - d;
        let m = measure(&shrunk);
        assert!(near(m.volume, PI * h * h * h / 12.0, 1e9), "{}", m.volume);
        assert!(
            near(m.area, PI * h * h * (1.0 + root5) / 4.0, 1e9),
            "{}",
            m.area
        );
    }
    Ok(())
}

#[test]
fn an_arc_is_tubed_wider_than_it_is_round() -> anyhow::Result<()> {
    // A quarter of a disk 1 across, 1 high: its rim's arcs tubed 1.5
    // wide are a quarter of the apples around their circles.
    let disk = turned(
        "disk",
        (0.0, 0.0),
        &[
            ((1.0, 0.0), None),
            ((1.0, 1.0), None),
            ((0.0, 1.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let quarter = block(
        "quarter",
        Point3::ZERO,
        [Point3::X, Point3::Y, Point3::Z],
        [2.0, 2.0, 1.0],
    )?;
    let piece =
        workpiece_boolean::combine(workpiece_boolean::Op::Intersect, &disk, &quarter)?.solid;
    let (s, c) = libm::sincos(std::f64::consts::FRAC_PI_4);
    let arc = edge_at(&piece, Point3::new(c, s, 1.0));
    let tube = crate::thick::tube(&piece, arc, 1.5, "tube")?;
    let apple = crate::blend::apple("apple", Point3::Z, Point3::Z, 1.0, 1.5)?;
    let (m, whole) = (measure(&tube), measure(&apple));
    assert!(near(m.volume * 4.0, whole.volume, 1e9), "{}", m.volume);
    Ok(())
}

#[test]
fn a_concave_round_grown_by_its_radius_closes_up() -> anyhow::Result<()> {
    // A plate 8 across and 2 thick with a frustum on it, from radius 4
    // to 1 over 6, joined by a round of radius 1.
    let boss = turned(
        "boss",
        (0.0, -2.0),
        &[
            ((8.0, -2.0), None),
            ((8.0, 0.0), None),
            ((4.0, 0.0), None),
            ((1.0, 6.0), None),
            ((0.0, 6.0), None),
            ((0.0, -2.0), None),
        ],
    )?;
    let root = (0..boss.edges.len())
        .find(|&e| {
            let edge = &boss.edges[e];
            (0..4).all(|k| {
                let (t0, t1) = edge.range;
                let p = edge.point(t0 + (t1 - t0) * f64::from(k) / 4.0);
                p.z.abs() < 1e-9 && (libm::hypot(p.x, p.y) - 4.0).abs() < 1e-9
            })
        })
        .expect("the root's edge");
    let rounded = crate::blend_each(&boss, "blend", &[(root, round(1.0))])?;
    let grown = crate::thick::thickened(&rounded, 1.0, None, false)?;
    // As the sharp one grown by 1.
    let sharp = crate::thick::thickened(&boss, 1.0, None, false)?;
    let (m, n) = (measure(&grown), measure(&sharp));
    assert!(near(m.volume, n.volume, 1e9), "{} {}", m.volume, n.volume);
    assert!(near(m.area, n.area, 1e9), "{} {}", m.area, n.area);
    Ok(())
}

#[test]
fn a_shell_out_of_an_l_open_at_its_step_keeps_the_walls_beside_it() -> anyhow::Result<()> {
    let axes = [Point3::X, Point3::Y, Point3::Z];
    let low = block("low", Point3::ZERO, axes, [20.0, 5.0, 20.0])?;
    let tall = block("tall", Point3::new(15.0, 0.0, 0.0), axes, [5.0, 20.0, 20.0])?;
    let l = workpiece_boolean::combine(workpiece_boolean::Op::Union, &low, &tall)?.solid;
    let step = (0..l.faces.len())
        .find(|&f| {
            l.faces[f].loops.iter().flatten().all(|step| {
                let uv = l.start(step);
                (l.faces[f].surface.point_at(uv.x, uv.y).y - 5.0).abs() < 1e-9
            })
        })
        .expect("the step");
    let shell = crate::thick::thickened(&l, 1.0, Some(&[step]), true)?;
    let m = measure(&shell);
    assert!(near(m.volume, 1868.0, 1e9), "{}", m.volume);
    assert!(near(m.area, 3814.0, 1e9), "{}", m.area);
    Ok(())
}

#[test]
fn the_surface_off_a_spheroid_takes_few_control_points() -> anyhow::Result<()> {
    let ball = crate::blend::ball("ball", Point3::ZERO, 3.0)?;
    let spheroid = ball.mapped(&|p| Point3::new(p.x, p.y, p.z * 2.0), false, 2.0)?;
    let surface = &spheroid.faces[0].surface;
    let within = 12.0 * 1e-9;
    let far = crate::thick::offset_surface(surface, &|_| -1.0, within)?;
    let (nu, nv) = far.counts();
    // (Fitted of the ball's own quadratics it took some 130 000.)
    assert!(nu * nv < 30_000, "{nu} × {nv}");
    // Everywhere 1 in from it, along its normal.
    let ((u0, u1), (v0, v1)) = surface.domain();
    for i in 0..=10 {
        for j in 1..10 {
            let (u, v) = (
                u0 + (u1 - u0) * f64::from(i) / 10.0,
                v0 + (v1 - v0) * f64::from(j) / 10.0,
            );
            let uv = workpiece_core::math::Point2::new(u, v);
            let moved = surface.point_at(u, v) - surface.normal_at(uv);
            assert!(far.point_at(u, v).distance(moved) < within * 4.0);
        }
    }
    Ok(())
}

#[test]
fn rounds_ending_at_a_sharp_inside_edge_turn_about_its_end() -> anyhow::Result<()> {
    // An L-prism, every edge but the inside one rounded to 1 in one go:
    // at each end of the inside edge the ball rolling along the two
    // rounds there turns about it, a quarter of a horn torus.
    let axes = [Point3::X, Point3::Y, Point3::Z];
    let along_x = block("x", Point3::ZERO, axes, [9.0, 3.0, 5.0])?;
    let along_y = block("y", Point3::ZERO, axes, [3.0, 7.0, 5.0])?;
    let l = workpiece_boolean::combine(workpiece_boolean::Op::Union, &along_x, &along_y)?.solid;
    let inside = edge_at(&l, Point3::new(3.0, 3.0, 2.5));
    let others: Vec<usize> = (0..l.edges.len()).filter(|&e| e != inside).collect();
    let made = crate::blend_solid(&l, "round", &others, &round(1.0), true)?;
    // (The prism opened by a ball of radius 1 and closed again.)
    let m = measure(&made);
    assert!(
        (m.volume - 177.423_886_618_713_28).abs() < 1e-7,
        "{}",
        m.volume
    );
    assert!((m.area - 198.607_359_769_007_86).abs() < 1e-7, "{}", m.area);
    Ok(())
}

#[test]
fn an_elliptic_rod_shrunk_past_its_curvature_meets_itself_sharply() -> anyhow::Result<()> {
    // The ellipse x²/25 + y²/9 ≤ 1 from z = 0 to 10, shrunk by 2.5: the
    // ellipse bends more tightly than that about the ends of its long
    // axis (to a radius of 1.8), where its side moved in by 2.5 turns
    // back on itself. What is left is the moved side trimmed where it
    // crosses itself on the long axis, from z = 2.5 to 7.5.
    let disk = turned(
        "disk",
        (0.0, 0.0),
        &[
            ((1.0, 0.0), None),
            ((1.0, 10.0), None),
            ((0.0, 10.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let rod = disk.mapped(&|p| p * Point3::new(5.0, 3.0, 1.0), false, 5.0)?;
    let shrunk = crate::thick::thickened(&rod, -2.5, None, false)?;
    // The moved ellipse, and where it crosses the long axis, past its
    // swallowtail; its area and length from there round to the other
    // end, by Simpson's rule.
    let (a, b, d) = (5.0, 3.0, 2.5);
    let moved = |t: f64| {
        let (s, c) = libm::sincos(t);
        let n = libm::hypot(b * c, a * s);
        (a * c - d * b * c / n, b * s - d * a * s / n)
    };
    let (mut lo, mut hi) = (0.3, 1.2);
    for _ in 0..100 {
        let mid = (lo + hi) / 2.0;
        if moved(mid).1 < 0.0 {
            lo = mid
        } else {
            hi = mid
        }
    }
    let h = 1e-6;
    let pace = |t: f64| {
        let ((x0, y0), (x1, y1)) = (moved(t - h), moved(t + h));
        ((x1 - x0) / (2.0 * h), (y1 - y0) / (2.0 * h))
    };
    let simpson = |g: &dyn Fn(f64) -> f64| {
        let (from, to, n) = (lo, std::f64::consts::PI - lo, 2000);
        let step = (to - from) / n as f64;
        (0..=n)
            .map(|k| {
                let weight = if k == 0 || k == n {
                    1.0
                } else if k % 2 == 1 {
                    4.0
                } else {
                    2.0
                };
                weight * g(from + step * k as f64)
            })
            .sum::<f64>()
            * step
            / 3.0
    };
    let plan = 2.0
        * simpson(&|t| {
            let ((x, y), (dx, dy)) = (moved(t), pace(t));
            (x * dy - y * dx) / 2.0
        });
    let rim = 2.0
        * simpson(&|t| {
            let (dx, dy) = pace(t);
            libm::hypot(dx, dy)
        });
    let m = measure(&shrunk);
    assert!(
        near(m.volume, plan * 5.0, 1e7),
        "{} {}",
        m.volume,
        plan * 5.0
    );
    assert!(
        near(m.area, 2.0 * plan + rim * 5.0, 1e7),
        "{} {}",
        m.area,
        2.0 * plan + rim * 5.0
    );
    Ok(())
}

#[test]
fn a_disc_turned_about_a_line_through_its_rim_sweeps_round_onto_the_line() -> anyhow::Result<()> {
    use crate::moved::{Motion, Place, passed};
    // The disc of radius 2 about the line through (2, 0, 0) along y, from
    // y = 0 to 0.5: its rim at y = 0 runs through the z axis, where the
    // turn holds it still, and its face there leads nowhere and trails
    // nowhere at that point alone.
    let disc = turned(
        "disc",
        (0.0, 0.0),
        &[
            ((2.0, 0.0), None),
            ((2.0, 0.5), None),
            ((0.0, 0.5), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let place = Place {
        axes: [Point3::X, -Point3::Z, Point3::Y],
        shift: Point3::new(2.0, 0.0, 0.0),
    };
    let disc = disc.moved(&|p| place.of(p))?;
    let turn = Motion::turn(Point3::ZERO, Point3::Z, 0.0, std::f64::consts::FRAC_PI_2);
    let made = passed(&disc, &turn, "turned")?;
    // (Open CASCADE's and cadrs's volume, to the twelve figures they
    // agree to.)
    assert!(near(measure(&made).volume, 46.5470010749, 1e9));
    Ok(())
}

#[test]
fn where_a_sweep_folds_back_inside_itself_is_told() -> anyhow::Result<()> {
    use crate::moved::{Motion, folded};
    let ball = turned(
        "ball",
        (0.0, -1.0),
        &[((0.0, 1.0), Some((0.0, 0.0))), ((0.0, -1.0), None)],
    )?;
    let ball = ball.moved(&|p| p + Point3::new(0.5, 0.0, 0.0))?;
    // Pushed, or turned about an axis clear of it, it folds nowhere.
    let push = Motion::Slide {
        by: Point3::new(1.0, 2.0, 3.0),
    };
    assert_eq!(folded(&ball, &push)?, None);
    let far = Motion::turn(Point3::new(-3.0, 0.0, 0.0), Point3::Z, 0.0, 1.0);
    assert_eq!(folded(&ball, &far)?, None);
    // Turned about an axis through it, the inside of its contour sweeps
    // a sheet the ball covers before and after: there, on the side of
    // the axis away from its centre.
    let turn = Motion::turn(Point3::ZERO, Point3::Z, 0.0, 1.0);
    let at = folded(&ball, &turn)?.expect("folded");
    assert!(at.x < 0.0, "{at}");
    // Screwed round a helix that turns tighter than the ball is wide.
    let screw = Motion::Screw {
        origin: Point3::ZERO,
        axis: Point3::Z,
        from: 0.0,
        to: 2.0,
        rise: 0.2,
    };
    assert!(folded(&ball, &screw)?.is_some());
    Ok(())
}

#[test]
fn a_flat_end_turned_away_from_the_axis_folds() -> anyhow::Result<()> {
    use crate::moved::{Motion, folded};
    // A pin of radius 0.5 from 6 to 11 up z, swung about the y axis: its
    // far end moves along itself across its middle, where the turn
    // carries the points beside into the pin just before and after —
    // the sheet that line sweeps is inside. (The near end's, facing the
    // axis, is the floor of the slot the pin sweeps.)
    let pin = turned(
        "pin",
        (0.0, 6.0),
        &[
            ((0.5, 6.0), None),
            ((0.5, 11.0), None),
            ((0.0, 11.0), None),
            ((0.0, 6.0), None),
        ],
    )?;
    let swing = Motion::turn(Point3::ZERO, Point3::Y, -1.0, 1.0);
    let at = folded(&pin, &swing)?.expect("folded");
    assert!(at.length() > 11.0 - 1e-9, "{at}");
    Ok(())
}

#[test]
fn a_cone_screwed_point_first_through_a_rod_threads_it() -> anyhow::Result<()> {
    use crate::moved::{Motion, Place, passed};
    use workpiece_boolean::{Op, combine};
    // A cone opening at 60° from its point at the origin to its base 8
    // up, laid along x with its point at (4, 0, 0): its contour runs into
    // its point from either side, and the edges of its side end there.
    let wide = 8.0 * libm::tan(std::f64::consts::FRAC_PI_6);
    let cone = turned(
        "cone",
        (0.0, 0.0),
        &[((wide, 8.0), None), ((0.0, 8.0), None), ((0.0, 0.0), None)],
    )?;
    let place = Place {
        axes: [-Point3::Z, Point3::Y, Point3::X],
        shift: Point3::new(4.0, 0.0, 0.0),
    };
    let cone = cone.moved(&|p| place.of(p))?;
    let rod = turned(
        "rod",
        (0.0, 0.0),
        &[
            ((5.0, 0.0), None),
            ((5.0, 20.0), None),
            ((0.0, 20.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let screw = Motion::Screw {
        origin: Point3::ZERO,
        axis: Point3::Z,
        from: -std::f64::consts::FRAC_PI_2,
        to: 7.5 * std::f64::consts::PI,
        rise: 6.0 / std::f64::consts::TAU,
    };
    let groove = passed(&cone, &screw, "groove")?;
    let cut = combine(Op::Cut, &rod, &groove)?.solid;
    // (cad-kernel's, next.BREP's and cadrs's volume, which agree to
    // 6e-10.)
    assert!(near(measure(&cut).volume, 1513.245602523, 1e8));
    Ok(())
}

#[test]
fn a_sweep_whose_contour_runs_along_a_hollow_edge_is_refused() -> anyhow::Result<()> {
    use crate::moved::{Motion, Place, passed};
    use workpiece_boolean::{Op, combine};
    // A ball of radius 0.8 about (10, 0, 0) on a stem of radius 0.4
    // leaning 20° from upright toward +y, swung about the z axis: where
    // the stem meets the ball the solid is hollow, and the contour runs
    // along that edge between the ball's and the stem's.
    let ball = turned(
        "ball",
        (0.0, -0.8),
        &[((0.0, 0.8), Some((0.0, 0.0))), ((0.0, -0.8), None)],
    )?;
    let stem = turned(
        "stem",
        (0.0, 0.0),
        &[
            ((0.4, 0.0), None),
            ((0.4, 3.0), None),
            ((0.0, 3.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let lean = Place::turning(Point3::ZERO, Point3::X, -20f64.to_radians());
    let stem = stem.moved(&|p| lean.of(p))?;
    let tool = combine(Op::Union, &ball, &stem)?.solid;
    let tool = tool.moved(&|p| p + Point3::new(10.0, 0.0, 0.0))?;
    let swing = Motion::turn(Point3::ZERO, Point3::Z, -1.0, 0.5);
    let why = passed(&tool, &swing, "swung").expect_err("hollow");
    assert!(format!("{why}").contains("hollow edge"), "{why}");
    Ok(())
}

#[test]
fn a_ball_swung_across_the_axis_through_it_is_trimmed_where_it_folds() -> anyhow::Result<()> {
    use crate::moved::{Motion, passed, passed_trimmed};
    // A ball of radius 2 about (1, 0, 0), turned a third of the way
    // round the z axis, which runs through it: the sheet its contour
    // sweeps folds back through itself about the axis, and what is
    // inside is buried in the ball where it starts and stops. (The
    // value: OCCT and cadrs, to 1e-9.)
    let ball = turned(
        "ball",
        (0.0, -2.0),
        &[((0.0, 2.0), Some((0.0, 0.0))), ((0.0, -2.0), None)],
    )?;
    let ball = ball.moved(&|p| p + Point3::new(1.0, 0.0, 0.0))?;
    let turn = Motion::turn(Point3::ZERO, Point3::Z, 0.0, 120f64.to_radians());
    let why = passed(&ball, &turn, "swept").expect_err("not trimmed");
    assert!(format!("{why}").contains("axis"), "{why}");
    let made = passed_trimmed(&ball, &turn, "swept")?;
    let volume = measure(&made).volume;
    assert!((volume / 59.333_194_370_9 - 1.0).abs() < 1e-6, "{volume}");
    Ok(())
}

#[test]
fn a_ball_screwed_round_a_helix_tighter_than_itself_is_trimmed() -> anyhow::Result<()> {
    use crate::moved::{Motion, passed_trimmed};
    // A ball of radius 2 about (1.5, 0, 0), screwed two turns about the
    // z axis rising 3 a turn: the sheet folds where the ball crosses
    // the axis, and each turn runs through the next. (The values:
    // cad-kernel and cadrs, to 5e-10.)
    let ball = turned(
        "ball",
        (0.0, -2.0),
        &[((0.0, 2.0), Some((0.0, 0.0))), ((0.0, -2.0), None)],
    )?;
    let ball = ball.moved(&|p| p + Point3::new(1.5, 0.0, 0.0))?;
    let screw = Motion::Screw {
        origin: Point3::ZERO,
        axis: Point3::Z,
        from: 0.0,
        to: 2.0 * std::f64::consts::TAU,
        rise: 3.0 / std::f64::consts::TAU,
    };
    let made = passed_trimmed(&ball, &screw, "swept")?;
    let m = measure(&made);
    assert!(
        (m.volume / 253.449_373_663 - 1.0).abs() < 1e-6,
        "{}",
        m.volume
    );
    assert!(
        (m.area / 220.314_739_292_5 - 1.0).abs() < 1e-6,
        "{}",
        m.area
    );
    Ok(())
}

#[test]
fn a_rod_spun_about_a_line_through_it_is_trimmed_where_it_folds() -> anyhow::Result<()> {
    use crate::moved::{Motion, Place, passed_trimmed};
    // A rod of radius 1/2 along x from -3 to 5, turned a third of the
    // way round the z axis, which crosses it square: about the axis the
    // sheet its side sweeps folds back on itself, and there its flat
    // ends' sheets touch it. (The values: next.BREP and cadrs, to 7e-9.)
    let rod = turned(
        "rod",
        (0.0, 0.0),
        &[
            ((0.5, 0.0), None),
            ((0.5, 8.0), None),
            ((0.0, 8.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let lay = Place::turning(Point3::ZERO, Point3::Y, std::f64::consts::FRAC_PI_2);
    let rod = rod.moved(&|p| lay.of(p) - Point3::new(3.0, 0.0, 0.0))?;
    let turn = Motion::turn(Point3::ZERO, Point3::Z, 0.0, 120f64.to_radians());
    let made = passed_trimmed(&rod, &turn, "swept")?;
    let m = measure(&made);
    assert!(
        (m.volume / 41.685_706_174_65 - 1.0).abs() < 1e-6,
        "{}",
        m.volume
    );
    assert!((m.area / 111.350_261_639 - 1.0).abs() < 1e-6, "{}", m.area);
    Ok(())
}

#[test]
fn a_cone_spun_about_a_line_through_it_is_trimmed_where_it_folds() -> anyhow::Result<()> {
    use crate::moved::{Motion, Place, passed_trimmed};
    // A cone opening at 50° from its point to a flat base 7 on, its axis
    // 60° from the z axis, which crosses it 2 from its point, turned 150°
    // about the z axis (brep-bench's swept/cone-spun-about-a-line-
    // through-it, and ten times as large). The turn holds its side still
    // where the axis leaves it, and the contour runs through those
    // points and down the two lines of the side in the plane y = 0, to
    // its point and across the middle of its base; where it starts and
    // stops the cone crosses itself about the axis, symmetrically about
    // the plane half way round, so that what meets there meets at once:
    // edges and faces of the pieces either end, and of the sheet. (The
    // values: cad-kernel and cadrs, to 2e-9.)
    for size in [1.0, 10.0] {
        let radius = 7.0 * size * libm::tan(25f64.to_radians());
        let cone = turned(
            "cone",
            (0.0, 0.0),
            &[
                ((radius, 7.0 * size), None),
                ((0.0, 7.0 * size), None),
                ((0.0, 0.0), None),
            ],
        )?;
        // (Its seam turned off the plane y = 0 the contour runs in.)
        let seam = Place::turning(Point3::ZERO, Point3::Z, 1.0);
        let lay = Place::turning(Point3::ZERO, Point3::Y, 60f64.to_radians());
        let cone = cone.moved(&|p| lay.of(seam.of(p) - Point3::new(0.0, 0.0, 2.0 * size)))?;
        let spin = Motion::turn(Point3::ZERO, Point3::Z, 0.0, 150f64.to_radians());
        let made = passed_trimmed(&cone, &spin, "spun")?;
        let m = measure(&made);
        let cube = size * size * size;
        assert!(
            (m.volume / (288.495_056_967 * cube) - 1.0).abs() < 1e-6,
            "{size}: {}",
            m.volume
        );
        assert!(
            (m.area / (267.008_823_656 * size * size) - 1.0).abs() < 1e-6,
            "{size}: {}",
            m.area
        );
    }
    Ok(())
}

#[test]
fn a_ring_pushed_along_past_its_fold_is_trimmed_where_its_outline_cusps() -> anyhow::Result<()> {
    use crate::moved::{Motion, Place, passed_trimmed};
    use workpiece_boolean::{Op, block, combine};
    // A ring (the circle through its tube's centres of radius 3, its
    // tube of radius 1) about (0, 0, 4), its axis leaning 65° from the z
    // axis toward x, slid 8 down the z axis, and what it passes through
    // cut from the box from (-8, -8, -8) to (8, 8, 0) (brep-bench's
    // swept/ring-pushed-in-past-its-fold). Leaning past its fold, its
    // outline seen down the slide has cusps; where a patch of the sheet
    // ends at one, its side touches the ring's end to the third order,
    // and the crossing of the two runs into the patch's corner along
    // its edge, where the patch folds. With its seam in several places:
    // where it is decides where the sheet's patches and the ring's
    // pieces end, which way a crossing at a cusp is followed (from the
    // corner where the patch folds, or to it), and how near the cusp a
    // piece is cut off. (The values: cad-kernel and cadrs, to 2e-9.)
    let ring = turned("ring", (4.0, 0.0), &[((4.0, 0.0), Some((3.0, 0.0)))])?;
    let lean = Place::turning(Point3::ZERO, Point3::Y, 65f64.to_radians());
    let push = Motion::Slide {
        by: Point3::new(0.0, 0.0, -8.0),
    };
    let box_ = block(
        "block",
        Point3::splat(-8.0),
        [Point3::X, Point3::Y, Point3::Z],
        [16.0, 16.0, 8.0],
    )?;
    for seam in [-65.0, 0.0, 4.0, 30.0, 72.0, 90.0, 135.0, 180.0, 270.0] {
        let seam = Place::turning(Point3::ZERO, Point3::Z, f64::to_radians(seam));
        let ring = ring.moved(&|p| lean.of(seam.of(p)) + Point3::new(0.0, 0.0, 4.0))?;
        let hole = passed_trimmed(&ring, &push, "hole")?;
        let made = combine(Op::Cut, &box_, &hole)?.solid;
        let m = measure(&made);
        assert!(
            (m.volume / 1_907.002_117_765 - 1.0).abs() < 1e-6,
            "{}",
            m.volume
        );
        assert!((m.area / 1_164.568_666_67 - 1.0).abs() < 1e-6, "{}", m.area);
    }
    Ok(())
}

#[test]
fn a_ball_on_a_leaning_stem_swung_partway_keeps_the_sliver_between_its_crossings()
-> anyhow::Result<()> {
    use crate::moved::{Motion, Place, passed_trimmed};
    use workpiece_boolean::{Op, combine};
    // A ball of radius 0.8 about (10, 0, 0) and a stem of radius 0.4
    // from its centre 3 along (0, sin 20°, cos 20°), together turned
    // about the z axis from -140° to 30°, and what they pass through
    // cut from the sector of the ring between 8 and 12 from the axis,
    // z from -1 to 1, from 0° to 60° (brep-bench's swept/ball-on-a-
    // leaning-stem-swung-partway). Where the stem starts, a piece of its
    // side between two crossings that run side by side is a sliver no
    // coarse grid over its (u, v) falls in, and is kept all the same.
    // (The values: cad-kernel and cadrs, to 2e-11.)
    let ball = turned(
        "ball",
        (0.0, -0.8),
        &[((0.0, 0.8), Some((0.0, 0.0))), ((0.0, -0.8), None)],
    )?;
    let stem = turned(
        "stem",
        (0.0, 0.0),
        &[
            ((0.4, 0.0), None),
            ((0.4, 3.0), None),
            ((0.0, 3.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let lean = Place::turning(Point3::ZERO, Point3::X, -20f64.to_radians());
    let at = Point3::new(10.0, 0.0, 0.0);
    let stem = stem.moved(&|p| lean.of(p) + at)?;
    // Its poles along the way it starts to move, off the contour; and
    // up and down, on it: where the contour runs into a pole, how the
    // ball bends is told no closer than a hair from it, and the sheet
    // it sweeps runs all the way to the pole all the same.
    for poles in [90.0, 0.0] {
        let poles = Place::turning(Point3::ZERO, Point3::X, f64::to_radians(poles));
        let ball = ball.moved(&|p| poles.of(p) + at)?;
        let tool = combine(Op::Union, &ball, &stem)?.solid;
        let turn = Motion::turn(
            Point3::ZERO,
            Point3::Z,
            -140f64.to_radians(),
            30f64.to_radians(),
        );
        let notch = passed_trimmed(&tool, &turn, "notch")?;
        let sector = turned_through(
            "sector",
            (8.0, -1.0),
            &[
                ((12.0, -1.0), None),
                ((12.0, 1.0), None),
                ((8.0, 1.0), None),
                ((8.0, -1.0), None),
            ],
            60f64.to_radians(),
        )?;
        let made = combine(Op::Cut, &sector, &notch)?.solid;
        let m = measure(&made);
        assert!(
            (m.volume / 71.033_248_555_15 - 1.0).abs() < 1e-6,
            "{}",
            m.volume
        );
        assert!(
            (m.area / 164.172_953_524_5 - 1.0).abs() < 1e-6,
            "{}",
            m.area
        );
    }
    Ok(())
}

#[test]
fn a_ring_turned_whole_beside_its_axis_is_followed_across_where_its_contour_crosses()
-> anyhow::Result<()> {
    use crate::moved::{Motion, passed, passed_trimmed};
    use std::f64::consts::PI;
    // A ring (the circle through its tube's centres of radius 3, its
    // tube of radius 1) lying flat about (8, 0, 0), turned a whole turn
    // about the z axis (brep-bench's swept/ring-lying-flat-turned-
    // whole). Its contour is its top and bottom circles and the two
    // meridians nearest and farthest from the axis, which cross them:
    // each is followed straight across where the other crosses it.
    // What they sweep runs into itself: refused untrimmed, trimmed it
    // is all that lies 5 - w to 11 + w from the axis at height z,
    // w = √(1 - z²).
    let ring = turned("ring", (4.0, 0.0), &[((4.0, 0.0), Some((3.0, 0.0)))])?;
    let ring = ring.moved(&|p| p + Point3::new(8.0, 0.0, 0.0))?;
    let turn = Motion::turn(Point3::ZERO, Point3::Z, 0.0, 2.0 * PI);
    let why = passed(&ring, &turn, "swept").expect_err("not trimmed");
    assert!(format!("{why}").contains("cross"), "{why}");
    let made = passed_trimmed(&ring, &turn, "swept")?;
    let volume = measure(&made).volume;
    let exact = 192.0 * PI + 16.0 * PI * PI;
    assert!((volume / exact - 1.0).abs() < 1e-6, "{volume}");
    Ok(())
}

#[test]
fn a_pin_swung_past_its_own_end_sweeps_the_zone_its_rim_does_once() -> anyhow::Result<()> {
    use crate::moved::{Motion, Place, passed_trimmed};
    // A pin of radius 1/2 along x from 6 to 11, swung about the z axis
    // from -140° to 140°: the two halves of its far rim sweep one zone
    // of a sphere, a little apart along the turn, which is made once —
    // swept by the half behind on past where the turn stops, as far as
    // the half ahead goes. (The value: as measured of this sweep, whose
    // cut from the ring sector of brep-bench's
    // swept/pin-swung-through-ring-sector meets the references there.)
    let pin = turned(
        "pin",
        (0.0, 0.0),
        &[
            ((0.5, 0.0), None),
            ((0.5, 5.0), None),
            ((0.0, 5.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let lay = Place::turning(Point3::ZERO, Point3::Y, std::f64::consts::FRAC_PI_2);
    let pin = pin.moved(&|p| lay.of(p) + Point3::new(6.0, 0.0, 0.0))?;
    let swing = Motion::turn(
        Point3::ZERO,
        Point3::Z,
        (-140f64).to_radians(),
        140f64.to_radians(),
    );
    let slot = passed_trimmed(&pin, &swing, "slot")?;
    let volume = measure(&slot).volume;
    assert!((volume / 212.032_876_250_5 - 1.0).abs() < 1e-6, "{volume}");
    Ok(())
}

#[test]
fn a_round_of_two_distances_is_a_quarter_ellipse_across_a_square_edge() -> anyhow::Result<()> {
    use crate::blend::{By, Section};
    // A 4 × 5 × 6 block, its edge along z at x = 4, y = 5 rounded 1
    // across the face x = 4 and 3 across the face y = 5 (or the other
    // way): the corner outside the quarter ellipse of semi-axes 1 and 3
    // is gone, 3 (1 − π/4) across, all 6 along.
    let solid = block(
        "box",
        Point3::ZERO,
        [Point3::X, Point3::Y, Point3::Z],
        [4.0, 5.0, 6.0],
    )?;
    let edge = edge_at(&solid, Point3::new(4.0, 5.0, 3.0));
    let shape = Shape::Fillet {
        by: By::Distance,
        size: 1.0,
        until: None,
        section: Section::Circular,
        rho: 0.5,
        second: Some(3.0),
    };
    let made = crate::blend_solid(&solid, "round", &[edge], &shape, true)?;
    let lost = 3.0 * (1.0 - std::f64::consts::FRAC_PI_4) * 6.0;
    let volume = measure(&made).volume;
    assert!((volume - (120.0 - lost)).abs() < 1e-9, "{volume}");
    Ok(())
}

#[test]
fn a_sweep_runs_on_smoothly_into_the_tool_where_it_starts_and_stops() -> anyhow::Result<()> {
    use crate::moved::program::{passed_in_turn, smooth_at_ends};
    use crate::moved::{Motion, passed};
    // A rod of radius 1, 1 high, slid 5 along x and then turned a
    // quarter round (5, 3) on the way it goes: a slab 5 by 2 and a
    // quarter of the ring between 2 and 4, with half the rod's disc
    // beyond each end.
    let rod = turned(
        "rod",
        (0.0, 0.0),
        &[
            ((1.0, 0.0), None),
            ((1.0, 1.0), None),
            ((0.0, 1.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let moves = [
        Motion::Slide {
            by: Point3::new(5.0, 0.0, 0.0),
        },
        Motion::turn(
            Point3::new(5.0, 3.0, 0.0),
            Point3::Z,
            0.0,
            std::f64::consts::FRAC_PI_2,
        ),
    ];
    // Where the turn starts and stops, the side it sweeps leaves the
    // rod along the upright lines of its contour, and the floor and the
    // roof it sweeps run on in the planes of the rod's ends: there, and
    // nowhere else, it runs on smoothly into the rod.
    let start = rod.moved(&|p| p + Point3::new(5.0, 0.0, 0.0))?;
    let end = start.moved(&|p| moves[1].from_start(1.0).of(p))?;
    let mut swept = passed(&start, &moves[1], "turn")?;
    smooth_at_ends(&mut swept, [&start, &end]);
    let smooth: Vec<usize> = swept.faces.iter().flat_map(|f| f.smooth.clone()).collect();
    let mut upright = 0;
    for &e in &smooth {
        let edge = &swept.edges[e];
        let (a, b) = (edge.point(edge.range.0), edge.point(edge.range.1));
        if (a - b).cross(Point3::Z).length() < 1e-9 {
            upright += 1;
        } else {
            let flat = |z: f64| (a.z - z).abs() < 1e-9 && (b.z - z).abs() < 1e-9;
            assert!(flat(0.0) || flat(1.0), "in an end's plane: {a} to {b}");
        }
    }
    assert_eq!(upright, 4, "the contour, where the turn starts and stops");
    let made = passed_in_turn(&rod, &moves, "rod")?;
    let volume = measure(&made).volume;
    let want = 10.0 + 4.0 * std::f64::consts::PI;
    assert!(near(volume, want, 1e9), "{volume} against {want}");
    Ok(())
}

/// A piece of the path the axis of an upright rod of radius 1 follows
/// in the plane z = 0: a straight stretch, or half a circle about a
/// centre, from its right through its top to its left.
#[derive(Clone, Copy)]
enum Path {
    Line(Point3, Point3),
    Top(Point3, f64),
}

/// The area of all within 1 of `path` (what a rod of radius 1 passes
/// through along it, seen from above): along x, the length of the
/// intervals each piece has across, joined, summed by the middle rule.
/// (Where the pieces' sides cross, the length has a corner: the sum
/// is then as near as some ten-millionths with millions of steps.)
fn area_near(path: &[Path], (lo, hi): (f64, f64), steps: usize) -> f64 {
    let disc = |c: Point3, x: f64, out: &mut Vec<(f64, f64)>| {
        let h = 1.0 - (x - c.x) * (x - c.x);
        if h > 0.0 {
            out.push((c.y - h.sqrt(), c.y + h.sqrt()));
        }
    };
    let width = (hi - lo) / steps as f64;
    let mut sum = 0.0;
    for k in 0..steps {
        let x = lo + width * (k as f64 + 0.5);
        let mut spans: Vec<(f64, f64)> = Vec::new();
        for piece in path {
            match *piece {
                Path::Line(a, b) => {
                    disc(a, x, &mut spans);
                    disc(b, x, &mut spans);
                    // Between the ends, within 1 across: where each of
                    // two linear bounds in y holds.
                    let d = b - a;
                    let mut span = (f64::NEG_INFINITY, f64::INFINITY);
                    let mut holds = true;
                    // (c0 + c1 y between lo and hi.)
                    let ways = [
                        ((x - a.x) * d.x - a.y * d.y, d.y, 0.0, d.dot(d)),
                        (d.x * (-a.y) - d.y * (x - a.x), d.x, -d.length(), d.length()),
                    ];
                    for (c0, c1, from, to) in ways {
                        if c1 == 0.0 {
                            holds &= c0 >= from && c0 <= to;
                        } else {
                            let (p, q) = ((from - c0) / c1, (to - c0) / c1);
                            span = (span.0.max(p.min(q)), span.1.min(p.max(q)));
                        }
                    }
                    if holds && span.0 < span.1 {
                        spans.push(span);
                    }
                }
                Path::Top(c, r) => {
                    let dx = (x - c.x).abs();
                    if dx < r + 1.0 {
                        let inner = if dx < r - 1.0 {
                            ((r - 1.0) * (r - 1.0) - dx * dx).sqrt()
                        } else {
                            0.0
                        };
                        let outer = ((r + 1.0) * (r + 1.0) - dx * dx).sqrt();
                        spans.push((c.y + inner, c.y + outer));
                    }
                    disc(c + Point3::new(r, 0.0, 0.0), x, &mut spans);
                    disc(c - Point3::new(r, 0.0, 0.0), x, &mut spans);
                }
            }
        }
        spans.sort_by(|p, q| p.0.total_cmp(&q.0));
        let mut end = f64::NEG_INFINITY;
        for (a, b) in spans {
            let a = a.max(end);
            if b > a {
                sum += (b - a) * width;
                end = b;
            }
        }
    }
    sum
}

/// What an upright rod of radius 1, 1 high, passes through over
/// `moves` from the origin, against the area within 1 of `path` (its
/// axis's way), 1 high.
fn rod_passes(moves: &[crate::moved::Motion], path: &[Path], x: (f64, f64)) -> anyhow::Result<()> {
    let rod = turned(
        "rod",
        (0.0, 0.0),
        &[
            ((1.0, 0.0), None),
            ((1.0, 1.0), None),
            ((0.0, 1.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let made = crate::moved::program::passed_in_turn(&rod, moves, "rod")?;
    let volume = measure(&made).volume;
    let want = area_near(path, x, 8_000_000);
    assert!(near(volume, want, 1e7), "{volume} against {want}");
    Ok(())
}

#[test]
fn a_rod_slid_out_and_straight_back_passes_through_what_it_did_going_out() -> anyhow::Result<()> {
    use crate::moved::Motion;
    // (The sweeps lie on each other all over, and run on smoothly into
    // the rod where they meet.)
    let moves = [
        Motion::Slide {
            by: Point3::new(5.0, 0.0, 0.0),
        },
        Motion::Slide {
            by: Point3::new(-5.0, 0.0, 0.0),
        },
    ];
    let (a, b) = (Point3::ZERO, Point3::new(5.0, 0.0, 0.0));
    rod_passes(&moves, &[Path::Line(a, b)], (-1.0, 6.0))
}

#[test]
fn a_rod_slid_and_swung_back_across_its_slide_passes_through_both() -> anyhow::Result<()> {
    use crate::moved::Motion;
    // Slid 5 along x, then half a turn about (2.5, 0) back to where it
    // started: the turn crosses the slide's sweep near both its ends.
    let moves = [
        Motion::Slide {
            by: Point3::new(5.0, 0.0, 0.0),
        },
        Motion::turn(
            Point3::new(2.5, 0.0, 0.0),
            Point3::Z,
            0.0,
            std::f64::consts::PI,
        ),
    ];
    let path = [
        Path::Line(Point3::ZERO, Point3::new(5.0, 0.0, 0.0)),
        Path::Top(Point3::new(2.5, 0.0, 0.0), 2.5),
    ];
    rod_passes(&moves, &path, (-1.0, 6.0))
}

#[test]
fn a_rod_zigzagging_back_across_its_first_slide_passes_through_all_three() -> anyhow::Result<()> {
    use crate::moved::Motion;
    // From the origin to (4, 0), on to (2, 3), and down through the
    // first slide's sweep to (2, −2).
    let corners = [
        Point3::ZERO,
        Point3::new(4.0, 0.0, 0.0),
        Point3::new(2.0, 3.0, 0.0),
        Point3::new(2.0, -2.0, 0.0),
    ];
    let moves: Vec<Motion> = corners
        .windows(2)
        .map(|w| Motion::Slide { by: w[1] - w[0] })
        .collect();
    let path: Vec<Path> = corners.windows(2).map(|w| Path::Line(w[0], w[1])).collect();
    rod_passes(&moves, &path, (-1.0, 5.0))
}

#[test]
fn a_ring_slid_flat_past_its_hole_fills_it() -> anyhow::Result<()> {
    use crate::moved::{Motion, passed_trimmed};
    use std::f64::consts::PI;
    // A ring about the z axis (its tube of radius 2 about the circle of
    // radius 6) slid along x by 15, farther than its hole is wide: its
    // top and bottom circles sweep flat faces, each half of which the
    // other half sweeps again, and where the ring stops the line along
    // the slide its rim is tangent to only touches its side.
    let ring = turned("ring", (8.0, 0.0), &[((8.0, 0.0), Some((6.0, 0.0)))])?;
    let made = passed_trimmed(
        &ring,
        &Motion::Slide {
            by: Point3::X * 15.0,
        },
        "swept",
    )?;
    let m = measure(&made);
    let (big, r, l) = (6.0, 2.0, 15.0);
    let volume = 2.0 * PI * r * big * big
        + PI * PI * big * r * r
        + 4.0 * PI * r * r * r / 3.0
        + 2.0 * l * (2.0 * r * big + PI * r * r / 2.0);
    let area = 2.0 * (PI * big * big + 2.0 * big * l)
        + 2.0 * PI * r * (PI * big + 2.0 * r)
        + 2.0 * PI * r * l;
    assert!((m.volume / volume - 1.0).abs() < 1e-6, "{}", m.volume);
    assert!((m.area / area - 1.0).abs() < 1e-6, "{}", m.area);
    Ok(())
}

#[test]
fn a_ring_slid_flat_less_than_its_hole_leaves_a_lens() -> anyhow::Result<()> {
    use crate::moved::{Motion, passed_trimmed};
    // The ring above slid by 6, less than its hole is wide: the inner
    // half of the ring where it stops (a piece of its face bounded by
    // curves of the contour alone) walls the lens left of the hole, and
    // the halves of its top circle sweep sheets that lie on each other
    // near y = ±6. (The values: next.BREP and cad-kernel, to 4e-9.)
    let ring = turned("ring", (8.0, 0.0), &[((8.0, 0.0), Some((6.0, 0.0)))])?;
    let made = passed_trimmed(
        &ring,
        &Motion::Slide {
            by: Point3::X * 6.0,
        },
        "swept",
    )?;
    let m = measure(&made);
    assert!(
        (m.volume / 1_031.876_234_895 - 1.0).abs() < 1e-6,
        "{}",
        m.volume
    );
    assert!((m.area / 748.657_817_72 - 1.0).abs() < 1e-6, "{}", m.area);
    Ok(())
}

#[test]
fn a_flat_ring_swung_partway_into_a_ring_sector_notches_it() -> anyhow::Result<()> {
    use crate::moved::{Motion, passed_trimmed};
    use workpiece_boolean::{Op, combine};
    // A ring (its tube of radius 0.4 about the circle of radius 1 round
    // the upright line through (10, 0)) turned about the z axis from
    // −140° to 30°, into a sector of a ring about it: its top circle's
    // halves sweep one flat sheet, and its meridians, which meet the
    // top circle where it is farthest from and nearest the axis, sweep
    // sheets that touch the flat one along the arcs those points take.
    // (The values: next.BREP, cad-kernel and OCCT, to twelve figures.)
    let ring = turned("ring", (1.4, 0.0), &[((1.4, 0.0), Some((1.0, 0.0)))])?;
    let ring = ring.moved(&|p| p + Point3::X * 10.0)?;
    let turn = Motion::turn(
        Point3::ZERO,
        Point3::Z,
        (-140f64).to_radians(),
        30f64.to_radians(),
    );
    let notch = passed_trimmed(&ring, &turn, "notch")?;
    let sector = turned_through(
        "sector",
        (8.0, -1.0),
        &[
            ((12.0, -1.0), None),
            ((12.0, 1.0), None),
            ((8.0, 1.0), None),
            ((8.0, -1.0), None),
        ],
        60f64.to_radians(),
    )?;
    let m = measure(&combine(Op::Cut, &sector, &notch)?.solid);
    assert!(
        (m.volume / 70.586_082_479_1 - 1.0).abs() < 1e-6,
        "{}",
        m.volume
    );
    assert!((m.area / 181.759_218_941 - 1.0).abs() < 1e-6, "{}", m.area);
    Ok(())
}

#[test]
fn a_round_given_sizes_along_its_edge_grows_evenly_between_them() -> anyhow::Result<()> {
    use workpiece_boolean::{Op, combine};
    // An L: a foot 20 by 10 by 4 with an upright 6 by 10 by 12 on its
    // end, its inside edge the line from (6, 0, 4) to (6, 10, 4).
    let axes = [Point3::X, Point3::Y, Point3::Z];
    let foot = block("foot", Point3::ZERO, axes, [20.0, 10.0, 4.0])?;
    let upright = block("upright", Point3::ZERO, axes, [6.0, 10.0, 12.0])?;
    let solid = combine(Op::Union, &foot, &upright)?.solid;
    let edge = edge_at(&solid, Point3::new(6.0, 5.0, 4.0));
    // 1 at both ends and 3 halfway, where the edge is cut in two and
    // the round has a crease across it.
    let at = |y: f64, size: f64| (Point3::new(6.0, y, 4.0), size);
    let sizes = [at(0.0, 1.0), at(5.0, 3.0), at(10.0, 1.0)];
    let made = crate::blend_varying(&solid, "fillet", &[edge], &round(1.0), &sizes)?;
    assert_eq!(faults(&made), Vec::<String>::new());
    // Each section square to the edge adds (1 − π/4) r², r = 1 + 0.4 t
    // a distance t from the nearer end: twice ∫₀⁵ that, (1 − π/4) 130/3.
    let added = measure(&made).volume - measure(&solid).volume;
    let exact = (1.0 - std::f64::consts::FRAC_PI_4) * 130.0 / 3.0;
    assert!((added - exact).abs() < 1e-6 * exact, "{added} {exact}");
    // A size given off the edge is refused.
    let off = [at(0.0, 1.0), (Point3::new(0.0, 5.0, 4.0), 3.0)];
    assert!(crate::blend_varying(&solid, "fillet", &[edge], &round(1.0), &off).is_err());
    Ok(())
}

/// The face of `solid` that `p` lies on.
fn face_at(solid: &Solid, p: Point3) -> usize {
    (0..solid.faces.len())
        .find(|&f| workpiece_boolean::lies_on(solid, f, p, 1e-9))
        .expect("a face there")
}

/// Whether `solid`, written out, passes the kernel's own checker.
fn sound(solid: &Solid) -> bool {
    let mut topo = workpiece_core::world::topo::Topo::new();
    workpiece_boolean::write(&mut topo, solid, "made").is_ok() && topo.validate().is_ok()
}

#[test]
fn a_frustums_top_offset_runs_its_side_on_along_the_cone() -> anyhow::Result<()> {
    use std::f64::consts::PI;
    // A frustum from radius 25 at z = 0 to 10 at z = 50 (the stress
    // corpus's S9211): its top moved 8 out, or 8 in, the side runs on
    // along the cone to it (or is cut back along it), narrowing as it
    // rises: no straight-sided slab on top.
    let frustum = turned(
        "frustum",
        (0.0, 0.0),
        &[
            ((25.0, 0.0), None),
            ((10.0, 50.0), None),
            ((0.0, 50.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let top = face_at(&frustum, Point3::new(0.0, 0.0, 50.0));
    let cone = |h: f64| {
        let r = 25.0 - 15.0 * h / 50.0;
        PI * h / 3.0 * (625.0 + 25.0 * r + r * r)
    };
    for d in [8.0, -8.0] {
        let made = crate::thick::faces_offset(&frustum, &[top], d)?;
        assert!(sound(&made));
        assert_eq!(made.faces.len(), frustum.faces.len());
        let volume = measure(&made).volume;
        assert!(near(volume, cone(50.0 + d), 1e10), "{d}: {volume}");
    }
    assert!(near(cone(58.0), 53_009.223_8, 1e9));
    // Upside down, wide at the top: its top moved in, the side is cut
    // back along the cone, under the old top.
    let flared = turned(
        "flared",
        (0.0, 0.0),
        &[
            ((10.0, 0.0), None),
            ((25.0, 50.0), None),
            ((0.0, 50.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let top = face_at(&flared, Point3::new(0.0, 0.0, 50.0));
    let made = crate::thick::faces_offset(&flared, &[top], -8.0)?;
    assert!(sound(&made));
    let r = 10.0 + 15.0 * 42.0 / 50.0;
    let volume = measure(&made).volume;
    assert!(
        near(volume, PI * 42.0 / 3.0 * (100.0 + 10.0 * r + r * r), 1e10),
        "{volume}"
    );
    Ok(())
}

#[test]
fn a_cut_balls_flat_offset_runs_the_ball_on_to_it() -> anyhow::Result<()> {
    use std::f64::consts::PI;
    // A ball of radius 10 cut flat at z = 5: its flat moved 2 out, or 2
    // in, the ball's face runs on around the ball to it (or is cut back).
    let ball = turned(
        "ball",
        (0.0, -10.0),
        &[
            ((75f64.sqrt(), 5.0), Some((0.0, 0.0))),
            ((0.0, 5.0), None),
            ((0.0, -10.0), None),
        ],
    )?;
    let top = face_at(&ball, Point3::new(0.0, 0.0, 5.0));
    let below = |c: f64| {
        let h = 10.0 + c;
        PI * h * h * (30.0 - h) / 3.0
    };
    for d in [2.0, -2.0] {
        let made = crate::thick::faces_offset(&ball, &[top], d)?;
        assert!(sound(&made));
        let volume = measure(&made).volume;
        assert!(near(volume, below(5.0 + d), 1e9), "{d}: {volume}");
    }
    // Moved 6 out, past the top of the ball, the ball's face cannot run
    // on to it: refused, not a straight-sided slab put on.
    assert!(crate::thick::faces_offset(&ball, &[top], 6.0).is_err());
    Ok(())
}

#[test]
fn a_halved_torus_flat_offset_runs_the_torus_on_to_it() -> anyhow::Result<()> {
    use std::f64::consts::PI;
    // The upper half of a torus (radius 30 about the axis, 8 around):
    // its flat moved 3.2 out (down) or in (up), the torus runs on around
    // its tube to it (or is cut back). The section left is the tube's
    // disk beyond the line 3.2 below (or above) its centre, the same
    // way about the centre: by Pappus, its area and the length of its
    // arc, carried around at radius 30.
    let torus = turned(
        "torus",
        (22.0, 0.0),
        &[((38.0, 0.0), None), ((22.0, 0.0), Some((30.0, 0.0)))],
    )?;
    let bottom = face_at(&torus, Point3::new(30.0, 0.0, 0.0));
    let (r, h): (f64, f64) = (8.0, 3.2);
    let half = (r * r - h * h).sqrt();
    let beyond = r * r * libm::acos(h / r) - h * half;
    let around = 2.0 * PI * 30.0;
    // (The flat: the ring between 30 less and 30 more than half the chord.)
    let flat = PI * ((30.0 + half).powi(2) - (30.0 - half).powi(2));
    for d in [h, -h] {
        let made = crate::thick::faces_offset(&torus, &[bottom], d)?;
        assert!(sound(&made));
        assert_eq!(made.faces.len(), torus.faces.len());
        // (The arc's angle: it, too, is about the centre's 30 out.)
        let ends = if d > 0.0 {
            libm::asin(h / r)
        } else {
            -libm::asin(h / r)
        };
        let angle = PI + 2.0 * ends;
        let section = if d > 0.0 { PI * r * r - beyond } else { beyond };
        let m = measure(&made);
        assert!(
            near(m.area, r * angle * around + flat, 1e9),
            "{d}: {}",
            m.area
        );
        // (The volume, measured over the torus's longer last piece, is
        // as near as a part in ten million.)
        assert!(near(m.volume, section * around, 1e7), "{d}: {}", m.volume);
    }
    Ok(())
}

#[test]
fn a_cone_drafted_shut_within_its_side_is_refused() -> anyhow::Result<()> {
    // A long frustum from radius 3 at z = 0 to a half at z = 1000 (the
    // stress corpus's draft that closes): drafted 3° more about z = 0
    // for a pull up its axis, its side would close to a point at about
    // z = 54.6, short of its top. What is past that is no body's.
    let long = turned(
        "long",
        (0.0, 0.0),
        &[
            ((3.0, 0.0), None),
            ((0.5, 1000.0), None),
            ((0.0, 1000.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let side = face_at(&long, Point3::new(1.75, 0.0, 500.0));
    let lean = 3.0_f64.to_radians();
    let made = crate::thick::drafted(&long, &[side], Point3::Z, Point3::ZERO, lean, false);
    let err = made.expect_err("refused");
    assert!(format!("{err:#}").contains("close"), "{err:#}");
    // Short of that, as one 50 high, it leans and stays one body.
    let short = turned(
        "short",
        (0.0, 0.0),
        &[
            ((3.0, 0.0), None),
            ((2.875, 50.0), None),
            ((0.0, 50.0), None),
            ((0.0, 0.0), None),
        ],
    )?;
    let side = face_at(&short, Point3::new(2.9375, 0.0, 25.0));
    let made = crate::thick::drafted(&short, &[side], Point3::Z, Point3::ZERO, lean, false)?;
    assert!(sound(&made));
    assert!(measure(&made).volume < measure(&short).volume);
    Ok(())
}

/// A cone (top radius `top`) or, with `top` its radius, a cylinder,
/// made as an editor makes it: its outline sketched and revolved,
/// standing on `at`, `height` high along z.
fn standing(id: &str, at: Point3, radius: f64, top: f64, height: f64) -> anyhow::Result<Solid> {
    use workpiece_ops_testing::{Standalone, body, cone, frame_at};
    let mut world = Standalone::new();
    let frame = frame_at(&mut world, &format!("{id}-frame"), at.to_array());
    cone(&mut world, id, &frame, radius, top, height)?;
    let body = body(&world, id);
    Ok(workpiece_boolean::read(&world.world.topo, body)?)
}

#[test]
fn a_slab_told_apart_more_coarsely_than_a_wall_is_thick_joins_it_soundly() -> anyhow::Result<()> {
    use std::f64::consts::PI;
    use workpiece_boolean::{Op, combine};
    // A cone 2000 high, radius 1000 at its foot and 400 at its top, and
    // down into its top a hole of radius 48 whose side comes within a
    // millionth of the top's rim: a wall that thin where they come
    // closest.
    let cone = standing("cone", Point3::ZERO, 1000.0, 400.0, 2000.0)?;
    let rod = standing(
        "rod",
        Point3::new(351.999_999, 0.0, 1600.0),
        48.0,
        48.0,
        400.0,
    )?;
    let solid = combine(Op::Cut, &cone, &rod)?.solid;
    assert_eq!(faults(&solid), Vec::<String>::new());
    let top = face_at(&solid, Point3::new(0.0, 0.0, 2000.0));
    // The top's own slab, 320 high: told apart to a billionth of the
    // cone's size, a few millionths, more coarsely than the wall is
    // thick. Joined to the cone, its rim and the hole's, which it meets
    // a millionth apart, are one corner where they come closest — not
    // the ends of an edge a millionth long whose tolerances overlap.
    let slab = crate::thick::slab(&solid, top, 320.0, "slab")?;
    let made = combine(Op::Union, &solid, &slab)?.solid;
    assert_eq!(faults(&made), Vec::<String>::new());
    let frustum = PI * 2000.0 / 3.0 * (1000.0 * 1000.0 + 1000.0 * 400.0 + 400.0 * 400.0);
    let hole = PI * 48.0 * 48.0;
    let exact = frustum - hole * 400.0 + (PI * 400.0 * 400.0 - hole) * 320.0;
    let volume = measure(&made).volume;
    assert!((volume / exact - 1.0).abs() < 1e-9, "{volume} {exact}");
    Ok(())
}

#[test]
fn a_round_ends_over_the_faces_at_an_apex_where_it_is() -> anyhow::Result<()> {
    use crate::blend::{By, Section};
    use crate::roll::Rolled;
    // A pyramid over a square, one of its ridges rounded: at the apex
    // four faces meet, and the round ends over the two across from it,
    // one after the other; at the foot it ends on the base, at a slant.
    let points = [
        Point3::new(-5.0, -5.0, 0.0),
        Point3::new(5.0, -5.0, 0.0),
        Point3::new(5.0, 5.0, 0.0),
        Point3::new(-5.0, 5.0, 0.0),
        Point3::new(0.0, 0.0, 8.0),
    ];
    let triangles = [
        [0, 2, 1],
        [0, 3, 2],
        [0, 1, 4],
        [1, 2, 4],
        [2, 3, 4],
        [3, 0, 4],
    ];
    let solid = workpiece_boolean::faceted("pyramid", &points, &triangles)?;
    let edge = edge_at(&solid, Point3::new(2.5, 2.5, 4.0));
    let shape = Shape::Fillet {
        by: By::Radius,
        size: 0.5,
        until: None,
        section: Section::Circular,
        rho: 0.5,
        second: None,
    };
    let found = vec![(edge, Rolled::of(&solid, edge, &shape)?)];
    let size = 300.0_f64.sqrt();
    let made = crate::local::blended(&solid, "round", &found, &shape, (true, true), (0.05, size))
        .expect("made where it is");
    let mut topo = workpiece_core::world::topo::Topo::new();
    workpiece_boolean::write(&mut topo, &made, "it")?;
    assert_eq!(topo.validate(), Ok(()));
    assert_eq!(made.faces.len(), 6);
    // (What a tool cut from it leaves, to a hundred-millionth.)
    let volume = measure(&made).volume;
    assert!((volume - 266.387_249_44).abs() < 1e-6, "{volume}");
    Ok(())
}

#[test]
fn three_chamfers_close_their_corner_where_they_are() -> anyhow::Result<()> {
    use crate::roll::Rolled;
    // A 4 × 4 × 2 block, the three edges at one corner cut off by half:
    // with corners closed, a flat face through the ends of the three
    // cuts takes all of the corner's cube but a tetrahedron; without,
    // the three cuts end in the point their planes share, and a quarter
    // of the cube is left.
    let solid = block(
        "box",
        Point3::ZERO,
        [Point3::X, Point3::Y, Point3::Z],
        [4.0, 4.0, 2.0],
    )?;
    let d: f64 = 0.5;
    let shape = Shape::Chamfer {
        first: d,
        second: d,
        angle: None,
        until: None,
    };
    let found: Vec<_> = [
        Point3::new(4.0, 4.0, 1.0),
        Point3::new(4.0, 2.0, 2.0),
        Point3::new(2.0, 4.0, 2.0),
    ]
    .into_iter()
    .map(|p| edge_at(&solid, p))
    .map(|e| Rolled::of(&solid, e, &shape).map(|r| (e, r)))
    .collect::<anyhow::Result<_>>()?;
    let edges = d * d / 2.0 * (2.0 * (4.0 - d) + (2.0 - d));
    for (corners, corner, faces) in [
        (true, d * d * d * 5.0 / 6.0, 10),
        (false, d * d * d * 0.75, 9),
    ] {
        let made = crate::local::blended(
            &solid,
            "chamfer",
            &found,
            &shape,
            (corners, true),
            (0.05, 6.0),
        )
        .expect("made where it is");
        let mut topo = workpiece_core::world::topo::Topo::new();
        workpiece_boolean::write(&mut topo, &made, "it")?;
        assert_eq!(topo.validate(), Ok(()));
        assert_eq!(made.faces.len(), faces);
        let volume = measure(&made).volume;
        assert!(
            (volume - (32.0 - edges - corner)).abs() < 1e-9,
            "{corners}: {volume}"
        );
    }
    Ok(())
}

#[test]
fn three_chamfers_of_very_different_sizes_close_their_corner() -> anyhow::Result<()> {
    // (From brep-conformance's chamfers/three-distances-at-a-corner.)
    for (sides, sizes) in [
        // (The largest reaches the third face, between the other two.)
        (
            [9.094711502157457, 9.390958107838326, 11.284726848764965],
            [0.8012914931778322, 1.0931903498282247, 2.556824604748112],
        ),
        // (The three meet in a point hard by the largest's rail.)
        (
            [9.742895294944468, 11.080245948979984, 10.154771467378945],
            [2.1981660791154427, 0.8852050578486604, 1.4277271255644457],
        ),
    ] {
        let solid = block(
            "box",
            Point3::ZERO,
            [Point3::X, Point3::Y, Point3::Z],
            sides,
        )?;
        let mut blends = Vec::new();
        for axis in 0..3 {
            let mut middle = Point3::from_array(sides);
            middle[axis] /= 2.0;
            let d = sizes[axis];
            blends.push((edge_at(&solid, middle), Shape::chamfer(d, d)));
        }
        let made = crate::blend_each(&solid, "chamfer", &blends)?;
        assert_eq!(faults(&made), Vec::<String>::new());
        // What the three planes cut off: by counting.
        let full: f64 = sides.iter().product();
        let volume = measure(&made).volume;
        assert!(volume < full && volume > full * 0.9, "{volume}");
    }
    Ok(())
}
