//! Builds memories from the block RAM of FPGAs.
//!
//! What a block RAM gives for an address that is written at the same moment is not documented. Where that can
//! happen, the write waits for a cycle, and registers serve the reads that come in between.
//!
//! Where the address of a read comes from a register, the block RAM reads what that register gets next. Such
//! a read must show a write at the same moment, which registers give to it then.

use ferrite_ir::{
    Bits, Block, BlockPath, Graph, Lane, Memory, Module, ReadPort, ReadResult, Register,
    RegisterId, Value, WritePort, exclude_each_other, find_memories,
};

use crate::{ecp5_ram, ice40_ram};

/// The block RAM that an FPGA has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockRam {
    /// `SB_RAM40_4K` of iCE40 FPGAs.
    Ice40,
    /// `DP16KD` of ECP5 FPGAs.
    Ecp5,
}

/// The neighbouring bits of an element that one cell holds.
pub(crate) struct Part {
    pub(crate) lo: u32,
    /// The data pin of the cell for each bit.
    pub(crate) pins: Vec<u32>,
}

impl Part {
    pub(crate) fn width(&self) -> u32 {
        self.pins.len() as u32
    }

    /// The bits that a lane writes here.
    pub(crate) fn bits_of(&self, lane: &Lane) -> std::ops::Range<u32> {
        let end = (lane.lo + lane.width).min(self.lo + self.width());
        lane.lo.max(self.lo)..end
    }
}

/// What differs between the cells of FPGAs.
pub(crate) struct Cell {
    pub(crate) kind: &'static str,
    pub(crate) parameters: Vec<(&'static str, String)>,
    pub(crate) attributes: Vec<(&'static str, String)>,
    pub(crate) inputs: Vec<(&'static str, Value)>,
    pub(crate) outputs: Vec<(&'static str, u32)>,
}

impl BlockRam {
    /// How to cut a memory into cells for a read port. `None` if it is too large or not worth it.
    fn parts(self, memory: &Memory) -> Option<Vec<Part>> {
        match self {
            Self::Ice40 => ice40_ram::parts(memory),
            Self::Ecp5 => ecp5_ram::parts(memory),
        }
    }

    fn cell(self, graph: &mut Graph, memory: &Memory, read: &ReadPort, part: &Part) -> Cell {
        match self {
            Self::Ice40 => ice40_ram::cell(graph, memory, read, part),
            Self::Ecp5 => ecp5_ram::cell(graph, memory, read, part),
        }
    }

    /// Levels of logic that take as long as the result after the clock.
    fn levels(self) -> u32 {
        match self {
            Self::Ice40 => 2,
            Self::Ecp5 => 5,
        }
    }

    /// The output of the cell, and its bit, that belong to a data pin.
    fn output(self, pin: u32) -> (u32, u32) {
        match self {
            Self::Ice40 => (0, pin),
            Self::Ecp5 => (pin, 0),
        }
    }
}

/// Moves arrays with clocked reads into block RAM. Use it after
/// [`infer_controls`](ferrite_ir::infer_controls).
pub fn use_block_ram(module: &mut Module, kind: BlockRam) {
    for memory in find_memories(module) {
        let Some(parts) = kind.parts(&memory) else { continue };
        let Some(delayed) = needs_delay(&mut module.graph, &memory) else { continue };
        Builder { module, kind, memory, parts, written: Vec::new() }.build(delayed);
    }
}

/// Whether the write has to wait, as a read into a register may meet it. `None` if other reads forbid that, as
/// they have another clock or show the element at any time.
fn needs_delay(graph: &mut Graph, memory: &Memory) -> Option<bool> {
    let Some(write) = memory.write.as_ref().filter(|_| !memory.any_on_collision) else {
        return Some(false);
    };
    let meets = |graph: &mut Graph, read: &ReadPort| {
        let mut lanes = write.lanes.iter();
        lanes.any(|lane| !exclude_each_other(graph, lane.enable, read.enable))
    };
    let stored = |read: &&ReadPort| matches!(read.result, ReadResult::Registers(_));
    let can_wait = memory.reads.iter().all(|read| read.clock == write.clock && stored(&read));
    let mut same = memory.reads.iter().filter(stored).filter(|read| read.clock == write.clock);
    match same.any(|read| meets(graph, read)) {
        true => can_wait.then_some(true),
        false => Some(false),
    }
}

struct Builder<'a> {
    module: &'a mut Module,
    kind: BlockRam,
    memory: Memory,
    parts: Vec<Part>,
    /// What the last edge wrote, for each lane.
    written: Vec<Value>,
}

impl Builder<'_> {
    fn build(mut self, delayed: bool) {
        if delayed && let Some(write) = self.memory.write.clone() {
            self.memory.write = Some(self.delay(&write));
        }
        for number in 0..self.memory.reads.len() {
            let read = self.memory.reads[number].clone();
            let data = self.add_cells(number, &read, delayed);
            let registers = match &read.result {
                ReadResult::Registers(registers) => registers,
                ReadResult::Always { value, .. } => {
                    let shown = self.show_writes(number, &read, data);
                    let name = format!("{}$ram{number}$value", self.memory.name);
                    self.module.replace(*value, shown, name);
                    continue;
                }
            };
            for &(register, lo) in registers {
                let width = self.module.registers[register.0 as usize].width();
                let mut value = self.module.graph.slice(data, lo, width);
                if delayed && let Some(write) = self.memory.write.clone() {
                    value = self.forward(&write, &read, register, lo, value);
                }
                self.module.replace_register(register, value);
            }
        }
    }

    /// A register that starts with 0 if `starts` is set, and its output.
    fn register(
        &mut self,
        names: Vec<String>,
        clock: Value,
        enable: Option<Value>,
        next: Value,
        starts: bool,
    ) -> Value {
        let width = names.len() as u32;
        let id = RegisterId(self.module.registers.len() as u32);
        let output = self.module.graph.register(id, width);
        self.module.registers.push(Register {
            names,
            clock,
            falling: false,
            next,
            hold: output,
            async_reset: None,
            sync_reset: None,
            enable,
            initial: starts.then(|| Bits::zero(width)),
        });
        output
    }

    /// Names for bits that belong to the memory.
    fn names(&self, what: &str, lo: u32, width: u32) -> Vec<String> {
        (lo..lo + width).map(|bit| format!("{}${what}[{bit}]", self.memory.name)).collect()
    }

    /// Takes what was written at the edge with which the block RAM read the same address.
    fn show_writes(&mut self, number: usize, read: &ReadPort, stored: Value) -> Value {
        let Some(write) = self.memory.write.clone() else { return stored };
        let same = self.module.graph.equal(write.address, read.address);
        let mut parts = Vec::new();
        for (at, lane) in write.lanes.iter().enumerate() {
            let hit = self.module.graph.and(lane.enable, same);
            let names = self.names(&format!("ram{number}$forward"), lane.lo, 1);
            let hit = self.register(names, read.clock, None, hit, false);
            // All read ports share what was written.
            while self.written.len() <= at {
                let lane = &write.lanes[self.written.len()];
                let names = self.names("written", lane.lo, lane.width);
                let data = self.register(names, write.clock, None, lane.data, false);
                self.written.push(data);
            }
            let graph = &mut self.module.graph;
            let stored = graph.slice(stored, lane.lo, lane.width);
            parts.push(graph.mux(hit, self.written[at], stored));
        }
        self.module.graph.concat(&parts)
    }

    /// Lets a write port wait for one cycle.
    fn delay(&mut self, write: &WritePort) -> WritePort {
        let clock = write.clock;
        let mut any = self.module.graph.number(1, 0);
        let mut lanes = Vec::new();
        for lane in &write.lanes {
            any = self.module.graph.or(any, lane.enable);
            let names = self.names("write_enable", lane.lo, 1);
            let enable = self.register(names, clock, None, lane.enable, true);
            let names = self.names("write_data", lane.lo, lane.width);
            let data = self.register(names, clock, Some(lane.enable), lane.data, false);
            lanes.push(Lane { enable, data, ..*lane });
        }
        let names = self.names("write_address", 0, self.module.graph.width(write.address));
        let address = self.register(names, clock, Some(any), write.address, false);
        WritePort { clock, address, lanes }
    }

    /// Takes the bits of a write that is still waiting from there, and others from the block RAM.
    fn forward(
        &mut self,
        write: &WritePort,
        read: &ReadPort,
        register: RegisterId,
        lo: u32,
        stored: Value,
    ) -> Value {
        let names = self.module.registers[register.0 as usize].names.clone();
        let width = names.len() as u32;
        let same = self.module.graph.equal(write.address, read.address);
        let mut parts = Vec::new();
        for lane in &write.lanes {
            let (from, to) = (lane.lo.max(lo), (lane.lo + lane.width).min(lo + width));
            if from >= to {
                continue;
            }
            let graph = &mut self.module.graph;
            let waiting = graph.and(lane.enable, same);
            let data = graph.slice(lane.data, from - lane.lo, to - from);
            let named = |what: &str, bits: std::ops::Range<u32>| -> Vec<String> {
                bits.map(|bit| format!("{}${what}", names[bit as usize])).collect()
            };
            let (first, last) = (from - lo, to - lo);
            let (clock, enable) = (read.clock, Some(read.enable));
            let waited = named("forward", first..first + 1);
            let waited = self.register(waited, clock, enable, waiting, false);
            let data = self.register(named("data", first..last), clock, enable, data, false);
            let graph = &mut self.module.graph;
            let stored = graph.slice(stored, first, to - from);
            parts.push(graph.mux(waited, data, stored));
        }
        self.module.graph.concat(&parts)
    }

    /// Adds the cells of a read port, and returns what it gives.
    fn add_cells(&mut self, number: usize, read: &ReadPort, delayed: bool) -> Value {
        let mut bits = Vec::new();
        for part in &self.parts {
            let (lo, width) = (part.lo, part.width());
            if !self.is_read(read, lo, width) {
                bits.push(self.module.graph.unknown(width));
                continue;
            }
            let Cell { kind, parameters, mut attributes, inputs, outputs } =
                self.kind.cell(&mut self.module.graph, &self.memory, read, part);
            let block = self.module.blocks.len() as u32;
            for &pin in &part.pins {
                let (output, bit) = self.kind.output(pin);
                let width = outputs[output as usize].1;
                let output = self.module.graph.output(block, output, width);
                bits.push(self.module.graph.slice(output, bit, 1));
            }
            let name = &self.memory.name;
            attributes.extend([
                ("memory", name.clone()),
                ("memory_bit", lo.to_string()),
                ("memory_width", width.to_string()),
            ]);
            if let ReadResult::Always { address, .. } = &read.result {
                attributes.push(("read_address", address.join(" ")));
            }
            self.module.blocks.push(Block {
                kind,
                name: format!("{name}$ram{number}[{lo}]"),
                parameters,
                attributes,
                inputs,
                outputs,
                names: self.output_names(read, part, delayed),
                path: BlockPath { from: &[], levels: self.kind.levels() },
            });
        }
        self.module.graph.concat(&bits)
    }

    fn is_read(&self, read: &ReadPort, lo: u32, width: u32) -> bool {
        let ReadResult::Registers(registers) = &read.result else { return true };
        registers.iter().any(|&(register, from)| {
            let to = from + self.module.registers[register.0 as usize].width();
            from < lo + width && lo < to
        })
    }

    /// The bits of the registers that the cell replaces, or `$ram` after their names if it only does so
    /// together with a write that waits.
    fn output_names(&self, read: &ReadPort, part: &Part, delayed: bool) -> Vec<(u32, u32, String)> {
        let mut names = Vec::new();
        let ReadResult::Registers(registers) = &read.result else { return names };
        for &(register, from) in registers {
            let register = &self.module.registers[register.0 as usize];
            for (bit, name) in (from..).zip(&register.names) {
                if let Some(&pin) =
                    bit.checked_sub(part.lo).and_then(|at| part.pins.get(at as usize))
                {
                    let name = if delayed { format!("{name}$ram") } else { name.clone() };
                    let (output, bit) = self.kind.output(pin);
                    names.push((output, bit, name));
                }
            }
        }
        names
    }
}
