//! Proves that nodes of a graph are equal, and merges them.
//!
//! [`sweep`] takes candidates from simulation. Only a proof by the SAT [`Solver`] merges two nodes.

mod solver;
mod sweep;

pub use solver::{Answer, Solver, Term};
pub use sweep::{Limits, Swept, sweep};
