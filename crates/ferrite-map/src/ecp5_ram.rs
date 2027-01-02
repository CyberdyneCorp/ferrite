//! The block RAM of ECP5 FPGAs, `DP16KD`. Port A writes, and port B reads.
//!
//! The cell has 1024 rows with two groups of 9 bits. Words of 18 or 36 bits have an enable for each group.
//! Narrower ones share a group, and then have only its lowest 8 bits.

use ferrite_ir::{Graph, Memory, ReadPort, Value};

use crate::block_ram::{Cell, Part};

/// Bits of an address, counted in single bits, and how many of them choose a row.
const ADDRESS_WIDTH: u32 = 14;
const ROWS: u32 = 1024;
/// Bits that have one enable.
const GROUP: u32 = 9;
const ROW_BITS: u32 = 2 * GROUP;
/// Cells with fewer bits cost more than LUT memory, or than logic if nothing writes them.
const LEAST_BITS: u32 = 2048;
const LEAST_CONSTANT_BITS: u32 = 4096;

const WRITE_ADDRESS: [&str; 14] = [
    "ADA0", "ADA1", "ADA2", "ADA3", "ADA4", "ADA5", "ADA6", "ADA7", "ADA8", "ADA9", "ADA10",
    "ADA11", "ADA12", "ADA13",
];
const READ_ADDRESS: [&str; 14] = [
    "ADB0", "ADB1", "ADB2", "ADB3", "ADB4", "ADB5", "ADB6", "ADB7", "ADB8", "ADB9", "ADB10",
    "ADB11", "ADB12", "ADB13",
];
const DATA: [&str; 36] = [
    "DIA0", "DIA1", "DIA2", "DIA3", "DIA4", "DIA5", "DIA6", "DIA7", "DIA8", "DIA9", "DIA10",
    "DIA11", "DIA12", "DIA13", "DIA14", "DIA15", "DIA16", "DIA17", "DIB0", "DIB1", "DIB2", "DIB3",
    "DIB4", "DIB5", "DIB6", "DIB7", "DIB8", "DIB9", "DIB10", "DIB11", "DIB12", "DIB13", "DIB14",
    "DIB15", "DIB16", "DIB17",
];
const LOW_RESULT: [&str; 18] = [
    "DOA0", "DOA1", "DOA2", "DOA3", "DOA4", "DOA5", "DOA6", "DOA7", "DOA8", "DOA9", "DOA10",
    "DOA11", "DOA12", "DOA13", "DOA14", "DOA15", "DOA16", "DOA17",
];
const HIGH_RESULT: [&str; 18] = [
    "DOB0", "DOB1", "DOB2", "DOB3", "DOB4", "DOB5", "DOB6", "DOB7", "DOB8", "DOB9", "DOB10",
    "DOB11", "DOB12", "DOB13", "DOB14", "DOB15", "DOB16", "DOB17",
];
/// Rows 0 to 15 are in the first.
const CONTENT: [&str; 64] = [
    "INITVAL_00",
    "INITVAL_01",
    "INITVAL_02",
    "INITVAL_03",
    "INITVAL_04",
    "INITVAL_05",
    "INITVAL_06",
    "INITVAL_07",
    "INITVAL_08",
    "INITVAL_09",
    "INITVAL_0A",
    "INITVAL_0B",
    "INITVAL_0C",
    "INITVAL_0D",
    "INITVAL_0E",
    "INITVAL_0F",
    "INITVAL_10",
    "INITVAL_11",
    "INITVAL_12",
    "INITVAL_13",
    "INITVAL_14",
    "INITVAL_15",
    "INITVAL_16",
    "INITVAL_17",
    "INITVAL_18",
    "INITVAL_19",
    "INITVAL_1A",
    "INITVAL_1B",
    "INITVAL_1C",
    "INITVAL_1D",
    "INITVAL_1E",
    "INITVAL_1F",
    "INITVAL_20",
    "INITVAL_21",
    "INITVAL_22",
    "INITVAL_23",
    "INITVAL_24",
    "INITVAL_25",
    "INITVAL_26",
    "INITVAL_27",
    "INITVAL_28",
    "INITVAL_29",
    "INITVAL_2A",
    "INITVAL_2B",
    "INITVAL_2C",
    "INITVAL_2D",
    "INITVAL_2E",
    "INITVAL_2F",
    "INITVAL_30",
    "INITVAL_31",
    "INITVAL_32",
    "INITVAL_33",
    "INITVAL_34",
    "INITVAL_35",
    "INITVAL_36",
    "INITVAL_37",
    "INITVAL_38",
    "INITVAL_39",
    "INITVAL_3A",
    "INITVAL_3B",
    "INITVAL_3C",
    "INITVAL_3D",
    "INITVAL_3E",
    "INITVAL_3F",
];

/// How many words of which width the cell has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    width: u32,
    /// The lowest bit of the address that belongs to the number of the word.
    shift: u32,
}

impl Shape {
    /// The widest words for a number of elements. `None` if there are too many.
    fn new(depth: u32) -> Option<Self> {
        let shift = ADDRESS_WIDTH.checked_sub(Memory::address_width(depth))?.min(5);
        Some(Self { width: [1, 2, 4, 9, 18, 36][shift as usize], shift })
    }

    /// Groups with an enable of their own.
    fn groups(self) -> u32 {
        (self.width / GROUP).max(1)
    }

    /// The row and the bit in it for a data pin of a word.
    fn place(self, word: u32, pin: u32) -> (u32, u32) {
        if self.width == 2 * ROW_BITS {
            return (2 * word + pin / ROW_BITS, pin % ROW_BITS);
        }
        let address = word << self.shift;
        (address >> 4, (address >> 3 & 1) * GROUP + (address & 7) + pin)
    }
}

/// Bits that are written together share groups. Each cell takes as many groups as it has enables.
pub(crate) fn parts(memory: &Memory) -> Option<Vec<Part>> {
    let shape = Shape::new(memory.depth)?;
    let lanes = match &memory.write {
        Some(write) => write.lanes.iter().map(|lane| (lane.lo, lane.width)).collect(),
        None => vec![(0, memory.width)],
    };
    let most = shape.width.min(GROUP);
    let mut groups = Vec::new();
    for (lo, width) in lanes {
        let starts = (0..width).step_by(most as usize);
        groups.extend(starts.map(|at| (lo + at, most.min(width - at))));
    }
    let cells = groups.chunks(shape.groups() as usize);
    let parts: Vec<Part> = cells
        .map(|groups| {
            let firsts = (0..).step_by(GROUP as usize);
            let pins = firsts.zip(groups).flat_map(|(first, &(_, width))| first..first + width);
            Part { lo: groups[0].0, pins: pins.collect() }
        })
        .collect();
    let least = if memory.write.is_some() { LEAST_BITS } else { LEAST_CONSTANT_BITS };
    (memory.width * memory.depth >= least * parts.len() as u32).then_some(parts)
}

pub(crate) fn cell(graph: &mut Graph, memory: &Memory, read: &ReadPort, part: &Part) -> Cell {
    let Some(shape) = Shape::new(memory.depth) else { unreachable!("the memory has parts") };
    let mut inputs = write_pins(graph, memory, shape, part);
    let zeros = graph.number(shape.shift, 0);
    let address = graph.concat(&[zeros, read.address]);
    inputs.extend(pins(graph, &READ_ADDRESS, address));
    let (zero, one) = (graph.number(1, 0), graph.number(1, 1));
    inputs.extend([("CLKB", read.clock), ("CEB", read.enable), ("WEB", zero)]);
    inputs.extend(
        ["CSA0", "CSA1", "CSA2", "CSB0", "CSB1", "CSB2", "RSTA", "RSTB"].map(|pin| (pin, zero)),
    );
    inputs.extend([("OCEA", one), ("OCEB", one)]);
    // Port B has the high half of a wide word, and narrower ones alone.
    let results = if shape.width > ROW_BITS {
        [LOW_RESULT, HIGH_RESULT].concat()
    } else {
        HIGH_RESULT.to_vec()
    };
    Cell {
        kind: "DP16KD",
        parameters: parameters(memory, shape, part),
        attributes: vec![(
            "memory_pins",
            part.pins.iter().map(u32::to_string).collect::<Vec<_>>().join(" "),
        )],
        inputs,
        outputs: results.into_iter().map(|name| (name, 1)).collect(),
    }
}

/// Connects each bit of a word to a pin. Missing high bits are 0.
fn pins(graph: &mut Graph, names: &[&'static str], word: Value) -> Vec<(&'static str, Value)> {
    let word = graph.zero_extend(word, names.len() as u32);
    (0..).zip(names).map(|(bit, &name)| (name, graph.slice(word, bit, 1))).collect()
}

fn write_pins(
    graph: &mut Graph,
    memory: &Memory,
    shape: Shape,
    part: &Part,
) -> Vec<(&'static str, Value)> {
    let (zero, one) = (graph.number(1, 0), graph.number(1, 1));
    let mut data = [graph.unknown(1); DATA.len()];
    let Some(write) = &memory.write else {
        let mut inputs = pins(graph, &WRITE_ADDRESS, zero);
        inputs.extend([("CLKA", zero), ("CEA", zero), ("WEA", zero)]);
        inputs.extend(DATA.into_iter().zip(data));
        return inputs;
    };
    let mut enable = zero;
    let mut groups = vec![zero; shape.groups() as usize];
    for lane in write.lanes.iter().filter(|lane| !part.bits_of(lane).is_empty()) {
        enable = graph.or(enable, lane.enable);
        for bit in part.bits_of(lane) {
            let pin = part.pins[(bit - part.lo) as usize];
            data[pin as usize] = graph.slice(lane.data, bit - lane.lo, 1);
            groups[(pin / GROUP) as usize] = lane.enable;
        }
    }
    // The lowest pins of the address are the enables of the groups, if there are some.
    let mut low = if groups.len() > 1 { groups } else { Vec::new() };
    low.resize(shape.shift as usize, zero);
    low.push(write.address);
    let address = graph.concat(&low);
    let mut inputs = pins(graph, &WRITE_ADDRESS, address);
    inputs.extend([("CLKA", write.clock), ("CEA", enable), ("WEA", one)]);
    inputs.extend(DATA.into_iter().zip(data));
    inputs
}

fn parameters(memory: &Memory, shape: Shape, part: &Part) -> Vec<(&'static str, String)> {
    let width = format!("{:032b}", shape.width);
    let mut parameters = vec![("DATA_WIDTH_A", width.clone()), ("DATA_WIDTH_B", width)];
    let settings = [
        ("CLKAMUX", "CLKA"),
        ("CLKBMUX", "CLKB"),
        ("REGMODE_A", "NOREG"),
        ("REGMODE_B", "NOREG"),
        ("RESETMODE", "SYNC"),
        ("GSR", "DISABLED"),
    ];
    parameters.extend(settings.map(|(name, value)| (name, value.into())));
    let Some(initial) = &memory.initial else { return parameters };
    // A parameter has 20 bits for each row, of which the cell has 18.
    let mut content = vec![b'0'; 20 * ROWS as usize];
    for element in 0..memory.depth {
        for (bit, &pin) in (part.lo..).zip(&part.pins) {
            if initial.get(element * memory.width + bit) == Some(true) {
                let (row, column) = shape.place(element, pin);
                content[(20 * row + column) as usize] = b'1';
            }
        }
    }
    for (name, rows) in CONTENT.into_iter().zip(content.chunks(320)) {
        parameters.push((name, rows.iter().rev().map(|&bit| char::from(bit)).collect()));
    }
    parameters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_get_wider_as_memories_get_smaller() {
        let widths = [40, 512, 513, 2048, 4096, 8192, 16384]
            .map(|depth| Shape::new(depth).map(|shape| shape.width));
        assert_eq!(widths, [Some(36), Some(36), Some(18), Some(9), Some(4), Some(2), Some(1)]);
        assert_eq!(Shape::new(16385), None);
    }

    #[test]
    fn narrow_words_share_a_group() {
        let place = |depth, word, pin| Shape::new(depth).map(|shape| shape.place(word, pin));
        assert_eq!(place(512, 5, 20), Some((11, 2)));
        assert_eq!(place(1024, 5, 17), Some((5, 17)));
        assert_eq!(place(2048, 5, 8), Some((2, 17)));
        assert_eq!(place(4096, 7, 3), Some((1, 16)));
        assert_eq!(place(16384, 16 + 9, 0), Some((1, 10)));
    }
}
