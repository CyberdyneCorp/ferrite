//! A flat module: ports, wires, registers and the operations between them.

use crate::{Array, Bits, Graph, Op, Value};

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

    /// Everything that the register reads besides its data.
    pub fn controls(&self) -> impl Iterator<Item = Value> + '_ {
        let resets = [
            self.async_reset.as_ref().map(|reset| reset.active),
            self.sync_reset.as_ref().map(|reset| reset.active),
        ];
        [Some(self.clock), self.enable].into_iter().chain(resets).flatten()
    }

    /// Whether the register only stores data at the rising edge, with no reset and no value at power-on.
    pub(crate) fn only_stores(&self) -> bool {
        let known = self.initial.as_ref().is_some_and(|bits| !bits.is_all_unknown());
        !self.falling && !known && self.async_reset.is_none() && self.sync_reset.is_none()
    }
}

/// When the outputs of a block change.
#[derive(Clone, Copy, Debug)]
pub struct BlockPath {
    /// Names of the inputs that reach every output without a clock. If there are none, a clock changes them.
    pub from: &'static [&'static str],
    /// Levels of logic that take as long.
    pub levels: u32,
}

/// A cell of the target, which the logic does not look into.
#[derive(Clone, Debug)]
pub struct Block {
    /// Type of the cell.
    pub kind: &'static str,
    /// Name of the cell.
    pub name: String,
    /// Names of the parameters with their bits, the most significant first.
    pub parameters: Vec<(&'static str, String)>,
    /// Notes for other tools, by name.
    pub attributes: Vec<(&'static str, String)>,
    /// Names of the inputs with their values.
    pub inputs: Vec<(&'static str, Value)>,
    /// Names of the outputs with their widths.
    pub outputs: Vec<(&'static str, u32)>,
    /// Names for bits of the outputs, each with the number of the output and the bit.
    pub names: Vec<(u32, u32, String)>,
    /// What the outputs wait for, and how long.
    pub path: BlockPath,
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
    /// Arrays, for which there are registers too.
    pub arrays: Vec<Array>,
    /// Cells of the target.
    pub blocks: Vec<Block>,
    /// Operations.
    pub graph: Graph,
}

impl Module {
    /// What drives a value, behind wires that only pass it on. Stops at a wire for which `stop` is true.
    pub(crate) fn behind_wires(&self, mut value: Value, stop: impl Fn(WireId) -> bool) -> Value {
        // Wires may form a loop, which another pass reports.
        for _ in 0..self.wires.len() {
            let Op::Wire(wire) = self.graph.node(value).op else { break };
            if stop(wire) {
                break;
            }
            let wire = &self.wires[wire.0 as usize];
            match wire.drivers[..] {
                [Driver { lo: 0, value: driver }] if self.graph.width(driver) == wire.width => {
                    value = driver;
                }
                _ => break,
            }
        }
        value
    }

    /// Gives the output of a register another value. The register is no longer in use then.
    pub fn replace_register(&mut self, id: RegisterId, value: Value) {
        let name = format!("{}$value", self.registers[id.0 as usize].names[0]);
        let output = self.graph.register(id, self.graph.width(value));
        self.replace(output, value, name);
    }

    /// Lets everything that reads `old` read `new` instead, through a wire with the given name.
    pub fn replace(&mut self, old: Value, new: Value, name: String) {
        let wire = WireId(self.wires.len() as u32);
        let width = self.graph.width(new);
        self.wires.push(Wire { name, width, drivers: vec![Driver { lo: 0, value: new }] });
        self.graph.replace_with_leaf(old, Op::Wire(wire));
    }
}
