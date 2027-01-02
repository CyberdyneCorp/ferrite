//! From words to bits.
//!
//! The first step builds all logic that is in use. Reading a wire gives a temporary input, as its
//! driver may come later. The second step starts at the outputs, puts the drivers in place of these
//! inputs, and so drops what nothing reads. Loops through logic show up there bit by bit.

use std::collections::HashSet;
use std::fmt;

use ferrite_ir::{Direction, Graph, Module, Op, Value};

use crate::arithmetic::{Columns, Comparison, divide, less};
use crate::choices::{Chains, Part, Step, choose};
use crate::sums::{Choice, Sums, Term};
use crate::words::{Reads, Shift, insert, select, shift};
use crate::{Adder, Aig, Block, Flop, Lit, Network, NetworkPort};

/// Why a module has no logic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LowerError {
    /// A signal depends on itself without a register in between.
    Loop {
        /// The signals on the loop.
        names: Vec<String>,
    },
    /// The design has too many bits.
    TooLarge,
}

impl fmt::Display for LowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loop { names } => {
                write!(f, "combinational loop through {}", names.join(", "))
            }
            Self::TooLarge => write!(f, "the design has too many bits"),
        }
    }
}

impl std::error::Error for LowerError {}

/// Largest number of bits in all words of a design.
const MAX_BITS: usize = 1 << 30;

/// Forms of the logic that suit what it is mapped to.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// How to read from many words.
    pub reads: Reads,
    /// How many neighbouring bits, and then groups, each step of a comparison joins. At least 2.
    pub compare_group: usize,
    /// The least number of bits for which an adder is a carry chain, or `None` for no carry chains.
    pub shortest_chain: Option<usize>,
}

/// Builds the logic of a module.
///
/// # Errors
///
/// When the module has a combinational loop, or is too large.
pub fn lower(module: &Module, style: Style) -> Result<Network, LowerError> {
    let uses = count_uses(module);
    let mut draft = Draft::new(module, &uses, style)?;
    for index in 0..module.graph.nodes().len() {
        let value = Value(index as u32);
        if uses[index] > 0 && !draft.sums.is_inner(value) && !draft.chains.is_inner(value) {
            let bits = draft.operation(value);
            draft.starts[index] = draft.bits.len() as u32;
            draft.bits.extend(bits);
        }
    }
    draft.connect_wires();
    Resolver::new(&draft).run()
}

/// Start of the bits of a value that has none, or none yet.
const NOT_BUILT: u32 = u32::MAX;

/// What an input of the draft stands for.
#[derive(Clone, Copy)]
enum Source {
    Port { port: u32, bit: u32 },
    Register { register: u32, bit: u32 },
    Wire { wire: u32, bit: u32 },
    Block { block: u32, output: u32, bit: u32 },
}

struct Draft<'a> {
    module: &'a Module,
    style: Style,
    aig: Aig,
    uses: &'a [u32],
    sums: Sums<'a>,
    chains: Chains<'a>,
    /// Operands whose differences are in the logic.
    compared: HashSet<[Value; 2]>,
    /// Where the bits of each value start in `bits`.
    starts: Vec<u32>,
    bits: Vec<Lit>,
    /// What each input of `aig` stands for.
    sources: Vec<Source>,
    /// The driver of each bit of each wire.
    wires: Vec<Vec<Lit>>,
}

impl<'a> Draft<'a> {
    fn new(module: &'a Module, uses: &'a [u32], style: Style) -> Result<Self, LowerError> {
        let nodes = module.graph.nodes().iter().zip(uses);
        let bits = nodes.filter(|(_, uses)| **uses > 0).map(|(node, _)| node.width as usize);
        if bits.sum::<usize>() > MAX_BITS {
            return Err(LowerError::TooLarge);
        }
        let sums = Sums::new(&module.graph, uses);
        Ok(Self {
            module,
            style,
            aig: Aig::default(),
            uses,
            chains: Chains::new(&module.graph, uses, &sums),
            sums,
            compared: find_compared(&module.graph, uses),
            starts: vec![NOT_BUILT; uses.len()],
            bits: Vec::new(),
            sources: Vec::new(),
            wires: Vec::new(),
        })
    }

    fn graph(&self) -> &'a Graph {
        &self.module.graph
    }

    fn word(&self, value: Value) -> Vec<Lit> {
        let start = self.starts[value.0 as usize] as usize;
        self.bits[start..start + self.graph().width(value) as usize].to_vec()
    }

    fn bit(&self, value: Value) -> Lit {
        self.bits[self.starts[value.0 as usize] as usize]
    }

    fn add_inputs(&mut self, width: u32, source: impl Fn(u32) -> Source) -> Vec<Lit> {
        (0..width)
            .map(|bit| {
                self.sources.push(source(bit));
                self.aig.add_input()
            })
            .collect()
    }

    fn operation(&mut self, value: Value) -> Vec<Lit> {
        let node = self.graph().node(value);
        match node.op {
            Op::Constant(_) => self.constant(value),
            Op::Wire(wire) => self.add_inputs(node.width, |bit| Source::Wire { wire: wire.0, bit }),
            Op::Register(register) => {
                self.add_inputs(node.width, |bit| Source::Register { register: register.0, bit })
            }
            Op::Input(port) => self.add_inputs(node.width, |bit| Source::Port { port, bit }),
            Op::Output { block, output } => {
                self.add_inputs(node.width, |bit| Source::Block { block, output, bit })
            }
            Op::Not(a) => self.word(a).iter().map(|&bit| !bit).collect(),
            Op::And(a, b) => self.bitwise(a, b, Aig::and),
            Op::Or(a, b) => self.bitwise(a, b, Aig::or),
            Op::Xor(a, b) => self.bitwise(a, b, Aig::xor),
            Op::ReduceAnd(a) => vec![self.reduce(a, Lit::TRUE, Aig::and)],
            Op::ReduceOr(a) => vec![self.reduce(a, Lit::FALSE, Aig::or)],
            Op::ReduceXor(a) => vec![self.reduce(a, Lit::FALSE, Aig::xor)],
            Op::Concat(list) => {
                self.graph().list(list).iter().flat_map(|&part| self.word(part)).collect()
            }
            Op::Slice { of, lo } => {
                let start = self.starts[of.0 as usize] as usize + lo as usize;
                self.bits[start..start + node.width as usize].to_vec()
            }
            Op::SignExtend(a) => {
                let mut bits = self.word(a);
                bits.resize(node.width as usize, bits.last().copied().unwrap_or(Lit::FALSE));
                bits
            }
            Op::Mux { select, when_true, when_false } => {
                let select = self.bit(select);
                if self.sums.is_inner(when_true)
                    && let Some(choice) = self.sums.choice(value)
                {
                    return self.sum_of_choice(select, &choice);
                }
                if let Some((steps, other)) = self.chains.steps(value) {
                    return self.chain(&steps, other);
                }
                self.bitwise(when_true, when_false, |aig, high, low| aig.mux(select, high, low))
            }
            Op::OneHotMux(list) => self.one_hot_mux(self.graph().list(list)),
            Op::Add(..) | Op::Sub(..) | Op::Mul(..) => {
                let mut columns = Columns::new(node.width as usize);
                self.add_terms(&mut columns, &self.sums.terms(value));
                columns.sum(&mut self.aig, self.style.shortest_chain)
            }
            _ => self.arithmetic(node.op, node.width as usize),
        }
    }

    fn arithmetic(&mut self, op: Op, width: usize) -> Vec<Lit> {
        match op {
            Op::Divide(a, b) => self.divide(a, b).0,
            Op::Remainder(a, b) => self.divide(a, b).1,
            Op::Less(a, b) => {
                let group = self.style.compare_group;
                let differences = self.compared.contains(&operands(self.graph(), a, b));
                let how = Comparison { group, differences };
                vec![self.binary(a, b, |aig, a, b| less(aig, a, b, how))]
            }
            Op::Equal(a, b) => {
                let differ = self.bitwise(a, b, Aig::xor);
                vec![!self.aig.reduce(&differ, Lit::FALSE, Aig::or)]
            }
            Op::ShiftLeft(a, by) => self.shift(a, by, Shift::Left, false),
            Op::ShiftRight(a, by) => self.shift(a, by, Shift::Right, false),
            Op::ShiftRightSigned(a, by) => self.shift(a, by, Shift::Right, true),
            Op::Select { of, index, stride } => {
                let (word, index) = (self.word(of), self.word(index));
                select(&mut self.aig, &word, &index, stride as usize, width, self.style.reads)
            }
            Op::Insert { of, index, data, stride, lo } => {
                let (word, index, data) = (self.word(of), self.word(index), self.word(data));
                insert(&mut self.aig, &word, &index, &data, stride as usize, lo as usize)
            }
            _ => Vec::new(),
        }
    }

    /// The value of the first step that applies, or else another one.
    fn chain(&mut self, steps: &[Step], other: Value) -> Vec<Lit> {
        let mut parts: Vec<Part> = steps
            .iter()
            .map(|step| Part {
                applies: self.bit(step.select).flip(!step.wanted),
                word: self.word(step.value),
            })
            .collect();
        parts.push(Part { applies: Lit::TRUE, word: self.word(other) });
        choose(&mut self.aig, parts)
    }

    fn add_terms(&mut self, columns: &mut Columns, terms: &[Term]) {
        for &Term { value, negative } in terms {
            match self.graph().node(value).op {
                Op::Mul(a, b) if self.starts[value.0 as usize] == NOT_BUILT => {
                    let (a, b) = (self.word(a), self.word(b));
                    columns.add_product(&mut self.aig, &a, &b, negative);
                }
                _ => columns.add_word(&self.aig, &self.word(value), negative),
            }
        }
    }

    /// Chooses the term in which two sums differ before the addition, which then serves both.
    fn sum_of_choice(&mut self, select: Lit, choice: &Choice) -> Vec<Lit> {
        let Choice { common, when_true, when_false } = choice;
        let (high, low) = (self.word(when_true.value), self.word(when_false.value));
        let mut columns = Columns::new(high.len());
        self.add_terms(&mut columns, common);
        let (high_sign, low_sign) = (when_true.negative, when_false.negative);
        for (column, (&high, &low)) in high.iter().zip(&low).enumerate() {
            let bit = self.aig.mux(select, high.flip(high_sign), low.flip(low_sign));
            columns.add_bit(&self.aig, column, bit, false);
        }
        // A subtraction adds the inverse and 1.
        let one = self.aig.mux(select, Lit::constant(high_sign), Lit::constant(low_sign));
        columns.add_bit(&self.aig, 0, one, false);
        columns.sum(&mut self.aig, self.style.shortest_chain)
    }

    fn divide(&mut self, a: Value, b: Value) -> (Vec<Lit>, Vec<Lit>) {
        let chain = self.style.shortest_chain;
        self.binary(a, b, |aig, a, b| divide(aig, a, b, chain))
    }

    fn binary<T>(
        &mut self,
        a: Value,
        b: Value,
        f: impl FnOnce(&mut Aig, &[Lit], &[Lit]) -> T,
    ) -> T {
        let (a, b) = (self.word(a), self.word(b));
        f(&mut self.aig, &a, &b)
    }

    fn reduce(&mut self, a: Value, empty: Lit, f: fn(&mut Aig, Lit, Lit) -> Lit) -> Lit {
        let word = self.word(a);
        self.aig.reduce(&word, empty, f)
    }

    fn constant(&self, value: Value) -> Vec<Lit> {
        let Some(bits) = self.graph().constant_of(value) else { return Vec::new() };
        (0..bits.width()).map(|at| bits.get(at).map_or(Lit::UNKNOWN, Lit::constant)).collect()
    }

    fn bitwise(
        &mut self,
        a: Value,
        b: Value,
        mut f: impl FnMut(&mut Aig, Lit, Lit) -> Lit,
    ) -> Vec<Lit> {
        let (a, b) = (self.word(a), self.word(b));
        a.iter().zip(&b).map(|(&a, &b)| f(&mut self.aig, a, b)).collect()
    }

    fn shift(&mut self, a: Value, amount: Value, direction: Shift, signed: bool) -> Vec<Lit> {
        let (word, amount) = (self.word(a), self.word(amount));
        let fill = word.last().copied().filter(|_| signed).unwrap_or(Lit::FALSE);
        shift(&mut self.aig, &word, &amount, direction, fill)
    }

    fn one_hot_mux(&mut self, list: &[Value]) -> Vec<Lit> {
        let default = self.word(list[0]);
        let arms: Vec<(Lit, Vec<Lit>)> = list[1..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|arm| (self.bit(arm[0]), self.word(arm[1])))
            .collect();
        let mut out = Vec::with_capacity(default.len());
        for (at, &default) in default.iter().enumerate() {
            // Arms often agree in a bit, even if their words differ.
            let mut groups: Vec<(Lit, Vec<Lit>)> = Vec::new();
            for (select, word) in arms.iter().filter(|(_, word)| word[at] != Lit::UNKNOWN) {
                match groups.iter_mut().find(|(value, _)| *value == word[at]) {
                    Some((_, selects)) => selects.push(*select),
                    None => groups.push((word[at], vec![*select])),
                }
            }
            let mut terms: Vec<Lit> = Vec::with_capacity(groups.len() + 1);
            if default != Lit::UNKNOWN {
                groups.retain(|(value, _)| *value != default);
                let others: Vec<Lit> =
                    groups.iter().flat_map(|(_, selects)| selects.iter().copied()).collect();
                let none = !self.aig.reduce(&others, Lit::FALSE, Aig::or);
                terms.push(self.aig.and(none, default));
            }
            for (value, selects) in &groups {
                let any = self.aig.reduce(selects, Lit::FALSE, Aig::or);
                terms.push(self.aig.and(any, *value));
            }
            out.push(self.aig.reduce(&terms, Lit::UNKNOWN, Aig::or));
        }
        out
    }

    fn connect_wires(&mut self) {
        for wire in &self.module.wires {
            let mut bits = vec![Lit::UNKNOWN; wire.width as usize];
            for driver in &wire.drivers {
                if self.uses[driver.value.0 as usize] > 0 {
                    let word = self.word(driver.value);
                    let lo = driver.lo as usize;
                    bits[lo..lo + word.len()].copy_from_slice(&word);
                }
            }
            self.wires.push(bits);
        }
    }
}

/// The operands of all operations that find where two words differ.
fn find_compared(graph: &Graph, uses: &[u32]) -> HashSet<[Value; 2]> {
    let nodes = graph.nodes().iter().zip(uses).filter(|(_, uses)| **uses > 0);
    nodes
        .filter_map(|(node, _)| match node.op {
            Op::Equal(a, b) | Op::Xor(a, b) => Some(operands(graph, a, b)),
            _ => None,
        })
        .collect()
}

/// Two words in a fixed order. A word of which only the highest bits changed counts as the original,
/// as in the comparison of signed numbers.
fn operands(graph: &Graph, a: Value, b: Value) -> [Value; 2] {
    let original = |value: Value| match graph.node(value).op {
        Op::Concat(list) => match graph.node(graph.list(list)[0]).op {
            Op::Slice { of, lo: 0 } => of,
            _ => value,
        },
        _ => value,
    };
    let (a, b) = (original(a), original(b));
    [a.min(b), a.max(b)]
}

/// How often each value is used by operations that an output port depends on.
fn count_uses(module: &Module) -> Vec<u32> {
    let graph = &module.graph;
    let mut uses = vec![0; graph.nodes().len()];
    let mut stack: Vec<Value> = module.ports.iter().filter_map(|port| port.value).collect();
    while let Some(value) = stack.pop() {
        uses[value.0 as usize] += 1;
        if uses[value.0 as usize] > 1 {
            continue;
        }
        graph.for_operands(value, |operand| stack.push(operand));
        match graph.node(value).op {
            Op::Wire(wire) => {
                let wire = &module.wires[wire.0 as usize];
                stack.extend(wire.drivers.iter().map(|driver| driver.value));
            }
            Op::Register(register) => {
                let register = &module.registers[register.0 as usize];
                stack.extend([register.clock, register.next]);
                stack.extend(register.enable);
                stack.extend(register.async_reset.iter().map(|reset| reset.active));
                stack.extend(register.sync_reset.iter().map(|reset| reset.active));
            }
            Op::Output { block, .. } => {
                let block = &module.blocks[block as usize];
                stack.extend(block.inputs.iter().map(|(_, value)| *value));
            }
            _ => {}
        }
    }
    uses
}

/// Marks a node whose fan-in is being resolved.
const PENDING: Lit = Lit::UNKNOWN;

/// Copies the draft from the outputs on.
struct Resolver<'a> {
    draft: &'a Draft<'a>,
    /// For each node of the draft its position in the list of inputs, without the outputs of adders.
    input_index: Vec<u32>,
    /// The new literal of each node of the draft.
    done: Vec<Option<Lit>>,
    /// Nodes of which the value is asked for while it is computed.
    pending: Vec<bool>,
    out: Network,
    /// Registers of the draft in use, as register and bit, in the order of `out.flops`.
    flops: Vec<(u32, u32)>,
    /// Blocks of the module in use, in the order of `out.blocks`.
    blocks: Vec<u32>,
}

impl<'a> Resolver<'a> {
    fn new(draft: &'a Draft<'a>) -> Self {
        let mut input_index = vec![0; draft.aig.len()];
        let inputs = draft.aig.inputs().iter().filter(|&&node| draft.aig.adder_of(node).is_none());
        for (index, &node) in inputs.enumerate() {
            input_index[node as usize] = index as u32;
        }
        let mut done = vec![None; draft.aig.len()];
        done[0] = Some(Lit::FALSE);
        let pending = vec![false; draft.aig.len()];
        let out = Network { name: draft.module.name.clone(), ..Network::default() };
        Self { draft, input_index, done, pending, out, flops: Vec::new(), blocks: Vec::new() }
    }

    fn run(mut self) -> Result<Network, LowerError> {
        self.add_ports();
        for (index, port) in self.draft.module.ports.iter().enumerate() {
            let Some(value) = port.value.filter(|_| port.direction == Direction::Output) else {
                continue;
            };
            let bits = self.draft.word(value);
            let bits: Result<_, _> = bits.iter().map(|&bit| self.settle(bit)).collect();
            self.out.ports[index].bits = bits?;
        }
        // New flip-flops join the list while the inputs of earlier ones are resolved.
        let (mut flop, mut block) = (0, 0);
        while flop < self.flops.len() || block < self.blocks.len() {
            if flop < self.flops.len() {
                self.finish_flop(flop)?;
                flop += 1;
            } else {
                self.finish_block(block)?;
                block += 1;
            }
        }
        Ok(self.out)
    }

    fn add_ports(&mut self) {
        for port in &self.draft.module.ports {
            let width = if port.direction == Direction::Input { port.width } else { 0 };
            let bits = (0..width).map(|_| self.out.aig.add_input()).collect();
            self.out.ports.push(NetworkPort {
                name: port.name.clone(),
                direction: port.direction,
                offset: port.offset,
                ascending: port.ascending,
                bits,
            });
        }
    }

    /// The literal for a sink, where an unknown bit becomes 0.
    fn settle(&mut self, lit: Lit) -> Result<Lit, LowerError> {
        let lit = self.resolve(lit)?;
        Ok(if lit == Lit::UNKNOWN { Lit::FALSE } else { lit })
    }

    fn finish_flop(&mut self, index: usize) -> Result<(), LowerError> {
        let (register, bit) = self.flops[index];
        let register = &self.draft.module.registers[register as usize];
        let data = self.draft.word(register.next)[bit as usize];
        self.out.flops[index].data = self.settle(data)?;
        self.out.flops[index].clock = self.settle(self.draft.bit(register.clock))?;
        if let Some(reset) = &register.async_reset {
            let active = self.settle(self.draft.bit(reset.active))?;
            self.out.flops[index].async_reset = reset.value.get(bit).map(|value| (active, value));
        }
        if let Some(reset) = &register.sync_reset {
            let active = self.settle(self.draft.bit(reset.active))?;
            self.out.flops[index].sync_reset = reset.value.get(bit).map(|value| (active, value));
        }
        if let Some(enable) = register.enable {
            self.out.flops[index].enable = Some(self.settle(self.draft.bit(enable))?);
        }
        Ok(())
    }

    fn known(&self, lit: Lit) -> Option<Lit> {
        if lit == Lit::UNKNOWN {
            return Some(lit);
        }
        self.done[lit.node() as usize].map(|done| done.flip(lit.inverted()))
    }

    fn resolve(&mut self, lit: Lit) -> Result<Lit, LowerError> {
        let mut stack = vec![lit.node()];
        if lit == Lit::UNKNOWN {
            stack.clear();
        }
        while let Some(&node) = stack.last() {
            if self.done[node as usize].is_some() {
                stack.pop();
                continue;
            }
            let missing = self.step(node);
            if missing.is_empty() {
                self.pending[node as usize] = false;
                stack.pop();
                continue;
            }
            self.pending[node as usize] = true;
            if missing.iter().any(|&fanin| self.pending[fanin as usize]) {
                return Err(self.report_loop(&stack, &missing));
            }
            stack.extend(missing);
        }
        Ok(self.known(lit).unwrap_or(PENDING))
    }

    /// Computes a node, or returns what it still needs.
    fn step(&mut self, node: u32) -> Vec<u32> {
        let draft = self.draft;
        let result = if let Some([a, b]) = draft.aig.fanins(node) {
            match (self.known(a), self.known(b)) {
                (Some(a), Some(b)) => self.out.aig.and(a, b),
                (Some(Lit::FALSE), _) | (_, Some(Lit::FALSE)) => Lit::FALSE,
                (None, _) => return vec![a.node()],
                (_, None) => return vec![b.node()],
            }
        } else if let Some(adder) = draft.aig.adder_of(node) {
            return self.add_adder(adder);
        } else {
            match draft.sources[self.input_index[node as usize] as usize] {
                Source::Port { port, bit } => self.out.ports[port as usize].bits[bit as usize],
                Source::Register { register, bit } => self.add_flop(register, bit),
                Source::Block { block, output, bit } => match self.block_output(block, output, bit)
                {
                    Ok(lit) => lit,
                    Err(missing) => return vec![missing],
                },
                Source::Wire { wire, bit } => {
                    let driver = draft.wires[wire as usize][bit as usize];
                    match self.known(driver) {
                        Some(lit) => lit,
                        None => return vec![driver.node()],
                    }
                }
            }
        };
        self.done[node as usize] = Some(result);
        Vec::new()
    }

    /// A bit that a block gives, or a node that the block still needs. The first bit brings the block into the
    /// design.
    fn block_output(&mut self, block: u32, output: u32, bit: u32) -> Result<Lit, u32> {
        let place = match self.blocks.iter().position(|&known| known == block) {
            Some(place) => place,
            None => self.add_block(block)?,
        };
        Ok(self.out.blocks[place].outputs[output as usize].1[bit as usize])
    }

    /// Adds a block and returns its number, or a node that it still needs.
    fn add_block(&mut self, block: u32) -> Result<usize, u32> {
        let source = &self.draft.module.blocks[block as usize];
        let count = source.outputs.iter().map(|output| output.1).sum();
        let path = source.path;
        let mut first = if path.from.is_empty() {
            let outputs = (0..count).map(|_| self.out.aig.add_late_input(path.levels));
            outputs.map(Lit::node).min().unwrap_or(0)
        } else {
            let mut inputs = Vec::new();
            for &(_, value) in source.inputs.iter().filter(|(name, _)| path.from.contains(name)) {
                for lit in self.draft.word(value) {
                    inputs.push(self.known(lit).ok_or(lit.node())?);
                }
            }
            for input in inputs.iter_mut().filter(|input| **input == Lit::UNKNOWN) {
                *input = Lit::FALSE;
            }
            self.out.aig.add_passage(inputs, count, path.levels).node()
        };
        let outputs = source.outputs.iter().map(|&(name, width)| {
            first += width;
            (name, (first - width..first).map(Lit::new).collect())
        });
        let outputs = outputs.collect();
        self.out.blocks.push(Block {
            kind: source.kind,
            name: source.name.clone(),
            parameters: source.parameters.clone(),
            attributes: source.attributes.clone(),
            inputs: Vec::new(),
            outputs,
            names: source.names.clone(),
        });
        self.blocks.push(block);
        Ok(self.blocks.len() - 1)
    }

    fn finish_block(&mut self, index: usize) -> Result<(), LowerError> {
        let source = &self.draft.module.blocks[self.blocks[index] as usize];
        for &(name, value) in &source.inputs {
            let bits = self.draft.word(value);
            let bits: Result<_, _> = bits.iter().map(|&bit| self.settle(bit)).collect();
            self.out.blocks[index].inputs.push((name, bits?));
        }
        Ok(())
    }

    /// Adds an adder, or returns an input that it still needs.
    fn add_adder(&mut self, adder: &Adder) -> Vec<u32> {
        let mut inputs = [Lit::FALSE; 3];
        for (input, lit) in inputs.iter_mut().zip(adder.inputs) {
            match self.known(lit) {
                Some(Lit::UNKNOWN) => {}
                Some(lit) => *input = lit,
                None => return vec![lit.node()],
            }
        }
        let [sum, carry] = self.out.aig.add_adder(inputs);
        self.done[adder.sum as usize] = Some(sum);
        self.done[adder.carry() as usize] = Some(carry);
        Vec::new()
    }

    fn add_flop(&mut self, register: u32, bit: u32) -> Lit {
        let output = self.out.aig.add_input();
        let source = &self.draft.module.registers[register as usize];
        self.flops.push((register, bit));
        self.out.flops.push(Flop {
            name: source.names[bit as usize].clone(),
            output,
            data: Lit::FALSE,
            clock: Lit::FALSE,
            falling: source.falling,
            async_reset: None,
            sync_reset: None,
            enable: None,
            initial: source.initial.as_ref().and_then(|bits| bits.get(bit)),
        });
        output
    }

    fn report_loop(&self, stack: &[u32], missing: &[u32]) -> LowerError {
        let start = stack.iter().position(|node| missing.contains(node)).unwrap_or(0);
        let mut names: Vec<String> = Vec::new();
        for &node in &stack[start..] {
            let is_source =
                self.draft.aig.fanins(node).is_none() && self.draft.aig.adder_of(node).is_none();
            if !self.pending[node as usize] || !is_source {
                continue;
            }
            let source = self.draft.sources[self.input_index[node as usize] as usize];
            if let Source::Wire { wire, bit } = source {
                let wire = &self.draft.module.wires[wire as usize];
                let name = if wire.width == 1 {
                    format!("`{}`", wire.name)
                } else {
                    format!("bit {bit} of `{}`", wire.name)
                };
                if !names.contains(&name) && names.len() < 8 {
                    names.push(name);
                }
            }
        }
        LowerError::Loop { names }
    }
}
