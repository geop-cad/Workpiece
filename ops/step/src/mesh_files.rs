//! The mesh files of other programs read as points and triangles:
//! Wavefront OBJ, Stanford PLY, OFF, AMF and glTF. Each gives the meshes
//! it holds, one for each solid; [`crate::mesh`] makes the solids.
//!
//! The numbers are taken as they stand, as an STL file's are, except
//! glTF's, which says what its are: metres with y up, read as millimetres
//! with z up.

use anyhow::Context;
use workpiece_core::math::Point3;

/// A mesh: its points and its triangles of them.
pub type Mesh = (Vec<Point3>, Vec<[usize; 3]>);

/// A mesh of only the points its triangles use.
fn compact(points: &[Point3], triangles: &[[usize; 3]]) -> Mesh {
    let mut new = vec![usize::MAX; points.len()];
    let mut kept = Vec::new();
    let triangles = triangles
        .iter()
        .map(|t| {
            t.map(|k| {
                if new[k] == usize::MAX {
                    new[k] = kept.len();
                    kept.push(points[k]);
                }
                new[k]
            })
        })
        .collect();
    (kept, triangles)
}

/// A face of `corners` as triangles from its first corner.
fn fan(corners: &[usize], triangles: &mut Vec<[usize; 3]>) {
    for k in 2..corners.len() {
        triangles.push([corners[0], corners[k - 1], corners[k]]);
    }
}

fn number(word: &str) -> anyhow::Result<f64> {
    word.parse()
        .ok()
        .with_context(|| format!("{word:?} is no number"))
}

/// A Wavefront OBJ file: each object (`o`) that has faces a mesh.
pub fn obj(bytes: &[u8]) -> anyhow::Result<Vec<Mesh>> {
    let text = String::from_utf8_lossy(bytes);
    let mut points: Vec<Point3> = Vec::new();
    let mut groups: Vec<Vec<[usize; 3]>> = vec![Vec::new()];
    for line in text.lines() {
        let mut words = line.split_ascii_whitespace();
        match words.next() {
            Some("v") => {
                let mut next = || {
                    number(
                        words
                            .next()
                            .context("a vertex of fewer than three numbers")?,
                    )
                };
                points.push(Point3::new(next()?, next()?, next()?));
            }
            Some("f") => {
                let corners = words
                    .map(|word| {
                        // (`7`, `7/2`, `7//3` or `7/2/3`: the point comes first; a
                        // negative number counts back from the last point.)
                        let said = word.split('/').next().unwrap_or_default();
                        let k: i64 = said
                            .parse()
                            .ok()
                            .with_context(|| format!("a face's corner {word:?} is no number"))?;
                        let at = if k < 0 {
                            points.len() as i64 + k
                        } else {
                            k - 1
                        };
                        anyhow::ensure!(
                            at >= 0 && (at as usize) < points.len(),
                            "a face of a vertex that is not there ({word})"
                        );
                        Ok(at as usize)
                    })
                    .collect::<anyhow::Result<Vec<usize>>>()?;
                if let Some(group) = groups.last_mut() {
                    fan(&corners, group);
                }
            }
            Some("o") => groups.push(Vec::new()),
            _ => {}
        }
    }
    let meshes: Vec<Mesh> = groups
        .iter()
        .filter(|g| !g.is_empty())
        .map(|g| compact(&points, g))
        .collect();
    anyhow::ensure!(!meshes.is_empty(), "the OBJ file has no faces");
    Ok(meshes)
}

/// An OFF file: one mesh.
pub fn off(bytes: &[u8]) -> anyhow::Result<Vec<Mesh>> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text
        .lines()
        .map(|l| l.split('#').next().unwrap_or_default().trim())
        .filter(|l| !l.is_empty());
    let mut head = lines.next().context("the OFF file is empty")?;
    if let Some(rest) = head.strip_prefix("OFF") {
        head = rest.trim();
        if head.is_empty() {
            head = lines
                .next()
                .context("the OFF file ends after its first line")?;
        }
    } else {
        anyhow::ensure!(
            head.chars().next().is_some_and(|c| c.is_ascii_digit()),
            "an OFF file with more than points to a vertex ({head}) is not read"
        );
    }
    let counts: Vec<usize> = head
        .split_ascii_whitespace()
        .map(|w| w.parse().ok().with_context(|| format!("{w:?} is no count")))
        .collect::<anyhow::Result<_>>()?;
    anyhow::ensure!(
        counts.len() >= 2,
        "an OFF file says how many points and faces it has"
    );
    let mut points = Vec::with_capacity(counts[0]);
    for _ in 0..counts[0] {
        let line = lines.next().context("the OFF file ends among its points")?;
        let mut words = line.split_ascii_whitespace();
        let mut next = || {
            number(
                words
                    .next()
                    .context("a point of fewer than three numbers")?,
            )
        };
        points.push(Point3::new(next()?, next()?, next()?));
    }
    let mut triangles = Vec::new();
    for _ in 0..counts[1] {
        let line = lines.next().context("the OFF file ends among its faces")?;
        let mut words = line.split_ascii_whitespace();
        let count: usize = words
            .next()
            .and_then(|w| w.parse().ok())
            .context("a face does not say how many corners it has")?;
        let corners = words
            .take(count)
            .map(|w| {
                let k: usize = w
                    .parse()
                    .ok()
                    .with_context(|| format!("{w:?} is no corner"))?;
                anyhow::ensure!(k < points.len(), "a face of a point that is not there");
                Ok(k)
            })
            .collect::<anyhow::Result<Vec<usize>>>()?;
        anyhow::ensure!(
            corners.len() == count,
            "a face of fewer corners than it says"
        );
        fan(&corners, &mut triangles);
    }
    Ok(vec![(points, triangles)])
}

/// A property of a PLY element: its name, a list's count type (if it is
/// a list), and its numbers' type.
type Property = (String, Option<String>, String);

/// A Stanford PLY file, text or binary: one mesh.
pub fn ply(bytes: &[u8]) -> anyhow::Result<Vec<Mesh>> {
    let end = b"end_header";
    let at = bytes
        .windows(end.len())
        .position(|w| w == end)
        .context("not a PLY file: its head does not end")?;
    let head = String::from_utf8_lossy(&bytes[..at]);
    anyhow::ensure!(head.trim_start().starts_with("ply"), "not a PLY file");
    let body_at = bytes[at..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(bytes.len(), |n| at + n + 1);
    let body = &bytes[body_at..];
    // What the head says: how the numbers are written, and the elements
    // with their properties (a list's count and item type, or one type).
    let mut format = "";
    let mut elements: Vec<(String, usize, Vec<Property>)> = Vec::new();
    for line in head.lines() {
        let words: Vec<&str> = line.split_ascii_whitespace().collect();
        match words[..] {
            ["format", how, ..] => format = how,
            ["element", name, count] => elements.push((
                name.to_owned(),
                count
                    .parse()
                    .ok()
                    .with_context(|| format!("{count:?} is no count"))?,
                Vec::new(),
            )),
            ["property", "list", count, item, name] => {
                if let Some(element) = elements.last_mut() {
                    element
                        .2
                        .push((name.to_owned(), Some(count.to_owned()), item.to_owned()));
                }
            }
            ["property", kind, name] => {
                if let Some(element) = elements.last_mut() {
                    element.2.push((name.to_owned(), None, kind.to_owned()));
                }
            }
            _ => {}
        }
    }
    // One number of a type, from the text's words or the bytes.
    let text = format == "ascii";
    let big = format == "binary_big_endian";
    anyhow::ensure!(
        text || big || format == "binary_little_endian",
        "a PLY file written as {format:?} is not read"
    );
    let said = String::from_utf8_lossy(if text { body } else { &[] });
    let mut words = said.split_ascii_whitespace();
    let mut at = 0;
    let mut read = |kind: &str| -> anyhow::Result<f64> {
        if text {
            return number(
                words
                    .next()
                    .context("the PLY file ends among its numbers")?,
            );
        }
        let size = match kind {
            "char" | "int8" | "uchar" | "uint8" => 1,
            "short" | "int16" | "ushort" | "uint16" => 2,
            "int" | "int32" | "uint" | "uint32" | "float" | "float32" => 4,
            "double" | "float64" => 8,
            other => anyhow::bail!("a PLY number of type {other:?} is not read"),
        };
        let mut b = [0_u8; 8];
        let found = body
            .get(at..at + size)
            .context("the PLY file ends among its numbers")?;
        at += size;
        // (Laid so that the lowest byte comes first.)
        for (k, byte) in found.iter().enumerate() {
            b[if big { size - 1 - k } else { k }] = *byte;
        }
        Ok(match kind {
            "char" | "int8" => f64::from(b[0] as i8),
            "uchar" | "uint8" => f64::from(b[0]),
            "short" | "int16" => f64::from(i16::from_le_bytes([b[0], b[1]])),
            "ushort" | "uint16" => f64::from(u16::from_le_bytes([b[0], b[1]])),
            "int" | "int32" => f64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            "uint" | "uint32" => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            "float" | "float32" => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            _ => f64::from_le_bytes(b),
        })
    };
    let mut points = Vec::new();
    let mut triangles = Vec::new();
    for (element, count, properties) in &elements {
        for _ in 0..*count {
            let mut place = [0.0; 3];
            for (name, list, kind) in properties {
                match list {
                    None => {
                        let value = read(kind)?;
                        if let Some(k) = ["x", "y", "z"].iter().position(|axis| axis == name) {
                            place[k] = value;
                        }
                    }
                    Some(count_kind) => {
                        let n = read(count_kind)? as usize;
                        let mut corners = Vec::with_capacity(n);
                        for _ in 0..n {
                            corners.push(read(kind)? as usize);
                        }
                        if element == "face" && name.starts_with("vertex_ind") {
                            fan(&corners, &mut triangles);
                        }
                    }
                }
            }
            if element == "vertex" {
                points.push(Point3::new(place[0], place[1], place[2]));
            }
        }
    }
    anyhow::ensure!(
        !triangles.is_empty(),
        "the PLY file has no faces (a cloud of points is no solid)"
    );
    anyhow::ensure!(
        triangles.iter().flatten().all(|&k| k < points.len()),
        "a face of a vertex that is not there"
    );
    Ok(vec![(points, triangles)])
}

/// An AMF file's model (the XML, unpacked where the file is a zip
/// file): each object a mesh.
pub fn amf(text: &str) -> anyhow::Result<Vec<Mesh>> {
    let mut meshes = Vec::new();
    let mut points: Vec<Point3> = Vec::new();
    let mut triangles: Vec<[usize; 3]> = Vec::new();
    let mut place = [0.0; 3];
    let mut corner = [0_usize; 3];
    for piece in text.split('<').skip(1) {
        let (tag, value) = piece.split_once('>').unwrap_or((piece, ""));
        let kind = tag.split_ascii_whitespace().next().unwrap_or_default();
        let value = value.trim();
        match kind {
            "x" => place[0] = number(value)?,
            "y" => place[1] = number(value)?,
            "z" => place[2] = number(value)?,
            "v1" | "v2" | "v3" => {
                let k = usize::from(kind.as_bytes()[1] - b'1');
                corner[k] = value
                    .parse()
                    .ok()
                    .with_context(|| format!("{value:?} is no corner"))?;
            }
            "/vertex" => points.push(Point3::new(place[0], place[1], place[2])),
            "/triangle" => {
                anyhow::ensure!(
                    corner.iter().all(|&k| k < points.len()),
                    "a triangle of a vertex that is not there"
                );
                triangles.push(corner);
            }
            "/object" => {
                if !triangles.is_empty() {
                    meshes.push((std::mem::take(&mut points), std::mem::take(&mut triangles)));
                }
                points.clear();
                triangles.clear();
            }
            _ => {}
        }
    }
    anyhow::ensure!(
        !meshes.is_empty(),
        "the AMF file has no object with triangles"
    );
    Ok(meshes)
}

/// The bytes base64 text stands for.
fn unbase64(text: &str) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut bits) = (0_u32, 0);
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            other => anyhow::bail!("{:?} is no base64", char::from(other)),
        };
        held = held << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    Ok(out)
}

/// A 4×4 matrix by another, both row by row.
fn times(a: &[[f64; 4]; 4], b: &[[f64; 4]; 4]) -> [[f64; 4]; 4] {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

/// A glTF file, as text (`.gltf`, its numbers within) or binary
/// (`.glb`): the meshes of its scene, each where its node puts it, in
/// millimetres with z up.
pub fn gltf(bytes: &[u8]) -> anyhow::Result<Vec<Mesh>> {
    use serde_json::Value;
    let word = |at: usize| -> anyhow::Result<usize> {
        let b = bytes
            .get(at..at + 4)
            .context("the glTF file is cut short")?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    // A binary file: a head, then chunks (the text, the numbers).
    let (json, own): (Value, Option<&[u8]>) = if bytes.starts_with(b"glTF") {
        let mut at = 12;
        let (mut json, mut own) = (None, None);
        while at + 8 <= bytes.len() {
            let length = word(at)?;
            let chunk = bytes
                .get(at + 8..at + 8 + length)
                .context("the glTF file is cut short")?;
            match &bytes[at + 4..at + 8] {
                b"JSON" => {
                    json = Some(serde_json::from_slice(chunk).context("its text does not read")?)
                }
                b"BIN\0" => own = Some(chunk),
                _ => {}
            }
            at += 8 + length;
        }
        (json.context("the glTF file has no text")?, own)
    } else {
        (
            serde_json::from_slice(bytes).context("not a glTF file")?,
            None,
        )
    };
    if let Some(needs) = json["extensionsRequired"]
        .as_array()
        .filter(|n| !n.is_empty())
    {
        let names: Vec<&str> = needs.iter().filter_map(Value::as_str).collect();
        anyhow::bail!(
            "the glTF file is packed in a way that is not read ({}): export it without",
            names.join(", ")
        );
    }
    let mut buffers: Vec<std::borrow::Cow<'_, [u8]>> = Vec::new();
    for (k, buffer) in json["buffers"].as_array().into_iter().flatten().enumerate() {
        buffers.push(match (buffer["uri"].as_str(), own) {
            (None, Some(own)) if k == 0 => own.into(),
            (Some(uri), _) if uri.starts_with("data:") => {
                let data = uri
                    .split_once("base64,")
                    .context("numbers that are not base64")?
                    .1;
                unbase64(data)?.into()
            }
            (Some(uri), _) => anyhow::bail!(
                "the glTF file's numbers are in another file ({uri}): export it as one .glb file"
            ),
            _ => anyhow::bail!("the glTF file's numbers are missing"),
        });
    }
    // The numbers an accessor tells of, each a row of `width`.
    let rows = |index: &Value, width: usize| -> anyhow::Result<Vec<Vec<f64>>> {
        let accessor = &json["accessors"][index.as_u64().context("no accessor")? as usize];
        anyhow::ensure!(accessor["sparse"].is_null(), "sparse numbers are not read");
        let view = &json["bufferViews"][accessor["bufferView"]
            .as_u64()
            .context("an accessor without numbers")?
            as usize];
        let buffer = buffers
            .get(view["buffer"].as_u64().unwrap_or(0) as usize)
            .context("a buffer that is not there")?;
        let kind = accessor["componentType"].as_u64().unwrap_or(0);
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            other => anyhow::bail!("numbers of type {other} are not read"),
        };
        let count = accessor["count"].as_u64().unwrap_or(0) as usize;
        let from = (view["byteOffset"].as_u64().unwrap_or(0)
            + accessor["byteOffset"].as_u64().unwrap_or(0)) as usize;
        let stride = view["byteStride"]
            .as_u64()
            .map_or(size * width, |s| s as usize);
        let mut out = Vec::with_capacity(count);
        for row in 0..count {
            let mut values = Vec::with_capacity(width);
            for column in 0..width {
                let at = from + row * stride + column * size;
                let b = buffer
                    .get(at..at + size)
                    .context("the glTF file's numbers are cut short")?;
                values.push(match kind {
                    5120 => f64::from(b[0] as i8),
                    5121 => f64::from(b[0]),
                    5122 => f64::from(i16::from_le_bytes([b[0], b[1]])),
                    5123 => f64::from(u16::from_le_bytes([b[0], b[1]])),
                    5125 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                    _ => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                });
            }
            out.push(values);
        }
        Ok(out)
    };
    // Where each node puts what it holds: its own placing after its
    // parents'.
    let nodes = json["nodes"].as_array().cloned().unwrap_or_default();
    let unit: [[f64; 4]; 4] =
        std::array::from_fn(|r| std::array::from_fn(|c| f64::from(u8::from(r == c))));
    let own_matrix = |node: &Value| -> [[f64; 4]; 4] {
        let numbers = |key: &str| -> Option<Vec<f64>> {
            node[key]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_f64).collect())
        };
        if let Some(m) = numbers("matrix").filter(|m| m.len() == 16) {
            // (Written column by column.)
            return std::array::from_fn(|r| std::array::from_fn(|c| m[c * 4 + r]));
        }
        let t = numbers("translation")
            .filter(|t| t.len() == 3)
            .unwrap_or(vec![0.0; 3]);
        let q = numbers("rotation")
            .filter(|q| q.len() == 4)
            .unwrap_or(vec![0.0, 0.0, 0.0, 1.0]);
        let s = numbers("scale")
            .filter(|s| s.len() == 3)
            .unwrap_or(vec![1.0; 3]);
        let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
        let turn = [
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y - z * w),
                2.0 * (x * z + y * w),
            ],
            [
                2.0 * (x * y + z * w),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z - x * w),
            ],
            [
                2.0 * (x * z - y * w),
                2.0 * (y * z + x * w),
                1.0 - 2.0 * (x * x + y * y),
            ],
        ];
        std::array::from_fn(|r| {
            std::array::from_fn(|c| match (r, c) {
                (3, 3) => 1.0,
                (3, _) => 0.0,
                (_, 3) => t[r],
                _ => turn[r][c] * s[c],
            })
        })
    };
    let mut placed: Vec<(usize, [[f64; 4]; 4])> = Vec::new();
    let roots: Vec<usize> =
        match json["scenes"][json["scene"].as_u64().unwrap_or(0) as usize]["nodes"].as_array() {
            Some(roots) => roots
                .iter()
                .filter_map(|n| n.as_u64().map(|n| n as usize))
                .collect(),
            None => (0..nodes.len()).collect(),
        };
    let mut todo: Vec<(usize, [[f64; 4]; 4], usize)> =
        roots.into_iter().map(|n| (n, unit, 0)).collect();
    while let Some((n, above, depth)) = todo.pop() {
        let Some(node) = nodes.get(n) else { continue };
        anyhow::ensure!(depth < 64, "the glTF file's nodes go round in a circle");
        let matrix = times(&above, &own_matrix(node));
        if let Some(mesh) = node["mesh"].as_u64() {
            placed.push((mesh as usize, matrix));
        }
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(child) = child.as_u64() {
                todo.push((child as usize, matrix, depth + 1));
            }
        }
    }
    if placed.is_empty() {
        let count = json["meshes"].as_array().map_or(0, Vec::len);
        placed = (0..count).map(|k| (k, unit)).collect();
    }
    placed.reverse();
    let mut meshes = Vec::new();
    for (mesh, matrix) in placed {
        let mut points: Vec<Point3> = Vec::new();
        let mut triangles: Vec<[usize; 3]> = Vec::new();
        for primitive in json["meshes"][mesh]["primitives"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if primitive["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let base = points.len();
            let found = rows(&primitive["attributes"]["POSITION"], 3)?;
            for p in &found {
                let at: Vec<f64> = (0..3)
                    .map(|r| {
                        matrix[r][0] * p[0]
                            + matrix[r][1] * p[1]
                            + matrix[r][2] * p[2]
                            + matrix[r][3]
                    })
                    .collect();
                // (Metres with y up, to millimetres with z up.)
                points.push(Point3::new(at[0] * 1000.0, -at[2] * 1000.0, at[1] * 1000.0));
            }
            let corners: Vec<usize> = if primitive["indices"].is_null() {
                (0..found.len()).collect()
            } else {
                rows(&primitive["indices"], 1)?
                    .iter()
                    .map(|row| row[0] as usize)
                    .collect()
            };
            anyhow::ensure!(
                corners.iter().all(|&k| k < found.len()),
                "a triangle of a vertex that is not there"
            );
            // (A node that mirrors turns its triangles inside out; they
            // are turned back by the mending.)
            triangles.extend(
                corners
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|t| t.map(|k| k + base)),
            );
        }
        if !triangles.is_empty() {
            meshes.push((points, triangles));
        }
    }
    anyhow::ensure!(!meshes.is_empty(), "the glTF file has no mesh of triangles");
    Ok(meshes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obj_faces_of_four_corners_are_two_triangles() {
        let file = b"# a square and a triangle\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1/1 2/2 3/3 4/4\no second\nv 0 0 1\nf -1 1 2\n";
        let meshes = obj(file).unwrap();
        assert_eq!(meshes.len(), 2);
        assert_eq!(meshes[0].1, vec![[0, 1, 2], [0, 2, 3]]);
        assert_eq!(meshes[1].0.len(), 3);
        assert_eq!(meshes[1].0[0], Point3::new(0.0, 0.0, 1.0));
    }

    #[test]
    fn off_and_ply_read_the_same_tetrahedron() {
        let off_file = b"OFF\n# four points\n4 4 6\n0 0 0\n1 0 0\n0 1 0\n0 0 1\n3 0 2 1\n3 0 1 3\n3 1 2 3\n3 0 3 2\n";
        let ply_file = b"ply\nformat ascii 1.0\nelement vertex 4\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nelement face 4\nproperty list uchar int vertex_indices\nend_header\n0 0 0 9\n1 0 0 9\n0 1 0 9\n0 0 1 9\n3 0 2 1\n3 0 1 3\n3 1 2 3\n3 0 3 2\n";
        let a = off(off_file).unwrap();
        let b = ply(ply_file).unwrap();
        assert_eq!(a, b);
        assert_eq!(a[0].0.len(), 4);
        assert_eq!(a[0].1.len(), 4);
    }

    #[test]
    fn binary_ply_is_read_either_way_round() {
        for big in [false, true] {
            let mut file = format!(
                "ply\nformat binary_{}_endian 1.0\nelement vertex 3\nproperty double x\nproperty float y\nproperty short z\nelement face 1\nproperty list uchar uint vertex_index\nend_header\n",
                if big { "big" } else { "little" }
            )
            .into_bytes();
            for (x, y, z) in [(0.0_f64, 0.0_f32, 0_i16), (2.5, 0.0, 0), (0.0, 1.5, -3)] {
                if big {
                    file.extend(x.to_be_bytes());
                    file.extend(y.to_be_bytes());
                    file.extend(z.to_be_bytes());
                } else {
                    file.extend(x.to_le_bytes());
                    file.extend(y.to_le_bytes());
                    file.extend(z.to_le_bytes());
                }
            }
            file.push(3);
            for k in [0_u32, 1, 2] {
                file.extend(if big {
                    k.to_be_bytes()
                } else {
                    k.to_le_bytes()
                });
            }
            let meshes = ply(&file).unwrap();
            assert_eq!(meshes[0].0[2], Point3::new(0.0, 1.5, -3.0));
            assert_eq!(meshes[0].1, vec![[0, 1, 2]]);
        }
    }

    #[test]
    fn amf_objects_are_meshes() {
        let file = "<amf unit=\"millimeter\"><object id=\"0\"><mesh><vertices>\
            <vertex><coordinates><x>0</x><y>0</y><z>0</z></coordinates></vertex>\
            <vertex><coordinates><x>2</x><y>0</y><z>0</z></coordinates></vertex>\
            <vertex><coordinates><x>0</x><y>3</y><z>0</z></coordinates></vertex>\
            </vertices><volume><triangle><v1>0</v1><v2>1</v2><v3>2</v3></triangle></volume></mesh></object></amf>";
        let meshes = amf(file).unwrap();
        assert_eq!(meshes.len(), 1);
        assert_eq!(meshes[0].0[2], Point3::new(0.0, 3.0, 0.0));
        assert_eq!(meshes[0].1, vec![[0, 1, 2]]);
    }

    #[test]
    fn gltf_is_read_in_millimetres_with_z_up_where_its_node_puts_it() {
        // One triangle, in a node moved 1 m along x.
        let mut numbers = Vec::new();
        for p in [[0.0_f32, 0.0, 0.0], [0.0, 0.002, 0.0], [0.0, 0.0, -0.003]] {
            for x in p {
                numbers.extend(x.to_le_bytes());
            }
        }
        let mut text = String::new();
        for chunk in numbers.chunks(3) {
            const L: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let all = chunk
                .iter()
                .enumerate()
                .fold(0_u32, |a, (k, b)| a | u32::from(*b) << (16 - 8 * k));
            for k in 0..4 {
                text.push(char::from(L[(all >> (18 - 6 * k) & 63) as usize]));
            }
        }
        let file = format!(
            "{{\"asset\":{{\"version\":\"2.0\"}},\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0,\"translation\":[1,0,0]}}],\
             \"meshes\":[{{\"primitives\":[{{\"attributes\":{{\"POSITION\":0}}}}]}}],\
             \"accessors\":[{{\"bufferView\":0,\"componentType\":5126,\"count\":3,\"type\":\"VEC3\"}}],\
             \"bufferViews\":[{{\"buffer\":0,\"byteLength\":36}}],\
             \"buffers\":[{{\"byteLength\":36,\"uri\":\"data:application/octet-stream;base64,{text}\"}}]}}"
        );
        let meshes = gltf(file.as_bytes()).unwrap();
        let near = |a: Point3, b: Point3| (a - b).length() < 1e-3;
        assert!(near(meshes[0].0[0], Point3::new(1000.0, 0.0, 0.0)));
        assert!(near(meshes[0].0[1], Point3::new(1000.0, 0.0, 2.0)));
        assert!(near(meshes[0].0[2], Point3::new(1000.0, 3.0, 0.0)));
        assert_eq!(meshes[0].1, vec![[0, 1, 2]]);
    }
}
