//! The solid bodies of a model as mesh files for other programs: the
//! formats that hold triangles. (STEP and IGES, which hold the faces as
//! they are, are written by the step operations; STL and 3MF by
//! [`crate::tessellate`], and handed out here with the rest.)
//!
//! Every format gets the same triangles: the sampled faces of each solid
//! body, wound to face out of it, with corners at one place made one
//! vertex. The numbers are in the part's unit, with z up, as in the
//! model, except where a format says what its numbers are: glTF is in
//! metres with y up, AMF has no centimetre.

use std::collections::HashMap;
use std::fmt::Write;

use workpiece_core::Unit;
use workpiece_core::math::Point3;
use workpiece_core::{Pose, World};

/// The endings of the mesh files [`file`] writes.
pub const ENDINGS: [&str; 12] = [
    ".stl", ".3mf", ".obj", ".ply", ".off", ".glb", ".gltf", ".amf", ".wrl", ".x3d", ".dae",
    ".usda",
];

/// One body's triangles, its corners shared.
struct Mesh {
    name: String,
    points: Vec<[f64; 3]>,
    triangles: Vec<[u32; 3]>,
}

/// The solid bodies of `world`, and of the parts placed in it (each
/// where it is placed, called by its place and its body), each as a
/// mesh.
fn meshes(world: &World) -> Vec<Mesh> {
    let mut all = Vec::new();
    gather(world, &[], "", 0, &mut all);
    all
}

/// Adds the bodies of `world`, placed by `poses` (the innermost first),
/// and of what is placed in it.
fn gather(world: &World, poses: &[Pose], within: &str, depth: usize, all: &mut Vec<Mesh>) {
    for (name, mut found) in crate::tessellate::solids(&world.topo) {
        for p in found.iter_mut().flatten() {
            *p = poses.iter().fold(*p, |p, pose| pose.transform_point(p));
        }
        all.push(welded(format!("{within}{name}"), &found));
    }
    // (A part placed in itself would never end.)
    if depth >= 16 {
        return;
    }
    for (name, instance) in &world.instances {
        let mut poses_within = vec![instance.pose];
        poses_within.extend_from_slice(poses);
        gather(
            &instance.world,
            &poses_within,
            &format!("{within}{name}/"),
            depth + 1,
            all,
        );
    }
}

/// `found` as a mesh: corners at one place made one point. One place is
/// what is nearer than a ten-millionth of the body's size: the faces
/// are sampled each by itself, and where two meet their corners agree
/// to the last digits only.
fn welded(name: String, found: &[[Point3; 3]]) -> Mesh {
    let (mut low, mut high) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in found.iter().flatten().map(|p| p.to_array()) {
        for k in 0..3 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    let size = (0..3).map(|k| high[k] - low[k]).fold(0.0, f64::max);
    let near = (size * 1e-5).max(1e-9);
    let mut index: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut triangles = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for triangle in found {
        let ids = triangle.map(|p| {
            let p = p.to_array();
            let at = p.map(|x| (x / near).floor() as i64);
            // (One that is near may lie in the next cell.)
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let there = [at[0] + dx, at[1] + dy, at[2] + dz];
                        let same = index.get(&there).into_iter().flatten().find(|&&m| {
                            let q = points[m as usize];
                            (0..3).map(|k| (q[k] - p[k]).powi(2)).sum::<f64>() <= near * near
                        });
                        if let Some(&m) = same {
                            return m;
                        }
                    }
                }
            }
            points.push(p);
            index.entry(at).or_default().push((points.len() - 1) as u32);
            (points.len() - 1) as u32
        });
        // (And a triangle once: a face's samples may say one twice.)
        let mut key = ids;
        key.sort_unstable();
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] && seen.insert(key) {
            triangles.push(ids);
        }
    }
    let triangles = stitched(&points, triangles, size);
    Mesh {
        name,
        points,
        triangles,
    }
}

/// `triangles` closed along the edges where two faces meet. Each face
/// is sampled by itself, so along a curved edge the one face's corners
/// are other points of the curve than its neighbour's: both lie on the
/// edge, neither fits the other, and the mesh has a slit there no wider
/// than the samples are off the curve. A triangle with such an open
/// side is cut at the neighbour's corners that lie along it, so that
/// both faces have all the corners of both. (`size`: how large the body
/// is.)
fn stitched(points: &[[f64; 3]], mut triangles: Vec<[u32; 3]>, size: f64) -> Vec<[u32; 3]> {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    triangles = joined(points, triangles, size * 5e-5);
    // (Each pass closes what the one before opened up at a triangle
    // with two open sides; few are ever needed.)
    for _ in 0..6 {
        let mut sides: HashMap<(u32, u32), u32> = HashMap::new();
        for t in &triangles {
            for k in 0..3 {
                *sides.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
            }
        }
        let open = |a: u32, b: u32| sides.get(&(b, a)).copied().unwrap_or(0) == 0;
        // The corners at open sides, by where they are: in cells as
        // wide as the longest open side.
        let mut longest = 0.0_f64;
        let mut loose: Vec<u32> = Vec::new();
        for &(a, b) in sides.keys() {
            if open(a, b) {
                let d = sub(points[b as usize], points[a as usize]);
                longest = longest.max(dot(d, d).sqrt());
                loose.extend([a, b]);
            }
        }
        if loose.is_empty() || longest <= 0.0 {
            break;
        }
        loose.sort_unstable();
        loose.dedup();
        let cell = |p: [f64; 3]| p.map(|x| (x / longest).floor() as i64);
        let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        for &v in &loose {
            cells.entry(cell(points[v as usize])).or_default().push(v);
        }
        let mut cut = false;
        let mut next = Vec::with_capacity(triangles.len());
        for t in &triangles {
            // The first open side with corners along it is cut; the
            // others in a later pass.
            let mut done = false;
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                if !open(a, b) {
                    continue;
                }
                let (pa, pb) = (points[a as usize], points[b as usize]);
                let along = sub(pb, pa);
                let length2 = dot(along, along);
                if length2 <= 0.0 {
                    continue;
                }
                // (Along it: off it by no more than a curve's samples are
                // off the line between their neighbours — a twentieth of
                // the side, and of the body's size a part in two
                // thousand, which is less than anything is thick: the
                // corners along the other side of a thin sheet are not
                // along this one.)
                let reach = (0.0025 * length2).min((size * 5e-4).powi(2));
                let mut on: Vec<(f64, u32)> = Vec::new();
                let (low, high) = (cell(pa), cell(pb));
                for x in low[0].min(high[0]) - 1..=low[0].max(high[0]) + 1 {
                    for y in low[1].min(high[1]) - 1..=low[1].max(high[1]) + 1 {
                        for z in low[2].min(high[2]) - 1..=low[2].max(high[2]) + 1 {
                            for &v in cells.get(&[x, y, z]).into_iter().flatten() {
                                if v == a || v == b || v == c {
                                    continue;
                                }
                                let to = sub(points[v as usize], pa);
                                let s = dot(to, along) / length2;
                                if s <= 1e-9 || s >= 1.0 - 1e-9 {
                                    continue;
                                }
                                let off = sub(to, along.map(|x| x * s));
                                if dot(off, off) <= reach {
                                    on.push((s, v));
                                }
                            }
                        }
                    }
                }
                if on.is_empty() {
                    continue;
                }
                on.sort_by(|x, y| x.0.total_cmp(&y.0));
                let mut from = a;
                for (_, v) in on {
                    next.push([from, v, c]);
                    from = v;
                }
                next.push([from, b, c]);
                done = true;
                cut = true;
                break;
            }
            if !done {
                next.push(*t);
            }
        }
        triangles = next;
        if !cut {
            break;
        }
    }
    triangles
}

/// The solid bodies of `world` (and of the parts placed in it) as the
/// mesh file `path` is by its ending (see [`ENDINGS`]); `None` for an
/// ending that is no mesh file's. A file of no triangles where there is
/// no solid: [`has_solids`] says so before.
pub fn file(world: &World, unit: Unit, path: &str) -> Option<Vec<u8>> {
    let lower = path.trim().to_ascii_lowercase();
    let ending = ENDINGS.iter().find(|e| lower.ends_with(*e))?;
    let meshes = meshes(world);
    Some(match *ending {
        ".stl" => stl(&meshes),
        ".3mf" => three_mf(&meshes, unit),
        ".obj" => obj(&meshes).into_bytes(),
        ".ply" => ply(&meshes),
        ".off" => off(&meshes).into_bytes(),
        ".glb" => gltf(&meshes, unit, true),
        ".gltf" => gltf(&meshes, unit, false),
        ".amf" => amf(&meshes, unit).into_bytes(),
        ".wrl" => vrml(&meshes).into_bytes(),
        ".x3d" => x3d(&meshes).into_bytes(),
        ".dae" => collada(&meshes, unit).into_bytes(),
        _ => usd(&meshes, unit).into_bytes(),
    })
}

/// Whether `world` has a solid body to write, of its own or of a part
/// placed in it.
pub fn has_solids(world: &World) -> bool {
    meshes(world).iter().any(|mesh| !mesh.triangles.is_empty())
}

/// 3MF: each body an object of its own, in the part's unit.
fn three_mf(meshes: &[Mesh], unit: Unit) -> Vec<u8> {
    let unit = match unit {
        Unit::Millimetre => "millimeter",
        Unit::Centimetre => "centimeter",
        Unit::Metre => "meter",
        Unit::Inch => "inch",
    };
    let mut model = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"{unit}\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n <resources>\n",
    );
    for (k, mesh) in meshes.iter().enumerate() {
        let _ = write!(
            model,
            "  <object id=\"{}\" type=\"model\" name=\"{}\">\n   <mesh>\n    <vertices>\n",
            k + 1,
            xml(&mesh.name)
        );
        for p in &mesh.points {
            let _ = writeln!(
                model,
                "     <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>",
                n(p[0]),
                n(p[1]),
                n(p[2])
            );
        }
        model.push_str("    </vertices>\n    <triangles>\n");
        for t in &mesh.triangles {
            let _ = writeln!(
                model,
                "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>",
                t[0], t[1], t[2]
            );
        }
        model.push_str("    </triangles>\n   </mesh>\n  </object>\n");
    }
    model.push_str(" </resources>\n <build>\n");
    for k in 0..meshes.len() {
        let _ = writeln!(model, "  <item objectid=\"{}\"/>", k + 1);
    }
    model.push_str(" </build>\n</model>\n");
    let types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>\n";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>\n";
    crate::tessellate::zip(&[
        ("[Content_Types].xml", types.into()),
        ("_rels/.rels", rels.into()),
        ("3D/3dmodel.model", model.into_bytes()),
    ])
}

/// `triangles` with the corners at open sides that are within `near`
/// of one another made one corner (and the triangles that are nothing
/// after that, or are there twice, left out). Where a face closes on
/// itself — round a cylinder, at its seam — its first and its last
/// samples are one place said twice, a little apart; so are the two
/// ends of one edge as two faces sample it.
fn joined(points: &[[f64; 3]], triangles: Vec<[u32; 3]>, near: f64) -> Vec<[u32; 3]> {
    if near <= 0.0 {
        return triangles;
    }
    let mut sides: HashMap<(u32, u32), u32> = HashMap::new();
    for t in &triangles {
        for k in 0..3 {
            *sides.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
        }
    }
    let mut loose: Vec<u32> = sides
        .keys()
        .filter(|(a, b)| !sides.contains_key(&(*b, *a)))
        .flat_map(|&(a, b)| [a, b])
        .collect();
    loose.sort_unstable();
    loose.dedup();
    if loose.is_empty() {
        return triangles;
    }
    let cell = |p: [f64; 3]| p.map(|x| (x / near).floor() as i64);
    let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    // Which corner each stands for from now on: the first that was
    // found near it.
    let mut stands: HashMap<u32, u32> = HashMap::new();
    for &v in &loose {
        let p = points[v as usize];
        let at = cell(p);
        let mut found = None;
        'cells: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &w in cells
                        .get(&[at[0] + dx, at[1] + dy, at[2] + dz])
                        .into_iter()
                        .flatten()
                    {
                        let q = points[w as usize];
                        if (0..3).map(|k| (q[k] - p[k]).powi(2)).sum::<f64>() <= near * near {
                            found = Some(w);
                            break 'cells;
                        }
                    }
                }
            }
        }
        match found {
            Some(w) => {
                stands.insert(v, w);
            }
            None => cells.entry(at).or_default().push(v),
        }
    }
    if stands.is_empty() {
        return triangles;
    }
    let mut seen = std::collections::HashSet::new();
    triangles
        .into_iter()
        .map(|t| t.map(|k| stands.get(&k).copied().unwrap_or(k)))
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .filter(|t| {
            let mut key = *t;
            key.sort_unstable();
            seen.insert(key)
        })
        .collect()
}

/// A number as files have it: short, and never `-0`.
fn n(x: f64) -> String {
    let said = format!("{x:.6}");
    let said = said.trim_end_matches('0').trim_end_matches('.');
    if said == "-0" {
        "0".to_owned()
    } else {
        said.to_owned()
    }
}

/// A name with what XML reads as its own taken out.
fn xml(name: &str) -> String {
    name.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A name of letters, digits and `_`, as formats that name things by
/// identifiers want it; one of its own by `k` where bodies share one.
fn identifier(name: &str, k: usize) -> String {
    let mut out: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if out.chars().next().is_none_or(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    format!("{out}_{}", k + 1)
}

/// All the meshes' points in one list, and their triangles numbered in
/// it: for the formats that hold one mesh.
fn merged(meshes: &[Mesh]) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let mut points = Vec::new();
    let mut triangles = Vec::new();
    for mesh in meshes {
        let base = points.len() as u32;
        points.extend_from_slice(&mesh.points);
        triangles.extend(mesh.triangles.iter().map(|t| t.map(|k| k + base)));
    }
    (points, triangles)
}

/// STL, binary: the triangles of all bodies, each with the way it
/// faces. (Of the shared points, so that a corner is the same numbers
/// in every triangle that has it: a reader that joins the triangles by
/// their corners finds them closed.)
fn stl(meshes: &[Mesh]) -> Vec<u8> {
    let count: usize = meshes.iter().map(|m| m.triangles.len()).sum();
    let mut out = vec![0_u8; 80];
    out[..13].copy_from_slice(b"workpiece stl");
    out.extend((count as u32).to_le_bytes());
    for mesh in meshes {
        for t in &mesh.triangles {
            let [a, b, c] = t.map(|k| Point3::from_array(mesh.points[k as usize]));
            let normal = (b - a).cross(c - a).normalize_or_zero();
            for p in [normal, a, b, c] {
                for x in p.to_array() {
                    out.extend((x as f32).to_le_bytes());
                }
            }
            out.extend(0_u16.to_le_bytes());
        }
    }
    out
}

/// Wavefront OBJ: each body an object.
fn obj(meshes: &[Mesh]) -> String {
    let mut out = String::from("# Workpiece\n");
    let mut base = 1;
    for mesh in meshes {
        let _ = writeln!(out, "o {}", mesh.name.replace(char::is_whitespace, "_"));
        for p in &mesh.points {
            let _ = writeln!(out, "v {} {} {}", n(p[0]), n(p[1]), n(p[2]));
        }
        for t in &mesh.triangles {
            let _ = writeln!(out, "f {} {} {}", t[0] + base, t[1] + base, t[2] + base);
        }
        base += mesh.points.len() as u32;
    }
    out
}

/// Stanford PLY, binary: one mesh of all bodies.
fn ply(meshes: &[Mesh]) -> Vec<u8> {
    let (points, triangles) = merged(meshes);
    let mut out = format!(
        "ply\nformat binary_little_endian 1.0\ncomment Workpiece\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\nelement face {}\nproperty list uchar int vertex_indices\nend_header\n",
        points.len(),
        triangles.len()
    )
    .into_bytes();
    for p in &points {
        for x in p {
            out.extend((*x as f32).to_le_bytes());
        }
    }
    for t in &triangles {
        out.push(3);
        for k in t {
            out.extend((*k as i32).to_le_bytes());
        }
    }
    out
}

/// Object File Format: one mesh of all bodies.
fn off(meshes: &[Mesh]) -> String {
    let (points, triangles) = merged(meshes);
    let mut out = format!("OFF\n{} {} 0\n", points.len(), triangles.len());
    for p in &points {
        let _ = writeln!(out, "{} {} {}", n(p[0]), n(p[1]), n(p[2]));
    }
    for t in &triangles {
        let _ = writeln!(out, "3 {} {} {}", t[0], t[1], t[2]);
    }
    out
}

/// glTF 2.0, as one binary file (`.glb`) or as text with its numbers
/// within (`.gltf`): each body a mesh of a node of its own, in metres
/// with y up, as the format has it.
fn gltf(meshes: &[Mesh], unit: Unit, binary: bool) -> Vec<u8> {
    let metres = unit.millimetres() / 1000.0;
    let mut buffer: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut gl_meshes, mut nodes) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for mesh in meshes.iter().filter(|m| !m.triangles.is_empty()) {
        // (y up: what was z is y, what was y points away.)
        let points: Vec<[f32; 3]> = mesh
            .points
            .iter()
            // (Plus nothing: no `-0` among the numbers.)
            .map(|p| [p[0] * metres, p[2] * metres, -p[1] * metres].map(|x| x as f32 + 0.0))
            .collect();
        let mut low = [f32::MAX; 3];
        let mut high = [f32::MIN; 3];
        let at = buffer.len();
        for p in &points {
            for k in 0..3 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
                buffer.extend(p[k].to_le_bytes());
            }
        }
        views.push(format!(
            "{{\"buffer\":0,\"byteOffset\":{at},\"byteLength\":{},\"target\":34962}}",
            buffer.len() - at
        ));
        accessors.push(format!(
            "{{\"bufferView\":{},\"componentType\":5126,\"count\":{},\"type\":\"VEC3\",\"min\":[{},{},{}],\"max\":[{},{},{}]}}",
            views.len() - 1,
            points.len(),
            low[0], low[1], low[2], high[0], high[1], high[2]
        ));
        let at = buffer.len();
        for t in &mesh.triangles {
            for k in t {
                buffer.extend(k.to_le_bytes());
            }
        }
        views.push(format!(
            "{{\"buffer\":0,\"byteOffset\":{at},\"byteLength\":{},\"target\":34963}}",
            buffer.len() - at
        ));
        accessors.push(format!(
            "{{\"bufferView\":{},\"componentType\":5125,\"count\":{},\"type\":\"SCALAR\"}}",
            views.len() - 1,
            mesh.triangles.len() * 3
        ));
        let name = mesh.name.replace('\\', "/").replace('"', "'");
        gl_meshes.push(format!(
            "{{\"name\":\"{name}\",\"primitives\":[{{\"attributes\":{{\"POSITION\":{}}},\"indices\":{},\"material\":0}}]}}",
            accessors.len() - 2,
            accessors.len() - 1
        ));
        nodes.push(format!(
            "{{\"name\":\"{name}\",\"mesh\":{}}}",
            gl_meshes.len() - 1
        ));
    }
    let scene: Vec<String> = (0..nodes.len()).map(|k| k.to_string()).collect();
    let uri = if binary {
        String::new()
    } else {
        format!(
            "\"uri\":\"data:application/octet-stream;base64,{}\",",
            base64(&buffer)
        )
    };
    let json = format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"Workpiece\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[{}]}}],\"nodes\":[{}],\"meshes\":[{}],\"materials\":[{{\"name\":\"body\",\"pbrMetallicRoughness\":{{\"baseColorFactor\":[0.72,0.74,0.78,1],\"metallicFactor\":0.2,\"roughnessFactor\":0.6}}}}],\"accessors\":[{}],\"bufferViews\":[{}],\"buffers\":[{{{uri}\"byteLength\":{}}}]}}",
        scene.join(","),
        nodes.join(","),
        gl_meshes.join(","),
        accessors.join(","),
        views.join(","),
        buffer.len()
    );
    if !binary {
        return json.into_bytes();
    }
    // A header, then the text and the numbers, each a chunk padded to
    // whole fours.
    let mut json = json.into_bytes();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    while !buffer.len().is_multiple_of(4) {
        buffer.push(0);
    }
    let mut out = Vec::with_capacity(28 + json.len() + buffer.len());
    out.extend(b"glTF");
    out.extend(2_u32.to_le_bytes());
    out.extend(((28 + json.len() + buffer.len()) as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(json);
    out.extend((buffer.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(buffer);
    out
}

/// `bytes` in base64.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let all = chunk
            .iter()
            .enumerate()
            .fold(0_u32, |all, (k, b)| all | u32::from(*b) << (16 - 8 * k));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(char::from(LETTERS[(all >> (18 - 6 * k) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Additive Manufacturing File Format: each body an object. (It has no
/// centimetre: a part in centimetres is written in millimetres.)
fn amf(meshes: &[Mesh], unit: Unit) -> String {
    let (unit, scale) = match unit {
        Unit::Millimetre => ("millimeter", 1.0),
        Unit::Centimetre => ("millimeter", 10.0),
        Unit::Metre => ("meter", 1.0),
        Unit::Inch => ("inch", 1.0),
    };
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<amf unit=\"{unit}\" version=\"1.1\">\n <metadata type=\"cad\">Workpiece</metadata>\n"
    );
    for (k, mesh) in meshes.iter().enumerate() {
        let _ = write!(
            out,
            " <object id=\"{k}\">\n  <metadata type=\"name\">{}</metadata>\n  <mesh>\n   <vertices>\n",
            xml(&mesh.name)
        );
        for p in &mesh.points {
            let _ = writeln!(
                out,
                "    <vertex><coordinates><x>{}</x><y>{}</y><z>{}</z></coordinates></vertex>",
                n(p[0] * scale),
                n(p[1] * scale),
                n(p[2] * scale)
            );
        }
        out.push_str("   </vertices>\n   <volume>\n");
        for t in &mesh.triangles {
            let _ = writeln!(
                out,
                "    <triangle><v1>{}</v1><v2>{}</v2><v3>{}</v3></triangle>",
                t[0], t[1], t[2]
            );
        }
        out.push_str("   </volume>\n  </mesh>\n </object>\n");
    }
    out.push_str("</amf>\n");
    out
}

/// The points of a mesh as numbers with `between` between the points.
fn points_said(mesh: &Mesh, between: &str) -> String {
    let said: Vec<String> = mesh
        .points
        .iter()
        .map(|p| format!("{} {} {}", n(p[0]), n(p[1]), n(p[2])))
        .collect();
    said.join(between)
}

/// VRML 97: each body a shape.
fn vrml(meshes: &[Mesh]) -> String {
    let mut out = String::from("#VRML V2.0 utf8\n# Workpiece\n");
    for (k, mesh) in meshes.iter().enumerate() {
        let corners: Vec<String> = mesh
            .triangles
            .iter()
            .map(|t| format!("{}, {}, {}, -1", t[0], t[1], t[2]))
            .collect();
        let _ = write!(
            out,
            "DEF {} Shape {{\n appearance Appearance {{ material Material {{ diffuseColor 0.72 0.74 0.78 }} }}\n geometry IndexedFaceSet {{\n  solid TRUE\n  coord Coordinate {{ point [ {} ] }}\n  coordIndex [ {} ]\n }}\n}}\n",
            identifier(&mesh.name, k),
            points_said(mesh, ", "),
            corners.join(", ")
        );
    }
    out
}

/// X3D, as XML: each body a shape.
fn x3d(meshes: &[Mesh]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE X3D PUBLIC \"ISO//Web3D//DTD X3D 3.3//EN\" \"http://www.web3d.org/specifications/x3d-3.3.dtd\">\n<X3D profile=\"Interchange\" version=\"3.3\">\n <head><meta name=\"generator\" content=\"Workpiece\"/></head>\n <Scene>\n",
    );
    for (k, mesh) in meshes.iter().enumerate() {
        let corners: Vec<String> = mesh
            .triangles
            .iter()
            .map(|t| format!("{} {} {} -1", t[0], t[1], t[2]))
            .collect();
        let _ = write!(
            out,
            "  <Shape DEF=\"{}\">\n   <Appearance><Material diffuseColor=\"0.72 0.74 0.78\"/></Appearance>\n   <IndexedFaceSet solid=\"true\" coordIndex=\"{}\">\n    <Coordinate point=\"{}\"/>\n   </IndexedFaceSet>\n  </Shape>\n",
            identifier(&mesh.name, k),
            corners.join(" "),
            points_said(mesh, " ")
        );
    }
    out.push_str(" </Scene>\n</X3D>\n");
    out
}

/// COLLADA 1.4.1: each body a geometry, placed in one scene, z up.
fn collada(meshes: &[Mesh], unit: Unit) -> String {
    let (unit_name, metres) = match unit {
        Unit::Millimetre => ("millimeter", 0.001),
        Unit::Centimetre => ("centimeter", 0.01),
        Unit::Metre => ("meter", 1.0),
        Unit::Inch => ("inch", 0.0254),
    };
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<COLLADA xmlns=\"http://www.collada.org/2005/11/COLLADASchema\" version=\"1.4.1\">\n <asset>\n  <contributor><authoring_tool>Workpiece</authoring_tool></contributor>\n  <unit name=\"{unit_name}\" meter=\"{metres}\"/>\n  <up_axis>Z_UP</up_axis>\n </asset>\n <library_geometries>\n"
    );
    let mut placed = String::new();
    for (k, mesh) in meshes.iter().enumerate() {
        let id = identifier(&mesh.name, k);
        let corners: Vec<String> = mesh
            .triangles
            .iter()
            .map(|t| format!("{} {} {}", t[0], t[1], t[2]))
            .collect();
        let _ = write!(
            out,
            "  <geometry id=\"{id}\" name=\"{name}\">\n   <mesh>\n    <source id=\"{id}-positions\">\n     <float_array id=\"{id}-positions-array\" count=\"{count}\">{points}</float_array>\n     <technique_common>\n      <accessor source=\"#{id}-positions-array\" count=\"{vertices}\" stride=\"3\">\n       <param name=\"X\" type=\"float\"/><param name=\"Y\" type=\"float\"/><param name=\"Z\" type=\"float\"/>\n      </accessor>\n     </technique_common>\n    </source>\n    <vertices id=\"{id}-vertices\"><input semantic=\"POSITION\" source=\"#{id}-positions\"/></vertices>\n    <triangles count=\"{triangles}\">\n     <input semantic=\"VERTEX\" source=\"#{id}-vertices\" offset=\"0\"/>\n     <p>{corners}</p>\n    </triangles>\n   </mesh>\n  </geometry>\n",
            name = xml(&mesh.name),
            count = mesh.points.len() * 3,
            points = points_said(mesh, " "),
            vertices = mesh.points.len(),
            triangles = mesh.triangles.len(),
            corners = corners.join(" ")
        );
        let _ = writeln!(
            placed,
            "   <node id=\"{id}-node\" name=\"{}\"><instance_geometry url=\"#{id}\"/></node>",
            xml(&mesh.name)
        );
    }
    let _ = write!(
        out,
        " </library_geometries>\n <library_visual_scenes>\n  <visual_scene id=\"scene\">\n{placed}  </visual_scene>\n </library_visual_scenes>\n <scene><instance_visual_scene url=\"#scene\"/></scene>\n</COLLADA>\n"
    );
    out
}

/// Universal Scene Description, as text: each body a mesh, z up.
fn usd(meshes: &[Mesh], unit: Unit) -> String {
    let mut out = format!(
        "#usda 1.0\n(\n    defaultPrim = \"Workpiece\"\n    metersPerUnit = {}\n    upAxis = \"Z\"\n)\n\ndef Xform \"Workpiece\"\n{{\n",
        unit.millimetres() / 1000.0
    );
    for (k, mesh) in meshes.iter().enumerate() {
        let counts = vec!["3"; mesh.triangles.len()].join(", ");
        let corners: Vec<String> = mesh
            .triangles
            .iter()
            .map(|t| format!("{}, {}, {}", t[0], t[1], t[2]))
            .collect();
        let points: Vec<String> = mesh
            .points
            .iter()
            .map(|p| format!("({}, {}, {})", n(p[0]), n(p[1]), n(p[2])))
            .collect();
        let _ = write!(
            out,
            "    def Mesh \"{}\"\n    {{\n        int[] faceVertexCounts = [{counts}]\n        int[] faceVertexIndices = [{}]\n        point3f[] points = [{}]\n        uniform token subdivisionScheme = \"none\"\n    }}\n",
            identifier(&mesh.name, k),
            corners.join(", "),
            points.join(", ")
        );
    }
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tetrahedron() -> Vec<Mesh> {
        vec![Mesh {
            name: "a body".into(),
            points: vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [0.0, 10.0, 0.0],
                [0.0, 0.0, 10.0],
            ],
            triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]],
        }]
    }

    #[test]
    fn corners_that_agree_to_the_last_digits_are_one_point() {
        // Two triangles along an edge whose ends are said a hair apart, on
        // either side of where a rounding would part them.
        let a = Point3::new(0.0, 0.0, 0.0);
        let (b, b2) = (
            Point3::new(10.0, 0.0, 0.000_000_5),
            Point3::new(10.0, 0.0, 0.000_000_500_000_1),
        );
        let c = Point3::new(0.0, 10.0, 0.0);
        let d = Point3::new(10.0, 10.0, 0.0);
        let mesh = welded("m".into(), &[[a, b, c], [b2, d, c]]);
        assert_eq!(mesh.points.len(), 4);
        assert_eq!(mesh.triangles, vec![[0, 1, 2], [1, 3, 2]]);
        // And in an STL file the shared corner is the same bytes twice.
        let file = stl(&[mesh]);
        assert_eq!(file.len(), 84 + 2 * 50);
        assert_eq!(file[84 + 24..84 + 36], file[84 + 50 + 12..84 + 50 + 24]);
    }

    #[test]
    fn faces_sampled_apart_are_closed_along_the_edge_they_share() {
        // Two triangles on either side of one edge from (0,0,0) to
        // (2,0,0): the one has it whole, the other in two halves, the
        // point between a little off the line (as on a curve).
        let points = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 0.0005, 0.0],
            [1.0, -1.0, 0.0],
        ];
        let triangles = vec![[0, 1, 2], [0, 4, 3], [3, 4, 1]];
        let closed = stitched(&points, triangles, 2.0);
        assert_eq!(closed.len(), 4);
        assert!(closed.contains(&[0, 3, 2]) && closed.contains(&[3, 1, 2]));
        // The other side of a thin sheet is not along this one: a
        // corner a hundredth off the side stays where it is.
        let mut sheet = points;
        sheet[3] = [1.0, 0.01, 0.0];
        let apart = vec![[0, 1, 2], [0, 4, 3], [3, 4, 1]];
        assert_eq!(stitched(&sheet, apart.clone(), 2.0), apart);
        // What was closed before stays as it was.
        let whole = vec![[0, 1, 2], [1, 0, 4]];
        assert_eq!(stitched(&points, whole.clone(), 2.0), whole);
    }

    #[test]
    fn text_formats_say_every_point_and_triangle() {
        let meshes = tetrahedron();
        let said = obj(&meshes);
        assert_eq!(said.lines().filter(|l| l.starts_with("v ")).count(), 4);
        assert!(said.contains("\nf 1 3 2\n"), "{said}");
        assert!(off(&meshes).starts_with("OFF\n4 4 0\n0 0 0\n"));
        assert_eq!(
            amf(&meshes, Unit::Centimetre).matches("<x>100</x>").count(),
            1
        );
        assert!(vrml(&meshes).contains("coordIndex [ 0, 2, 1, -1,"));
        assert!(x3d(&meshes).contains("coordIndex=\"0 2 1 -1 0 1 3 -1"));
        assert!(collada(&meshes, Unit::Inch).contains("meter=\"0.0254\""));
        assert!(usd(&meshes, Unit::Millimetre).contains("def Mesh \"a_body_1\""));
    }

    #[test]
    fn a_binary_gltf_file_is_as_long_as_it_says() {
        let file = gltf(&tetrahedron(), Unit::Millimetre, true);
        assert_eq!(&file[..4], b"glTF");
        let length = u32::from_le_bytes([file[8], file[9], file[10], file[11]]) as usize;
        assert_eq!(length, file.len());
        assert_eq!(file.len() % 4, 0);
        // In metres, y up: the point 10 mm up the z axis is 0.01 up y.
        let text = String::from_utf8_lossy(&file);
        assert!(text.contains("\"max\":[0.01,0.01,0]"), "{text}");
        assert!(
            String::from_utf8(gltf(&tetrahedron(), Unit::Millimetre, false))
                .is_ok_and(|text| text.contains("base64,"))
        );
    }

    #[test]
    fn a_ply_file_holds_its_counts() {
        let file = ply(&tetrahedron());
        let head = b"end_header\n";
        let at = file
            .windows(head.len())
            .position(|w| w == head)
            .map(|at| at + head.len());
        assert_eq!(at.map(|at| file.len() - at), Some(4 * 12 + 4 * 13));
    }
}
