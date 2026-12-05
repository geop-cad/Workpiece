//! Mass properties: how the volume of bodies is spread — what their
//! mass, their centre of gravity and their moments of inertia follow
//! from, given what each is made of. (What they weigh is found where
//! that is known: see the mass properties step.)

use std::collections::BTreeMap;

use crate::math::Point3;

/// How the volume of a body is spread.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spread {
    /// Its volume.
    pub volume: f64,
    /// Its centre: its centre of gravity, if it is of one material.
    pub centre: Point3,
    /// Its moments of inertia about its centre for a density of one,
    /// along the axes of space: `[[Ixx, Ixy, Ixz], [Ixy, Iyy, Iyz],
    /// [Ixz, Iyz, Izz]]` with the products of inertia taken negative,
    /// as the tensor has them.
    pub inertia: [[f64; 3]; 3],
}

/// The mass properties a step asks for: of these bodies, taken
/// together. What they weigh is told where what they are made of is
/// known.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct MassProperties {
    /// The bodies, by their names, each with how its volume is spread.
    pub bodies: BTreeMap<String, Spread>,
}
