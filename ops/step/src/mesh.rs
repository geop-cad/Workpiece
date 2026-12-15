//! Mesh files read as solids: an STL file's triangles as the flat faces
//! of the solid they bound.

use std::collections::HashMap;

use anyhow::Context;
use workpiece_boolean::Solid;
use workpiece_core::math::Point3;

/// More triangles than this are not made faces of: a mesh that fine is
/// a picture of a part, not a part to work on.
const MOST: usize = 20_000;

/// The endings of the mesh files that are read as solids.
pub const MESH_ENDINGS: [&str; 8] = [
    ".stl", ".3mf", ".obj", ".ply", ".off", ".amf", ".glb", ".gltf",
];

/// Whether `path` names a mesh file that is read as solids.
pub fn is_mesh(path: &str) -> bool {
    let lower = path.trim().to_ascii_lowercase();
    MESH_ENDINGS.iter().any(|ending| lower.ends_with(ending))
}

/// The solids a mesh file at `path` holds (by what it is called: an STL
/// file's one, the objects of a 3MF, OBJ, AMF or glTF file), their
/// faces called `{id}/…`.
pub fn import_mesh(bytes: &[u8], path: &str, id: &str) -> anyhow::Result<Vec<Solid>> {
    let meshes = if path.trim().to_ascii_lowercase().ends_with(".3mf") {
        read_3mf(bytes)?
    } else {
        read_mesh(bytes, path)?
    };
    solids_of(&meshes, id)
}

/// The solids `meshes` bound, called `{id}` (the first) and
/// `{id}/body2`, …: each mesh a solid — or, where one does not close by
/// itself, all of them one (a file may say one body in pieces: by
/// group, by material, by strip).
fn solids_of(meshes: &[crate::mesh_files::Mesh], id: &str) -> anyhow::Result<Vec<Solid>> {
    let each: anyhow::Result<Vec<Solid>> = meshes
        .iter()
        .enumerate()
        .map(|(k, (points, triangles))| {
            let name = match k {
                0 => id.to_owned(),
                k => format!("{id}/body{}", k + 1),
            };
            faceted_of(&name, points, triangles, true)
                .with_context(|| format!("the mesh {} of {}", k + 1, meshes.len()))
        })
        .collect();
    match each {
        Ok(solids) => Ok(solids),
        Err(apart) if meshes.len() > 1 => {
            let mut points = Vec::new();
            let mut triangles = Vec::new();
            for (p, t) in meshes {
                let base = points.len();
                points.extend_from_slice(p);
                triangles.extend(t.iter().map(|t| t.map(|k| k + base)));
            }
            faceted_of(id, &points, &triangles, true)
                .map(|solid| vec![solid])
                .map_err(|_| apart)
        }
        Err(apart) => Err(apart),
    }
}

/// The meshes a mesh file at `path` holds, as it says them: each its
/// points and its triangles of them, before anything is made of them.
/// (A 3MF file is read by [`read_3mf`].)
pub fn read_mesh(bytes: &[u8], path: &str) -> anyhow::Result<Vec<crate::mesh_files::Mesh>> {
    let lower = path.trim().to_ascii_lowercase();
    Ok(match lower.rsplit('.').next().unwrap_or_default() {
        "obj" => crate::mesh_files::obj(bytes)?,
        "ply" => crate::mesh_files::ply(bytes)?,
        "off" => crate::mesh_files::off(bytes)?,
        "amf" => {
            // (Often a zip file of the one model.)
            let unpacked;
            let text = if bytes.starts_with(b"PK") {
                unpacked = unzipped(bytes, ".amf")?;
                &unpacked[..]
            } else {
                bytes
            };
            crate::mesh_files::amf(&String::from_utf8_lossy(text))?
        }
        "glb" | "gltf" => crate::mesh_files::gltf(bytes, &|uri| {
            // (Beside the file, by its name as an address writes it.)
            let mut name = Vec::new();
            let mut rest = uri.bytes();
            while let Some(b) = rest.next() {
                let coded = (b == b'%')
                    .then(|| {
                        let pair = [rest.next()?, rest.next()?];
                        u8::from_str_radix(std::str::from_utf8(&pair).ok()?, 16).ok()
                    })
                    .flatten();
                name.push(coded.unwrap_or(b));
            }
            let name = String::from_utf8_lossy(&name).into_owned();
            let folder = path
                .trim()
                .rfind(['/', '\\'])
                .map_or("", |at| &path.trim()[..=at]);
            Ok(workpiece_core::files::read(&format!("{folder}{name}"))?)
        })?,
        _ => {
            let found = triangles(bytes)?;
            let points: Vec<Point3> = found.iter().flatten().copied().collect();
            let faces = (0..found.len())
                .map(|k| [3 * k, 3 * k + 1, 3 * k + 2])
                .collect();
            vec![(points, faces)]
        }
    })
}

/// The file called `name` (or, for a name that starts with a dot, the
/// first whose name ends so) in a zip file, unpacked.
fn unzipped(bytes: &[u8], name: &str) -> anyhow::Result<Vec<u8>> {
    let wanted = |called: &str| {
        if name.starts_with('.') {
            called.to_ascii_lowercase().ends_with(name)
        } else {
            called.trim_start_matches('/') == name
        }
    };
    unzipped_all(bytes, &wanted)?
        .into_iter()
        .next()
        .map(|(_, data)| data)
        .with_context(|| format!("there is no {name} in the file"))
}

/// The files of a zip file whose names are `wanted`, each by its name,
/// unpacked.
fn unzipped_all(
    bytes: &[u8],
    wanted: &dyn Fn(&str) -> bool,
) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
    let word = |at: usize, n: usize| -> anyhow::Result<usize> {
        let b = bytes.get(at..at + n).context("the zip file is cut short")?;
        Ok(b.iter().rev().fold(0, |all, &x| all << 8 | usize::from(x)))
    };
    // The directory is told of at the end.
    let end = (0..bytes.len().saturating_sub(21))
        .rev()
        .find(|&at| bytes[at..at + 4] == *b"PK\x05\x06")
        .context("not a zip file")?;
    let (count, mut at) = (word(end + 10, 2)?, word(end + 16, 4)?);
    let mut found = Vec::new();
    for _ in 0..count {
        anyhow::ensure!(
            word(at, 4)? == 0x0201_4b50,
            "the zip file's directory is broken"
        );
        let (method, mut packed) = (word(at + 10, 2)?, word(at + 20, 4)?);
        let lengths = [word(at + 28, 2)?, word(at + 30, 2)?, word(at + 32, 2)?];
        let mut local = word(at + 42, 4)?;
        // (A file written for sizes of more than four bytes says them
        // in what follows the name: in the order of the fields that say
        // "see there", each eight bytes.)
        let unpacked = word(at + 24, 4)?;
        let (mut extra, extra_end) = (at + 46 + lengths[0], at + 46 + lengths[0] + lengths[1]);
        while extra + 4 <= extra_end {
            let (kind, size) = (word(extra, 2)?, word(extra + 2, 2)?);
            if kind == 1 {
                let mut field = extra + 4;
                if unpacked == 0xFFFF_FFFF {
                    field += 8;
                }
                if packed == 0xFFFF_FFFF {
                    packed = word(field, 8)?;
                    field += 8;
                }
                if local == 0xFFFF_FFFF {
                    local = word(field, 8)?;
                }
            }
            extra += 4 + size;
        }
        let called = bytes
            .get(at + 46..at + 46 + lengths[0])
            .context("the zip file is cut short")?;
        let called = String::from_utf8_lossy(called).into_owned();
        if wanted(&called) {
            let from = local + 30 + word(local + 26, 2)? + word(local + 28, 2)?;
            let data = bytes
                .get(from..from + packed)
                .context("the zip file is cut short")?;
            found.push((
                called.clone(),
                match method {
                    0 => data.to_vec(),
                    8 => miniz_oxide::inflate::decompress_to_vec(data)
                        .map_err(|e| anyhow::anyhow!("{called} cannot be unpacked: {e}"))?,
                    other => {
                        anyhow::bail!("{called} is packed in a way ({other}) that is not read")
                    }
                },
            ));
        }
        at += 46 + lengths.iter().sum::<usize>();
    }
    Ok(found)
}

/// The value of attribute `name` of an XML tag's text.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(at) = rest.find(name) {
        let before = rest[..at].chars().next_back();
        let after = rest[at + name.len()..].trim_start();
        if before.is_none_or(char::is_whitespace) && after.starts_with('=') {
            let value = after[1..].trim_start();
            let quote = value.chars().next()?;
            let value = &value[1..];
            return Some(&value[..value.find(quote)?]);
        }
        rest = &rest[at + name.len()..];
    }
    None
}

/// The solids of a 3MF file (see [`read_3mf`]), called `{id}` (the
/// first) and `{id}/body2`, …
pub fn import_3mf(bytes: &[u8], id: &str) -> anyhow::Result<Vec<Solid>> {
    solids_of(&read_3mf(bytes)?, id)
}

/// What a 3MF object is: a mesh, or other objects, each placed (by the
/// model file it is in, its number, and where: twelve numbers, three
/// rows of what the axes become and one of how far it is moved).
#[derive(Default)]
struct Object3mf {
    mesh: crate::mesh_files::Mesh,
    parts: Vec<(String, String, [f64; 12])>,
}

/// The meshes of a 3MF file: what it says to build, each item's object
/// where the item puts it, an object put together of others as all of
/// them; in millimetres, whatever unit the file is in. (A file that
/// says nothing to build: all its objects.)
pub fn read_3mf(bytes: &[u8]) -> anyhow::Result<Vec<crate::mesh_files::Mesh>> {
    let models = unzipped_all(bytes, &|name| name.to_ascii_lowercase().ends_with(".model"))?;
    anyhow::ensure!(!models.is_empty(), "there is no model in the file");
    const STILL: [f64; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
    let placing = |tag: &str| -> anyhow::Result<[f64; 12]> {
        let Some(said) = attribute(tag, "transform") else {
            return Ok(STILL);
        };
        let numbers: Vec<f64> = said
            .split_ascii_whitespace()
            .map(|w| {
                w.parse()
                    .ok()
                    .with_context(|| format!("{w:?} is no number"))
            })
            .collect::<anyhow::Result<_>>()?;
        <[f64; 12]>::try_from(numbers)
            .map_err(|n| anyhow::anyhow!("a transform of {} numbers", n.len()))
    };
    let path_of = |tag: &str, own: &str| {
        // (The production extension: an object in another model file.)
        ["p:path", "path"]
            .iter()
            .find_map(|name| attribute(tag, name))
            .map_or_else(|| own.to_owned(), |p| p.trim_start_matches('/').to_owned())
    };
    let mut objects: std::collections::HashMap<(String, String), Object3mf> =
        std::collections::HashMap::new();
    let mut order: Vec<(String, String)> = Vec::new();
    let mut items: Vec<(String, String, [f64; 12])> = Vec::new();
    let mut scale = 1.0;
    for (name, model) in &models {
        let own = name.trim_start_matches('/').to_owned();
        let text = String::from_utf8_lossy(model);
        let mut open: Option<(String, String)> = None;
        let mut in_mesh = false;
        for tag in text.split('<').skip(1) {
            let tag = tag.split('>').next().unwrap_or_default();
            let kind = tag
                .split(|c: char| c.is_whitespace() || c == '/')
                .find(|k| !k.is_empty())
                .unwrap_or_default();
            let closing = tag.trim_start().starts_with('/');
            let number = |name: &str| -> anyhow::Result<f64> {
                let value =
                    attribute(tag, name).with_context(|| format!("a {kind} without {name}"))?;
                value
                    .trim()
                    .parse()
                    .ok()
                    .with_context(|| format!("{value:?} is no number"))
            };
            match (kind, closing) {
                ("model", false) => {
                    // (The first model's unit is the file's.)
                    if order.is_empty() && items.is_empty() {
                        scale = match attribute(tag, "unit").unwrap_or("millimeter") {
                            "micron" => 0.001,
                            "centimeter" => 10.0,
                            "inch" => 25.4,
                            "foot" => 304.8,
                            "meter" => 1000.0,
                            _ => 1.0,
                        };
                    }
                }
                ("object", false) => {
                    let key = (
                        own.clone(),
                        attribute(tag, "id").unwrap_or_default().to_owned(),
                    );
                    objects.entry(key.clone()).or_default();
                    order.push(key.clone());
                    open = Some(key);
                }
                ("object", true) => open = None,
                ("mesh", _) => in_mesh = !closing,
                // (Only a mesh's own: the slice extension has vertices too.)
                ("vertex", false) if in_mesh => {
                    if let Some(object) = open.as_ref().and_then(|key| objects.get_mut(key)) {
                        object
                            .mesh
                            .0
                            .push(Point3::new(number("x")?, number("y")?, number("z")?));
                    }
                }
                ("triangle", false) if in_mesh => {
                    if let Some(object) = open.as_ref().and_then(|key| objects.get_mut(key)) {
                        let count = object.mesh.0.len();
                        let corner = |name: &str| -> anyhow::Result<usize> {
                            let k = number(name)? as usize;
                            anyhow::ensure!(k < count, "a triangle of a vertex that is not there");
                            Ok(k)
                        };
                        object
                            .mesh
                            .1
                            .push([corner("v1")?, corner("v2")?, corner("v3")?]);
                    }
                }
                ("component", false) => {
                    if let Some(object) = open.as_ref().and_then(|key| objects.get_mut(key)) {
                        object.parts.push((
                            path_of(tag, &own),
                            attribute(tag, "objectid").unwrap_or_default().to_owned(),
                            placing(tag)?,
                        ));
                    }
                }
                ("item", false) => items.push((
                    path_of(tag, &own),
                    attribute(tag, "objectid").unwrap_or_default().to_owned(),
                    placing(tag)?,
                )),
                _ => {}
            }
        }
    }
    if items.is_empty() {
        items = order
            .iter()
            .filter(|key| objects.get(*key).is_some_and(|o| !o.mesh.1.is_empty()))
            .map(|(path, id)| (path.clone(), id.clone(), STILL))
            .collect();
    }
    // `a` placed, then `b`: a point goes through both.
    let then = |a: &[f64; 12], b: &[f64; 12]| -> [f64; 12] {
        let mut out = [0.0; 12];
        for row in 0..4 {
            for column in 0..3 {
                out[row * 3 + column] = (0..3)
                    .map(|k| a[row * 3 + k] * b[k * 3 + column])
                    .sum::<f64>()
                    + if row == 3 { b[9 + column] } else { 0.0 };
            }
        }
        out
    };
    let mut meshes = Vec::new();
    for (path, id, placed) in items {
        let mut mesh: crate::mesh_files::Mesh = Default::default();
        let mut todo = vec![(path, id, placed, 0_usize)];
        while let Some((path, id, placed, depth)) = todo.pop() {
            anyhow::ensure!(
                depth < 32,
                "the file's objects are put together in a circle"
            );
            let Some(object) = objects.get(&(path, id)) else {
                continue;
            };
            let base = mesh.0.len();
            let m = placed;
            mesh.0.extend(object.mesh.0.iter().map(|p| {
                let at = |c: usize| p.x * m[c] + p.y * m[3 + c] + p.z * m[6 + c] + m[9 + c];
                Point3::new(at(0), at(1), at(2)) * scale
            }));
            // (A placing that mirrors turns the triangles inside out.)
            let mirrored = m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
                + m[2] * (m[3] * m[7] - m[4] * m[6])
                < 0.0;
            mesh.1.extend(object.mesh.1.iter().map(|t| {
                let t = t.map(|k| k + base);
                if mirrored { [t[0], t[2], t[1]] } else { t }
            }));
            for (path, id, within) in &object.parts {
                todo.push((path.clone(), id.clone(), then(within, &placed), depth + 1));
            }
        }
        if !mesh.1.is_empty() {
            meshes.push(mesh);
        }
    }
    anyhow::ensure!(!meshes.is_empty(), "the file has no mesh");
    Ok(meshes)
}

/// The solid `triangles` of `points` bound, with points at one place
/// made one. A mesh that does not close is mended first if `mend`, and
/// refused otherwise.
fn faceted_of(
    id: &str,
    points: &[Point3],
    triangles: &[[usize; 3]],
    mend: bool,
) -> anyhow::Result<Solid> {
    anyhow::ensure!(
        triangles.len() <= MOST,
        "the mesh has {} triangles: more than the {MOST} that are made faces of",
        triangles.len()
    );
    // Points at one place are one: to a millionth of the mesh's size,
    // which is what is left of a place in a file of single-precision
    // numbers (an STL file, a glTF file) after a face or two.
    let (mut low, mut high) = (Point3::splat(f64::MAX), Point3::splat(f64::MIN));
    for &k in triangles.iter().flatten() {
        low = low.min(points[k]);
        high = high.max(points[k]);
    }
    let near = ((high - low).max_element() * 1e-6).max(1e-12);
    let cell = |p: Point3| p.to_array().map(|x| (x / near).floor() as i64);
    let mut index: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut merged: Vec<Point3> = Vec::new();
    let mut faces = Vec::new();
    for triangle in triangles {
        let ids = triangle.map(|k| {
            let p = points[k];
            let at = cell(p);
            // (One that is near may lie in the next cell.)
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let there = [at[0] + dx, at[1] + dy, at[2] + dz];
                        let found = index
                            .get(&there)
                            .into_iter()
                            .flatten()
                            .find(|&&m| (merged[m] - p).length() <= near);
                        if let Some(&m) = found {
                            return m;
                        }
                    }
                }
            }
            merged.push(p);
            index.entry(at).or_default().push(merged.len() - 1);
            merged.len() - 1
        });
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
            faces.push(ids);
        }
    }
    // As it is, if it closes; else mended first.
    match workpiece_boolean::faceted(id, &merged, &faces) {
        Ok(solid) => Ok(solid),
        Err(open) if !mend => Err(open.into()),
        Err(_) => Ok(workpiece_boolean::faceted(
            id,
            &merged,
            &mended(&merged, &faces),
        )?),
    }
}

/// The solid the triangles of the tessellated solid or shell `#root` of
/// a STEP file bound (AP242: `TESSELLATED_SOLID`, `TESSELLATED_SHELL`,
/// of triangulated faces over lists of points): flat faces, those in one
/// plane made one. A solid's mesh is mended if it does not close; a
/// shell's has to close as it is, or it is a surface and no solid.
pub(crate) fn tessellated(r: &crate::geometry::Reader<'_>, root: u32) -> anyhow::Result<Solid> {
    use crate::part21::Value;
    use anyhow::Context;
    let instance = r.file.get(root).context("no such instance")?;
    let items = instance.own().list(1).context("no faces")?;
    let mut points: Vec<Point3> = Vec::new();
    let mut triangles: Vec<[usize; 3]> = Vec::new();
    // Where each list of points starts among all of them.
    let mut lists: HashMap<u32, (usize, usize)> = HashMap::new();
    for item in items.values().filter_map(|v| v.reference()) {
        let face = r.file.get(item).context("no such face")?;
        // After the points, their count and the normals: the link to
        // the exact face (of a face, not of a set of triangles), the
        // points' numbers, and the triangles — or strips and fans.
        let (linked, complex) = match face.name() {
            "TRIANGULATED_FACE" => (1, false),
            "COMPLEX_TRIANGULATED_FACE" => (1, true),
            "TRIANGULATED_SURFACE_SET" => (0, false),
            "COMPLEX_TRIANGULATED_SURFACE_SET" => (0, true),
            other => anyhow::bail!("tessellated solid #{root} has a {other}: that is not read"),
        };
        let args = face.own();
        let list = args.reference(1).context("a face has no points")?;
        let (base, count) = match lists.get(&list) {
            Some(known) => *known,
            None => {
                let coordinates = r.file.get(list).context("no such list of points")?;
                let rows = coordinates.own().list(2).context("a list has no points")?;
                let base = points.len();
                for row in rows.values() {
                    let Value::List(row) = row else {
                        anyhow::bail!("a point of list #{list} is no list of numbers");
                    };
                    let at = |k: usize| row.real(k).context("a point has no three numbers");
                    points.push(Point3::new(at(0)?, at(1)?, at(2)?) * r.length);
                }
                lists.insert(list, (base, points.len() - base));
                (base, points.len() - base)
            }
        };
        // A corner is a number among the face's own points, if it has
        // such a list, and that a number of the list of points: from 1.
        let own: Vec<usize> = args
            .list(4 + linked)
            .map(|l| {
                l.values()
                    .filter_map(|v| v.real())
                    .map(|x| x as usize)
                    .collect()
            })
            .unwrap_or_default();
        let corner = |v: Value<'_>| -> anyhow::Result<usize> {
            let k = v.real().context("a corner is no number")? as usize;
            let k = if own.is_empty() {
                k
            } else {
                *own.get(k.wrapping_sub(1))
                    .context("a corner is not among its face's points")?
            };
            anyhow::ensure!(k >= 1 && k <= count, "a corner is not among the points");
            Ok(base + k - 1)
        };
        let rows = |index: usize| -> anyhow::Result<Vec<Vec<usize>>> {
            let Some(rows) = args.list(index) else {
                return Ok(Vec::new());
            };
            rows.values()
                .map(|row| match row {
                    Value::List(row) => row.values().map(&corner).collect(),
                    _ => anyhow::bail!("a triangle is no list of corners"),
                })
                .collect()
        };
        if !complex {
            for row in rows(5 + linked)? {
                let [a, b, c] = row[..] else {
                    anyhow::bail!("a triangle of {} corners", row.len());
                };
                triangles.push([a, b, c]);
            }
            continue;
        }
        // A strip: each corner after the second with the two before
        // it, turned the same way every time. A fan: with the first
        // and the one before.
        for strip in rows(5 + linked)? {
            for k in 2..strip.len() {
                let (a, b) = if k % 2 == 0 {
                    (strip[k - 2], strip[k - 1])
                } else {
                    (strip[k - 1], strip[k - 2])
                };
                triangles.push([a, b, strip[k]]);
            }
        }
        for fan in rows(6 + linked)? {
            for k in 2..fan.len() {
                triangles.push([fan[0], fan[k - 1], fan[k]]);
            }
        }
    }
    anyhow::ensure!(
        !triangles.is_empty(),
        "tessellated solid #{root} has no triangles"
    );
    let solid = faceted_of(
        "solid",
        &points,
        &triangles,
        instance.name() == "TESSELLATED_SOLID",
    )?;
    Ok(solid)
}

/// `triangles` mended as far as that is plain: those there twice once,
/// all turned to face one way across the edges they share, the holes
/// left open closed by triangles from one of their corners, and all of
/// it turned to face out of what it encloses.
pub fn mended(points: &[Point3], triangles: &[[usize; 3]]) -> Vec<[usize; 3]> {
    let mut faces: Vec<[usize; 3]> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for t in triangles {
        let mut key = *t;
        key.sort_unstable();
        if seen.insert(key) {
            faces.push(*t);
        }
    }
    let sides = |t: &[usize; 3]| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    // Across each edge two triangles share, they walk it opposite ways:
    // from each triangle on to its neighbours, turning those that do
    // not.
    let mut beside: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (k, t) in faces.iter().enumerate() {
        for (a, b) in sides(t) {
            beside.entry((a.min(b), a.max(b))).or_default().push(k);
        }
    }
    let mut settled = vec![false; faces.len()];
    for start in 0..faces.len() {
        if settled[start] {
            continue;
        }
        settled[start] = true;
        let mut todo = vec![start];
        while let Some(k) = todo.pop() {
            for (a, b) in sides(&faces[k].clone()) {
                let Some(&[one, other]) = beside.get(&(a.min(b), a.max(b))).map(|v| &v[..]) else {
                    continue;
                };
                let next = if one == k { other } else { one };
                if settled[next] {
                    continue;
                }
                if sides(&faces[next]).contains(&(a, b)) {
                    faces[next].swap(1, 2);
                }
                settled[next] = true;
                todo.push(next);
            }
        }
    }
    // The edges of one triangle only are around holes: each hole is
    // walked the other way around, and closed from its first corner.
    let mut onward: HashMap<usize, usize> = HashMap::new();
    for t in &faces {
        for (a, b) in sides(t) {
            if beside
                .get(&(a.min(b), a.max(b)))
                .is_some_and(|v| v.len() == 1)
            {
                onward.insert(b, a);
            }
        }
    }
    while let Some(&first) = onward.keys().next() {
        let mut around = vec![first];
        let mut at = first;
        while let Some(next) = onward.remove(&at) {
            if next == first {
                break;
            }
            around.push(next);
            at = next;
        }
        for k in 1..around.len().saturating_sub(1) {
            faces.push([around[0], around[k], around[k + 1]]);
        }
    }
    // Facing out: what they enclose has more than nothing in it.
    let inside: f64 = faces
        .iter()
        .map(|t| points[t[0]].dot(points[t[1]].cross(points[t[2]])))
        .sum();
    if inside < 0.0 {
        for t in &mut faces {
            t.swap(1, 2);
        }
    }
    faces
}

/// The corners of the triangles of an STL file, binary or text.
fn triangles(bytes: &[u8]) -> anyhow::Result<Vec<[Point3; 3]>> {
    let count = bytes
        .get(80..84)
        .map(|n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize);
    // A binary file is as long as its count says.
    if let Some(count) = count.filter(|n| bytes.len() == 84 + n * 50) {
        let number = |at: usize| {
            let b = &bytes[at..at + 4];
            f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        return Ok((0..count)
            .map(|k| {
                let at = 84 + k * 50 + 12;
                std::array::from_fn(|c| {
                    let at = at + c * 12;
                    Point3::new(number(at), number(at + 4), number(at + 8))
                })
            })
            .collect());
    }
    let text = std::str::from_utf8(bytes)
        .ok()
        .context("neither a binary nor a text STL file")?;
    let mut corners = Vec::new();
    let mut words = text.split_ascii_whitespace();
    while let Some(word) = words.next() {
        if word.eq_ignore_ascii_case("vertex") {
            let mut number = || -> anyhow::Result<f64> {
                let word = words.next().context("the file ends in a vertex")?;
                word.parse()
                    .ok()
                    .with_context(|| format!("{word:?} is no number"))
            };
            corners.push(Point3::new(number()?, number()?, number()?));
        }
    }
    anyhow::ensure!(
        !corners.is_empty() && corners.len() % 3 == 0,
        "neither a binary nor a text STL file"
    );
    Ok(corners.as_chunks::<3>().0.to_vec())
}

/// The solid an STL file's triangles bound, its faces called `{id}/f0`,
/// `{id}/f1`, …: flat, those in one plane made one.
pub fn import_stl(bytes: &[u8], id: &str) -> anyhow::Result<Solid> {
    let found = triangles(bytes)?;
    let points: Vec<Point3> = found.iter().flatten().copied().collect();
    let faces: Vec<[usize; 3]> = (0..found.len())
        .map(|k| [3 * k, 3 * k + 1, 3 * k + 2])
        .collect();
    faceted_of(id, &points, &faces, true)
}
