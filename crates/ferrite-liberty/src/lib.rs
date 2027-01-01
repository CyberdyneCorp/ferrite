//! Reads cell libraries in the Liberty format, as far as mapping needs them: areas, logic functions
//! and flip-flops. Timing and power are skipped.

mod function;
mod library;
mod syntax;

pub use library::{FlipFlop, Gate, Library};
pub use syntax::LibertyError;
