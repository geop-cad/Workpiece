//! Where a ray of the pointer meets the parts of an assembly: the face
//! it hits first, and where.

use workpiece_core::math::Point3;
use workpiece_core::world::World;
use workpiece_core::{Pose, Ray};
use workpiece_rasterize::tessellate;

/// Where a ray met a face.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// The placed parts it is on, from the world the ray was cast in.
    pub instance: Vec<String>,
    /// The face, by its name in that part's world.
    pub face: String,
    /// Where, in that part's coordinates.
    pub at: Point3,
    /// The face's normal there, towards where the ray came from.
    pub normal: Point3,
    /// How far along the ray.
    pub t: f64,
}

/// Whether `ray` passes through the box `lo`–`hi`.
fn through(ray: &Ray, (lo, hi): (Point3, Point3)) -> bool {
    let (s, d) = (ray.start(), ray.direction());
    let (mut t0, mut t1) = (0.0_f64, f64::INFINITY);
    for k in 0..3 {
        if d[k].abs() < 1e-300 {
            if s[k] < lo[k] || s[k] > hi[k] {
                return false;
            }
            continue;
        }
        let (a, b) = ((lo[k] - s[k]) / d[k], (hi[k] - s[k]) / d[k]);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
        if t0 > t1 {
            return false;
        }
    }
    true
}

fn placed(ray: &Ray, pose: Pose) -> Option<Ray> {
    Ray::new(
        pose.transform_point(ray.start()),
        pose.transform_vector(ray.direction()),
        ray.projection(),
    )
}

/// The first face of `world` (or of what is placed in it) that `ray`
/// meets, in front of where it starts.
pub fn hit(world: &World, ray: &Ray) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    walk(world, ray, Pose::IDENTITY, &mut Vec::new(), &mut best);
    best
}

fn walk(world: &World, ray: &Ray, pose: Pose, path: &mut Vec<String>, best: &mut Option<Hit>) {
    // (The ray in this world's coordinates.)
    let Some(local) = placed(ray, pose.inverse()) else {
        return;
    };
    let topo = &world.topo;
    // (Known only once the ray comes near one of them.)
    let faces = std::cell::OnceCell::new();
    for (id, face) in topo.faces().iter() {
        let Some(surface) = topo.surface(face.surface) else {
            continue;
        };
        let points = surface.control_points();
        let Some(first) = points.first() else {
            continue;
        };
        let bounds = points
            .iter()
            .fold((*first, *first), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        if !through(&local, bounds) {
            continue;
        }
        let faces = faces.get_or_init(|| tessellate::Faces::of(topo));
        let Some(mesh) = faces.face(id) else {
            continue;
        };
        for ([a, b, c], _) in &mesh.triangles {
            let Some(t) = local.hit_triangle(*a, *b, *c) else {
                continue;
            };
            // (The same distance along the ray in every world: poses
            // are rigid.)
            if best.as_ref().is_some_and(|h| h.t <= t) {
                continue;
            }
            let Some(name) = topo.name_of(id) else {
                continue;
            };
            let mut normal = (*b - *a).cross(*c - *a).normalize_or_zero();
            if normal.dot(local.direction()) > 0.0 {
                normal = -normal;
            }
            *best = Some(Hit {
                instance: path.clone(),
                face: name.to_owned(),
                at: local.at(t),
                normal,
                t,
            });
        }
    }
    for (name, inst) in &world.instances {
        let here = pose * inst.pose;
        // (A placed part the ray passes by, skipped whole.)
        if let Some(inner) = placed(ray, here.inverse())
            && let Some(bounds) = inst.world.extent()
            && !through(&inner, bounds)
        {
            continue;
        }
        path.push(name.clone());
        walk(&inst.world, ray, here, path, best);
        path.pop();
    }
}
