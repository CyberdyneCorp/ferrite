//! The word-level netlist of Ferrite.
//!
//! A [`Module`] holds a [`Graph`] of operations on words. Names of the source stay as [`Wire`]s,
//! which may be read before their drivers are known. Every frontend produces this form, and
//! `ferrite-aig` lowers it to single bits.

mod bits;
mod clock_gate;
mod control;
mod graph;
mod join;
mod memory;
mod module;

pub use bits::Bits;
pub use clock_gate::remove_clock_gates;
pub use control::infer_controls;
pub use graph::{Graph, ListId, Node, Op, Value};
pub use join::{Argument, OtherLanguage, Part, same_name};
pub use memory::{
    Array, DirectRead, Lane, Memory, ReadPort, ReadResult, WritePort, exclude_each_other,
    find_direct_memories, find_memories,
};
pub use module::{
    AsyncReset, Block, BlockPath, Direction, Driver, Module, Port, Register, RegisterId, SyncReset,
    Wire, WireId,
};
