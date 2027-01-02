//! A mapped design.

use std::sync::Arc;

use ferrite_ir::Direction;

/// What a pin connects to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Net {
    /// A fixed value.
    Constant(bool),
    /// A wire, by its number.
    Wire(u32),
}

/// A control input of a flip-flop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Control {
    /// The signal.
    pub net: Net,
    /// Whether it acts while it is high, or at the rising edge.
    pub high: bool,
}

/// What a cell does.
#[derive(Clone, Debug)]
pub enum CellKind {
    /// A table of up to six inputs.
    Lut {
        /// Inputs, the lowest bit of the position in the table first.
        inputs: Vec<Net>,
        /// Output for each combination of inputs.
        table: u64,
        /// Output.
        output: Net,
    },
    /// A flip-flop of no particular technology.
    Flop {
        /// Clock.
        clock: Control,
        /// Data.
        data: Net,
        /// Output.
        output: Net,
        /// Asynchronous reset and its value.
        async_reset: Option<(Control, bool)>,
        /// Synchronous reset and its value. It acts even without the enable.
        sync_reset: Option<(Control, bool)>,
        /// Enable.
        enable: Option<Control>,
        /// Value at power-on.
        initial: Option<bool>,
    },
    /// A cell of a library.
    Library {
        /// Name of the cell in the library.
        cell: Arc<str>,
        /// Names of the inputs with what they connect to.
        inputs: Vec<(Arc<str>, Net)>,
        /// Name of the output with what it drives.
        output: (Arc<str>, Net),
    },
    /// A cell of an FPGA.
    Primitive(Primitive),
}

/// A cell of an FPGA.
#[derive(Clone, Debug)]
pub struct Primitive {
    /// Type of the cell.
    pub kind: String,
    /// Names of the parameters with their bits, the most significant first.
    pub parameters: Vec<(&'static str, String)>,
    /// Notes for other tools, by name.
    pub attributes: Vec<(&'static str, String)>,
    /// Names of the inputs with what they connect to, the least significant bit first.
    pub inputs: Vec<(&'static str, Vec<Net>)>,
    /// Names of the outputs with what they drive, the least significant bit first.
    pub outputs: Vec<(&'static str, Vec<Net>)>,
}

/// A cell of a mapped design.
#[derive(Clone, Debug)]
pub struct Cell {
    /// Name, unique in the design.
    pub name: String,
    /// What it does.
    pub kind: CellKind,
}

/// A port of a mapped design.
#[derive(Clone, Debug)]
pub struct NetlistPort {
    /// Name.
    pub name: String,
    /// Direction.
    pub direction: Direction,
    /// Index of the lowest bit in the source.
    pub offset: i64,
    /// Whether the indices rise to the right.
    pub ascending: bool,
    /// Bits, the least significant first.
    pub bits: Vec<Net>,
}

impl NetlistPort {
    /// Index of a bit in the source.
    #[must_use]
    pub fn index(&self, bit: usize) -> i64 {
        let bit = bit as i64;
        if self.ascending {
            self.offset + self.bits.len() as i64 - 1 - bit
        } else {
            self.offset + bit
        }
    }

    /// Whether the port is a single wire without an index.
    #[must_use]
    pub fn is_scalar(&self) -> bool {
        self.bits.len() == 1 && self.offset == 0
    }

    /// Name of a bit, as registers of the same name have it.
    #[must_use]
    pub fn bit_name(&self, bit: usize) -> String {
        if self.is_scalar() {
            self.name.clone()
        } else {
            format!("{}[{}]", self.name, self.index(bit))
        }
    }
}

/// A mapped design.
#[derive(Clone, Debug, Default)]
pub struct Netlist {
    /// Name of the module.
    pub name: String,
    /// Ports in order.
    pub ports: Vec<NetlistPort>,
    /// Cells.
    pub cells: Vec<Cell>,
    /// Names from the source for single wires.
    pub names: Vec<(String, Net)>,
    /// Number of wires.
    pub wires: u32,
    /// Cells on the longest path between registers and ports.
    pub depth: u32,
    /// Total area of library cells.
    pub area: f64,
}

impl Netlist {
    /// A new wire.
    pub(crate) fn add_wire(&mut self) -> Net {
        self.wires += 1;
        Net::Wire(self.wires - 1)
    }
}

/// A bit of an adder, before it becomes cells.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AdderBit {
    /// The last one is the carry.
    pub(crate) inputs: [Net; 3],
    pub(crate) sum: Option<Net>,
    pub(crate) carry: Option<Net>,
}
