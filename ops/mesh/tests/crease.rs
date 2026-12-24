//! Creased edges of a smooth body: wherever they end, and however sharp,
//! the body stays closed and as smooth as they say.

use workpiece_boolean::Solid;
use workpiece_boolean::model::Walk;
use workpiece_core::math::Point3;
use workpiece_ops_mesh::poly::{Edge, Item, Poly};
use workpiece_ops_mesh::{Primitive, body, ops};

/// How far the curve of each edge is off the faces beside it, at most;
/// and the largest angle between those at an edge that is said to be
/// smooth.
fn fit(solid: &Solid) -> (f64, f64) {
    let mut sides: Vec<Vec<Vec<(Point3, Point3)>>> = vec![Vec::new(); solid.edges.len()];
    let mut off: f64 = 0.0;
    for face in &solid.faces {
        for step in face.loops.iter().flatten() {
            let Walk::Edge { edge, .. } = step.walk else {
                continue;
            };
            let (a, b) = solid.edges[edge].range;
            let along = (0..=8).map(|k| {
                let t = a + (b - a) * f64::from(k) / 8.0;
                let uv = step.pcurve.point_at(t);
                let on = face.surface.point_at(uv.x, uv.y);
                off = off.max(on.distance(solid.edges[edge].curve.point_at(t)));
                let normal = face.surface.normal_at(uv);
                (on, normal)
            });
            let along = along.collect();
            sides[edge].push(along);
        }
    }
    let mut kink: f64 = 0.0;
    for (edge, sides) in solid.edges.iter().zip(&sides) {
        if let (true, [one, other]) = (edge.smooth, &sides[..]) {
            for (a, b) in one.iter().zip(other) {
                kink = kink.max(workpiece_core::math::angle_between(a.1, b.1));
            }
        }
    }
    (off, kink.to_degrees())
}

/// A box with a spike: points where three and where five edges meet.
fn spiked() -> Poly {
    let mut made = Primitive::Box.mesh(4.0, 2, Point3::ZERO);
    let top = (0..made.faces.len()).max_by(|&f, &g| {
        let of = |f: usize| made.center(f).dot(Point3::new(0.1, 0.2, 1.0));
        of(f).total_cmp(&of(g))
    });
    let top = [Item::Face(top.unwrap())];
    made = ops::extrude(&made, &top, 2.5).unwrap().0;
    made
}

fn edges(poly: &Poly) -> Vec<Edge> {
    poly.edges().into_keys().collect()
}

fn made(poly: &Poly) -> body::Piece {
    let mut all = body::bodies(poly, true, 0, "m").unwrap();
    assert_eq!(all.len(), 1);
    all.remove(0)
}

#[test]
fn any_edge_can_be_creased_by_any_weight() {
    let mesh = spiked();
    let plain = made(&mesh);
    let (off, as_it_was) = fit(&plain.solid);
    assert!(off < 1e-12, "{off}");
    let volume = |piece: &body::Piece| workpiece_boolean::measure(&piece.solid).volume;
    let mut most: f64 = 0.0;
    for e in edges(&mesh).into_iter().step_by(2) {
        let mut before = 0.0;
        for weight in [0.3, 0.7, 1.0] {
            let piece = made(&ops::crease_by(&mesh, &[Item::Edge(e.0, e.1)], weight));
            let what = format!("{e:?} by {weight}");
            // Closed, its patches ending in the curves they share, and no
            // rougher than around the points that are not plain anyway.
            assert!(piece.closed, "{what}");
            let (off, kink) = fit(&piece.solid);
            assert!(off < 1e-12, "{what}: {off}");
            assert!(kink < as_it_was + 2.0, "{what}: {kink}° of {as_it_was}°");
            // It shows where it is, and the surface keeps closer to the
            // mesh the more it is creased.
            assert!(!piece.rounded.is_empty(), "{what}");
            let far = (volume(&piece) - volume(&plain)).abs();
            assert!(far > before - 1e-9, "{what}: {far} after {before}");
            before = far;
        }
        most = most.max(before);
    }
    assert!(most > 0.1, "{most}");
    // All of them at once.
    let all: Vec<Item> = edges(&mesh).iter().map(|e| Item::Edge(e.0, e.1)).collect();
    let piece = made(&ops::crease_by(&mesh, &all, 0.7));
    assert!(piece.closed && fit(&piece.solid).0 < 1e-12);
}

#[test]
fn a_crease_is_sharp_where_it_runs_on_and_a_tight_round_where_it_ends() {
    let mesh = Primitive::Box.mesh(4.0, 3, Point3::ZERO);
    let top: Vec<Edge> = edges(&mesh)
        .into_iter()
        .filter(|&(a, b)| mesh.points[a].z > 1.9 && mesh.points[b].z > 1.9)
        .filter(|e| mesh.edges()[e].iter().any(|s| mesh.center(s.face).z < 1.9))
        .collect();
    assert_eq!(top.len(), 12);
    let items = |of: &[Edge]| -> Vec<Item> { of.iter().map(|e| Item::Edge(e.0, e.1)).collect() };
    let sharp = |piece: &body::Piece| piece.solid.edges.iter().filter(|e| !e.smooth).count();
    // All around: an edge of the body.
    let round = made(&ops::crease_by(&mesh, &items(&top), 1.0));
    assert!(sharp(&round) >= 12 && round.rounded.is_empty());
    // One short of that: no edge, a round.
    let open = made(&ops::crease_by(&mesh, &items(&top[1..]), 1.0));
    assert_eq!(sharp(&open), 0);
    assert!(!open.rounded.is_empty());
    // Both make a shell.
    for piece in [&round, &open] {
        let shell = workpiece_shape::thick::shelled(&piece.solid, 0.05, &[]).unwrap();
        workpiece_ops_testing::sound(&shell).unwrap();
    }
}

#[test]
fn creases_are_written_as_edges_and_weights() -> anyhow::Result<()> {
    let mut mesh = Primitive::Box.mesh(2.0, 1, Point3::ZERO);
    let some = edges(&mesh);
    mesh.creases.insert(some[0], 1.0);
    mesh.creases.insert(some[1], 0.25);
    let text = serde_json::to_string(&mesh)?;
    assert_eq!(serde_json::from_str::<Poly>(&text)?, mesh);
    // A sharp one is its two points, as all were before there were
    // weights.
    let (a, b) = some[0];
    assert!(text.contains(&format!("[{a},{b}]")), "{text}");
    Ok(())
}
