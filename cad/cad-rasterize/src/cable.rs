//! Cables drawn: each a tube along where it lies now, its connectors at
//! its ends, and where it bends tighter than it may, tinted.

use glam::Vec3;
use workpiece_core::math::Point3;
use workpiece_core::world::cable::HullPiece;
use workpiece_core::world::{Cable, World};

use crate::buffers::{Color, Triangle};
use crate::world::Style;
use crate::{Scene, palette};

/// How many sides a cable's tube has.
const SIDES: usize = 12;

/// A tube of radius `r` along `line`, its ends closed, `color` (each
/// segment's, by the first point it starts at: `tint` says which).
fn tube(
    scene: &mut Scene,
    line: &[Point3],
    r: f64,
    color: Color,
    tint: &dyn Fn(usize) -> Color,
    pick: Option<crate::PickId>,
) {
    if line.len() < 2 {
        return;
    }
    let f = |p: Point3| Vec3::new(p.x as f32, p.y as f32, p.z as f32);
    // Frames carried along the line without twisting.
    let tangent = |k: usize| {
        let (a, b) = (line[k.saturating_sub(1)], line[(k + 1).min(line.len() - 1)]);
        (b - a).normalize_or(Point3::Z)
    };
    let mut normal = tangent(0).any_orthonormal_vector();
    let mut rings: Vec<Vec<(Point3, Point3)>> = Vec::with_capacity(line.len());
    for (k, &p) in line.iter().enumerate() {
        let t = tangent(k);
        normal = normal
            .reject_from_normalized(t)
            .normalize_or(t.any_orthonormal_vector());
        let binormal = t.cross(normal);
        rings.push(
            (0..SIDES)
                .map(|i| {
                    let a = std::f64::consts::TAU * i as f64 / SIDES as f64;
                    let n = normal * libm::cos(a) + binormal * libm::sin(a);
                    (p + n * r, n)
                })
                .collect(),
        );
    }
    let mut push = |c: [(Point3, Point3); 3], color: Color| {
        scene.triangles.triangles.push(Triangle {
            positions: c.map(|(p, _)| f(p)),
            normals: c.map(|(_, n)| f(n)),
            color,
            pick,
            texture: [0.0, 1.0],
        });
    };
    for k in 0..rings.len() - 1 {
        let color = tint(k);
        for i in 0..SIDES {
            let j = (i + 1) % SIDES;
            let (a, b, c, d) = (rings[k][i], rings[k][j], rings[k + 1][j], rings[k + 1][i]);
            push([a, b, c], color);
            push([a, c, d], color);
        }
    }
    // The ends, closed.
    for (k, way) in [(0, -1.0), (rings.len() - 1, 1.0)] {
        let n = tangent(k) * way;
        let centre = (line[k], n);
        for i in 0..SIDES {
            let j = (i + 1) % SIDES;
            let (a, b) = ((rings[k][i].0, n), (rings[k][j].0, n));
            push(
                if way > 0.0 {
                    [centre, a, b]
                } else {
                    [centre, b, a]
                },
                color,
            );
        }
    }
}

/// The colour a screen's red, green and blue show as, as light adds up.
fn linear([r, g, b]: [u8; 3]) -> Color {
    let l = |c: u8| libm::powf(f32::from(c) / 255.0, 2.2);
    [l(r), l(g), l(b), 1.0]
}

/// Draws `cable` of `world` as it lies now into `scene`.
fn draw(scene: &mut Scene, world: &World, name: &str, cable: &Cable, style: Style) {
    let Some(laid) = cable.laid(world) else {
        return;
    };
    // (Pointed at and picked as itself, in colour.)
    let pick = scene.pick_id((style == Style::Normal).then(|| crate::Pick::Cable {
        instance: Vec::new(),
        name: name.to_owned(),
    }));
    let shade = |c: Color| match style {
        Style::Normal => c,
        Style::Ghost => palette::ghost(c),
        Style::Failed => palette::failed(c),
    };
    let color = shade(linear(cable.colour));
    // (Too tight: orange, so it shows.)
    let tight = shade([0.95, 0.35, 0.02, 1.0]);
    let tinted = |k: usize| {
        if laid.too_tight.iter().any(|r| r.contains(&k)) {
            tight
        } else {
            color
        }
    };
    // Where the model is cut open, the cable is too: what of it lies
    // where a section takes the parts away is not drawn, and it ends at
    // the cut.
    let away = |p: Point3| world.cut_away.iter().any(|c| c.takes_away(p));
    let crossing = |kept: Point3, gone: Point3| {
        let (mut a, mut b) = (kept, gone);
        for _ in 0..24 {
            let m = (a + b) / 2.0;
            if away(m) { b = m } else { a = m }
        }
        a
    };
    let mut runs: Vec<(usize, Vec<Point3>)> = Vec::new();
    let mut run: Option<(usize, Vec<Point3>)> = None;
    for (k, p) in laid.line.iter().enumerate() {
        match (away(*p), &mut run) {
            (false, None) => {
                let mut points = Vec::new();
                if k > 0 {
                    points.push(crossing(*p, laid.line[k - 1]));
                }
                points.push(*p);
                run = Some((k.saturating_sub(1), points));
            }
            (false, Some((_, points))) => points.push(*p),
            (true, Some((_, points))) => {
                if let Some(last) = points.last().copied() {
                    points.push(crossing(last, *p));
                }
                runs.extend(run.take());
            }
            (true, None) => {}
        }
    }
    runs.extend(run);
    for (start, points) in &runs {
        tube(
            scene,
            points,
            cable.diameter / 2.0,
            color,
            &|k| tinted(k + start),
            pick,
        );
    }
    // Each connector: its hull where it is known (housing, nut, body,
    // boot), else a short, thicker tube at the port.
    let plug = shade(linear([40, 40, 44]));
    let line = &laid.line;
    for (end, p) in [(0usize, &cable.plugs[0]), (1, &cable.plugs[1])] {
        if line.len() < 2 || p.length <= 0.0 {
            continue;
        }
        // (A connector where the section took the parts away is gone
        // with them.)
        if away(if end == 0 {
            line[0]
        } else {
            line[line.len() - 1]
        }) {
            continue;
        }
        let (at, next) = if end == 0 {
            (line[0], line[1])
        } else {
            (line[line.len() - 1], line[line.len() - 2])
        };
        let along = (next - at).normalize_or(Point3::Z);
        let Some(hull) = workpiece_core::world::cable::connector_hull(&p.name) else {
            tube(
                scene,
                &[at, at + along * p.length],
                p.diameter / 2.0,
                plug,
                &|_| plug,
                pick,
            );
            continue;
        };
        // (Across it: square to the cable, the same way at both ends.)
        let across = along.any_orthonormal_vector();
        for piece in hull {
            match piece {
                HullPiece::Round { radius, from, to } => tube(
                    scene,
                    &[at + along * from, at + along * to],
                    radius,
                    plug,
                    &|_| plug,
                    pick,
                ),
                HullPiece::Block {
                    width,
                    height,
                    from,
                    to,
                } => block(
                    scene,
                    at + along * from,
                    along * (to - from),
                    across * (width / 2.0),
                    along.cross(across) * (height / 2.0),
                    plug,
                    pick,
                ),
            }
        }
    }
}

/// A block from `base` along `length`, `u` and `v` its half sides across.
fn block(
    scene: &mut Scene,
    base: Point3,
    length: Point3,
    u: Point3,
    v: Point3,
    color: Color,
    pick: Option<crate::PickId>,
) {
    let f = |p: Point3| Vec3::new(p.x as f32, p.y as f32, p.z as f32);
    let corner = |i: f64, j: f64, k: f64| base + u * i + v * j + length * k;
    let mut quad = |a: Point3, b: Point3, c: Point3, d: Point3, n: Point3| {
        for t in [[a, b, c], [a, c, d]] {
            scene.triangles.triangles.push(Triangle {
                positions: t.map(f),
                normals: [f(n); 3],
                color,
                pick,
                texture: [0.0, 1.0],
            });
        }
    };
    let (un, vn, ln) = (
        u.normalize_or_zero(),
        v.normalize_or_zero(),
        length.normalize_or_zero(),
    );
    for (s, n) in [(1.0, un), (-1.0, -un)] {
        quad(
            corner(s, -1.0, 0.0),
            corner(s, 1.0, 0.0),
            corner(s, 1.0, 1.0),
            corner(s, -1.0, 1.0),
            n,
        );
    }
    for (s, n) in [(1.0, vn), (-1.0, -vn)] {
        quad(
            corner(-1.0, s, 0.0),
            corner(1.0, s, 0.0),
            corner(1.0, s, 1.0),
            corner(-1.0, s, 1.0),
            n,
        );
    }
    for (k, n) in [(0.0, -ln), (1.0, ln)] {
        quad(
            corner(-1.0, -1.0, k),
            corner(1.0, -1.0, k),
            corner(1.0, 1.0, k),
            corner(-1.0, 1.0, k),
            n,
        );
    }
}

/// The scene of the cables of `world`, where its parts are now: `None`
/// if it has none.
pub fn cables(
    world: &World,
    style: Style,
    hidden: &std::collections::BTreeSet<String>,
) -> Option<Scene> {
    if world.cables.keys().all(|name| hidden.contains(name)) {
        return None;
    }
    let mut scene = Scene::default();
    scene.live = true;
    for (name, cable) in world.cables.iter().filter(|(n, _)| !hidden.contains(*n)) {
        draw(&mut scene, world, name, cable, style);
    }
    Some(scene)
}
