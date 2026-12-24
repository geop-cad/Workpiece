//! The body a mesh makes: its faces as flat (or, for a quad that is
//! not flat, ruled) faces between straight edges, or — subdivided —
//! one bicubic NURBS face for each quad of the smooth surface it
//! controls, the faces sharing the curves of their edges. A closed
//! mesh makes a solid, an open one a sheet.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use anyhow::Context;
use workpiece_boolean::Solid;
use workpiece_boolean::model::{Edge as SolidEdge, Face, Use, Vertex, Walk};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::world::topo::{Curve2, Curve3, NurbsSurface};

use crate::ops;
use crate::poly::{Item, Poly, edge};
use crate::subd;

/// A piece of a mesh as a body, and whether it is closed: a solid.
pub struct Piece {
    /// Its vertices, edges and faces.
    pub solid: Solid,
    /// Whether it encloses a volume.
    pub closed: bool,
    /// Where it is creased but not sharp: the names of the faces on the
    /// two sides, the lower first.
    pub rounded: BTreeSet<(String, String)>,
}

/// The mesh ready to be made faces of: what faces nothing is gone,
/// and its faces are turned to face one way.
fn sound(poly: &Poly) -> Poly {
    let mut made = poly.clone();
    // (The lines make curves of their own.)
    made.lines.clear();
    made.corners.clear();
    made.tidy();
    let floor = made.size() * 1e-9;
    let thin: std::collections::BTreeSet<usize> = (0..made.faces.len())
        .filter(|&f| {
            let ring = &made.faces[f];
            let distinct: std::collections::BTreeSet<usize> = ring.iter().copied().collect();
            distinct.len() != ring.len() || made.area_normal(f).length() <= floor * floor
        })
        .collect();
    let (made, _) = made.without_faces(&thin);
    ops::outwards(&made)
}

/// The faces of `poly` that hang together across edges, piece by
/// piece.
fn pieces_of(poly: &Poly) -> Vec<Vec<usize>> {
    let sides = poly.edges();
    let mut seen = vec![false; poly.faces.len()];
    let mut all = Vec::new();
    for start in 0..poly.faces.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut piece = vec![start];
        let mut todo = vec![start];
        while let Some(f) = todo.pop() {
            let ring = &poly.faces[f];
            for k in 0..ring.len() {
                for side in &sides[&edge(ring[k], ring[(k + 1) % ring.len()])] {
                    if !seen[side.face] {
                        seen[side.face] = true;
                        piece.push(side.face);
                        todo.push(side.face);
                    }
                }
            }
        }
        piece.sort_unstable();
        all.push(piece);
    }
    all
}

/// Builds a solid face by face: its vertices and edges are made when
/// the first face asks for them.
struct Maker<'a> {
    id: &'a str,
    tolerance: f64,
    solid: Solid,
    vertices: BTreeMap<usize, usize>,
    edges: BTreeMap<(usize, usize), usize>,
    /// How often each edge is walked, each way.
    walked: Vec<[usize; 2]>,
    /// Of a smooth body, its creased edges, and how much each is; `None`
    /// for a flat-faced body, all of whose edges are sharp.
    creases: Option<BTreeMap<crate::poly::Edge, f64>>,
    /// The faces at each edge.
    beside: Vec<Vec<usize>>,
}

impl Maker<'_> {
    fn vertex(&mut self, v: usize, at: Point3) -> usize {
        let next = self.solid.vertices.len();
        *self.vertices.entry(v).or_insert_with(|| {
            self.solid.vertices.push(Vertex {
                point: at,
                tolerance: self.tolerance,
                name: None,
            });
            next
        })
    }

    /// The step of a loop along the edge from point `from` to point
    /// `to`, which the surface has from `uv_from` to `uv_to`; `curve`
    /// gives the edge's curve from its lower point to its higher.
    fn step(
        &mut self,
        (from, to): (usize, usize),
        (uv_from, uv_to): (Point2, Point2),
        ends: (Point3, Point3),
        curve: &dyn Fn() -> anyhow::Result<Curve3>,
    ) -> anyhow::Result<Use> {
        let reversed = from > to;
        let key = edge(from, to);
        let (lo, hi) = if reversed { (ends.1, ends.0) } else { ends };
        let (a, b) = (self.vertex(key.0, lo), self.vertex(key.1, hi));
        let found = match self.edges.get(&key) {
            Some(&found) => found,
            None => {
                self.solid.edges.push(SolidEdge {
                    curve: Arc::new(curve()?),
                    range: (0.0, 1.0),
                    ends: [a, b],
                    tolerance: self.tolerance,
                    name: None,
                    also: Vec::new(),
                    smooth: false,
                });
                self.walked.push([0, 0]);
                self.beside.push(Vec::new());
                self.edges.insert(key, self.solid.edges.len() - 1);
                self.solid.edges.len() - 1
            }
        };
        self.walked[found][usize::from(reversed)] += 1;
        self.beside[found].push(self.solid.faces.len());
        let (first, last) = if reversed {
            (uv_to, uv_from)
        } else {
            (uv_from, uv_to)
        };
        Ok(Use {
            walk: Walk::Edge {
                edge: found,
                reversed,
            },
            pcurve: Arc::new(Curve2::line(first, last)?),
        })
    }

    fn face(&mut self, surface: NurbsSurface, walk: Vec<Use>, name: String, tolerance: f64) {
        // (A face made pieces of is what refers to it whole means.)
        let also = workpiece_boolean::io::wholes(&name);
        self.solid.faces.push(Face {
            surface: Arc::new(surface),
            outward: true,
            loops: vec![walk],
            tolerance: self.tolerance + tolerance,
            also: also
                .iter()
                .map(|whole| format!("{}/{whole}", self.id))
                .collect(),
            name: Some(format!("{}/{name}", self.id)),
            smooth: Vec::new(),
        });
    }

    fn done(self) -> anyhow::Result<Piece> {
        anyhow::ensure!(
            self.walked.iter().all(|w| w[0] <= 1 && w[1] <= 1),
            "more than two faces of the mesh meet in an edge, or two beside each other face opposite ways: a body cannot be made of it"
        );
        let closed = self.walked.iter().all(|w| *w == [1, 1]);
        let mut solid = self.solid;
        // Of a smooth body, each edge between two patches but a sharp
        // crease is a seam the surface runs on smoothly across.
        let mut rounded = BTreeSet::new();
        if let Some(creases) = &self.creases {
            for (key, &e) in &self.edges {
                let crease = creases.get(key);
                solid.edges[e].smooth =
                    self.walked[e] == [1, 1] && crease.is_none_or(|weight| *weight < 1.0);
                if let (true, Some(_), [f, g]) =
                    (solid.edges[e].smooth, crease, &self.beside[e][..])
                {
                    let name = |f: usize| solid.faces[f].name.clone().unwrap_or_default();
                    let (f, g) = (name(*f), name(*g));
                    rounded.insert(if f <= g { (f, g) } else { (g, f) });
                }
            }
        }
        Ok(Piece {
            solid,
            closed,
            rounded,
        })
    }
}

/// The flat-faced body of the faces `piece` of `poly`.
fn faceted(poly: &Poly, piece: &[usize], id: &str, tolerance: f64) -> anyhow::Result<Piece> {
    let mut maker = Maker {
        id,
        tolerance,
        solid: Solid::default(),
        vertices: BTreeMap::new(),
        edges: BTreeMap::new(),
        walked: Vec::new(),
        creases: None,
        beside: Vec::new(),
    };
    for &f in piece {
        let ring = &poly.faces[f];
        let at: Vec<Point3> = ring.iter().map(|&v| poly.points[v]).collect();
        let n = ring.len();
        // The surface, and where each corner is on it.
        let (surface, uv, off): (NurbsSurface, Vec<Point2>, f64) = if n == 3 {
            let surface = NurbsSurface::bilinear(at[0], at[1], at[2], at[1] + at[2] - at[0])?;
            let uv = vec![Point2::ZERO, Point2::X, Point2::Y];
            (surface, uv, 0.0)
        } else if n == 4 {
            let surface = NurbsSurface::bilinear(at[0], at[1], at[3], at[2])?;
            let uv = vec![Point2::ZERO, Point2::X, Point2::ONE, Point2::Y];
            (surface, uv, 0.0)
        } else {
            let (normal, middle) = ops::plane_of(&at);
            // (Facing as the face does.)
            let normal = if normal.dot(poly.area_normal(f)) < 0.0 {
                -normal
            } else {
                normal
            };
            let x = normal.any_orthonormal_vector();
            let y = normal.cross(x);
            let flat: Vec<Point2> = at
                .iter()
                .map(|p| Point2::new((*p - middle).dot(x), (*p - middle).dot(y)))
                .collect();
            let off = at
                .iter()
                .map(|p| (*p - middle).dot(normal).abs())
                .fold(0.0, f64::max);
            let lo = flat.iter().fold(Point2::splat(f64::MAX), |a, b| a.min(*b));
            let hi = flat.iter().fold(Point2::splat(f64::MIN), |a, b| a.max(*b));
            let span = (hi - lo).max(Point2::splat(1e-12));
            let place = |u: f64, v: f64| middle + x * (lo.x + span.x * u) + y * (lo.y + span.y * v);
            let surface = NurbsSurface::bilinear(
                place(0.0, 0.0),
                place(1.0, 0.0),
                place(0.0, 1.0),
                place(1.0, 1.0),
            )?;
            let uv = flat.iter().map(|p| (*p - lo) / span).collect();
            (surface, uv, off)
        };
        let mut walk = Vec::with_capacity(n);
        for k in 0..n {
            let next = (k + 1) % n;
            let (a, b) = (ring[k], ring[next]);
            let (lo, hi) = (poly.points[a.min(b)], poly.points[a.max(b)]);
            let line = move || Ok(Curve3::line(lo, hi)?);
            walk.push(maker.step((a, b), (uv[k], uv[next]), (at[k], at[next]), &line)?);
        }
        maker.face(surface, walk, ring.called.to_string(), off);
    }
    maker.done()
}

/// The mesh after some steps of subdivision, and what is made of it.
struct Level {
    poly: Poly,
    /// The faces to make something of here: not only there for what is
    /// beside them.
    own: Vec<usize>,
    patches: subd::Patches,
    /// The faces cut in four, made one level finer.
    cut: BTreeSet<usize>,
    /// The points on the edges, one level finer.
    middles: BTreeMap<crate::poly::Edge, usize>,
}

/// The faces of `own` that are to be cut in four, `depth` steps of
/// subdivision in: those that are more than one bicubic patch, till they
/// are small.
fn to_cut(poly: &Poly, own: &[usize], depth: usize) -> BTreeSet<usize> {
    let plain = subd::regular(poly);
    let passing = subd::passing(poly);
    let closer = subd::closer(poly);
    let wanted = |v: usize| passing[v] || (!plain[v] && depth < closer[v]);
    let mut cut: BTreeSet<usize> = own
        .iter()
        .copied()
        .filter(|&f| poly.faces[f].iter().any(|&v| wanted(v)))
        .collect();
    // (Around a point that is not plain all or none are: patches of two
    // levels only fit each other where both are the very surface.)
    loop {
        let odd: BTreeSet<usize> = cut
            .iter()
            .flat_map(|&f| poly.faces[f].iter().copied())
            .filter(|&v| !plain[v])
            .collect();
        let more: Vec<usize> = own
            .iter()
            .copied()
            .filter(|f| !cut.contains(f) && poly.faces[*f].iter().any(|v| odd.contains(v)))
            .collect();
        if more.is_empty() {
            return cut;
        }
        cut.extend(more);
    }
}

/// The levels of the faces `piece` of `poly`, each finer than the last:
/// only what is cut in the one before, and the faces around it.
fn levels(poly: &Poly, piece: &[usize]) -> Vec<Level> {
    let mut poly = poly.clone();
    let mut own = piece.to_vec();
    let mut all: Vec<Level> = Vec::new();
    loop {
        let cut = to_cut(&poly, &own, all.len());
        let patches = subd::patches(&poly);
        // What the next is made of: the faces cut, and all at their
        // corners (the surface hangs on those).
        let corners: BTreeSet<usize> = cut
            .iter()
            .flat_map(|&f| poly.faces[f].iter().copied())
            .collect();
        let kept: Vec<usize> = (0..poly.faces.len())
            .filter(|&f| poly.faces[f].iter().any(|v| corners.contains(v)))
            .collect();
        let part = Poly {
            points: poly.points.clone(),
            faces: kept.iter().map(|&f| poly.faces[f].clone()).collect(),
            creases: poly.creases.clone(),
            ..Poly::default()
        };
        let (finer, middles) = subd::refined_with(&part);
        let finer_own = kept
            .iter()
            .enumerate()
            .filter(|(_, f)| cut.contains(f))
            .flat_map(|(k, _)| 4 * k..4 * k + 4)
            .collect();
        let done = cut.is_empty();
        all.push(Level {
            poly: std::mem::replace(&mut poly, finer),
            own: std::mem::replace(&mut own, finer_own),
            patches,
            cut,
            middles,
        });
        if done {
            return all;
        }
    }
}

/// The smooth body of the faces `piece` of `poly`, all quads: a
/// bicubic face for each, where the surface is the plain bicubic one
/// (see [`subd::regular`]) — and four for a face with a corner where
/// it is not, of the mesh one step finer, so that the surface is only
/// come close to in the quarter of the face at that corner. Along
/// creases that are not sharp for good it is cut on, till they are
/// smooth: the round there is the very surface.
fn smooth(poly: &Poly, piece: &[usize], id: &str, tolerance: f64) -> anyhow::Result<Piece> {
    let mut maker = Maker {
        id,
        tolerance,
        solid: Solid::default(),
        vertices: BTreeMap::new(),
        edges: BTreeMap::new(),
        walked: Vec::new(),
        creases: None,
        beside: Vec::new(),
    };
    let levels = levels(poly, piece);
    // (The points of a level keep their numbers in the finer ones, and
    // each edge has a point of its own there: an edge of any is a crease
    // if it is one of its own.)
    let creases = levels.iter().flat_map(|level| &level.poly.creases);
    maker.creases = Some(creases.map(|(&e, &weight)| (e, weight)).collect());
    let knots = || vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    let curve_of = |patches: &subd::Patches, a: usize, b: usize| {
        let (lo, hi) = (a.min(b), a.max(b));
        let control = vec![
            patches.corners[lo],
            patches.along[&(lo, hi)],
            patches.along[&(hi, lo)],
            patches.corners[hi],
        ];
        Ok(Curve3::new(3, knots(), control, None)?)
    };
    let uv = [Point2::ZERO, Point2::X, Point2::ONE, Point2::Y];
    for (depth, level) in levels.iter().enumerate() {
        let Level { poly, patches, .. } = level;
        // The edges that are in two halves: those of a face in four.
        let halved: BTreeSet<crate::poly::Edge> = level
            .cut
            .iter()
            .flat_map(|&f| {
                let ring = &poly.faces[f];
                (0..4).map(|k| edge(ring[k], ring[(k + 1) % 4]))
            })
            .collect();
        for &f in level.own.iter().filter(|f| !level.cut.contains(f)) {
            let ring = &poly.faces[f];
            let control: Vec<Point3> = patches.grid(f, ring).iter().flatten().copied().collect();
            let surface = NurbsSurface::new(3, 3, knots(), knots(), 4, 4, control, None)?;
            let mut walk = Vec::with_capacity(8);
            for k in 0..4 {
                let next = (k + 1) % 4;
                let (a, b) = (ring[k], ring[next]);
                let key = edge(a, b);
                let finer = levels.get(depth + 1).filter(|_| halved.contains(&key));
                let Some(finer) = finer else {
                    let ends = (patches.corners[a], patches.corners[b]);
                    let curve = || curve_of(patches, a, b);
                    walk.push(maker.step((a, b), (uv[k], uv[next]), ends, &curve)?);
                    continue;
                };
                let m = level.middles[&key];
                let half = (uv[k] + uv[next]) / 2.0;
                let patches = &finer.patches;
                for ((a, b), uvs) in [((a, m), (uv[k], half)), ((m, b), (half, uv[next]))] {
                    let ends = (patches.corners[a], patches.corners[b]);
                    let curve = || curve_of(patches, a, b);
                    walk.push(maker.step((a, b), uvs, ends, &curve)?);
                }
            }
            maker.face(surface, walk, level.poly.faces[f].called.to_string(), 0.0);
        }
    }
    maker.done()
}

/// The bodies of `poly`, one for each piece of it that hangs
/// together, their faces called as the mesh's are (`{id}/f0`,
/// `{id}/f1`, …): flat-faced, or (`smooth`) the subdivision surface it controls, after `finer`
/// more steps of subdivision than it takes to make quads of it —
/// more, smaller faces, closer to the true surface around the points
/// where not four quads meet. Its faces are called after the quads:
/// `{id}/f3`, or — a quad made four faces of — `{id}/f3.0` …, and four
/// of one of those `{id}/f3.0.0` …
pub fn bodies(
    poly: &Poly,
    smooth_surface: bool,
    finer: usize,
    id: &str,
) -> anyhow::Result<Vec<Piece>> {
    let mesh = prepared(poly, smooth_surface, finer)?;
    let tolerance = mesh.size() * 1e-10;
    if !smooth_surface {
        return pieces_of(&mesh)
            .iter()
            .map(|piece| faceted(&mesh, piece, id, tolerance))
            .collect();
    }
    pieces_of(&mesh)
        .iter()
        .map(|piece| smooth(&mesh, piece, id, tolerance))
        .collect::<anyhow::Result<Vec<_>>>()
        .context("the surface of the mesh")
}

/// The mesh whose faces are made faces of the body of `poly`: flat ones,
/// or quads. Each is called after the face of `poly` it is of.
pub(crate) fn prepared(poly: &Poly, smooth_surface: bool, finer: usize) -> anyhow::Result<Poly> {
    let mut mesh = sound(&poly.clone().with_names());
    anyhow::ensure!(!mesh.faces.is_empty(), "the mesh has no faces");
    if !smooth_surface {
        // A face of five corners or more that is not flat is made
        // triangles of, about its middle.
        let bent: Vec<usize> = (0..mesh.faces.len())
            .filter(|&f| {
                let ring = &mesh.faces[f];
                if ring.len() <= 4 {
                    return false;
                }
                let at: Vec<Point3> = ring.iter().map(|&v| mesh.points[v]).collect();
                let (normal, middle) = ops::plane_of(&at);
                at.iter()
                    .any(|p| (*p - middle).dot(normal).abs() > mesh.size() * 1e-7)
            })
            .collect();
        if !bent.is_empty() {
            let picked: Vec<Item> = bent.iter().copied().map(Item::Face).collect();
            let (mut cut, made) =
                ops::triangulate(&mesh, &picked, true).map_err(anyhow::Error::msg)?;
            let mut made = made.into_iter();
            for f in bent {
                for (k, piece) in made.by_ref().take(mesh.faces[f].len()).enumerate() {
                    if let Item::Face(g) = piece {
                        cut.faces[g].called = mesh.faces[f].called.piece(k);
                    }
                }
            }
            mesh = cut;
        }
        return Ok(mesh);
    }
    mesh = subd::settled(&mesh);
    if !mesh.faces.iter().all(|ring| ring.len() == 4) {
        mesh = subd::refined(&mesh);
    }
    for _ in 0..finer.min(3) {
        mesh = subd::refined(&mesh);
    }
    anyhow::ensure!(
        mesh.faces.len() <= 20_000,
        "the mesh is too fine to make a surface of ({} faces)",
        mesh.faces.len()
    );
    Ok(mesh)
}
