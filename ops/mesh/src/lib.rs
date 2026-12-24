//! Polygon meshes and subdivision surfaces.
//!
//! A [`Mesh`] step holds a control mesh ([`Poly`]): points, and faces
//! that are rings of them. It is edited by its points, edges and
//! faces — picked, moved with a gizmo, extruded, inset, bevelled, cut,
//! bridged, filled, dissolved — and makes a body of it: of flat faces,
//! or (smooth) of the subdivision surface the mesh controls, as NURBS
//! faces that every other step can work on. Its lines (free edges)
//! make curves the same way: the limit curve of their subdivision.
//!
//! * [`poly`]: the mesh.
//! * [`prims`]: the meshes to start from.
//! * [`ops`]: what is done to a mesh.
//! * [`subd`]: the smooth surface of a mesh, as bicubic patches.
//! * [`body`]: the body a mesh makes.
//! * [`session`]: the edit session — what is picked, the tool in use,
//!   what the pointer does.

pub mod body;
mod draw;
pub mod face;
pub mod lines;
pub mod ops;
pub mod poly;
pub mod prims;
pub mod session;
pub mod subd;
mod ui;

use std::collections::BTreeMap;
use std::rc::Rc;

use workpiece_core::handles::{Gizmo, Handle, SnapKind, SnapTargets, Space};
use workpiece_core::math::Point3;
use workpiece_core::{Builder, EditContext, EditVisualization, Operation, Source, Widget};

pub use poly::{Item, Poly};
pub use prims::Primitive;
pub use session::{MeshState, Tool};

use session::MeshEdit;

/// The name of the wire body of a mesh step's curves (its lines).
pub fn curves_name(id: &str) -> String {
    format!("{id}/curves")
}

/// The gizmo's size, in pixels.
const GIZMO_SIZE: f64 = 90.0;

/// What a mesh step is made of.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct MeshArgs {
    /// The control mesh.
    pub mesh: Poly,
    /// Whether the body is the smooth surface the mesh controls (else
    /// its flat faces).
    pub smooth: bool,
    /// How many more steps the mesh is subdivided by before the
    /// smooth surface is made of it: more, smaller faces.
    #[serde(default)]
    pub finer: usize,
    /// The planes through the origin the mesh is mirrored in: across
    /// x, y and z. What is edited is the one side; the body is whole.
    #[serde(default)]
    pub mirror: [bool; 3],
    /// Whether what it makes is a surface even where the mesh closes
    /// (made on the Surfacing tab); else a closed mesh makes a solid.
    #[serde(default)]
    pub surface: bool,
}

impl MeshArgs {
    /// Gives the faces of a mesh an older program wrote names of their
    /// own; those have been called by where they were among the faces,
    /// images and all, which was another whenever a face came or went.
    /// Says what each was called and is called now, where that is not the
    /// same.
    pub fn name_faces(&mut self) -> Vec<(String, String)> {
        if self.mesh.named > 0 {
            return Vec::new();
        }
        self.mesh.name_faces();
        let whole = self.whole();
        let made = body::prepared(&whole, self.smooth, self.finer);
        let faces = made.map(|mesh| mesh.faces).unwrap_or_default();
        faces
            .iter()
            .enumerate()
            .map(|(k, face)| (format!("f{k}"), face.called.to_string()))
            .filter(|(was, now)| was != now)
            .collect()
    }

    /// The mesh with its mirror images.
    pub fn whole(&self) -> Poly {
        if self.mirror.contains(&true) {
            let mesh = self.mesh.clone().with_names();
            ops::mirrored(&mesh, self.mirror, mesh.size() * 1e-6)
        } else {
            self.mesh.clone()
        }
    }
}

/// A mesh is edited in the scene, by its own tools: it refers to
/// nothing and has no fields.
impl workpiece_core::Arguments for MeshArgs {
    fn references(&self) -> Vec<Source> {
        Vec::new()
    }

    fn references_mut(&mut self) -> Vec<&mut Source> {
        Vec::new()
    }

    fn fields(&self, _: &EditContext<'_>) -> Vec<Widget<Self>> {
        Vec::new()
    }
}

/// A mesh, and the body it makes: called after the step.
pub type Mesh = workpiece_core::Step<MeshArgs>;

impl MeshArgs {
    /// A box `size` across to start from, about the origin: smooth —
    /// a subdivision surface — or of flat faces.
    pub fn starting(id: impl Into<String>, size: f64, smooth: bool) -> Mesh {
        Mesh {
            id: id.into(),
            args: MeshArgs {
                mesh: Primitive::Box.mesh(size, 1, Point3::ZERO).with_names(),
                smooth,
                finer: 0,
                mirror: [false; 3],
                surface: false,
            },
        }
    }

    /// A surface to start from: a flat patch `size` across of three by
    /// three faces about the origin, smooth or of flat faces. It stays
    /// a surface (a sheet body) whatever it is made into.
    pub fn patch(id: impl Into<String>, size: f64, smooth: bool) -> Mesh {
        Mesh {
            id: id.into(),
            args: MeshArgs {
                mesh: Primitive::Plane.mesh(size, 3, Point3::ZERO).with_names(),
                smooth,
                finer: 0,
                mirror: [false; 3],
                surface: true,
            },
        }
    }
}

impl Operation for MeshArgs {
    const KIND: &'static str = "Mesh";
    type EditState = MeshState;

    fn make<'a>(
        &'a self,
        id: &'a str,
        _: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let mut out = workpiece_boolean::io::Out::default();
        let whole = self.whole();
        // The curves of its lines: a wire body.
        if !whole.lines.is_empty() {
            let curves = lines::curves(&whole, self.smooth)?;
            out.made
                .bodies
                .push((curves_name(id), Box::new(lines::Wire(curves))));
        }
        // (A mesh of no faces yet makes no other body.)
        if whole.faces.is_empty() {
            return Ok(out.made);
        }
        let pieces = body::bodies(&whole, self.smooth, self.finer, id)?;
        for (k, piece) in pieces.iter().enumerate() {
            let name = if k == 0 {
                id.to_owned()
            } else {
                format!("{}/body{}", id, k + 1)
            };
            // A smooth surface looks like one: of the edges between its
            // patches only those along creases are seen. (By its name,
            // so that it holds for what later steps make of the body
            // too.)
            if self.smooth {
                let look = workpiece_core::world::Look {
                    seams: Some(piece.rounded.clone()),
                    ..Default::default()
                };
                out.made.looks.push((name.clone(), look));
            }
            if piece.closed && !self.surface {
                out.write(&piece.solid, &name);
            } else {
                out.write_sheet(&piece.solid, &name);
            }
        }
        Ok(out.made)
    }

    fn summary(&self) -> String {
        let faces = self.mesh.faces.len();
        let curves = lines::runs(&self.mesh).len();
        let curves = match curves {
            0 => String::new(),
            1 => ", 1 curve".to_owned(),
            n => format!(", {n} curves"),
        };
        format!(
            "{faces} face{}{curves}, {}",
            if faces == 1 { "" } else { "s" },
            if self.smooth { "smooth" } else { "flat" }
        )
    }

    fn visualize_edit(
        &self,
        _: &EditContext<'_>,
        state: &MeshState,
    ) -> EditVisualization<MeshEdit> {
        let args = Rc::new(self.clone());
        // (What is picked may be gone: the mesh was undone under it.)
        let mut state = state.clone();
        state.picked.retain(|item| args.mesh.has(item));
        if state.hover.is_some_and(|item| !args.mesh.has(&item)) {
            state.hover = None;
        }
        let points = args.mesh.points.len();
        state.drawn.retain(|&v| v < points);
        state.knife = state.knife.filter(|&v| v < points);
        let state = Rc::new(state);
        let mut handles: BTreeMap<String, Handle<MeshEdit>> = BTreeMap::new();
        let anchor = args
            .mesh
            .extent()
            .map_or(Point3::ZERO, |(lo, hi)| (lo + hi) / 2.0);
        let space = {
            let (a, s) = (args.clone(), state.clone());
            let draw = move |view: &_| draw::shapes(&a, &s, view);
            let (a, s) = (args.clone(), state.clone());
            Space::new(anchor, draw, move |event| session::handle(&a, &s, event))
                .with_targets(snap_targets(&args.mesh, &state))
                .placing(matches!(state.tool, Tool::Draw | Tool::Line))
        };
        handles.insert("mesh".to_owned(), space.into());
        if let Some(pivot) = session::pivot(&args, &state) {
            // The gizmo moves, turns and scales what is picked.
            if state.tool == Tool::Select {
                let (a, s) = (args.clone(), state.clone());
                let (a2, s2) = (args.clone(), state.clone());
                let (a3, s3) = (args.clone(), state.clone());
                let gizmo =
                    Gizmo::new(pivot, GIZMO_SIZE, move |to| session::drag_gizmo(&a, &s, to))
                        .with_scale(move |by| session::scale(&a2, &s2, by))
                        .with_end(move || session::let_go(&a3, &s3));
                handles.insert("gizmo".to_owned(), gizmo.into());
            }
        }
        let session = ui::Session { args, state };
        EditVisualization::new(session.ribbon(), handles)
            .in_ribbon()
            .with_menu(session.menu())
    }
}

/// What of `poly` a point moved or placed in `state` snaps to: its
/// points, the middles of its edges and lines, the middles of its
/// faces, and its edges and lines — but for what moves (what is
/// picked and what is held, while what is picked is moved).
fn snap_targets(poly: &Poly, state: &MeshState) -> SnapTargets {
    let mut moving = std::collections::BTreeSet::new();
    if state.tool == Tool::Select {
        moving = poly.points_of(&state.picked);
        if let Some((item, _)) = state.grab {
            moving.extend(poly.points_of(&[item]));
        }
    }
    let mut targets = SnapTargets::default();
    for (v, &p) in poly.points.iter().enumerate() {
        if !moving.contains(&v) {
            targets.points.push((p, SnapKind::Point));
        }
    }
    for (a, b) in poly.all_edges() {
        if moving.contains(&a) || moving.contains(&b) {
            continue;
        }
        let (pa, pb) = (poly.points[a], poly.points[b]);
        targets.points.push(((pa + pb) / 2.0, SnapKind::Middle));
        targets.segments.push([pa, pb]);
    }
    for (f, ring) in poly.faces.iter().enumerate() {
        if !ring.iter().any(|v| moving.contains(v)) {
            targets.points.push((poly.center(f), SnapKind::Centre));
        }
    }
    targets
}

/// Tells `r` of this crate's operation: its kind, the tools that add
/// it, and its icons.
pub fn register(r: &mut workpiece_core::Registry) {
    use workpiece_core::Tool;
    r.kind::<Mesh>("subd");
    r.tool(Tool {
        tab: "Modeling",
        group: "Create",
        label: "SubD",
        icon: "subd",
        key: 'U',
        hint: "A subdivision surface: a mesh of a few faces, edited by its points, edges and faces, that controls a smooth surface — made a NURBS body every other tool works on",
        small: true,
        make: |cx| MeshArgs::starting((cx.fresh_id)("subd"), session::ADD_SIZE, true).into(),
    });
    r.tool(Tool {
        tab: "Surfacing",
        group: "Create",
        label: "SubD",
        icon: "subd",
        key: 'V',
        hint: "A subdivision surface: a patch of a few faces, edited by its points, edges and faces, that controls a smooth surface — a surface body (not a solid, even closed) every other tool works on",
        small: true,
        make: |cx| MeshArgs::patch((cx.fresh_id)("subd"), session::ADD_SIZE, true).into(),
    });
    r.tool(Tool {
        tab: "Surfacing",
        group: "Create",
        label: "Mesh",
        icon: "mesh",
        key: 'M',
        hint: "A polygon mesh, edited by its points, edges and faces: a surface body of flat faces",
        small: true,
        make: |cx| MeshArgs::patch((cx.fresh_id)("mesh"), session::ADD_SIZE, false).into(),
    });
    ui::icons(r);
}
