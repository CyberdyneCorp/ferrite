//! Restructures logic so that it needs fewer gates.

mod cone;
mod factor;
mod registers;
mod rewrite;
mod shapes;

pub use registers::remove_registers;
pub use rewrite::{RewriteLimits, rewrite};
