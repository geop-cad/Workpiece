//! What the mesh readers make of files: for each file named, a line of
//! JSON with its meshes' counts, the box around them, their area and the
//! volume their triangles enclose — to hold against what other programs
//! read of the same files.
//!
//!     cargo run -p workpiece-ops-step --example mesh_info -- a.obj b.ply ...

fn main() {
    for path in std::env::args().skip(1) {
        let name = serde_json::to_string(&path).unwrap_or_default();
        let read = std::fs::read(&path)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| {
                if path.to_ascii_lowercase().ends_with(".3mf") {
                    workpiece_ops_step::read_3mf(&bytes)
                } else {
                    workpiece_ops_step::read_mesh(&bytes, &path)
                }
            });
        match read {
            Err(e) => {
                let why = serde_json::to_string(&format!("{e:#}")).unwrap_or_default();
                println!("{{\"file\":{name},\"error\":{why}}}");
            }
            Ok(meshes) => {
                let (mut points, mut triangles) = (0, 0);
                let (mut area, mut volume) = (0.0, 0.0);
                let (mut low, mut high) = ([f64::MAX; 3], [f64::MIN; 3]);
                for (p, t) in &meshes {
                    points += p.len();
                    triangles += t.len();
                    for [a, b, c] in t {
                        let (a, b, c) = (p[*a], p[*b], p[*c]);
                        area += (b - a).cross(c - a).length() / 2.0;
                        volume += a.dot(b.cross(c)) / 6.0;
                        for q in [a, b, c] {
                            for k in 0..3 {
                                low[k] = low[k].min(q.to_array()[k]);
                                high[k] = high[k].max(q.to_array()[k]);
                            }
                        }
                    }
                }
                println!(
                    "{{\"file\":{name},\"meshes\":{},\"points\":{points},\"triangles\":{triangles},\"area\":{area},\"volume\":{volume},\"low\":{low:?},\"high\":{high:?}}}",
                    meshes.len()
                );
            }
        }
    }
}
