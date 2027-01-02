//! Builds memories from the LUTs of ECP5 FPGAs.
//!
//! Each cell has 16 words with 4 bits. Its output follows the address of a read without a clock, and shows a
//! write after the edge, just as an array in Verilog.

use ferrite_ir::{
    Bits, Block, BlockPath, DirectRead, Memory, Module, Value, WritePort, find_direct_memories,
};

const DEPTH: u32 = 16;
const WIDTH: u32 = 4;
const ADDRESS_WIDTH: u32 = DEPTH.trailing_zeros();
/// What a cell takes the place of, in LUTs: 4 that store, and 2 for the write port.
const COST: u64 = 6;

/// Moves arrays into LUT memory where that is smaller than registers. Use it after
/// [`infer_controls`](ferrite_ir::infer_controls).
pub fn use_lut_memory(module: &mut Module) {
    for memory in find_direct_memories(module) {
        let Some(write) = &memory.write else { continue };
        if !is_smaller(&memory, write) {
            continue;
        }
        for (number, read) in memory.reads.iter().enumerate() {
            let data = Port { memory: &memory, write, number, read }.build(module);
            for &value in &read.values {
                let name = format!("{}$lutram{number}$value", memory.name);
                module.replace(value, data, name);
            }
        }
    }
}

/// Compares the cells and the choice between them with registers and the choice between those.
fn is_smaller(memory: &Memory<DirectRead>, write: &WritePort) -> bool {
    let [width, depth] = [memory.width, memory.depth].map(u64::from);
    let reads = memory.reads.len() as u64;
    let banks = depth.div_ceil(DEPTH.into());
    let parts: u64 = write.lanes.iter().map(|lane| u64::from(lane.width.div_ceil(WIDTH))).sum();
    let cells = reads * (COST * parts * banks + width * (banks - 1));
    cells < width * depth + reads * width * depth / 2
}

/// Everything for one read port, which has its own copy of the array.
struct Port<'a> {
    memory: &'a Memory<DirectRead>,
    write: &'a WritePort,
    number: usize,
    read: &'a DirectRead,
}

/// What one cell stores: some bits of 16 elements.
#[derive(Clone, Copy)]
struct Place {
    first: u32,
    lo: u32,
    width: u32,
}

impl Port<'_> {
    /// Adds the cells, and returns what the port gives.
    fn build(&self, module: &mut Module) -> Value {
        let mut rows = Vec::new();
        for first in (0..self.memory.depth).step_by(DEPTH as usize) {
            let mut parts = Vec::new();
            for lane in &self.write.lanes {
                let enable = self.choose_bank(module, lane.enable, first);
                for at in (0..lane.width).step_by(WIDTH as usize) {
                    let width = WIDTH.min(lane.width - at);
                    let data = module.graph.slice(lane.data, at, width);
                    let place = Place { first, lo: lane.lo + at, width };
                    parts.push(self.add_cell(module, place, enable, data));
                }
            }
            rows.push(module.graph.concat(&parts));
        }
        let all = module.graph.concat(&rows);
        let high = self.high(module, self.read.address);
        high.map_or(all, |bank| {
            let unsigned = module.graph.zero_extend(bank, module.graph.width(bank) + 1);
            module.graph.select(all, unsigned, self.memory.width, self.memory.width)
        })
    }

    /// The part of an address that chooses between cells, if there are several.
    fn high(&self, module: &mut Module, address: Value) -> Option<Value> {
        let width = module.graph.width(address);
        (self.memory.depth > DEPTH)
            .then(|| module.graph.slice(address, ADDRESS_WIDTH, width - ADDRESS_WIDTH))
    }

    /// The enable of a write, for the cells with some elements.
    fn choose_bank(&self, module: &mut Module, enable: Value, first: u32) -> Value {
        let Some(high) = self.high(module, self.write.address) else { return enable };
        let graph = &mut module.graph;
        let wanted = graph.number(graph.width(high), (first / DEPTH).into());
        let same = graph.equal(high, wanted);
        graph.and(enable, same)
    }

    fn add_cell(&self, module: &mut Module, place: Place, enable: Value, data: Value) -> Value {
        let name = &self.memory.name;
        let low = |module: &mut Module, address: Value| {
            let graph = &mut module.graph;
            let low = graph.width(address).min(ADDRESS_WIDTH);
            let low = graph.slice(address, 0, low);
            graph.zero_extend(low, ADDRESS_WIDTH)
        };
        let inputs = vec![
            ("DI", module.graph.zero_extend(data, WIDTH)),
            ("WAD", low(module, self.write.address)),
            ("WRE", enable),
            ("WCK", self.write.clock),
            ("RAD", low(module, self.read.address)),
        ];
        let block = module.blocks.len() as u32;
        module.blocks.push(Block {
            kind: "TRELLIS_DPR16X4",
            name: format!("{name}$lutram{}[{}][{}]", self.number, place.first, place.lo),
            parameters: vec![
                ("WCKMUX", "WCK".into()),
                ("WREMUX", "WRE".into()),
                ("INITVAL", self.content(place)),
            ],
            attributes: vec![
                ("memory", name.clone()),
                ("memory_first", place.first.to_string()),
                ("memory_bit", place.lo.to_string()),
                ("memory_width", place.width.to_string()),
            ],
            inputs,
            outputs: vec![("DO", WIDTH)],
            names: Vec::new(),
            path: Some(BlockPath { from: &["RAD"], levels: 2 }),
        });
        let output = module.graph.output(block, 0, WIDTH);
        module.graph.slice(output, 0, place.width)
    }

    /// The value at power-on, with the last bit first.
    fn content(&self, place: Place) -> String {
        let is_set = |at: u32| {
            let (element, bit) = (place.first + at / WIDTH, at % WIDTH);
            let at = element * self.memory.width + place.lo + bit;
            let inside = element < self.memory.depth && bit < place.width;
            inside
                && self.memory.initial.as_ref().and_then(|bits: &Bits| bits.get(at)) == Some(true)
        };
        (0..DEPTH * WIDTH).rev().map(|at| if is_set(at) { '1' } else { '0' }).collect()
    }
}
