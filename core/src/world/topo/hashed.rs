//! What a piece of topology is, as a number: the same for the same
//! geometry under the same names, whatever world it is in. By it a step
//! knows that what it read has not changed, and what is worked out of a
//! body (how a plane cuts it) is found again.

use std::hash::{Hash, Hasher};

use super::{BodyId, CoedgeKind, EdgeId, FaceId, Topo, VertexId};

/// What the numbers are made with.
pub type Hashed = std::collections::hash_map::DefaultHasher;

fn floats(h: &mut Hashed, xs: &[f64]) {
    xs.len().hash(h);
    for x in xs {
        x.to_bits().hash(h);
    }
}

/// Adds the vertex `id`: its name and where it is.
pub fn vertex(h: &mut Hashed, topo: &Topo, id: VertexId) {
    if let Some(v) = topo.vertex(id) {
        topo.name_of(id).hash(h);
        floats(h, &v.point.to_array());
        v.tolerance.to_bits().hash(h);
    }
}

/// Adds the edge `id`: its name, its curve and its ends.
pub fn edge(h: &mut Hashed, topo: &Topo, id: EdgeId) {
    let Some(e) = topo.edge(id) else {
        return;
    };
    topo.name_of(id).hash(h);
    floats(h, &[e.t0, e.t1, e.tolerance]);
    if let Some(curve) = topo.curve(e.curve) {
        curve.degree().hash(h);
        floats(h, curve.knots());
        floats(h, curve.weights());
        for p in curve.control_points() {
            floats(h, &p.to_array());
        }
    }
    vertex(h, topo, e.start);
    vertex(h, topo, e.end);
}

/// Adds the face `id`: its name, its surface and its loops.
pub fn face(h: &mut Hashed, topo: &Topo, id: FaceId) {
    let Some(f) = topo.face(id) else {
        return;
    };
    topo.name_of(id).hash(h);
    f.tolerance.to_bits().hash(h);
    if let Some(surface) = topo.surface(f.surface) {
        surface.degrees().hash(h);
        surface.counts().hash(h);
        let (ku, kv) = surface.knots();
        floats(h, ku);
        floats(h, kv);
        floats(h, surface.weights());
        for p in surface.control_points() {
            floats(h, &p.to_array());
        }
    }
    for &l in &f.loops {
        let Some(lp) = topo.loop_(l) else {
            continue;
        };
        lp.coedges.len().hash(h);
        for &c in &lp.coedges {
            let Some(coedge) = topo.coedge(c) else {
                continue;
            };
            match coedge.kind {
                CoedgeKind::Edge {
                    edge: used,
                    orientation,
                } => {
                    format!("{orientation:?}").hash(h);
                    edge(h, topo, used);
                }
                CoedgeKind::Pole { vertex: at, .. } => vertex(h, topo, at),
            }
            if let Some(pcurve) = coedge.pcurve.and_then(|p| topo.pcurve(p)) {
                pcurve.degree().hash(h);
                floats(h, pcurve.knots());
                floats(h, pcurve.weights());
                for p in pcurve.control_points() {
                    floats(h, &p.to_array());
                }
            }
        }
    }
}

/// What a body is, hashed: its kind, and every face of it with its
/// edges and vertices, their names and their geometry.
pub fn body(topo: &Topo, id: BodyId) -> u64 {
    let mut h = Hashed::new();
    topo.name_of(id).hash(&mut h);
    if let Some(b) = topo.body(id) {
        format!("{:?}", b.kind).hash(&mut h);
        (b.free_edges.len(), b.free_vertices.len()).hash(&mut h);
    }
    for f in topo.body_faces(id).unwrap_or_default() {
        face(&mut h, topo, f);
    }
    h.finish()
}
