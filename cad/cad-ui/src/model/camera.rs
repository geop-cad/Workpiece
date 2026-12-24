//! The viewport's camera.

use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use workpiece_core::{Projection, Ray};

/// Pick tolerance in pixels.
pub const PICK_RADIUS_PX: f32 = 6.0;

/// How far out from the middle of the view, in half its size, going round
/// starts to roll the view (see [`Camera::arcball`]).
pub const ROLL_FROM: f32 = 0.45;
/// How far out going round only rolls it.
pub const ROLL_TO: f32 = 0.9;

/// The world's up direction: z up, with x forward (towards the viewer of
/// the front view) and y to the right.
pub const UP: Vec3 = Vec3::Z;

/// An orbit camera around `target` that turns freely like a trackball, as
/// in most CAD programs: no direction stays up, and moving the pointer in
/// circles near the edge of the view rolls what is seen with it (see
/// [`Camera::arcball`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// What the camera looks at and orbits.
    pub target: Vec3,
    /// Turns the camera's axes (x right, y up, z towards the eye) into the
    /// world's.
    pub rotation: Quat,
    /// From the target to the eye.
    pub distance: f32,
    /// Vertical field of view, radians. Orthographic views show what a
    /// perspective view shows at the target.
    pub fov_y: f32,
    /// Parallel projection instead of perspective.
    pub orthographic: bool,
}

impl Default for Camera {
    fn default() -> Self {
        // From the front (+x) right (+y), above.
        let back = Vec3::new(1.3, 1.0, 0.9);
        Self {
            target: Vec3::ZERO,
            rotation: orientation(back, UP),
            distance: 300.0,
            fov_y: 40f32.to_radians(),
            orthographic: true,
        }
    }
}

/// The rotation of a camera looking from `back` (towards the eye) with
/// `up`, or what is nearest to it, up on the screen.
fn orientation(back: Vec3, up: Vec3) -> Quat {
    let back = back.normalize_or(UP);
    let mut up = up - back * up.dot(back);
    if up.length_squared() < 1e-8 {
        up = back.any_orthonormal_vector();
    }
    let up = up.normalize();
    Quat::from_mat3(&Mat3::from_cols(up.cross(back), up, back)).normalize()
}

/// How long the camera takes to a new view, in seconds.
pub const TRANSITION_SECONDS: f32 = 0.25;

/// The field of view an orthographic camera counts as while it turns
/// into a perspective one (or back): a perspective camera this narrow,
/// far away, shows almost the same.
const NARROW: f32 = 0.02;

/// The camera on its way from one view to another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    /// Where it started.
    pub from: Camera,
    /// Where it is going.
    pub to: Camera,
    /// How far it is, from 0 to 1.
    pub progress: f32,
}

impl Transition {
    /// The camera as it is now: eased in and out.
    pub fn camera(&self) -> Camera {
        let t = self.progress.clamp(0.0, 1.0);
        Camera::blend(&self.from, &self.to, t * t * (3.0 - 2.0 * t))
    }
}

impl Camera {
    /// The camera `t` of the way (0 to 1) from `from` to `to`: the target
    /// moves straight, the view turns the short way, and the size of
    /// what is seen at the target changes evenly. Between perspective and
    /// orthographic, the field of view narrows (or widens) while the
    /// camera moves away (or in), so what is at the target keeps its
    /// size: a dolly zoom.
    pub fn blend(from: &Camera, to: &Camera, t: f32) -> Camera {
        if t >= 1.0 {
            return *to;
        }
        let height = libm::expf(
            libm::logf(from.view_height()) * (1.0 - t) + libm::logf(to.view_height()) * t,
        );
        let half = |c: &Camera| {
            if c.orthographic {
                NARROW / 2.0
            } else {
                c.fov_y / 2.0
            }
        };
        let mut camera = Camera {
            target: from.target.lerp(to.target, t),
            rotation: from.rotation.slerp(to.rotation, t).normalize(),
            ..*to
        };
        if from.orthographic != to.orthographic || (!to.orthographic && from.fov_y != to.fov_y) {
            let tan = libm::expf(
                libm::logf(libm::tanf(half(from))) * (1.0 - t)
                    + libm::logf(libm::tanf(half(to))) * t,
            );
            camera.fov_y = 2.0 * libm::atanf(tan);
            camera.orthographic = false;
        }
        camera.distance = height / (2.0 * libm::tanf(camera.fov_y / 2.0));
        camera
    }

    /// The same view (what is looked at, from where, and how much of it
    /// shows) with the projection of `like`: what a camera caught between
    /// two projections settles to.
    #[must_use]
    pub fn settled(&self, like: &Camera) -> Camera {
        Camera {
            fov_y: like.fov_y,
            orthographic: like.orthographic,
            distance: self.view_height() / (2.0 * libm::tanf(like.fov_y / 2.0)),
            ..*self
        }
    }

    /// The same camera looking at `target` from direction `back`, with
    /// `up` (or what is nearest to it) up on the screen.
    #[must_use]
    pub fn facing(&self, target: Vec3, back: Vec3, up: Vec3) -> Camera {
        Camera {
            target,
            rotation: orientation(back, up),
            ..*self
        }
    }

    /// Where the camera is.
    pub fn eye(&self) -> Vec3 {
        self.target + self.distance * self.back()
    }

    /// The screen's right direction in the world.
    pub fn right(&self) -> Vec3 {
        self.rotation * Vec3::X
    }

    /// The screen's up direction in the world.
    pub fn up(&self) -> Vec3 {
        self.rotation * Vec3::Y
    }

    /// Unit vector from the target towards the eye.
    pub fn back(&self) -> Vec3 {
        self.rotation * Vec3::Z
    }

    /// Height of the view at the target, in world units.
    pub fn view_height(&self) -> f32 {
        2.0 * self.distance * libm::tanf(self.fov_y / 2.0)
    }

    /// World to OpenGL clip space (depth −1..1) for a viewport of
    /// `aspect` (width over height).
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = glam::camera::rh::view::look_at_mat4(self.eye(), self.target, self.up());
        use glam::camera::rh::proj::opengl as proj;
        let aspect = aspect.max(1e-3);
        // Depth ranges no deeper than needed, for depth precision: lines
        // are drawn a fixed fraction of it in front of their faces.
        let proj = if self.orthographic {
            let (h, depth) = (self.view_height() / 2.0, self.distance * 10.0);
            proj::orthographic(-h * aspect, h * aspect, -h, h, -depth, depth)
        } else {
            proj::perspective(
                self.fov_y,
                aspect,
                self.distance * 0.05,
                self.distance * 20.0,
            )
        };
        proj * view
    }

    /// The pick ray through `position` in a viewport of `size` (pixels,
    /// origin top left), [`PICK_RADIUS_PX`] wide.
    pub fn ray(&self, position: Vec2, size: Vec2) -> Option<Ray> {
        let size = size.max(Vec2::ONE);
        let ndc = Vec2::new(
            2.0 * position.x / size.x - 1.0,
            1.0 - 2.0 * position.y / size.y,
        );
        let inverse = self.view_proj(size.x / size.y).inverse();
        let near = inverse.project_point3(ndc.extend(-1.0));
        let far = inverse.project_point3(ndc.extend(1.0));
        let pixel = PICK_RADIUS_PX / size.y;
        let (start, projection) = if self.orthographic {
            let radius = f64::from(pixel * self.view_height());
            (near, Projection::Orthographic { radius })
        } else {
            let slope = f64::from(pixel * 2.0 * libm::tanf(self.fov_y / 2.0));
            (self.eye(), Projection::Perspective { slope })
        };
        Ray::new(start.as_dvec3(), (far - near).as_dvec3(), projection)
    }

    /// Orbits by a pointer movement of `delta` pixels, as if dragging the
    /// scene like a trackball.
    pub fn orbit(&mut self, delta: Vec2) {
        const SPEED: f32 = 0.007;
        let angle = delta.length() * SPEED;
        if angle <= 0.0 {
            return;
        }
        let axis = (self.up() * delta.x + self.right() * delta.y).normalize();
        self.rotation = (Quat::from_axis_angle(axis, -angle) * self.rotation).normalize();
    }

    /// Turns by a pointer moved from `from` to `to` (pixels from the
    /// view's top left corner) in a view `size` pixels large, as CAD
    /// programs do: across the middle of the view it orbits as
    /// [`orbit`](Self::orbit) does; going round near the edge it rolls
    /// what is seen the way the pointer goes round (clockwise, the camera
    /// the other way), by as far as it went round. Between the two, the
    /// pointer's way round rolls the more the farther out it is (none
    /// within [`ROLL_FROM`] of the half size, all from [`ROLL_TO`]).
    pub fn arcball(&mut self, from: Vec2, to: Vec2, size: Vec2) {
        let half = 0.5 * size.x.min(size.y).max(1.0);
        let middle = size / 2.0;
        let (v0, v1) = (from - middle, to - middle);
        let out = 0.5 * (v0.length() + v1.length()) / half;
        let t = ((out - ROLL_FROM) / (ROLL_TO - ROLL_FROM)).clamp(0.0, 1.0);
        let weight = t * t * (3.0 - 2.0 * t);
        // How far round the middle it went: clockwise as seen (the
        // screen's y goes down) positive.
        let round = libm::atan2f(v0.perp_dot(v1), v0.dot(v1));
        let delta = to - from;
        // The part of the move round the middle rolls; the rest orbits.
        let tangent = v0.perp().normalize_or_zero();
        let along = tangent * delta.dot(tangent) * weight;
        if round.is_finite() && weight > 0.0 {
            self.roll(round * weight);
        }
        self.orbit(delta - along);
    }

    /// Turns what is seen about the line of sight by `angle` radians,
    /// clockwise as seen: the camera rolls the other way.
    pub fn roll(&mut self, angle: f32) {
        self.rotation = (Quat::from_axis_angle(self.back(), angle) * self.rotation).normalize();
    }

    /// Turns what is seen about the world's up by `angle` radians,
    /// clockwise as seen from where the eye is (from above, or from
    /// below): how a turntable takes two fingers turned on the screen.
    pub fn swivel(&mut self, angle: f32) {
        let above = if self.back().dot(UP) < 0.0 { -1.0 } else { 1.0 };
        self.rotation = (Quat::from_axis_angle(UP, above * angle) * self.rotation).normalize();
    }

    /// Orbits by a pointer movement of `delta` pixels like a turntable:
    /// across turns about the world's up (z), up and down tilts towards
    /// or away from it, no further than looking straight down or up. The
    /// view stays upright (a roll it had is levelled out).
    pub fn turntable(&mut self, delta: Vec2) {
        const SPEED: f32 = 0.007;
        use std::f32::consts::FRAC_PI_2;
        let (back, up) = (self.back(), self.up());
        let elevation = libm::asinf(back.dot(UP).clamp(-1.0, 1.0));
        // Which way the eye lies seen from above: for an upright camera
        // `back` cos e - `up` sin e, which holds looking straight down too.
        let (sin, cos) = libm::sincosf(elevation);
        let heading = back * cos - up * sin;
        let heading = Vec3::new(heading.x, heading.y, 0.0).normalize_or(Vec3::X);
        let heading = Quat::from_axis_angle(UP, -delta.x * SPEED) * heading;
        let elevation = (elevation + delta.y * SPEED).clamp(-FRAC_PI_2, FRAC_PI_2);
        let (sin, cos) = libm::sincosf(elevation);
        let back = heading * cos + UP * sin;
        let up = UP * cos - heading * sin;
        self.rotation = Quat::from_mat3(&Mat3::from_cols(up.cross(back), up, back)).normalize();
    }

    /// Moves the view with the pointer by `delta` pixels, in a viewport
    /// `height` pixels tall.
    pub fn pan(&mut self, delta: Vec2, height: f32) {
        let pixel = self.view_height() / height.max(1.0);
        self.target += (self.up() * delta.y - self.right() * delta.x) * pixel;
    }

    /// Zooms by a scroll of `delta` (positive is closer).
    pub fn zoom(&mut self, delta: f32) {
        self.distance = (self.distance * libm::expf(-delta * 0.0015)).clamp(0.05, 10_000.0);
    }

    /// The size of a pixel in model units at `at`, in a viewport `height`
    /// pixels tall.
    pub fn pixel_size(&self, at: Vec3, height: f32) -> f32 {
        let height = height.max(1.0);
        if self.orthographic {
            self.view_height() / height
        } else {
            let depth = (at - self.eye())
                .dot(-self.back())
                .max(self.distance * 0.05);
            2.0 * depth * libm::tanf(self.fov_y / 2.0) / height
        }
    }

    /// Back to the starting view, keeping the projection: from the
    /// starting side, onto all of what lies between `extent`'s corners
    /// if there is anything (with room around it), else onto the origin.
    pub fn home(&mut self, extent: Option<(Vec3, Vec3)>) {
        *self = Self {
            orthographic: self.orthographic,
            ..Self::default()
        };
        if let Some((lo, hi)) = extent {
            let across = (hi - lo).length();
            if across > 0.0 {
                self.target = (lo + hi) / 2.0;
                self.distance = across * 0.75 / libm::tanf(self.fov_y / 2.0);
            }
        }
    }

    /// Looks at the target from direction `back`, keeping the distance:
    /// with z up, or for views along z (from the top, from below) with
    /// the world's axis (x or y, either way) nearest the screen's up now
    /// up: the view square to the axes.
    pub fn look_from(&mut self, back: Vec3) {
        let back = back.normalize_or(UP);
        let up = if back.cross(UP).length_squared() > 1e-6 {
            UP
        } else {
            let now = self.up();
            [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y]
                .into_iter()
                .max_by(|a, b| a.dot(now).total_cmp(&b.dot(now)))
                .unwrap_or(Vec3::X)
        };
        self.rotation = orientation(back, up);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transitions_keep_the_size_of_what_is_at_the_target() {
        let from = Camera::default();
        let mut to = from;
        to.orthographic = false;
        to.look_from(Vec3::Z);
        let mut transition = Transition {
            from,
            to,
            progress: 0.0,
        };
        assert_eq!(transition.camera().rotation, from.rotation);
        for step in 0..=10 {
            transition.progress = step as f32 / 10.0;
            let camera = transition.camera();
            // The same height at the target all the way: a dolly zoom.
            assert!((camera.view_height() - from.view_height()).abs() < 1e-3);
            assert!(camera.distance.is_finite() && camera.distance > 0.0);
        }
        assert_eq!(transition.camera(), to);
        // Halfway, it looks from between the two directions.
        transition.progress = 0.5;
        let back = transition.camera().back();
        assert!(back.dot(from.back()) > 0.5 && back.dot(to.back()) > 0.5);
    }

    #[test]
    fn the_turntable_keeps_the_view_upright() {
        let mut camera = Camera::default();
        // (Rolled by the trackball first: the turntable levels it.)
        camera.orbit(Vec2::new(40.0, -25.0));
        for delta in [[120.0, 0.0], [0.0, 80.0], [-300.0, 45.0], [10.0, -500.0]] {
            camera.turntable(Vec2::from(delta));
            // Screen right is level, and up is never upside down.
            assert!(camera.right().z.abs() < 1e-5, "{:?}", camera.right());
            assert!(camera.up().z >= -1e-5, "{:?}", camera.up());
            assert!((camera.rotation.length() - 1.0).abs() < 1e-5);
        }
        // Across turns about z only: the height of the eye stays.
        let height = camera.back().z;
        camera.turntable(Vec2::new(200.0, 0.0));
        assert!((camera.back().z - height).abs() < 1e-5);
    }

    #[test]
    fn the_turntable_stops_at_straight_down_and_turns_on_from_there() {
        let mut camera = Camera::default();
        camera.turntable(Vec2::new(0.0, 10_000.0));
        assert!(camera.back().abs_diff_eq(UP, 1e-5), "{:?}", camera.back());
        // From the top view, a turn across spins it, and a tilt back
        // comes down on the side it was going to.
        let up = camera.up();
        camera.turntable(Vec2::new(0.0, 0.0));
        assert!(
            camera.up().abs_diff_eq(up, 1e-5),
            "no jump: {:?}",
            camera.up()
        );
        camera.turntable(Vec2::new(100.0, 0.0));
        assert!(camera.back().abs_diff_eq(UP, 1e-5));
        assert!(camera.up().dot(up) < 0.9);
        camera.turntable(Vec2::new(0.0, -100.0));
        assert!(camera.back().z < 0.9 && camera.right().z.abs() < 1e-5);
        // From the top view looked at as the cube sends it (screen up
        // along y), tilting down neither jumps nor rolls.
        let mut top = Camera::default();
        top.look_from(UP);
        let up = top.up();
        top.turntable(Vec2::new(0.0, -1.0));
        assert!(top.up().dot(up) > 0.99, "{:?} from {up:?}", top.up());
    }

    #[test]
    fn the_top_view_is_square_to_the_axes() {
        // Turned a little about z, then looked at from the top: up on
        // the screen is the world's axis nearest it, exactly.
        let mut camera = Camera::default();
        camera.look_from(Vec3::new(1.0, 0.2, 0.0));
        camera.roll(0.3);
        camera.look_from(UP);
        let up = camera.up();
        let axes = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y];
        assert!(axes.iter().any(|a| a.distance(up) < 1e-5), "{up}");
        assert!(camera.back().distance(UP) < 1e-5);
    }

    #[test]
    fn the_arcball_tilts_with_the_pointer_and_rolls_the_way_it_goes_round() {
        let size = Vec2::new(800.0, 600.0);
        // Dragged right across the middle: as the trackball turns.
        let mut ball = Camera::default();
        let mut trackball = Camera::default();
        ball.arcball(Vec2::new(400.0, 300.0), Vec2::new(402.0, 300.0), size);
        trackball.orbit(Vec2::new(2.0, 0.0));
        assert!(ball.rotation.angle_between(trackball.rotation) < 1e-3);
        // Round near the rim clockwise (as seen; y goes down the screen):
        // what is seen turns clockwise, the camera's right turns
        // counter-clockwise as seen, by as far as the pointer went round.
        let mut camera = Camera::default();
        let (right, back) = (camera.right(), camera.back());
        let middle = size / 2.0;
        let mut at = middle + Vec2::new(280.0, 0.0);
        let steps = 90;
        let total = std::f32::consts::FRAC_PI_2;
        for k in 1..=steps {
            let a = total * k as f32 / steps as f32;
            let next = middle + Vec2::new(libm::cosf(a), libm::sinf(a)) * 280.0;
            camera.arcball(at, next, size);
            at = next;
        }
        assert!(camera.back().distance(back) < 0.05, "it rolls, not tilts");
        let turned = libm::atan2f(
            camera.right().cross(right).dot(back),
            camera.right().dot(right),
        );
        assert!(turned < 0.0, "the camera rolls counter-clockwise: {turned}");
        assert!((turned.abs() - total).abs() < 0.2, "{turned}");
    }

    #[test]
    fn the_center_ray_hits_the_target() {
        for orthographic in [true, false] {
            let camera = Camera {
                orthographic,
                ..Camera::default()
            };
            let size = Vec2::new(800.0, 600.0);
            let ray = camera.ray(size / 2.0, size).expect("a ray");
            let t = ray.direction().dot(camera.target.as_dvec3() - ray.start());
            assert!(ray.at(t).distance(camera.target.as_dvec3()) < 1e-3);
        }
    }
}
