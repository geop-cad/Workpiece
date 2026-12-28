//! Edges given by a few of their points.
//!
//! Where two surfaces meet along no simple curve, a file may give the
//! edge there as straight pieces from point to point: the points are on
//! both surfaces, what is between them is not. The edge is where the
//! surfaces meet. So it is followed there, through the same points.

use workpiece_core::math::Point3;
use workpiece_core::world::topo::Curve3;

use crate::geometry::{SurfaceKind, near};

/// How often a stretch is halved at most.
const HALVINGS: usize = 12;

/// The edge between `a` and `b` that `points` are of: where the two
/// meet, or, where they do not quite, a smooth curve through the points,
/// if it keeps nearer to both than the straight pieces do. `None` where
/// those are as good.
pub(crate) fn edge(
    points: &[Point3],
    between: [&SurfaceKind; 2],
    size: f64,
    tol: f64,
) -> Option<Curve3> {
    // How far a stretch strays from the two, seen at a few places.
    let off = |p: Point3| {
        between
            .iter()
            .map(|s| beside(s, p, size).map_or(f64::INFINITY, |b| b.0.distance(p)))
            .fold(0.0, f64::max)
    };
    const PLACES: [f64; 3] = [0.25, 0.5, 0.75];
    let straight = points
        .windows(2)
        .flat_map(|w| PLACES.map(|s| off(w[0].lerp(w[1], s))))
        .fold(0.0, f64::max);
    if straight <= tol * 16.0 {
        return None;
    }
    follow(points, between, size, tol).or_else(|| {
        let curve = smooth(points, between, size)?;
        let knots = curve.knots();
        let strays = knots
            .windows(2)
            .filter(|w| w[1] > w[0])
            .flat_map(|w| PLACES.map(|s| off(curve.point_at(w[0] + (w[1] - w[0]) * s))))
            .fold(0.0, f64::max);
        (strays < straight / 2.0).then_some(curve)
    })
}

/// The way the line where `a` and `b` meet runs at `p`, towards `ahead`:
/// none where they touch each other.
fn run(p: Point3, [a, b]: [&SurfaceKind; 2], ahead: Point3, size: f64) -> Option<Point3> {
    let (na, nb) = (beside(a, p, size)?.1, beside(b, p, size)?.1);
    let way = na.cross(nb);
    if way.length() < 1e-2 {
        return None;
    }
    let way = way.normalize();
    let along = way.dot(ahead) / ahead.length();
    (along.abs() > 0.2).then(|| way * along.signum())
}

/// A smooth curve through `points`: along where `between` meet at each,
/// or else the way the points beside it say.
fn smooth(points: &[Point3], between: [&SurfaceKind; 2], size: f64) -> Option<Curve3> {
    let n = points.len();
    let mut nodes = Vec::with_capacity(n);
    let mut t = 0.0;
    for k in 0..n {
        let before = (k > 0).then(|| points[k] - points[k - 1]);
        let after = (k + 1 < n).then(|| points[k + 1] - points[k]);
        // The parabola's through three points: at the ends, that of the
        // first three or the last.
        let bend = |a: Point3, b: Point3, end: f64| {
            let (h, g) = (a.length(), b.length());
            let (da, db) = (a / h, b / g);
            da + (db - da) * (h / (h + g)) * end
        };
        let way = match (before, after) {
            (Some(a), Some(b)) => bend(a, b, 1.0),
            (None, Some(b)) if n > 2 => {
                let next = points[2] - points[1];
                bend(b, next, -1.0)
            }
            (Some(a), None) if n > 2 => {
                let last = points[k - 1] - points[k - 2];
                -bend(-a, -last, -1.0)
            }
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return None,
        };
        let way = run(points[k], between, way, size).or_else(|| way.try_normalize())?;
        t += before.map_or(0.0, Point3::length);
        nodes.push((t, points[k], way));
    }
    Curve3::hermite(&nodes)
}

/// The curve through `points` along which `a` and `b` meet, within
/// `tol` of both. `None` where it is no such curve: a point is not on
/// both, or the way between two cannot be followed.
fn follow(points: &[Point3], [a, b]: [&SurfaceKind; 2], size: f64, tol: f64) -> Option<Curve3> {
    // (A point for the search to start from is anywhere near.)
    let reach = size;
    let onto = |p: Point3| -> Option<Point3> {
        let mut p = p;
        for _ in 0..40 {
            let (qa, na) = beside(a, p, reach)?;
            let (qb, nb) = beside(b, p, reach)?;
            let (da, db) = ((qa - p).dot(na), (qb - p).dot(nb));
            if qa.distance(p).max(qb.distance(p)) <= tol {
                return Some(p);
            }
            // Where the planes that touch the two there meet; or,
            // where the surfaces touch each other, between them.
            let across = na.dot(nb);
            let square = 1.0 - across * across;
            p += if square > 1e-6 {
                (na * (da - across * db) + nb * (db - across * da)) / square
            } else {
                (qa + qb) / 2.0 - p
            };
        }
        None
    };
    let on = |p: Point3| {
        let off = |s| beside(s, p, reach).is_some_and(|(q, _)| q.distance(p) <= size * 1e-6);
        off(a) && off(b)
    };
    if points.len() < 2 || !points.iter().all(|p| on(*p)) {
        return None;
    }
    // The way it runs at a point on both.
    let way = |p: Point3, ahead: Point3| -> Option<Point3> {
        if let Some(way) = run(p, [a, b], ahead, size) {
            return Some(way);
        }
        let step = ahead * 1e-3;
        let run = onto(p + step)? - onto(p - step)?;
        (run.dot(ahead) > 0.0).then(|| run.normalize())
    };
    // Between two points that are on both, halved until a cubic through
    // what is there keeps to the surfaces.
    struct Node {
        t: f64,
        p: Point3,
        d: Point3,
    }
    let mut nodes: Vec<Node> = Vec::new();
    let mut t = 0.0;
    for w in points.windows(2) {
        if w[0].distance(w[1]) <= tol {
            return None;
        }
        let mut waiting = vec![(w[1], 0)];
        let mut from = w[0];
        let mut d0 = way(from, w[1] - from)?;
        if nodes.is_empty() {
            nodes.push(Node { t, p: from, d: d0 });
        }
        while let Some((to, halved)) = waiting.pop() {
            let over = to - from;
            let h = over.length();
            let d1 = way(to, over)?;
            // The cubic's points a quarter, a half and three quarters
            // along.
            let good = [0.25, 0.5, 0.75].into_iter().all(|s: f64| {
                let (r, s2) = (1.0 - s, s * s);
                let q = from * (r * r * (1.0 + 2.0 * s))
                    + to * (s2 * (3.0 - 2.0 * s))
                    + d0 * (h * s * r * r)
                    - d1 * (h * s2 * r);
                let off = |k| beside(k, q, reach).map_or(f64::INFINITY, |b| b.0.distance(q));
                off(a).max(off(b)) <= tol * 16.0
            });
            if good {
                t += h;
                nodes.push(Node { t, p: to, d: d1 });
                (from, d0) = (to, d1);
                continue;
            }
            if halved == HALVINGS {
                return None;
            }
            let middle = onto(from.midpoint(to))?;
            // (Not somewhere else where the two meet.)
            if middle.distance(from).max(middle.distance(to)) > h * 0.9 {
                return None;
            }
            waiting.push((to, halved + 1));
            waiting.push((middle, halved + 1));
        }
    }
    let nodes: Vec<_> = nodes.into_iter().map(|n| (n.t, n.p, n.d)).collect();
    Curve3::hermite(&nodes)
}

/// The point of `surface` nearest to `p`, and its normal there.
fn beside(surface: &SurfaceKind, p: Point3, reach: f64) -> Option<(Point3, Point3)> {
    match surface {
        SurfaceKind::Plane(frame) => Some((p - frame.z * (p - frame.o).dot(frame.z), frame.z)),
        SurfaceKind::Turned { frame, profile } => {
            let (angle, rho, _) = frame.around(p);
            if rho <= 0.0 {
                return None;
            }
            let t = surface.along_profile(p)?;
            let (q, d) = profile.derivative_at(t);
            // The profile's point and its way, in its half plane.
            let (_, r, h) = frame.around(q);
            let e = q - frame.o;
            let (x, y) = (e.dot(frame.x), e.dot(frame.y));
            let out = if r > 0.0 {
                (x * d.dot(frame.x) + y * d.dot(frame.y)) / r
            } else {
                libm::hypot(d.dot(frame.x), d.dot(frame.y))
            };
            let up = d.dot(frame.z);
            let (s, c) = libm::sincos(angle);
            let radial = frame.x * c + frame.y * s;
            let normal = (radial * up - frame.z * out).try_normalize()?;
            Some((frame.o + radial * r + frame.z * h, normal))
        }
        SurfaceKind::Ring {
            frame,
            major,
            minor,
            ..
        }
        | SurfaceKind::Tube {
            frame,
            major,
            minor,
            ..
        } => {
            let (angle, _, _) = frame.around(p);
            let (s, c) = libm::sincos(angle);
            let centre = frame.o + (frame.x * c + frame.y * s) * *major;
            let normal = (p - centre).try_normalize()?;
            Some((centre + normal * *minor, normal))
        }
        SurfaceKind::Spline(surface) | SurfaceKind::Closed { surface, .. } => {
            let uv = near(surface, p, reach)?;
            let normal = surface.normal_at(uv).try_normalize()?;
            Some((surface.point_at(uv.x, uv.y), normal))
        }
    }
}
