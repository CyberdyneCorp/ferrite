//! The block RAM of iCE40 FPGAs, `SB_RAM40_4K`.

use ferrite_ir::{Graph, Lane, Memory, ReadPort, Value};

use crate::block_ram::{Cell, Part};

/// Bits of an address of a block RAM, and how many of them choose one of 256 rows with 16 bits.
const ADDRESS_WIDTH: u32 = 11;
const ROW_WIDTH: u32 = 8;
const ROW_BITS: u32 = 16;
/// Memories with fewer bits stay registers, or logic if nothing writes them.
const LEAST_BITS: u32 = 256;
const LEAST_CONSTANT_BITS: u32 = 1024;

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

/// The bits of an element for each block RAM. Bits that are written apart can only share one that gives a
/// whole row.
pub(crate) fn parts(memory: &Memory) -> Option<Vec<Part>> {
    let least = if memory.write.is_some() { LEAST_BITS } else { LEAST_CONSTANT_BITS };
    let fits = Memory::address_width(memory.depth) <= ADDRESS_WIDTH;
    if !fits || memory.width * memory.depth < least {
        return None;
    }
    let shape = Shape::new(memory.depth);
    let whole = vec![(0, memory.width)];
    let lanes = match &memory.write {
        Some(write) if shape.mode > 0 => {
            write.lanes.iter().map(|lane| (lane.lo, lane.width)).collect()
        }
        _ => whole,
    };
    let mut parts = Vec::new();
    for (lo, width) in lanes {
        parts.extend((0..width).step_by(shape.width() as usize).map(|at| Part {
            lo: lo + at,
            pins: (0..shape.width().min(width - at)).map(|bit| shape.pin(bit)).collect(),
        }));
    }
    Some(parts)
}

pub(crate) fn cell(graph: &mut Graph, memory: &Memory, read: &ReadPort, part: &Part) -> Cell {
    let shape = Shape::new(memory.depth);
    let mut inputs = write_pins(graph, memory, shape, part);
    let (one, address) = (graph.number(1, 1), graph.zero_extend(read.address, ADDRESS_WIDTH));
    inputs.extend([("RCLK", read.clock), ("RCLKE", read.enable), ("RE", one), ("RADDR", address)]);
    Cell {
        kind: "SB_RAM40_4K",
        parameters: parameters(memory, shape, part),
        attributes: Vec::new(),
        inputs,
        outputs: vec![("RDATA", ROW_BITS)],
    }
}

fn write_pins(
    graph: &mut Graph,
    memory: &Memory,
    shape: Shape,
    part: &Part,
) -> Vec<(&'static str, Value)> {
    let (zero, one, any) = (graph.number(1, 0), graph.number(1, 1), graph.unknown(1));
    let mut pins = [any; ROW_BITS as usize];
    // A mask of 1 keeps the bit. Only whole rows have masks.
    let mut mask = [if shape.mode == 0 { one } else { zero }; ROW_BITS as usize];
    let Some(write) = &memory.write else {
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
    let lanes = write.lanes.iter().filter(|lane| !part.bits_of(lane).is_empty());
    let lanes: Vec<&Lane> = lanes.collect();
    let mut enable = zero;
    for lane in &lanes {
        enable = graph.or(enable, lane.enable);
        for bit in part.bits_of(lane) {
            let pin = part.pins[(bit - part.lo) as usize] as usize;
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

fn parameters(memory: &Memory, shape: Shape, part: &Part) -> Vec<(&'static str, String)> {
    const NAMES: [&str; 16] = [
        "INIT_0", "INIT_1", "INIT_2", "INIT_3", "INIT_4", "INIT_5", "INIT_6", "INIT_7", "INIT_8",
        "INIT_9", "INIT_A", "INIT_B", "INIT_C", "INIT_D", "INIT_E", "INIT_F",
    ];
    let mode = format!("{:032b}", shape.mode);
    let mut parameters = vec![("READ_MODE", mode.clone()), ("WRITE_MODE", mode)];
    let Some(initial) = &memory.initial else { return parameters };
    let mut content = vec![b'0'; (ROW_BITS << ROW_WIDTH) as usize];
    for element in 0..memory.depth {
        for bit in 0..part.width() {
            if initial.get(element * memory.width + part.lo + bit) == Some(true) {
                content[shape.place(element, bit) as usize] = b'1';
            }
        }
    }
    for (name, part) in NAMES.iter().zip(content.chunks(256)) {
        parameters.push((name, part.iter().rev().map(|&bit| char::from(bit)).collect()));
    }
    parameters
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
