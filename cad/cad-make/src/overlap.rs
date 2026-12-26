//! Whether the parts of an assembly stand in one another where they
//! are placed: what no assembly instruction's way in tells (a part goes
//! in freely and then sits in another's material).
//!
//! Looked for by points: of each solid its edges, a point every few
//! millimetres, and the middle of each face, asked of every other
//! solid near it whether it holds them — deeper than `margin`, so that
//! faces that touch, a press fit, and a screw's thread in the bore
//! tapped for it are no overlap. What is found is found; a part wholly
//! inside another's material, or a bar through a wall met by none of
//! its points, is not. The assembly's cables are looked at as well: see
//! [`workpiece_ops_cable::through`].

use workpiece_core::math::Point3;
use workpiece_core::{Pose, World};

/// One solid of an assembly, where it is placed.
struct Placed {
    name: String,
    /// The placed part it is of: the path of its instances.
    part: String,
    pose: Pose,
    solid: workpiece_boolean::Solid,
    lo: Point3,
    hi: Point3,
    points: Vec<Point3>,
    /// Gives way (an O-ring, a retaining ring), or is threaded (a
    /// screw, a nut, a pushrod's end): what it stands in by design is no
    /// overlap.
    soft: bool,
    threaded: bool,
    /// How deep the threads of its part are cut, the deepest.
    thread: f64,
}

/// Two solids of which one stands in the other.
pub struct Overlap {
    pub a: String,
    pub b: String,
    /// How many of the points looked at are inside the other.
    pub points: usize,
    /// One of them, in the assembly.
    pub at: Point3,
}

fn walk(world: &World, path: &str, pose: Pose, soft: bool, threaded: bool, out: &mut Vec<Placed>) {
    let designation = world.designation.as_deref().unwrap_or_default();
    let soft = soft || designation.starts_with("O-ring") || designation.contains("retaining ring");
    let threaded = threaded
        || ["screw", "nut", "bolt", "stud", "pushrod"]
            .iter()
            .any(|w| designation.to_lowercase().contains(w));
    let topo = &world.topo;
    for (id, body) in topo.bodies().iter() {
        if body.kind != workpiece_core::world::topo::BodyKind::Solid {
            continue;
        }
        let (Some(name), Ok(solid)) = (topo.name_of(id), workpiece_boolean::read(topo, id)) else {
            continue;
        };
        let mut points = Vec::new();
        for edge in &solid.edges {
            let (a, b) = edge.range;
            let at = |k: usize, of: usize| edge.point(a + (b - a) * k as f64 / of as f64);
            let length: f64 = (0..8).map(|k| at(k, 8).distance(at(k + 1, 8))).sum();
            let steps = ((length / 3.0).ceil() as usize).clamp(2, 48);
            points.extend((0..=steps).map(|k| pose.transform_point(at(k, steps))));
        }
        // (A face's middle where it is on the face: not in the hole
        // of a ring, nor on the axis of a bore.)
        let reach = points
            .iter()
            .fold(0.0f64, |m, p: &Point3| m.max(p.length()))
            .max(1.0);
        for f in 0..solid.faces.len() {
            let middle = workpiece_shape::on::middle(&solid, f).0;
            if workpiece_boolean::lies_on(&solid, f, middle, reach * 1e-6) {
                points.push(pose.transform_point(middle));
            }
        }
        if points.is_empty() {
            continue;
        }
        let lo = points
            .iter()
            .fold(Point3::splat(f64::INFINITY), |m, p| m.min(*p));
        let hi = points
            .iter()
            .fold(Point3::splat(f64::NEG_INFINITY), |m, p| m.max(*p));
        out.push(Placed {
            name: if path.is_empty() {
                name.to_owned()
            } else {
                format!("{path} › {name}")
            },
            part: path.to_owned(),
            pose,
            solid,
            lo,
            hi,
            points,
            soft,
            threaded,
            thread: world
                .threads
                .values()
                .map(|t| (t.major - t.minor) / 2.0)
                .fold(0.0, f64::max),
        });
    }
    for (name, instance) in &world.instances {
        let inner = if path.is_empty() {
            name.clone()
        } else {
            format!("{path}/{name}")
        };
        let (r, t) = (
            pose.rotation() * instance.pose.rotation(),
            pose.transform_point(instance.pose.translation()),
        );
        walk(
            &instance.world,
            &inner,
            Pose::from_rotation_translation(r, t),
            soft,
            threaded,
            out,
        );
    }
}

/// The solids of `world` that stand in one another deeper than
/// `margin`, where they are placed (not two bodies of one part).
pub fn overlaps(world: &World, margin: f64) -> Vec<Overlap> {
    let mut placed = Vec::new();
    walk(world, "", Pose::IDENTITY, false, false, &mut placed);
    let holders: Vec<workpiece_boolean::Holder<'_>> = placed
        .iter()
        .map(|p| workpiece_boolean::Holder::new(&p.solid))
        .collect();
    let mut found = Vec::new();
    for i in 0..placed.len() {
        for j in 0..placed.len() {
            let (a, b) = (&placed[i], &placed[j]);
            if i == j || a.part == b.part || a.soft || b.soft {
                continue;
            }
            if a.lo.cmpgt(b.hi).any() || b.lo.cmpgt(a.hi).any() {
                continue;
            }
            // (A thread stands in its tapped bore as deep as it is cut.)
            let margin = if a.threaded || b.threaded {
                margin
                    .max(0.08 * (a.hi - a.lo).min_element().min((b.hi - b.lo).min_element()) + 0.3)
            } else {
                margin
            };
            // (A thread cut on a made part too: in the bore tapped for
            // it as deep as the thread.)
            let margin = margin.max(match a.thread.max(b.thread) {
                deep if deep > 0.0 => deep + 0.05,
                _ => 0.0,
            });
            let back = b.pose.inverse();
            let deep = |p: Point3| {
                let q = back.transform_point(p);
                holders[j].holds(q) == Some(true)
                    && [Point3::X, Point3::Y, Point3::Z]
                        .iter()
                        .flat_map(|d| [*d * margin, *d * -margin])
                        .all(|d| holders[j].holds(q + d) == Some(true))
            };
            let inside: Vec<Point3> = a
                .points
                .iter()
                .copied()
                .filter(|p| p.cmpge(b.lo).all() && p.cmple(b.hi).all() && deep(*p))
                .collect();
            if let Some(at) = inside.first() {
                // (Each pair once: the one with more points in the other.)
                if let Some(k) = found
                    .iter()
                    .position(|o: &Overlap| o.a == b.name && o.b == a.name)
                {
                    if found[k].points >= inside.len() {
                        continue;
                    }
                    found.remove(k);
                }
                found.push(Overlap {
                    a: a.name.clone(),
                    b: b.name.clone(),
                    points: inside.len(),
                    at: *at,
                });
            }
        }
    }
    // The cables, as they lie: through a part, or through one another.
    for met in workpiece_ops_cable::through(world) {
        let b = match &met.with {
            workpiece_ops_cable::With::Body(part, body) => format!("{part} › {body}"),
            workpiece_ops_cable::With::Cable(name) => format!("cable {name}"),
        };
        found.push(Overlap {
            a: match met.plug {
                true => format!("cable {} (its connector)", met.cable),
                false => format!("cable {}", met.cable),
            },
            b,
            points: (met.length.round() as usize).max(1),
            at: met.at,
        });
    }
    found
}
