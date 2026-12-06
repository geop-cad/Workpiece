//! How a solid's volume is spread: where its centre is, and its second
//! moments about that centre — what its mass, its centre of gravity and
//! its moments of inertia follow from, given what it is made of.

use workpiece_core::world::Spread;

use crate::model::Solid;

/// How the volume of `solid` is spread: summed over its faces'
/// surfaces themselves, as its volume is — no mesh stands in for them.
pub fn spread(solid: &Solid) -> Spread {
    let (volume, centre, [xx, yy, zz, xy, xz, yz]) = crate::measure::second_moments(solid);
    Spread {
        volume,
        centre,
        inertia: [
            [yy + zz, -xy, -xz],
            [-xy, xx + zz, -yz],
            [-xz, -yz, xx + yy],
        ],
    }
}
