//! What handles look like, as pieces that are both drawn and picked.
//!
//! Handles keep their size on screen: pieces are measured in pixels and
//! turned into model units with the size of a pixel at the handle, which
//! the view knows.

use crate::math::{Axis, Point3};

use super::{AngularHandle, Gizmo, GizmoKind, GizmoPart, Handle, LinearHandle, PlanarHandle};

/// Length of a linear handle's arrow, in pixels.
pub const ARROW_PX: f64 = 60.0;
/// Radius of an angular handle's ring, in pixels.
pub const ANGLE_PX: f64 = 70.0;
/// A gizmo's rings, as a fraction of its size.
pub const RING_RADIUS: f64 = 0.9;
/// The ring around a gizmo's middle knob, and where its arrows start.
pub const MIDDLE: f64 = 0.16;
/// How nearly along an axis the eye looks where its arrow, seen end on,
/// is only in the way (the cosine of the angle between).
const END_ON: f64 = 0.985;
/// How nearly from the side a square is seen that is not shown (the
/// cosine of the angle between its normal and the eye).
const EDGE_ON: f64 = 0.17;
/// A gizmo's outer ring, that scales, as a fraction of its size: out
/// beyond its arrows' tips.
pub const SCALE_RADIUS: f64 = 1.25;
/// A gizmo's outer ring that turns about the way the eye looks.
pub const TURN_RADIUS: f64 = 1.1;
/// How far along a frame's arrows its squares reach, as fractions of
/// their length: as a datum frame's inset planes do.
pub const PLANE_INSET: (f64, f64) = (0.2, 0.5);
/// Radius of the ring that lies around a planar handle's knob, in its
/// plane, in pixels.
pub const PLANAR_PX: f64 = 14.0;

/// The geometry of a piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// A round knob at a point.
    Knob(Point3),
    /// An arrow from one point to another.
    Arrow(Point3, Point3),
    /// A ring around `center` with unit `normal`.
    Ring {
        /// The center.
        center: Point3,
        /// The unit normal of its plane.
        normal: Point3,
        /// The radius.
        radius: f64,
    },
    /// The half of a ring that is nearer to who looks (all of it, seen
    /// square on).
    Arc {
        /// The center.
        center: Point3,
        /// The unit normal of its plane.
        normal: Point3,
        /// The radius.
        radius: f64,
        /// The unit direction towards who looks.
        facing: Point3,
    },
    /// A bar from one point to a knob at another.
    Bar(Point3, Point3),
    /// A flat four-sided face, by its corners in turn.
    Quad([Point3; 4]),
}

/// How many straight pieces a ring is drawn (and hit) of.
pub const RING_PIECES: usize = 64;

/// The pieces of the ring around `center` with unit `normal`: all, or
/// those of its half towards `facing`.
pub fn ring_pieces(
    center: Point3,
    normal: Point3,
    radius: f64,
    facing: Option<Point3>,
) -> Vec<[Point3; 2]> {
    let u = normal.any_orthonormal_vector();
    let v = normal.cross(u);
    let at = |k: usize| {
        let a = std::f64::consts::TAU * k as f64 / RING_PIECES as f64;
        u * libm::cos(a) + v * libm::sin(a)
    };
    (0..RING_PIECES)
        .map(|k| [at(k), at(k + 1)])
        .filter(|[a, b]| facing.is_none_or(|n| (*a + *b).dot(n) > -0.04))
        .map(|piece| piece.map(|d| center + d * radius))
        .collect()
}

/// One piece of a handle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    /// What dragging it moves: a gizmo part, or `None` for a linear
    /// handle.
    pub part: Option<GizmoPart>,
    /// The axis it belongs to, for its color.
    pub axis: Option<Axis>,
    /// Its geometry.
    pub shape: Shape,
}

impl<M: 'static> Handle<M> {
    /// The point the handle's size is measured at.
    pub fn anchor(&self) -> Point3 {
        match self {
            Handle::Linear(h) => h.tip(),
            Handle::Gizmo(g) => g.origin(),
            Handle::Planar(h) => h.at,
            Handle::Angular(h) => h.center,
            Handle::Canvas(c) => c.place(c.anchor),
            Handle::Space(s) => s.anchor,
        }
    }

    /// The handle's pieces where a pixel at [`anchor`](Self::anchor) is
    /// `pixel` model units long, seen from the unit direction `facing`
    /// (towards the eye); of a gizmo, what does what `kind` says.
    pub fn pieces(&self, pixel: f64, facing: Point3, kind: GizmoKind) -> Vec<Piece> {
        match self {
            Handle::Linear(h) => linear(h, pixel),
            Handle::Gizmo(g) => gizmo(g, pixel, facing, kind),
            Handle::Planar(h) => planar(h, pixel),
            Handle::Angular(h) => angular(h, pixel),
            // A canvas draws its own shapes (see `Canvas::shapes`).
            Handle::Canvas(_) | Handle::Space(_) => Vec::new(),
        }
    }
}

/// A knob at the tip and an arrow from it, outwards along the direction:
/// the same size wherever the tip is.
fn linear<M: 'static>(h: &LinearHandle<M>, pixel: f64) -> Vec<Piece> {
    let tip = h.tip();
    let piece = |shape| Piece {
        part: None,
        axis: None,
        shape,
    };
    vec![
        piece(Shape::Arrow(tip, tip + h.direction * ARROW_PX * pixel)),
        piece(Shape::Knob(tip)),
    ]
}

/// A knob, picked before what else is there (as a gizmo's centre is),
/// with a small ring around it in the plane it moves in.
fn planar<M: 'static>(h: &PlanarHandle<M>, pixel: f64) -> Vec<Piece> {
    let piece = |shape| Piece {
        part: Some(GizmoPart::Free),
        axis: None,
        shape,
    };
    let mut pieces = vec![
        piece(Shape::Ring {
            center: h.at,
            normal: h.normal,
            radius: PLANAR_PX * pixel,
        }),
        piece(Shape::Knob(h.at)),
    ];
    // (The tip of a direction: the arrow to it.)
    if let Some(from) = h.from {
        pieces.insert(0, piece(Shape::Arrow(from, h.at)));
    }
    pieces
}

/// A ring about the axis, and a knob on it at the angle.
fn angular<M: 'static>(h: &AngularHandle<M>, pixel: f64) -> Vec<Piece> {
    let radius = ANGLE_PX * pixel;
    let piece = |shape| Piece {
        part: None,
        axis: None,
        shape,
    };
    vec![
        piece(Shape::Ring {
            center: h.center,
            normal: h.axis,
            radius,
        }),
        piece(Shape::Knob(h.center + h.direction() * radius)),
    ]
}

/// What a gizmo shows to do what `kind` says, `size` pixels across (or
/// `length` long in the model), seen from `facing`: moving, a knob with a
/// ring that moves freely, an arrow along each axis and a square between
/// each two; turning, the near half of a ring about each axis and one
/// round them that faces the eye; scaling (moving, for one that does not
/// scale), bars and squares, and a ring round them for all at once. What
/// is seen too nearly end on to be of use is left out; but one with a
/// length stands for a frame, whose arrows always show.
fn gizmo<M: 'static>(g: &Gizmo<M>, pixel: f64, facing: Point3, kind: GizmoKind) -> Vec<Piece> {
    let o = g.origin();
    let size = g.length.unwrap_or(g.size * pixel);
    let frame = g.length.is_some();
    let kind = match kind {
        GizmoKind::Scale if g.on_scale.is_none() => GizmoKind::Move,
        kind => kind,
    };
    let piece = |part: GizmoPart, axis: Option<Axis>, shape: Shape| Piece {
        part: Some(part),
        axis,
        shape,
    };
    let around = |radius: f64| Shape::Ring {
        center: o,
        normal: facing,
        radius: size * radius,
    };
    let mut pieces = Vec::new();
    if kind == GizmoKind::Move || frame {
        pieces.push(piece(GizmoPart::Free, None, Shape::Knob(o)));
    }
    if kind == GizmoKind::Move {
        pieces.push(piece(GizmoPart::Free, None, around(MIDDLE)));
    }
    let start = if frame { 0.0 } else { size * MIDDLE };
    for axis in Axis::ALL {
        let direction = g.axis(axis);
        let end_on = direction.dot(facing).abs() > END_ON;
        let (from, to) = (o + direction * start, o + direction * size);
        if frame || (kind == GizmoKind::Move && !end_on) {
            let shape = Shape::Arrow(from, to);
            pieces.push(piece(GizmoPart::Translate(axis), Some(axis), shape));
        }
        if kind == GizmoKind::Scale && !end_on {
            let shape = Shape::Bar(from, to);
            pieces.push(piece(GizmoPart::Stretch(axis), Some(axis), shape));
        }
        if kind == GizmoKind::Rotate {
            let shape = Shape::Arc {
                center: o,
                normal: direction,
                radius: size * RING_RADIUS,
                facing,
            };
            pieces.push(piece(GizmoPart::Rotate(axis), Some(axis), shape));
        } else if direction.dot(facing).abs() > EDGE_ON {
            // The square between the other two axes.
            let (u, v) = (
                g.axis(axis.next()) * size,
                g.axis(axis.next().next()) * size,
            );
            let (lo, hi) = if frame { PLANE_INSET } else { (0.3, 0.5) };
            let shape = Shape::Quad([
                o + u * lo + v * lo,
                o + u * hi + v * lo,
                o + u * hi + v * hi,
                o + u * lo + v * hi,
            ]);
            pieces.push(piece(kind.across(axis), Some(axis), shape));
        }
    }
    match kind {
        GizmoKind::Move => {}
        GizmoKind::Rotate => pieces.push(piece(GizmoPart::Turn, None, around(TURN_RADIUS))),
        GizmoKind::Scale => pieces.push(piece(GizmoPart::Scale, None, around(SCALE_RADIUS))),
    }
    pieces
}
