//! Builds products from the multipliers of iCE40 UltraPlus FPGAs.

use ferrite_ir::{Block, BlockPath, Graph, Module, Op, Value};

/// Bits of each operand of a multiplier.
const OPERAND_WIDTH: u32 = 16;
/// Products that need fewer bits to add up than this stay in LUTs.
const LEAST_COST: u32 = 36;

/// Moves the most expensive products into at most `limit` multipliers. Use it after
/// [`use_block_ram`](crate::use_block_ram), which has to see all readers of an array.
pub fn use_multipliers(module: &mut Module, limit: usize) {
    let mut products: Vec<Product> = (0..module.graph.nodes().len() as u32)
        .filter_map(|index| Product::new(&mut module.graph, Value(index)))
        .collect();
    // For each multiplier, the most logic goes away.
    products.sort_by_key(|product| std::cmp::Reverse(product.saved / product.multipliers as u32));
    let mut free = limit;
    for product in products {
        if product.multipliers <= free {
            product.build(module, limit - free);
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
    fn new(graph: &mut Graph, value: Value) -> Option<Self> {
        let Op::Mul(a, b) = graph.node(value).op else { return None };
        let width = graph.width(value);
        let (a, b) = (parts(graph, a), parts(graph, b));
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

    fn build(&self, module: &mut Module, mut number: usize) {
        let mut sum: Option<Value> = None;
        for partial in &self.partials {
            let product = if partial.is_large() {
                number += 1;
                multiply(module, partial, number - 1)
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

/// Cuts an operand into parts for the multiplier. Only the highest may be signed.
fn parts(graph: &mut Graph, value: Value) -> Vec<Part> {
    let (width, signed) = significant(graph, value);
    let mut parts = Vec::new();
    for lo in (0..width).step_by(OPERAND_WIDTH as usize) {
        let part = (width - lo).min(OPERAND_WIDTH);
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
fn multiply(module: &mut Module, partial: &Partial, number: usize) -> Value {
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
    let graph = &mut module.graph;
    let (off, unused) = (graph.number(1, 0), graph.number(OPERAND_WIDTH, 0));
    let mut inputs: Vec<(&'static str, Value)> = OFF.iter().map(|&name| (name, off)).collect();
    inputs.extend([("C", unused), ("D", unused)]);
    for (name, part) in [("A", partial.a), ("B", partial.b)] {
        inputs.push((name, graph.extend(part.value, OPERAND_WIDTH, part.signed)));
    }
    let flag = |on: bool| u8::from(on).to_string();
    let output = graph.output(module.blocks.len() as u32, 0, 2 * OPERAND_WIDTH);
    let signed = partial.a.signed || partial.b.signed;
    module.blocks.push(Block {
        kind: "SB_MAC16",
        name: format!("multiplier${number}"),
        parameters: vec![
            ("A_SIGNED", flag(partial.a.signed)),
            ("B_SIGNED", flag(partial.b.signed)),
            // The result of the multiplier leaves directly.
            ("TOPOUTPUT_SELECT", "11".into()),
            ("BOTOUTPUT_SELECT", "11".into()),
        ],
        attributes: Vec::new(),
        inputs,
        outputs: vec![("O", 2 * OPERAND_WIDTH)],
        names: Vec::new(),
        path: Some(BlockPath { from: &["A", "B"], levels: 6 }),
    });
    module.graph.extend(output, partial.width, signed)
}
