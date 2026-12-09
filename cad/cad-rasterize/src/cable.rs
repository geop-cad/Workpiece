//! Cables drawn: each a tube along where it lies now, its connectors at
//! its ends, and where it bends tighter than it may, tinted.

use glam::Vec3;
use workpiece_core::math::Point3;
use workpiece_core::world::{Cable, World};

use crate::buffers::{Color, Triangle};
use crate::world::Style;
use crate::{Scene, palette};

/// How many sides a cable's tube has.
const SIDES: usize = 12;

/// A tube of radius `r` along `line`, its ends closed, `color` (each
/// segment's, by the first point it starts at: `tint` says which).
fn tube(scene: &mut Scene, line: &[Point3], r: f64, color: Color, tint: &dyn Fn(usize) -> Color) {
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
            pick: None,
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
fn draw(scene: &mut Scene, world: &World, cable: &Cable, style: Style) {
    let Some(laid) = cable.laid(world) else {
        return;
    };
    let shade = |c: Color| match style {
        Style::Normal => c,
        Style::Ghost => palette::ghost(c),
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
    tube(scene, &laid.line, cable.diameter / 2.0, color, &tinted);
    // Each connector: a short, thicker tube at the port.
    let plug = shade(linear([40, 40, 44]));
    let line = &laid.line;
    for (end, p) in [(0usize, &cable.plugs[0]), (1, &cable.plugs[1])] {
        if line.len() < 2 || p.length <= 0.0 {
            continue;
        }
        let (at, next) = if end == 0 {
            (line[0], line[1])
        } else {
            (line[line.len() - 1], line[line.len() - 2])
        };
        let along = (next - at).normalize_or(Point3::Z);
        tube(
            scene,
            &[at, at + along * p.length],
            p.diameter / 2.0,
            plug,
            &|_| plug,
        );
    }
}

/// The scene of the cables of `world`, where its parts are now: `None`
/// if it has none.
pub fn cables(world: &World, style: Style) -> Option<Scene> {
    if world.cables.is_empty() {
        return None;
    }
    let mut scene = Scene::default();
    for cable in world.cables.values() {
        draw(&mut scene, world, cable, style);
    }
    Some(scene)
}
