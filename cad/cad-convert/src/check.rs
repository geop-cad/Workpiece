//! Whether a rebuilt part is the design: its solids measured against
//! those of the final shape.

use workpiece_core::World;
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
