//! Builds memories from the block RAM of iCE40 FPGAs.
//!
//! What a block RAM gives for an address that is written at the same moment is not documented. Where that can
//! happen, the write waits for a cycle, and registers serve the reads that come in between.
//!
//! Where the address of a read comes from a register, the block RAM reads what that register gets next. Such
//! a read must show a write at the same moment, which registers give to it then.

use ferrite_ir::{
    Bits, Block, Graph, Lane, Memory, Module, ReadPort, ReadResult, Register, RegisterId, Value,
    WritePort, exclude_each_other, find_memories,
};

/// Bits of an address of a block RAM, and how many of them choose one of 256 rows with 16 bits.
const ADDRESS_WIDTH: u32 = 11;
const ROW_WIDTH: u32 = 8;
const ROW_BITS: u32 = 16;
/// Memories with fewer bits stay registers, or logic if nothing writes them.
const LEAST_BITS: u32 = 256;
const LEAST_CONSTANT_BITS: u32 = 1024;

/// Moves arrays with clocked reads into block RAM. Use it after
/// [`infer_controls`](ferrite_ir::infer_controls).
pub fn use_block_ram(module: &mut Module) {
    for memory in find_memories(module) {
        let least = if memory.write.is_some() { LEAST_BITS } else { LEAST_CONSTANT_BITS };
        let fits = Memory::address_width(memory.depth) <= ADDRESS_WIDTH;
        if !fits || memory.width * memory.depth < least {
            continue;
        }
        let Some(delayed) = needs_delay(&mut module.graph, &memory) else { continue };
        Builder { module, memory, written: Vec::new() }.build(delayed);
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

/// How a memory is cut into block RAMs: each gives some bits of an element.
#[derive(Clone, Copy)]
struct Shape {
    /// The value of the parameters for the width, from 0 for 16 bits to 3 for 2 bits.
    mode: u32,
}

impl Shape {
    fn new(depth: u32) -> Self {
        Self { mode: Memory::address_width(depth).saturating_sub(ROW_WIDTH) }
    }

    /// Bits of an element in one block RAM.
    fn width(self) -> u32 {
        ROW_BITS >> self.mode
    }

    /// The pin for a bit. The cell fixes the place among those that share a row.
    fn pin(self, bit: u32) -> u32 {
        bit * (1 << self.mode) + [0, 0, 1, 3][self.mode as usize]
    }

    /// Where a bit of an element is in the memory of the cell.
    fn place(self, element: u32, bit: u32) -> u32 {
        let (row, column) = (element % (1 << ROW_WIDTH), element >> ROW_WIDTH);
        row * ROW_BITS + bit * (1 << self.mode) + column
    }
}

struct Builder<'a> {
    module: &'a mut Module,
    memory: Memory,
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
        let shape = Shape::new(self.memory.depth);
        let mut parts = Vec::new();
        for (lo, width) in self.chunks(shape) {
            if !self.is_read(read, lo, width) {
                parts.push(self.module.graph.unknown(width));
                continue;
            }
            let block = self.module.blocks.len() as u32;
            let output = self.module.graph.output(block, 0, ROW_BITS);
            for bit in 0..width {
                parts.push(self.module.graph.slice(output, shape.pin(bit), 1));
            }
            let mut inputs = self.write_pins(shape, lo, width);
            let graph = &mut self.module.graph;
            let (one, address) =
                (graph.number(1, 1), graph.zero_extend(read.address, ADDRESS_WIDTH));
            inputs.extend([("RCLK", read.clock), ("RCLKE", read.enable), ("RE", one)]);
            inputs.push(("RADDR", address));
            let name = &self.memory.name;
            let mut attributes = vec![
                ("memory", name.clone()),
                ("memory_bit", lo.to_string()),
                ("memory_width", width.to_string()),
            ];
            if let ReadResult::Always { address, .. } = &read.result {
                attributes.push(("read_address", address.join(" ")));
            }
            self.module.blocks.push(Block {
                kind: "SB_RAM40_4K",
                name: format!("{name}$ram{number}[{lo}]"),
                parameters: self.parameters(shape, lo, width),
                attributes,
                inputs,
                outputs: vec![("RDATA", ROW_BITS)],
                names: self.output_names(shape, read, lo, width, delayed),
                levels: None,
            });
        }
        self.module.graph.concat(&parts)
    }

    /// The bits of an element for each block RAM. Bits that are written apart can only share one that
    /// gives a whole row.
    fn chunks(&self, shape: Shape) -> Vec<(u32, u32)> {
        let whole = vec![(0, self.memory.width)];
        let parts = match &self.memory.write {
            Some(write) if shape.mode > 0 => {
                write.lanes.iter().map(|lane| (lane.lo, lane.width)).collect()
            }
            _ => whole,
        };
        let mut chunks = Vec::new();
        for (lo, width) in parts {
            let starts = (0..width).step_by(shape.width() as usize);
            chunks.extend(starts.map(|at| (lo + at, shape.width().min(width - at))));
        }
        chunks
    }

    fn is_read(&self, read: &ReadPort, lo: u32, width: u32) -> bool {
        let ReadResult::Registers(registers) = &read.result else { return true };
        registers.iter().any(|&(register, from)| {
            let to = from + self.module.registers[register.0 as usize].width();
            from < lo + width && lo < to
        })
    }

    fn write_pins(&mut self, shape: Shape, lo: u32, width: u32) -> Vec<(&'static str, Value)> {
        let graph = &mut self.module.graph;
        let (zero, one, any) = (graph.number(1, 0), graph.number(1, 1), graph.unknown(1));
        let mut pins = [any; ROW_BITS as usize];
        // A mask of 1 keeps the bit. Only whole rows have masks.
        let mut mask = [if shape.mode == 0 { one } else { zero }; ROW_BITS as usize];
        let Some(write) = &self.memory.write else {
            let (data, mask) = (graph.concat(&pins), graph.concat(&mask));
            let address = graph.number(ADDRESS_WIDTH, 0);
            return vec![
                ("WCLK", zero),
                ("WCLKE", zero),
                ("WE", zero),
                ("WADDR", address),
                ("WDATA", data),
                ("MASK", mask),
            ];
        };
        let lanes = write.lanes.iter().filter(|l| l.lo < lo + width && lo < l.lo + l.width);
        let lanes: Vec<&Lane> = lanes.collect();
        let mut enable = zero;
        for lane in &lanes {
            enable = graph.or(enable, lane.enable);
            for bit in lane.lo.max(lo)..(lane.lo + lane.width).min(lo + width) {
                let pin = shape.pin(bit - lo) as usize;
                pins[pin] = graph.slice(lane.data, bit - lane.lo, 1);
                mask[pin] = if lanes.len() > 1 { graph.not(lane.enable) } else { zero };
            }
        }
        let address = graph.zero_extend(write.address, ADDRESS_WIDTH);
        let (data, mask) = (graph.concat(&pins), graph.concat(&mask));
        vec![
            ("WCLK", write.clock),
            ("WCLKE", enable),
            ("WE", one),
            ("WADDR", address),
            ("WDATA", data),
            ("MASK", mask),
        ]
    }

    fn parameters(&self, shape: Shape, lo: u32, width: u32) -> Vec<(&'static str, String)> {
        const NAMES: [&str; 16] = [
            "INIT_0", "INIT_1", "INIT_2", "INIT_3", "INIT_4", "INIT_5", "INIT_6", "INIT_7",
            "INIT_8", "INIT_9", "INIT_A", "INIT_B", "INIT_C", "INIT_D", "INIT_E", "INIT_F",
        ];
        let mode = format!("{:032b}", shape.mode);
        let mut parameters = vec![("READ_MODE", mode.clone()), ("WRITE_MODE", mode)];
        let Some(initial) = &self.memory.initial else { return parameters };
        let mut content = vec![b'0'; (ROW_BITS << ROW_WIDTH) as usize];
        for element in 0..self.memory.depth {
            for bit in 0..width {
                if initial.get(element * self.memory.width + lo + bit) == Some(true) {
                    content[shape.place(element, bit) as usize] = b'1';
                }
            }
        }
        for (name, part) in NAMES.iter().zip(content.chunks(256)) {
            parameters.push((name, part.iter().rev().map(|&bit| char::from(bit)).collect()));
        }
        parameters
    }

    /// The bits of the registers that the cell replaces, or `$ram` after their names if it only does so
    /// together with a write that waits.
    fn output_names(
        &self,
        shape: Shape,
        read: &ReadPort,
        lo: u32,
        width: u32,
        delayed: bool,
    ) -> Vec<(u32, u32, String)> {
        let mut names = Vec::new();
        let ReadResult::Registers(registers) = &read.result else { return names };
        for &(register, from) in registers {
            let register = &self.module.registers[register.0 as usize];
            for (bit, name) in (from..).zip(&register.names) {
                if (lo..lo + width).contains(&bit) {
                    let name = if delayed { format!("{name}$ram") } else { name.clone() };
                    names.push((0, shape.pin(bit - lo), name));
                }
            }
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The places follow from the masks that the description of the cell gives for each width.
    #[test]
    fn bits_of_a_row_are_shared_as_in_the_cell() {
        for (depth, width, pins) in
            [(200, 16, [0, 1]), (512, 8, [0, 2]), (1000, 4, [1, 5]), (2048, 2, [3, 11])]
        {
            let shape = Shape::new(depth);
            assert_eq!(shape.width(), width);
            assert_eq!([shape.pin(0), shape.pin(1)], pins);
        }
        assert_eq!(Shape::new(2048).place(256 * 5 + 7, 1), 7 * 16 + 8 + 5);
    }
}
