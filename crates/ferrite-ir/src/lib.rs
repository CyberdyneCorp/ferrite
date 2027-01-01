//! The word-level netlist of Ferrite.
//!
//! A [`Module`] holds a [`Graph`] of operations on words. Names of the source stay as [`Wire`]s,
//! which may be read before their drivers are known. Every frontend produces this form, and
//! `ferrite-aig` lowers it to single bits.

mod bits;
mod control;
mod graph;
mod module;

pub use bits::Bits;
pub use control::infer_controls;
pub use graph::{Graph, ListId, Node, Op, Value};
pub use module::{
    AsyncReset, Direction, Driver, Module, Port, Register, RegisterId, SyncReset, Wire, WireId,
};
