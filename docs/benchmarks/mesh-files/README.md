# Mesh files: read against other people's files

The readers for STL, OBJ, PLY, OFF, AMF, glTF and 3MF are held against the test files of other
projects, with [trimesh](https://trimesh.org) as the second reader.

The files (cloned shallow; none of them is kept in this repository):

- `assimp/assimp`, `test/models`: the importers' test files, many of them odd or broken on purpose
- `mikedh/trimesh`, `models`
- `KhronosGroup/glTF-Sample-Assets`, a selection of `Models/`
- `alecjacobson/common-3d-test-models`
- `3MFConsortium/3mf-samples`

## What is compared

1. **What the readers read.** `cargo run -p workpiece-ops-step --example mesh_info -- files...`
   prints a line of JSON for each file: triangles, area, the box around them.
   `reference.py file` prints the same from trimesh, and `compare.py` holds the two lists
   (`ours.jsonl`, `ref.jsonl`) against each other.
2. **What becomes a solid.** Every file trimesh finds closed, of at most 20 000 triangles, is
   imported as a part (`p.op("ImportStep", "imp", path=...)`) and its volume held against the
   reference's.

## Results (15 December 2026)

Of 334 STL, OBJ, PLY, OFF, AMF and glTF files:

| | files |
|---|---|
| read the same by both (triangles and area) | 234 |
| refused by both (empty, clouds of points, broken on purpose) | 69 |
| read here and not by the reference (AMF, a UTF-16 OBJ file, ...) | 19 |
| read differently | 5 |
| not read here | 7 |

The 7 not read are glTF files packed with Draco. The 5 read differently are one file of
infinities and four where this reader takes more of the file than the reference does (triangle
strips and fans, sparse accessors).

Of the 154 closed meshes (the above and 3MF), 151 become solids of the reference's volume. The
other three: a 3MF file in centimetres, which is read here in millimetres and by the reference as
its bare numbers; a file that is invalid on purpose; and an STL file of two bodies, one of them
inside out, which the reference takes off the other and this reader adds.

What the comparison found and is mended: a crash on an OFF file that says it has billions of
points; text PLY files whose rows have more than their head tells of; OBJ files in UTF-16, with
lines that go on in the next, and with numbers such as `3.1+e2`; glTF files with their numbers
in a `.bin` beside them, with whole numbers for places, with strips, fans and sparse accessors;
3MF files with build items, components, transforms, units, several model files and sizes of
eight bytes in the zip file; and bodies said in pieces that close only together.
