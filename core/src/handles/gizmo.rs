use crate::math::rotation;

use crate::math::{Axis, Point3};
use crate::pose::Pose;
use crate::ray::Ray;
use crate::widgets::{MapFn, WidgetHandler, map_handler};

/// What a gizmo does with what it is at: one at a time, as only so much
/// can be told apart (and hit) round one point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GizmoKind {
    /// Moves it: arrows, squares, and a knob in the middle.
    #[default]
    Move,
    /// Turns it: rings.
    Rotate,
    /// Scales it: bars, squares, and a ring round them.
    Scale,
}

impl GizmoKind {
    /// Every kind.
    pub const ALL: [GizmoKind; 3] = [GizmoKind::Move, GizmoKind::Rotate, GizmoKind::Scale];

    /// Its name.
    pub fn label(self) -> &'static str {
        match self {
            GizmoKind::Move => "Move",
            GizmoKind::Rotate => "Rotate",
            GizmoKind::Scale => "Scale",
        }
    }

    /// The part that does it bound to no axis.
    pub fn free(self) -> GizmoPart {
        match self {
            GizmoKind::Move => GizmoPart::Free,
            GizmoKind::Rotate => GizmoPart::Turn,
            GizmoKind::Scale => GizmoPart::Scale,
        }
    }

    /// The part that does it along (about) `axis`.
    pub fn along(self, axis: Axis) -> GizmoPart {
        match self {
            GizmoKind::Move => GizmoPart::Translate(axis),
            GizmoKind::Rotate => GizmoPart::Rotate(axis),
            GizmoKind::Scale => GizmoPart::Stretch(axis),
        }
    }

    /// The part that does it along both axes but `axis` (turning, there
    /// is no such thing: about it).
    pub fn across(self, axis: Axis) -> GizmoPart {
        match self {
            GizmoKind::Move => GizmoPart::Plane(axis),
            GizmoKind::Rotate => GizmoPart::Rotate(axis),
            GizmoKind::Scale => GizmoPart::StretchPlane(axis),
        }
    }
}

/// The part of a gizmo the pointer grabbed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GizmoPart {
    /// The center knob, which moves freely in the view's plane.
    Free,
    /// The arrow that translates along an axis.
    Translate(Axis),
    /// The ring that rotates about an axis.
    Rotate(Axis),
    /// The square between the two other axes, that moves in the plane
    /// square to this one (as a frame's inset planes lie).
    Plane(Axis),
    /// The outer ring, facing the eye, that turns about the way the eye
    /// looks.
    Turn,
    /// The bar that scales along an axis.
    Stretch(Axis),
    /// The square between the two other axes, that scales along both.
    StretchPlane(Axis),
    /// The outer ring, facing the eye, that scales all dimensions at
    /// once: by how much farther from the centre the pointer is than
    /// where it took hold.
    Scale,
}

/// A gizmo at a pose: what moves it, turns it or (with a scale) scales it,
/// as the view has it do (see [`GizmoKind`] and [`shape`](super::shape)),
/// `size` pixels large on screen however far away.
pub struct Gizmo<M> {
    /// Where the gizmo sits and how it is turned.
    pub pose: Pose,
    /// Arrow length, in pixels.
    pub size: f64,
    /// Arrow length in the model's units instead, if it is set: the
    /// gizmo as large as what it moves is drawn (a frame's arrows).
    pub length: Option<f64>,
    /// The message for a dragged pose.
    pub on_drag: WidgetHandler<Pose, M>,
    /// The message for a drag that scales: the factors it scales by along
    /// its axes since the drag before. None: the gizmo does not scale.
    pub on_scale: Option<WidgetHandler<Point3, M>>,
}

impl GizmoPart {
    /// What kind of gizmo it is of.
    pub fn kind(self) -> GizmoKind {
        match self {
            GizmoPart::Free | GizmoPart::Translate(_) | GizmoPart::Plane(_) => GizmoKind::Move,
            GizmoPart::Rotate(_) | GizmoPart::Turn => GizmoKind::Rotate,
            GizmoPart::Stretch(_) | GizmoPart::StretchPlane(_) | GizmoPart::Scale => {
                GizmoKind::Scale
            }
        }
    }

    /// The axes it is bound to: moves or scales along, or turns about.
    pub fn axes(self) -> Vec<Axis> {
        match self {
            GizmoPart::Free | GizmoPart::Turn | GizmoPart::Scale => Vec::new(),
            GizmoPart::Translate(a) | GizmoPart::Rotate(a) | GizmoPart::Stretch(a) => vec![a],
            GizmoPart::Plane(a) | GizmoPart::StretchPlane(a) => vec![a.next(), a.next().next()],
        }
    }

    /// What scaling by `factor` with it scales each axis by.
    pub fn factors(self, factor: f64) -> Point3 {
        if self == GizmoPart::Scale {
            return Point3::splat(factor);
        }
        let mut by = Point3::ONE;
        for axis in self.axes() {
            by[axis.index()] = factor;
        }
        by
    }
}

/// How square a ring has to face the eye for the pointer to be followed
/// around in its plane (the cosine of the angle between).
const FACING: f64 = 0.2;

impl<M: 'static> Gizmo<M> {
    /// A gizmo at `pose`; dragging it to `p` produces `on_drag(p)`.
    pub fn new(pose: Pose, size: f64, on_drag: impl Fn(Pose) -> M + 'static) -> Self {
        Self {
            pose,
            size,
            length: None,
            on_drag: Box::new(on_drag),
            on_scale: None,
        }
    }

    /// The same gizmo, its arrows `length` long in the model's units
    /// (not a size on screen): as large as a frame it stands for.
    #[must_use]
    pub fn with_length(mut self, length: f64) -> Self {
        self.length = (length.is_finite() && length > 0.0).then_some(length);
        self
    }

    /// The same gizmo, scaling too: a drag that scales by factors along
    /// its axes produces `on_scale(factors)`.
    #[must_use]
    pub fn with_scale(mut self, on_scale: impl Fn(Point3) -> M + 'static) -> Self {
        self.on_scale = Some(Box::new(on_scale));
        self
    }

    /// The gizmo's centre.
    pub fn origin(&self) -> Point3 {
        self.pose.translation()
    }

    /// The unit direction of a local axis in model space.
    pub fn axis(&self, axis: Axis) -> Point3 {
        self.pose.axis(axis)
    }

    /// `pose` moved or turned by the pointer's motion from `from` to `to`
    /// on `part` of a gizmo there: in the plane facing the pointer for the
    /// center knob, along the axis line for an arrow, about the axis for
    /// a ring. None when the view is edge-on to the motion, when the
    /// result would not be finite, or for a part that scales.
    pub fn moved(pose: Pose, part: GizmoPart, from: &Ray, to: &Ray) -> Option<Pose> {
        let o = pose.translation();
        let moved = match part {
            GizmoPart::Free => {
                // In the plane through the origin facing the pointer.
                let n = from.direction();
                let on_plane = |ray: &Ray| ray.intersect_plane(o, n).map(|t| ray.at(t));
                Pose::from_translation(on_plane(to)? - on_plane(from)?) * pose
            }
            GizmoPart::Translate(axis) => {
                let a = pose.axis(axis);
                let along = |ray: &Ray| ray.closest_on_line(o, a);
                Pose::from_translation(a * (along(to)? - along(from)?)) * pose
            }
            GizmoPart::Plane(axis) => {
                // In the plane through the origin square to the axis.
                let n = pose.axis(axis);
                let on_plane = |ray: &Ray| ray.intersect_plane(o, n).map(|t| ray.at(t));
                Pose::from_translation(on_plane(to)? - on_plane(from)?) * pose
            }
            GizmoPart::Rotate(_) | GizmoPart::Turn => {
                let (axis, angle) = Self::angle(pose, part, from, to, None)?;
                Self::turned(pose, axis, angle)
            }
            GizmoPart::Stretch(_) | GizmoPart::StretchPlane(_) | GizmoPart::Scale => return None,
        };
        moved.is_finite().then_some(moved)
    }

    /// `pose` turned by `angle` about the unit `axis` through it.
    pub fn turned(pose: Pose, axis: Point3, angle: f64) -> Pose {
        let turn = rotation(axis, angle);
        Pose::from_rotation_translation(turn * pose.rotation(), pose.translation())
    }

    /// The axis `part` of a gizmo at `pose` turns about, seen along `ray`.
    pub fn turns_about(pose: Pose, part: GizmoPart, ray: &Ray) -> Option<Point3> {
        match part {
            GizmoPart::Rotate(axis) => Some(pose.axis(axis)),
            GizmoPart::Turn => Some(-ray.direction()),
            _ => None,
        }
    }

    /// The axis `part` of a gizmo at `pose` turns about, and how far the
    /// pointer turned it from `from` to `to`: as it goes around in the
    /// ring's plane; as it goes along the ring, where that is seen from
    /// the side (the ring `reach` large); with no `reach` (no ring is
    /// held: turned from the keyboard), as it goes around the middle on
    /// the screen, however the axis lies.
    pub fn angle(
        pose: Pose,
        part: GizmoPart,
        from: &Ray,
        to: &Ray,
        reach: Option<f64>,
    ) -> Option<(Point3, f64)> {
        let o = pose.translation();
        let a = Self::turns_about(pose, part, from)?;
        let eye = -from.direction();
        let square = a.dot(eye);
        let arm = |ray: &Ray, n: Point3| ray.intersect_plane(o, n).map(|t| ray.at(t) - o);
        let around = |n: Point3| -> Option<f64> {
            let (v0, v1) = (arm(from, n)?, arm(to, n)?);
            let angle = libm::atan2(n.dot(v0.cross(v1)), v0.dot(v1));
            angle.is_finite().then_some(angle)
        };
        let angle = match reach {
            _ if square.abs() >= 1.0 - 1e-9 => around(a)?,
            None => around(eye)? * if square < 0.0 { -1.0 } else { 1.0 },
            Some(reach) if square.abs() < FACING => {
                let along = a.cross(eye).try_normalize()?;
                (arm(to, eye)? - arm(from, eye)?).dot(along) / reach.max(1e-300)
            }
            Some(_) => around(a)?,
        };
        Some((a, angle))
    }

    /// The factor `part` of a gizmo at `pose` scales by when the pointer
    /// goes from `from` to `to`: how much farther from the middle it is —
    /// along the axis for a bar, in its plane for a square; as seen, for
    /// the outer ring, and where nothing is `held` (scaled from the
    /// keyboard).
    pub fn factor(pose: Pose, part: GizmoPart, from: &Ray, to: &Ray, held: bool) -> Option<f64> {
        let o = pose.translation();
        let out = |ray: &Ray, n: Point3| {
            ray.intersect_plane(o, n)
                .map(|t| ray.at(t).distance(o))
                .filter(|far| *far > 0.0)
        };
        let by = match part {
            GizmoPart::Stretch(axis) if held => {
                let along = |ray: &Ray| ray.closest_on_line(o, pose.axis(axis));
                along(to)? / along(from)?
            }
            GizmoPart::StretchPlane(axis) if held => {
                let n = pose.axis(axis);
                out(to, n)? / out(from, n)?
            }
            _ => out(to, from.direction())? / out(from, from.direction())?,
        };
        by.is_finite().then_some(by.max(0.0))
    }

    pub(crate) fn map_rc<N: 'static>(self, f: &MapFn<M, N>) -> Gizmo<N> {
        Gizmo {
            pose: self.pose,
            size: self.size,
            length: self.length,
            on_drag: map_handler(self.on_drag, f),
            on_scale: self.on_scale.map(|on| map_handler(on, f)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::rotation_z;
    use crate::ray::Projection;
    use std::f64::consts::FRAC_PI_2;

    const ORTHO: Projection = Projection::Orthographic { radius: 0.05 };

    fn gizmo() -> Gizmo<Pose> {
        Gizmo::new(Pose::from_translation(Point3::Z), 1.0, |p| p)
    }

    /// A ray looking down −z through (x, y).
    fn down(x: f64, y: f64) -> Ray {
        Ray::new(Point3::new(x, y, 10.0), -Point3::Z, ORTHO).unwrap()
    }

    #[test]
    fn a_gizmo_with_a_length_is_that_long_however_near() {
        use crate::handles::Handle;
        use crate::handles::shape::Shape;
        let g: Handle<Pose> = gizmo().with_length(5.0).into();
        for pixel in [0.001, 0.1] {
            let arrows: Vec<f64> = g
                .pieces(pixel, Point3::Z, GizmoKind::Move)
                .iter()
                .filter_map(|p| match p.shape {
                    Shape::Arrow(a, b) => Some(a.distance(b)),
                    _ => None,
                })
                .collect();
            assert_eq!(arrows.len(), 3);
            assert!(arrows.iter().all(|l| (l - 5.0).abs() < 1e-12), "{arrows:?}");
        }
    }

    #[test]
    fn arrows_translate_and_rings_rotate() -> anyhow::Result<()> {
        let drag = |part, from: &Ray, to: &Ray| Gizmo::<Pose>::moved(gizmo().pose, part, from, to);
        let x = GizmoPart::Translate(Axis::X);
        let pose = drag(x, &down(0.5, 0.0), &down(2.5, 0.0));
        let pose = pose.ok_or_else(|| anyhow::anyhow!("no translation"))?;
        assert!(
            pose.translation()
                .abs_diff_eq(Point3::new(2.0, 0.0, 1.0), 1e-12)
        );

        let z = GizmoPart::Rotate(Axis::Z);
        let pose = drag(z, &down(1.0, 0.0), &down(0.0, 1.0));
        let pose = pose.ok_or_else(|| anyhow::anyhow!("no rotation"))?;
        assert!(pose.translation().abs_diff_eq(Point3::Z, 1e-12));
        assert!(pose.rotation().abs_diff_eq(rotation_z(FRAC_PI_2), 1e-12));

        // The center knob follows the pointer in the plane facing it.
        let free = drag(GizmoPart::Free, &down(0.0, 0.0), &down(1.0, 2.0));
        let free = free.ok_or_else(|| anyhow::anyhow!("no free move"))?;
        assert!(
            free.translation()
                .abs_diff_eq(Point3::new(1.0, 2.0, 1.0), 1e-12)
        );

        // The square across z moves in the plane z = 1, wherever the
        // pointer goes in it (seen from the side, at a slant too).
        let slant = |x: f64| {
            Ray::new(
                Point3::new(x, -10.0, 11.0),
                Point3::new(0.0, 1.0, -1.0),
                ORTHO,
            )
            .unwrap()
        };
        let moved = drag(GizmoPart::Plane(Axis::Z), &slant(0.0), &slant(2.0));
        let moved = moved.ok_or_else(|| anyhow::anyhow!("no move in the plane"))?;
        assert!(
            moved
                .translation()
                .abs_diff_eq(Point3::new(2.0, 0.0, 1.0), 1e-9)
        );

        // The outer ring scales by how much farther out the pointer is; a
        // bar by how much farther along it.
        let at = gizmo().pose;
        let by = |part, held, from: &Ray, to: &Ray| {
            Gizmo::<Pose>::factor(at, part, from, to, held).unwrap_or(f64::NAN)
        };
        let near = |got: f64, wanted: f64| assert!((got - wanted).abs() < 1e-12, "{got}");
        near(
            by(GizmoPart::Scale, true, &down(1.0, 0.0), &down(1.5, 0.0)),
            1.5,
        );
        let bar = GizmoPart::Stretch(Axis::X);
        near(by(bar, true, &down(1.0, 0.0), &down(2.0, 5.0)), 2.0);
        near(by(bar, true, &down(1.0, 0.0), &down(-1.0, 0.0)), 0.0);
        // (Nothing held: as far from the middle as seen.)
        near(by(bar, false, &down(1.0, 0.0), &down(0.0, 3.0)), 3.0);
        assert_eq!(bar.factors(2.0), Point3::new(2.0, 1.0, 1.0));
        assert_eq!(
            GizmoPart::StretchPlane(Axis::X).factors(2.0),
            Point3::new(1.0, 2.0, 2.0)
        );
        Ok(())
    }

    #[test]
    fn a_ring_seen_from_the_side_turns_as_the_pointer_goes_along_it() {
        let at = gizmo().pose;
        let turned = |part, reach, from: &Ray, to: &Ray| {
            Gizmo::<Pose>::angle(at, part, from, to, reach).map(|(_, angle)| angle)
        };
        // Seen from above, the ring about x is a line along y: its front
        // goes the way of −y.
        let x = GizmoPart::Rotate(Axis::X);
        let along = turned(x, Some(2.0), &down(0.0, 0.0), &down(0.0, -1.0));
        assert!(along.is_some_and(|a| (a - 0.5).abs() < 1e-12), "{along:?}");
        // Turned about the way the eye looks, and from the keyboard, it is
        // how the pointer goes round on the screen.
        for (part, reach) in [(GizmoPart::Turn, Some(2.0)), (x, None)] {
            let round = turned(part, reach, &down(1.0, 0.0), &down(0.0, 1.0));
            assert!(round.is_some_and(|a| (a - FRAC_PI_2).abs() < 1e-12));
        }
    }
}
