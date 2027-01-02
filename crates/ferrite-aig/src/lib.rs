//! Logic as an and-inverter graph with flip-flops.
//!
//! [`lower`] turns the words of a [`ferrite_ir::Module`] into single bits. [`balance`] then
//! restructures the logic for depth.

mod arithmetic;
mod balance;
mod choices;
mod graph;
mod lower;
mod network;
mod sums;
mod words;

pub use balance::{balance, count_live_fanouts, is_needed};
pub use graph::{Adder, Aig, Lit, Passage};
pub use lower::{LowerError, Style, lower};
pub use network::{Block, Flop, Network, NetworkPort};
pub use words::Reads;
