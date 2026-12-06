//! How sizes and their tolerances are written and held to: numbers as a
//! drawing writes them (ISO 129-1), the tolerance of a size — entered
//! after it, written on a drawing, checked — and the limits of the ISO
//! 286 tolerance classes. Nothing of the model is here: what a part's
//! measures and what is said of it on a drawing both write their
//! numbers so.

pub mod fits;
mod numbers;
mod tolerance;

pub use numbers::{Numbers, alike, deviations, number, numbers, written};
pub use tolerance::Tolerance;
