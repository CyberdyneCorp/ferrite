//! A flat module: ports, wires, registers and the operations between them.

use crate::{Bits, Graph, Value};

/// A [`Wire`] of a [`Module`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WireId(pub u32);

/// A [`Register`] of a [`Module`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RegisterId(pub u32);

/// What drives some bits of a wire.
#[derive(Clone, Copy, Debug)]
pub struct Driver {
    /// First driven bit.
    pub lo: u32,
    /// The value.
    pub value: Value,
}

/// A named word. Bits without a driver are unknown.
#[derive(Clone, Debug)]
pub struct Wire {
    /// Name in the source, with its path.
    pub name: String,
    /// Number of bits.
    pub width: u32,
    /// Drivers of distinct bits.
    pub drivers: Vec<Driver>,
}

/// An asynchronous set or reset.
#[derive(Clone, Debug)]
pub struct AsyncReset {
    /// One bit that is 1 during the reset.
    pub active: Value,
    /// The value that the register takes.
    pub value: Bits,
}

/// A synchronous set or reset, which acts even without the enable.
#[derive(Clone, Debug)]
pub struct SyncReset {
    /// One bit that is 1 for the reset.
    pub active: Value,
    /// The value that the register takes.
    pub value: Bits,
}

/// Flip-flops with common controls.
#[derive(Clone, Debug)]
pub struct Register {
    /// Name of each bit in the source, with its path, as `cpu.count[3]`.
    pub names: Vec<String>,
    /// One bit, whose rising edge stores `next`.
    pub clock: Value,
    /// Whether the falling edge stores instead.
    pub falling: bool,
    /// What is stored.
    pub next: Value,
    /// How the register reads its own output.
    pub hold: Value,
    /// Asynchronous reset.
    pub async_reset: Option<AsyncReset>,
    /// Synchronous reset.
    pub sync_reset: Option<SyncReset>,
    /// One bit that is 1 when `next` is stored.
    pub enable: Option<Value>,
    /// Value at power-on, where known.
    pub initial: Option<Bits>,
}

/// Direction of a port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Into the module.
    Input,
    /// Out of the module.
    Output,
}

/// A port of the module.
#[derive(Clone, Debug)]
pub struct Port {
    /// Name.
    pub name: String,
    /// Direction.
    pub direction: Direction,
    /// Number of bits.
    pub width: u32,
    /// Index of the lowest bit in the source, as 4 in `[7:4]`.
    pub offset: i64,
    /// Whether the indices rise to the right, as in `[0:7]`.
    pub ascending: bool,
    /// Value of an output.
    pub value: Option<Value>,
}

impl Register {
    /// Number of bits.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.names.len() as u32
    }
}

/// A design without hierarchy.
#[derive(Clone, Debug, Default)]
pub struct Module {
    /// Name.
    pub name: String,
    /// Ports in order.
    pub ports: Vec<Port>,
    /// Named words.
    pub wires: Vec<Wire>,
    /// Flip-flops.
    pub registers: Vec<Register>,
    /// Operations.
    pub graph: Graph,
}
