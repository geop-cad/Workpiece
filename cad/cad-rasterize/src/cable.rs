//! Cables drawn: each a tube along where it lies now, its connectors at
//! its ends, and where it bends tighter than it may, tinted. A wire of a
//! harness is drawn as its type says: in its jacket, or as its conductors
//! twisted together, each in its colours, with its stripe or its rings.

use glam::Vec3;
use workpiece_core::math::Point3;
use workpiece_core::world::cable::{HullPiece, Through, across, placed_at, world_at};
use workpiece_core::world::harness::{Colouring, Pattern};
use workpiece_core::world::{Cable, World};

use crate::buffers::{Color, Triangle};
use crate::world::Style;
use crate::{Scene, palette};

/// How many sides a cable's tube has.
const SIDES: usize = 12;

/// The way `line` goes at its point `k`.
fn tangent(line: &[Point3], k: usize) -> Point3 {
    let (a, b) = (line[k.saturating_sub(1)], line[(k + 1).min(line.len() - 1)]);
    (b - a).normalize_or(Point3::Z)
}

/// A tube of radius `r` along `line` with `sides` sides, its ends closed
/// in `color`; `tint` says each piece's colour, by the point it starts at
/// and its side.
fn tube(
    scene: &mut Scene,
    line: &[Point3],
    (r, sides): (f64, usize),
    color: Color,
    tint: &dyn Fn(usize, usize) -> Color,
    pick: Option<crate::PickId>,
) {
    if line.len() < 2 {
        return;
    }
    let f = |p: Point3| Vec3::new(p.x as f32, p.y as f32, p.z as f32);
    let rings: Vec<Vec<(Point3, Point3)>> = across(line)
        .iter()
        .zip(line)
        .map(|([normal, binormal], &p)| {
            (0..sides)
                .map(|i| {
                    let a = std::f64::consts::TAU * i as f64 / sides as f64;
                    let n = *normal * libm::cos(a) + *binormal * libm::sin(a);
                    (p + n * r, n)
                })
                .collect()
        })
        .collect();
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
        for i in 0..sides {
            let color = tint(k, i);
            let j = (i + 1) % sides;
            let (a, b, c, d) = (rings[k][i], rings[k][j], rings[k + 1][j], rings[k + 1][i]);
            push([a, b, c], color);
            push([a, c, d], color);
        }
    }
    // The ends, closed.
    for (k, way) in [(0, -1.0), (rings.len() - 1, 1.0)] {
        let n = tangent(line, k) * way;
        let centre = (line[k], n);
        for i in 0..sides {
            let j = (i + 1) % sides;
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

/// `line` with points no further apart than `step`, each with how far
/// along the line it is and which piece of `line` it is on.
fn finer(line: &[Point3], step: f64) -> Vec<(Point3, f64, usize)> {
    let mut out = Vec::new();
    let mut gone = 0.0;
    for (k, w) in line.windows(2).enumerate() {
        let length = w[0].distance(w[1]);
        let n = (length / step).ceil().max(1.0) as usize;
        for i in 0..n {
            let t = i as f64 / n as f64;
            out.push((w[0] + (w[1] - w[0]) * t, gone + length * t, k));
        }
        gone += length;
    }
    if let Some(last) = line.last() {
        out.push((*last, gone, line.len().saturating_sub(2)));
    }
    out
}

/// Whether a wire marked as `pattern`, `d` thick, shows its mark `along`
/// it, on the side that is `turn` of the way around.
fn marked(pattern: Pattern, d: f64, along: f64, turn: f64) -> bool {
    match pattern {
        Pattern::Plain => false,
        Pattern::Stripe => turn < 0.17,
        Pattern::Spiral => (turn - along / (5.0 * d)).rem_euclid(1.0) < 0.2,
        Pattern::Rings => along.rem_euclid(5.0 * d) < 1.2 * d,
    }
}

/// A wire `d` thick along `line`, coloured as `colouring` says, but
/// `tight` on the pieces of the line that `is_tight` names; `shade` turns
/// a colour into what shows.
fn coloured(
    scene: &mut Scene,
    line: &[Point3],
    d: f64,
    colouring: &Colouring,
    shade: &dyn Fn([u8; 3]) -> Color,
    tight: (&dyn Fn(usize) -> bool, Color),
    pick: Option<crate::PickId>,
) {
    // (As fine as its pattern needs, and no finer than a few hundred
    // pieces.)
    let length: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let step = match colouring.pattern {
        Pattern::Plain | Pattern::Stripe => f64::INFINITY,
        Pattern::Spiral | Pattern::Rings => (0.6 * d).max(length / 600.0),
    };
    let points = finer(line, step);
    let (colour, mark) = (shade(colouring.colour), shade(colouring.mark));
    let line: Vec<Point3> = points.iter().map(|(p, _, _)| *p).collect();
    let tint = |k: usize, i: usize| {
        let (_, along, piece) = points[k];
        if tight.0(piece) {
            tight.1
        } else if marked(colouring.pattern, d, along, i as f64 / SIDES as f64) {
            mark
        } else {
            colour
        }
    };
    tube(scene, &line, (d / 2.0, SIDES), colour, &tint, pick);
}

/// The conductors `cores` of a wire `d` thick along `line`, as they are
/// without a jacket: twisted together, or not, where it says so.
fn twisted(
    scene: &mut Scene,
    line: &[Point3],
    (d, twist): (f64, bool),
    cores: &[Colouring],
    shade: &dyn Fn([u8; 3]) -> Color,
    tight: (&dyn Fn(usize) -> bool, Color),
    pick: Option<crate::PickId>,
) {
    use std::f64::consts::{PI, TAU};
    // Beside each other around the middle, one in it where they are
    // more than five; as thick as they then are.
    let middle = usize::from(cores.len() > 5);
    let around = cores.len() - middle;
    let r = d / 2.0 / (1.0 + 1.0 / libm::sin(PI / around as f64));
    // (Not twisted: in a row, flat.)
    let r = if twist {
        r
    } else {
        d / 2.0 / cores.len() as f64
    };
    let off = d / 2.0 - r;
    let length: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let pitch = 9.0 * d;
    let points = finer(line, (pitch / 10.0).max(length / 300.0));
    let spine: Vec<Point3> = points.iter().map(|(p, _, _)| *p).collect();
    let ways = across(&spine);
    for (k, core) in cores.iter().enumerate() {
        let own: Vec<Point3> = if !twist {
            let aside = (2 * k + 1) as f64 * r - d / 2.0;
            spine
                .iter()
                .zip(&ways)
                .map(|(p, [n, _])| *p + *n * aside)
                .collect()
        } else if k < around {
            spine
                .iter()
                .zip(&ways)
                .zip(&points)
                .map(|((p, [n, b]), (_, along, _))| {
                    let a = TAU * (k as f64 / around as f64 + along / pitch);
                    *p + (*n * libm::cos(a) + *b * libm::sin(a)) * off
                })
                .collect()
        } else {
            spine.clone()
        };
        let on = |piece: usize| (tight.0)(points[piece].2);
        coloured(scene, &own, 2.0 * r, core, shade, (&on, tight.1), pick);
    }
}

/// The colour a screen's red, green and blue show as, as light adds up.
fn linear([r, g, b]: [u8; 3]) -> Color {
    let l = |c: u8| libm::powf(f32::from(c) / 255.0, 2.2);
    [l(r), l(g), l(b), 1.0]
}

/// The first `share` of the way along `line`.
fn first_of(line: &[Point3], share: f64) -> Vec<Point3> {
    let length: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = length * share.clamp(0.0, 1.0);
    let mut out: Vec<Point3> = line.first().copied().into_iter().collect();
    for w in line.windows(2) {
        let long = w[0].distance(w[1]);
        if long >= left {
            if left > 1e-9 {
                out.push(w[0].lerp(w[1], left / long));
            }
            break;
        }
        out.push(w[1]);
        left -= long;
    }
    out
}

/// Draws `cable` of `world` as it lies now into `scene`: the first
/// `share` of it, all of it at 1.
fn draw(scene: &mut Scene, world: &World, name: &str, cable: &Cable, style: Style, share: f64) {
    let Some(mut laid) = cable.laid(world) else {
        return;
    };
    let whole = share >= 1.0;
    if !whole {
        laid.line = first_of(&laid.line, share);
    }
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
        let Some(wired) = &cable.wired else {
            let tint = |k: usize, _: usize| tinted(k + start);
            let size = (cable.diameter / 2.0, SIDES);
            tube(scene, points, size, color, &tint, pick);
            continue;
        };
        // A wire of a harness: in the colours the diagram says.
        let paint = |c: [u8; 3]| shade(linear(c));
        let is_tight = |k: usize| laid.too_tight.iter().any(|r| r.contains(&(k + start)));
        let tight = (&is_tight as &dyn Fn(usize) -> bool, tight);
        match (&wired.jacket, &wired.conductors[..]) {
            (Some(one), _) | (None, [one]) => {
                coloured(scene, points, cable.diameter, one, &paint, tight, pick);
            }
            (None, []) => {
                let one = Colouring::plain(cable.colour);
                coloured(scene, points, cable.diameter, &one, &paint, tight, pick);
            }
            (None, cores) => {
                let size = (cable.diameter, !wired.straight);
                twisted(scene, points, size, cores, &paint, tight, pick);
            }
        }
    }
    // Each connector: its hull where it is known (housing, nut, body,
    // boot), else a short, thicker tube at the port.
    let plug = shade(linear([40, 40, 44]));
    let line = &laid.line;
    for (end, p) in [(0usize, &cable.plugs[0]), (1, &cable.plugs[1])] {
        // (The far one is plugged in last.)
        if line.len() < 2 || p.length <= 0.0 || (end == 1 && !whole) {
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
        let Some(hull) = p.hull(cable.wired.is_some()) else {
            tube(
                scene,
                &[at, at + along * p.length],
                (p.diameter / 2.0, SIDES),
                plug,
                &|_, _| plug,
                pick,
            );
            continue;
        };
        // (Across it: square to the cable, the same way at both ends;
        // for a wire of a harness, along the pins of its port.)
        let row = cable.wired.as_ref().and_then(|_| {
            let point = match end {
                0 => cable.points.first()?,
                _ => cable.points.last()?,
            };
            let Through::Port(name) = &point.through else {
                return None;
            };
            let port = world_at(world, &point.instance)?.ports.get(name)?;
            let frame = placed_at(world, &point.instance)? * port.frame;
            (frame.rotation() * Point3::X)
                .reject_from_normalized(along)
                .try_normalize()
        });
        let across = row.unwrap_or_else(|| along.any_orthonormal_vector());
        for piece in hull {
            match piece {
                HullPiece::Round { radius, from, to } => tube(
                    scene,
                    &[at + along * from, at + along * to],
                    (radius, SIDES),
                    plug,
                    &|_, _| plug,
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
    growing(world, style, hidden, &|_| 1.0)
}

/// The same with each cable laid as far as `share` says of it by name,
/// from its first end: 0, not at all; 1, all of it and plugged in.
pub fn growing(
    world: &World,
    style: Style,
    hidden: &std::collections::BTreeSet<String>,
    share: &dyn Fn(&str) -> f64,
) -> Option<Scene> {
    if world.cables.keys().all(|name| hidden.contains(name)) {
        return None;
    }
    let mut scene = Scene::default();
    scene.live = true;
    for (name, cable) in world.cables.iter().filter(|(n, _)| !hidden.contains(*n)) {
        let share = share(name);
        if share > 0.0 {
            draw(&mut scene, world, name, cable, style, share);
        }
    }
    Some(scene)
}
