//! Builds products from the multipliers of FPGAs.

use ferrite_ir::{Block, BlockPath, Graph, Module, Op, Value};

/// Products that need fewer bits to add up than this stay in LUTs.
const LEAST_COST: u32 = 36;

/// A multiplier that an FPGA has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Multiplier {
    /// `SB_MAC16` of iCE40 UltraPlus FPGAs.
    Ice40Up,
    /// `MULT18X18D` of ECP5 FPGAs.
    Ecp5,
}

impl Multiplier {
    /// Bits of each operand.
    fn width(self) -> u32 {
        match self {
            Self::Ice40Up => 16,
            Self::Ecp5 => 18,
        }
    }

    /// How many there are. The UP5K has 8. ECP5 FPGAs have 28 to 156, and the size is not known here.
    fn limit(self) -> usize {
        match self {
            Self::Ice40Up => 8,
            Self::Ecp5 => usize::MAX,
        }
    }
}

/// Moves the most expensive products into multipliers, as far as the FPGA has enough of them. Use it after the
/// search for memories, which has to see all readers of an array.
pub fn use_multipliers(module: &mut Module, kind: Multiplier) {
    let limit = kind.limit();
    let mut products: Vec<Product> = (0..module.graph.nodes().len() as u32)
        .filter_map(|index| Product::new(&mut module.graph, Value(index), kind.width()))
        .collect();
    // For each multiplier, the most logic goes away.
    products.sort_by_key(|product| std::cmp::Reverse(product.saved / product.multipliers as u32));
    let mut free = limit;
    for product in products {
        if product.multipliers <= free {
            product.build(module, kind, limit - free);
            free -= product.multipliers;
        }
    }
}

/// Some bits of an operand with their weight.
#[derive(Clone, Copy)]
struct Part {
    value: Value,
    lo: u32,
    width: u32,
    signed: bool,
}

/// A product of two parts. The sum of all gives the whole product.
struct Partial {
    a: Part,
    b: Part,
    /// Bits of the result that it reaches.
    width: u32,
    cost: u32,
}

impl Partial {
    /// Whether this is worth a multiplier.
    fn is_large(&self) -> bool {
        self.cost >= LEAST_COST && self.a.width > 2 && self.b.width > 2
    }
}

struct Product {
    value: Value,
    partials: Vec<Partial>,
    multipliers: usize,
    /// Bits that LUTs need not add up.
    saved: u32,
}

impl Product {
    fn new(graph: &mut Graph, value: Value, operand: u32) -> Option<Self> {
        let Op::Mul(a, b) = graph.node(value).op else { return None };
        let width = graph.width(value);
        let (a, b) = (parts(graph, a, operand), parts(graph, b, operand));
        let mut partials = Vec::new();
        for &a in &a {
            for &b in b.iter().filter(|b| a.lo + b.lo < width) {
                let width = width - a.lo - b.lo;
                let (a, b) = (cut(graph, a, width), cut(graph, b, width));
                let cost = bits_to_add(graph, a, b, width);
                partials.push(Partial { a, b, width, cost });
            }
        }
        let large = partials.iter().filter(|partial| partial.is_large());
        let (multipliers, saved) = (large.clone().count(), large.map(|partial| partial.cost).sum());
        (multipliers > 0).then_some(Self { value, partials, multipliers, saved })
    }

    fn build(&self, module: &mut Module, kind: Multiplier, mut number: usize) {
        let mut sum: Option<Value> = None;
        for partial in &self.partials {
            let product = if partial.is_large() {
                number += 1;
                multiply(module, kind, partial, number - 1)
            } else {
                let graph = &mut module.graph;
                let [a, b] = [partial.a, partial.b]
                    .map(|part| graph.extend(part.value, partial.width, part.signed));
                graph.mul(a, b)
            };
            let graph = &mut module.graph;
            let zeros = graph.number(partial.a.lo + partial.b.lo, 0);
            let term = graph.concat(&[zeros, product]);
            sum = Some(sum.map_or(term, |sum| graph.add(sum, term)));
        }
        if let Some(sum) = sum {
            module.replace(self.value, sum, format!("product${number}"));
        }
    }
}

/// Cuts an operand into parts of some width. Only the highest may be signed.
fn parts(graph: &mut Graph, value: Value, most: u32) -> Vec<Part> {
    let (width, signed) = significant(graph, value);
    let mut parts = Vec::new();
    for lo in (0..width).step_by(most as usize) {
        let part = (width - lo).min(most);
        let signed = signed && lo + part == width;
        parts.push(Part { value: graph.slice(value, lo, part), lo, width: part, signed });
    }
    parts
}

/// The number of low bits that decide the others, and whether those are copies of the highest one and not 0.
fn significant(graph: &Graph, value: Value) -> (u32, bool) {
    match graph.node(value).op {
        Op::SignExtend(of) => match significant(graph, of) {
            // A zero above makes the whole word unsigned.
            (width, false) if width < graph.width(of) => (width, false),
            (width, true) => (width, true),
            (width, false) => (width, true),
        },
        Op::Concat(list) => {
            let mut width = graph.width(value);
            for &part in graph.list(list).iter().rev() {
                let Some(bits) = graph.constant_of(part) else { break };
                let used = (0..bits.width()).rev().find(|&bit| bits.get(bit) != Some(false));
                width -= bits.width() - used.map_or(0, |bit| bit + 1);
                if used.is_some() {
                    break;
                }
            }
            (width, false)
        }
        Op::Constant(_) => {
            let used = graph
                .constant_of(value)
                .and_then(|bits| (0..bits.width()).rev().find(|&bit| bits.get(bit) != Some(false)));
            (used.map_or(0, |bit| bit + 1), false)
        }
        _ => (graph.width(value), false),
    }
}

/// Drops the bits of a part that do not reach a result with some bits.
fn cut(graph: &mut Graph, part: Part, width: u32) -> Part {
    if part.width <= width {
        return part;
    }
    Part { value: graph.slice(part.value, 0, width), width, signed: false, ..part }
}

/// How many bits the columns of a product have, if LUTs add them up.
fn bits_to_add(graph: &Graph, a: Part, b: Part, width: u32) -> u32 {
    let may_be_one = |part: Part| {
        let bits = graph.constant_of(part.value);
        (0..part.width).filter(move |&at| bits.is_none_or(|bits| bits.get(at) != Some(false)))
    };
    may_be_one(a).map(|at| may_be_one(b).filter(|other| at + other < width).count() as u32).sum()
}

/// Adds a multiplier, and returns its result.
fn multiply(module: &mut Module, kind: Multiplier, partial: &Partial, number: usize) -> Value {
    let (a, b) = (partial.a, partial.b);
    let graph = &mut module.graph;
    let [x, y] = [a, b].map(|part| graph.extend(part.value, kind.width(), part.signed));
    let block = Block {
        kind: "",
        name: format!("multiplier${number}"),
        parameters: Vec::new(),
        attributes: Vec::new(),
        inputs: Vec::new(),
        outputs: Vec::new(),
        names: Vec::new(),
        path: BlockPath { from: &[], levels: 0 },
    };
    let signed = [a.signed, b.signed];
    let block = match kind {
        Multiplier::Ice40Up => mac16(graph, [x, y], signed, block),
        Multiplier::Ecp5 => mult18x18d(graph, [x, y], signed, block),
    };
    let number = module.blocks.len() as u32;
    let outputs = block.outputs.iter().enumerate();
    let bits: Vec<Value> =
        outputs.map(|(at, &(_, width))| graph.output(number, at as u32, width)).collect();
    module.blocks.push(block);
    let product = graph.concat(&bits);
    graph.extend(product, partial.width, a.signed || b.signed)
}

fn mac16(graph: &mut Graph, [a, b]: [Value; 2], signed: [bool; 2], block: Block) -> Block {
    const OFF: [&str; 19] = [
        "CLK",
        "CE",
        "AHOLD",
        "BHOLD",
        "CHOLD",
        "DHOLD",
        "IRSTTOP",
        "IRSTBOT",
        "ORSTTOP",
        "ORSTBOT",
        "OLOADTOP",
        "OLOADBOT",
        "ADDSUBTOP",
        "ADDSUBBOT",
        "OHOLDTOP",
        "OHOLDBOT",
        "CI",
        "ACCUMCI",
        "SIGNEXTIN",
    ];
    let (off, unused) = (graph.number(1, 0), graph.number(16, 0));
    let mut inputs: Vec<(&'static str, Value)> = OFF.iter().map(|&name| (name, off)).collect();
    inputs.extend([("A", a), ("B", b), ("C", unused), ("D", unused)]);
    let [a_signed, b_signed] = signed.map(|on| u8::from(on).to_string());
    Block {
        kind: "SB_MAC16",
        parameters: vec![
            ("A_SIGNED", a_signed),
            ("B_SIGNED", b_signed),
            // The result of the multiplier leaves directly.
            ("TOPOUTPUT_SELECT", "11".into()),
            ("BOTOUTPUT_SELECT", "11".into()),
        ],
        inputs,
        outputs: vec![("O", 32)],
        path: BlockPath { from: &["A", "B"], levels: 6 },
        ..block
    }
}

fn mult18x18d(graph: &mut Graph, [a, b]: [Value; 2], signed: [bool; 2], block: Block) -> Block {
    /// The bits of both operands.
    const OPERANDS: [&str; 36] = [
        "A0", "A1", "A2", "A3", "A4", "A5", "A6", "A7", "A8", "A9", "A10", "A11", "A12", "A13",
        "A14", "A15", "A16", "A17", "B0", "B1", "B2", "B3", "B4", "B5", "B6", "B7", "B8", "B9",
        "B10", "B11", "B12", "B13", "B14", "B15", "B16", "B17",
    ];
    const RESULT: [&str; 36] = [
        "P0", "P1", "P2", "P3", "P4", "P5", "P6", "P7", "P8", "P9", "P10", "P11", "P12", "P13",
        "P14", "P15", "P16", "P17", "P18", "P19", "P20", "P21", "P22", "P23", "P24", "P25", "P26",
        "P27", "P28", "P29", "P30", "P31", "P32", "P33", "P34", "P35",
    ];
    let mut inputs = Vec::new();
    for (names, value) in OPERANDS.chunks(18).zip([a, b]) {
        inputs.extend((0..).zip(names).map(|(bit, &name)| (name, graph.slice(value, bit, 1))));
    }
    let [off, a_signed, b_signed] =
        [false, signed[0], signed[1]].map(|on| graph.number(1, on.into()));
    inputs.extend([
        ("SIGNEDA", a_signed),
        ("SIGNEDB", b_signed),
        ("SOURCEA", off),
        ("SOURCEB", off),
    ]);
    Block {
        kind: "MULT18X18D",
        inputs,
        outputs: RESULT.map(|name| (name, 1)).to_vec(),
        path: BlockPath { from: &OPERANDS, levels: 8 },
        ..block
    }
}
