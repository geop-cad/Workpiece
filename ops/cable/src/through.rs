//! What a cable runs through where it lies: the material of a placed
//! part, or another cable. A cable that lies against a face, or against
//! another in a bundle, is through neither.

use workpiece_core::math::Point3;
use workpiece_core::world::cable::{HullPiece, Laid, Through, across, placed_at, world_at};
use workpiece_core::world::topo::BodyKind;
use workpiece_core::{Pose, World};
use workpiece_rasterize::tessellate;

/// How much of its radius a cable may be pressed in by what it lies
/// against, and is not through it.
pub(crate) const GIVES: f64 = 0.25;

/// The ways round a cable it is tried.
pub(crate) const AROUND: [(f64, f64); 8] = {
    const D: f64 = std::f64::consts::FRAC_1_SQRT_2;
    [
        (1.0, 0.0),
        (D, D),
        (0.0, 1.0),
        (-D, D),
        (-1.0, 0.0),
        (-D, -D),
        (0.0, -1.0),
        (D, -D),
    ]
};

/// How far in a connector's hull is tried: what touches it, or is within
/// what its outline is simplified by, is not met.
const HULL_GIVES: f64 = 0.4;

/// Something a cable runs through.
#[derive(Debug, Clone, PartialEq)]
pub struct Met {
    /// The cable, by name (`part/name`, of one in a placed assembly).
    pub cable: String,
    /// What it runs through: a placed part (its path) and its body, or
    /// another cable.
    pub with: With,
    /// Whether it is the connector at its end that does.
    pub plug: bool,
    /// How much of its length does, in millimetres.
    pub length: f64,
    /// Where, first.
    pub at: Point3,
}

/// What a cable runs through.
#[derive(Debug, Clone, PartialEq)]
pub enum With {
    /// A body of a placed part: the part's path, and the body's name.
    Body(String, String),
    /// Another cable, by name.
    Cable(String),
}

impl Met {
    /// It in words, as of the cable.
    pub fn said(&self) -> String {
        let with = match &self.with {
            With::Body(part, body) if part.is_empty() => body.clone(),
            With::Body(part, _) => part.clone(),
            With::Cable(name) => format!("the cable {name}"),
        };
        let what = if self.plug {
            "its connector is in"
        } else {
            "it runs through"
        };
        format!(
            "{what} {with} at [{:.0}, {:.0}, {:.0}]: route it round",
            self.at.x, self.at.y, self.at.z
        )
    }
}

/// A solid that is placed, to ask what is in it.
pub(crate) struct Body {
    pub(crate) part: String,
    pub(crate) name: String,
    back: Pose,
    solid: workpiece_boolean::Solid,
    /// The triangles its faces are drawn of, in the assembly; none where one
    /// of them cannot be.
    pub(crate) skin: Option<Vec<[Point3; 3]>>,
    pub(crate) lo: Point3,
    pub(crate) hi: Point3,
}

pub(crate) fn bodies(world: &World, path: &str, pose: Pose, out: &mut Vec<Body>) {
    let topo = &world.topo;
    for (id, body) in topo.bodies().iter() {
        if body.kind != BodyKind::Solid {
            continue;
        }
        let (Some(name), Ok(solid)) = (topo.name_of(id), workpiece_boolean::read(topo, id)) else {
            continue;
        };
        let (mut lo, mut hi) = (
            Point3::splat(f64::INFINITY),
            Point3::splat(f64::NEG_INFINITY),
        );
        for edge in &solid.edges {
            let (a, b) = edge.range;
            for k in 0..=16 {
                let p = edge.point(a + (b - a) * f64::from(k) / 16.0);
                (lo, hi) = (lo.min(p), hi.max(p));
            }
        }
        // (A face may bulge past its edges.)
        for f in 0..solid.faces.len() {
            let p = workpiece_shape::on::middle(&solid, f).0;
            (lo, hi) = (lo.min(p), hi.max(p));
        }
        if lo.x > hi.x {
            continue;
        }
        let mut skin = Some(Vec::new());
        let faces = tessellate::Faces::of(topo);
        let uses = body.lumps.iter().filter_map(|&l| topo.lump(l));
        let uses = uses.flat_map(|l| &l.shells).filter_map(|&s| topo.shell(s));
        for used in uses.flat_map(|s| &s.faces) {
            let mesh = faces.face(used.face);
            skin = skin.zip(mesh).map(|(mut skin, mesh)| {
                let placed = |t: &[Point3; 3]| t.map(|p| pose.transform_point(p));
                skin.extend(mesh.triangles.iter().map(|(t, _)| placed(t)));
                skin
            });
        }
        let more = Point3::splat(1.0 + 0.1 * (hi - lo).max_element());
        out.push(Body {
            part: path.to_owned(),
            name: name.to_owned(),
            back: pose.inverse(),
            solid,
            skin,
            lo: lo - more,
            hi: hi + more,
        });
    }
    for (name, instance) in &world.instances {
        let inner = under(path, name);
        bodies(&instance.world, &inner, pose * instance.pose, out);
    }
}

impl Body {
    /// Whether the point `p` of the assembly is in its material; `holder`
    /// is its own.
    pub(crate) fn has(&self, holder: &workpiece_boolean::Holder<'_>, p: Point3) -> bool {
        let q = self.back.transform_point(p);
        q.cmpge(self.lo).all() && q.cmple(self.hi).all() && holder.holds(q) == Some(true)
    }

    /// The box about it, in the assembly.
    pub(crate) fn placed_box(&self) -> (Point3, Point3) {
        let pose = self.back.inverse();
        let mut out = (
            Point3::splat(f64::INFINITY),
            Point3::splat(f64::NEG_INFINITY),
        );
        for k in 0..8 {
            let of = |bit: i32, lo: f64, hi: f64| if k & bit == 0 { lo } else { hi };
            let p = pose.transform_point(Point3::new(
                of(1, self.lo.x, self.hi.x),
                of(2, self.lo.y, self.hi.y),
                of(4, self.lo.z, self.hi.z),
            ));
            out = (out.0.min(p), out.1.max(p));
        }
        out
    }

    /// It made ready to be asked.
    pub(crate) fn holder(&self) -> workpiece_boolean::Holder<'_> {
        workpiece_boolean::Holder::new(&self.solid)
    }
}

fn under(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}/{name}")
    }
}

/// `line` with a point at least every `step`, and at each how far along
/// it is.
pub(crate) fn fine(line: &[Point3], step: f64) -> Vec<(Point3, f64)> {
    let mut out: Vec<(Point3, f64)> = line.first().map(|p| (*p, 0.0)).into_iter().collect();
    let mut at = 0.0;
    for w in line.windows(2) {
        let long = w[0].distance(w[1]);
        let n = (long / step).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|k| {
            let t = k as f64 / n as f64;
            (w[0].lerp(w[1], t), at + long * t)
        }));
        at += long;
    }
    out
}

/// A cable as it lies, with what is asked of it.
struct Lying<'a> {
    name: &'a str,
    cable: &'a workpiece_core::world::Cable,
    laid: Laid,
    points: Vec<(Point3, f64)>,
}

/// What the cables of `world` run through, as they lie now — those of the
/// assemblies placed in it too, each through what it is placed with. Of
/// each cable and each part once. A cable goes into the part it is
/// plugged into by its connector, which is not through it.
pub fn through(world: &World) -> Vec<Met> {
    let mut out = Vec::new();
    through_in(world, "", Pose::IDENTITY, &mut out);
    out
}

fn through_in(world: &World, path: &str, pose: Pose, out: &mut Vec<Met>) {
    for (name, instance) in &world.instances {
        let inner = under(path, name);
        through_in(&instance.world, &inner, pose * instance.pose, out);
    }
    if world.cables.is_empty() {
        return;
    }
    let mut there = Vec::new();
    bodies(world, "", Pose::IDENTITY, &mut there);
    let holders: Vec<workpiece_boolean::Holder<'_>> = there.iter().map(Body::holder).collect();
    let inside = |k: usize, p: Point3| there[k].has(&holders[k], p);
    let lying: Vec<Lying<'_>> = world
        .cables
        .iter()
        .filter_map(|(name, cable)| {
            let laid = cable.laid(world)?;
            let points = fine(&laid.line, 1.0);
            Some(Lying {
                name,
                cable,
                laid,
                points,
            })
        })
        .collect();
    for one in &lying {
        let Lying {
            name,
            cable,
            laid,
            points,
        } = one;
        let length = points.last().map_or(0.0, |p| p.1);
        // The parts its ends are plugged into, and how far its connector
        // reaches along it there.
        let ends = [cable.points.first(), cable.points.last()];
        let into = |k: usize| {
            let end = ends[k].filter(|p| matches!(p.through, Through::Port(_)));
            end.map(|p| p.instance.join("/"))
        };
        let into = [into(0), into(1)];
        let reach = |k: usize| cable.plugs[k].length + cable.diameter;
        let met = |k: usize, plug: bool, length: f64, at: Point3| Met {
            cable: under(path, name),
            with: With::Body(under(path, &there[k].part), there[k].name.clone()),
            plug,
            length,
            at: pose.transform_point(at),
        };
        let mut found: Vec<Met> = Vec::new();
        // Along it, its middle and round it, as deep as it may be pressed
        // in.
        let reaches = cable.reach().map(|r| r * (1.0 - GIVES));
        let ways = across(&points.iter().map(|p| p.0).collect::<Vec<_>>());
        for (k, of) in there.iter().enumerate() {
            let mut hits = (0usize, None);
            for (i, (p, along)) in points.iter().enumerate() {
                let own = |end: usize, off: f64| {
                    into[end].as_ref() == Some(&of.part) && off <= reach(end)
                };
                if own(0, *along) || own(1, length - along) {
                    continue;
                }
                let [u, v] = ways[i];
                if inside(k, *p)
                    || AROUND
                        .iter()
                        .any(|(a, b)| inside(k, *p + u * (*a * reaches[0]) + v * (*b * reaches[1])))
                {
                    hits.0 += 1;
                    hits.1 = hits.1.or(Some(*p));
                }
            }
            if let (n, Some(at)) = hits {
                let each = length / points.len().max(1) as f64;
                found.push(met(k, false, n as f64 * each, at));
            }
        }
        // The connectors at its ends, where a hull of them is known.
        for end in 0..2 {
            // (Plugged onto a lead of the part's own, it is not at the port.)
            if cable.plugs[end].length <= 0.0 {
                continue;
            }
            let Some(hull) = cable.plugs[end].hull(cable.wired.is_some()) else {
                continue;
            };
            let n = laid.line.len();
            if n < 2 {
                continue;
            }
            let (at, next) = match end {
                0 => (laid.line[0], laid.line[1]),
                _ => (laid.line[n - 1], laid.line[n - 2]),
            };
            let along = (next - at).normalize_or(Point3::Z);
            let row = ends[end].and_then(|point| {
                let Through::Port(name) = &point.through else {
                    return None;
                };
                let port = world_at(world, &point.instance)?.ports.get(name)?;
                let frame = placed_at(world, &point.instance)? * port.frame;
                (frame.rotation() * Point3::X)
                    .reject_from_normalized(along)
                    .try_normalize()
            });
            let u = row.unwrap_or_else(|| along.any_orthonormal_vector());
            let v = along.cross(u);
            let tried = hull_points(&hull, [at, along, u, v]);
            for (k, of) in there.iter().enumerate() {
                if into[end].as_ref() == Some(&of.part) {
                    continue;
                }
                // (Said once of each part.)
                if found.iter().any(|m| matches!(&m.with, With::Body(part, body) if *part == under(path, &of.part) && *body == of.name)) {
                    continue;
                }
                if let Some(p) = tried.iter().find(|p| inside(k, **p)) {
                    found.push(met(k, true, 0.0, *p));
                }
            }
        }
        out.extend(found);
    }
    // One through another: their middles nearer than they are thick.
    for (i, a) in lying.iter().enumerate() {
        for b in &lying[..i] {
            let near = (a.cable.diameter + b.cable.diameter) / 2.0 * 0.5;
            // (Not where they are plugged in side by side: their pins are as
            // near as they are.)
            let ends = [a.laid.line.first(), a.laid.line.last()];
            let plugged = |p: Point3| {
                ends.iter().zip(&a.cable.plugs).any(|(end, plug)| {
                    let reach = plug.length + a.cable.diameter + crate::find::PINS;
                    end.is_some_and(|q| p.distance(*q) <= reach)
                })
            };
            let hits: Vec<Point3> = a
                .points
                .iter()
                .filter(|(p, _)| !plugged(*p))
                .filter(|(p, _)| b.points.iter().any(|(q, _)| p.distance(*q) < near))
                .map(|(p, _)| *p)
                .collect();
            if let Some(at) = hits.first() {
                out.push(Met {
                    cable: under(path, a.name),
                    with: With::Cable(under(path, b.name)),
                    plug: false,
                    length: hits.len() as f64,
                    at: pose.transform_point(*at),
                });
            }
        }
    }
}

/// Points of a connector's `hull`, a little in from its outline: from
/// `at` `along` the cable, `u` and `v` across it.
fn hull_points(hull: &[HullPiece], [at, along, u, v]: [Point3; 4]) -> Vec<Point3> {
    let mut out = Vec::new();
    for piece in hull {
        let (from, to, across): (f64, f64, Vec<(f64, f64)>) = match *piece {
            HullPiece::Round { radius, from, to } => {
                let r = (radius - HULL_GIVES).max(0.0);
                let ring = (0..12).map(|k| {
                    let a = std::f64::consts::TAU * f64::from(k) / 12.0;
                    (r * libm::cos(a), r * libm::sin(a))
                });
                (from, to, ring.collect())
            }
            HullPiece::Block {
                width,
                height,
                from,
                to,
            } => {
                let w = (width / 2.0 - HULL_GIVES).max(0.0);
                let h = (height / 2.0 - HULL_GIVES).max(0.0);
                let steps = [-1.0, -0.5, 0.0, 0.5, 1.0];
                let all = steps
                    .iter()
                    .flat_map(|a| steps.iter().map(move |b| (*a * w, *b * h)));
                (from, to, all.collect())
            }
        };
        let (from, to) = (from + HULL_GIVES, to - HULL_GIVES);
        if to <= from {
            continue;
        }
        let n = ((to - from) / 2.0).ceil().max(1.0) as usize;
        for k in 0..=n {
            let s = from + (to - from) * k as f64 / n as f64;
            out.extend(across.iter().map(|(a, b)| at + along * s + u * *a + v * *b));
        }
    }
    out
}
