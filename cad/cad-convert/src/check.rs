//! Whether a rebuilt part is the design: its solids measured against
//! those of the final shape.

use workpiece_core::World;
use workpiece_core::math::Point3;
use workpiece_core::world::topo::BodyKind;

/// What the solids of a world come to. (Their moments say where they are
/// and how they are spread; a box around them would be only as tight as
/// the poles of their surfaces.)
#[derive(Debug, Clone, PartialEq)]
pub struct Sizes {
    /// How many pieces there are: two that do not touch are two, whether
    /// or not they are called one body.
    pub pieces: usize,
    /// Their volume (mm³).
    pub volume: f64,
    /// Their area (mm²).
    pub area: f64,
    /// Their centre of gravity.
    pub centre: [f64; 3],
    /// `∫ q qᵀ dV` about the origin: xx, yy, zz, xy, xz, yz.
    pub spread: [f64; 6],
}

/// How far volume, area and moments may be apart, as a share.
const SHARE: f64 = 1e-5;

/// Measures the solids of `world`.
pub fn sizes(world: &World) -> anyhow::Result<Sizes> {
    let topo = &world.topo;
    let mut all = Sizes {
        pieces: 0,
        volume: 0.0,
        area: 0.0,
        centre: [0.0; 3],
        spread: [0.0; 6],
    };
    for (id, body) in topo.bodies().iter() {
        if body.kind != BodyKind::Solid {
            continue;
        }
        let solid = workpiece_boolean::read(topo, id)
            .map_err(|e| anyhow::anyhow!("a body cannot be measured: {e}"))?;
        let (volume, centre, spread) = workpiece_boolean::measure::second_moments(&solid);
        all.pieces += body.lumps.len();
        all.volume += volume;
        all.area += workpiece_boolean::measure(&solid).area;
        let c = centre.to_array();
        for (sum, c) in all.centre.iter_mut().zip(c) {
            *sum += volume * c;
        }
        for (k, (i, j)) in PAIRS.into_iter().enumerate() {
            all.spread[k] += spread[k] + volume * c[i] * c[j];
        }
    }
    if all.volume > 0.0 {
        all.centre = all.centre.map(|c| c / all.volume);
    }
    Ok(all)
}

const PAIRS: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (0, 1), (0, 2), (1, 2)];

/// How `got` differs from `want`, in words; `None` if it does not.
pub fn difference(got: &Sizes, want: &Sizes) -> Option<String> {
    let off = |a: f64, b: f64| (a - b).abs() > SHARE * b.abs().max(1e-9);
    if got.pieces != want.pieces {
        return Some(format!("{} solids, not {}", got.pieces, want.pieces));
    }
    if off(got.volume, want.volume) {
        return Some(format!("volume {:.4}, not {:.4}", got.volume, want.volume));
    }
    if off(got.area, want.area) {
        return Some(format!("area {:.4}, not {:.4}", got.area, want.area));
    }
    let whole = want.spread[0] + want.spread[1] + want.spread[2];
    let reach = (whole / want.volume.max(1e-9)).abs().sqrt();
    let moved = (0..3).any(|k| (got.centre[k] - want.centre[k]).abs() > SHARE * reach);
    let spread = (0..6).any(|k| (got.spread[k] - want.spread[k]).abs() > SHARE * whole.abs());
    if moved || spread {
        return Some("as large, but not in the same place or not of the same form".to_owned());
    }
    None
}

/// How far (mm) an edge of the one may be off the other, besides what the
/// edge itself is known to.
const OFF: f64 = 1e-3;

/// A point off a shape: where it is, and by how much at most (of 0.01,
/// 0.1 and 1 mm or more).
pub type Stray = ([f64; 3], f64);

/// Those of the ends and middles of the edges of `a` that are not on the
/// boundary of `b`, forty at most, and how many
/// there are in all. However the two are cut into
/// faces, a hole, a round or a step only one of them has leaves edges
/// here, which volume and area may be too coarse to show.
pub fn strays(a: &World, b: &World) -> anyhow::Result<(Vec<Stray>, usize)> {
    let (a, b) = (solids(a)?, solids(b)?);
    let mut points = Vec::new();
    for solid in &a {
        for e in &solid.edges {
            let (from, to) = e.range;
            for t in [from, (from + to) / 2.0, to] {
                points.push((e.curve.point_at(t), OFF + e.tolerance));
            }
        }
    }
    let mut off: Vec<bool> = vec![true; points.len()];
    for solid in &b {
        for (k, face) in solid.faces.iter().enumerate() {
            // (A surface stays within its poles.)
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for q in face.surface.control_points() {
                for (k, x) in q.to_array().into_iter().enumerate() {
                    (lo[k], hi[k]) = (lo[k].min(x), hi[k].max(x));
                }
            }
            for ((p, tol), off) in points.iter().zip(&mut off) {
                let tol = tol + face.tolerance;
                let at = p.to_array();
                let near = (0..3).all(|k| lo[k] - tol <= at[k] && at[k] <= hi[k] + tol);
                if *off && near {
                    *off = !on(solid, k, *p, tol);
                }
            }
        }
    }
    let strays = points.iter().zip(&off).filter(|(_, off)| **off);
    let strays = strays.map(|((p, _), _)| {
        let mut within = 1e-2;
        let near = |tol: f64| {
            let faces = b
                .iter()
                .flat_map(|s| (0..s.faces.len()).map(move |k| (s, k)));
            faces.into_iter().any(|(s, k)| on(s, k, *p, tol))
        };
        while within < 1.0 && !near(within) {
            within *= 10.0;
        }
        (p.to_array(), within)
    });
    Ok((strays.take(40).collect(), points.len()))
}

/// Whether `p` is on face `k` of `solid`. A point right where a face
/// closes on itself may be on neither side of that seam: one a hair
/// beside it tells.
fn on(solid: &workpiece_boolean::Solid, k: usize, p: Point3, tol: f64) -> bool {
    const HAIR: f64 = 0.3 * OFF;
    let [x, y, z] = p.to_array();
    let beside = [-HAIR, HAIR].into_iter().flat_map(|h| {
        let sides = [[x + h, y, z], [x, y + h, z], [x, y, z + h]];
        sides.map(Point3::from_array)
    });
    std::iter::once(p)
        .chain(beside)
        .any(|p| workpiece_boolean::lies_on(solid, k, p, tol))
}

/// The volume of each solid body.
pub fn volumes(world: &World) -> anyhow::Result<Vec<f64>> {
    let solids = solids(world)?;
    let each = solids.iter().map(|s| workpiece_boolean::measure(s).volume);
    Ok(each.collect())
}

fn solids(world: &World) -> anyhow::Result<Vec<workpiece_boolean::Solid>> {
    let topo = &world.topo;
    let solid = topo
        .bodies()
        .iter()
        .filter(|(_, b)| b.kind == BodyKind::Solid);
    solid
        .map(|(id, _)| {
            workpiece_boolean::read(topo, id)
                .map_err(|e| anyhow::anyhow!("a body cannot be read: {e}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(at: f64) -> Sizes {
        let (lo, hi) = (at, at + 1.0);
        let second = (hi * hi * hi - lo * lo * lo) / 3.0;
        let mid = (lo + hi) / 2.0;
        Sizes {
            pieces: 1,
            volume: 1.0,
            area: 6.0,
            centre: [mid, 0.5, 0.5],
            spread: [second, 1.0 / 3.0, 1.0 / 3.0, mid / 2.0, mid / 2.0, 0.25],
        }
    }

    #[test]
    fn the_same_shape_elsewhere_is_not_the_same() {
        assert_eq!(difference(&cube(0.0), &cube(0.0)), None);
        assert!(difference(&cube(0.001), &cube(0.0)).is_some());
    }

    #[test]
    fn a_shape_turned_about_its_centre_is_not_the_same() {
        let mut turned = cube(0.0);
        turned.spread.swap(0, 1);
        turned.spread[0] += 0.01;
        turned.spread[1] -= 0.01;
        assert!(difference(&turned, &cube(0.0)).is_some());
    }
}
