//! Removes registers that always have the same value, or that nothing depends on.

use ferrite_aig::{Aig, Flop, Lit, Network};
use ferrite_ir::Direction;

/// The values that a signal can take, as a set: bit 0 for the value 0, and bit 1 for the value 1.
type Values = u8;
const ZERO: Values = 1;
const ONE: Values = 2;

/// Replaces registers that only ever hold one value by that value, and drops those that no output
/// depends on. A register that is never loaded and has no value at power-on counts as 0.
#[must_use]
pub fn remove_registers(network: &Network) -> Network {
    let values = Search::new(network).run();
    let old = &network.aig;
    let (mut aig, mut map) = (Aig::default(), vec![Lit::FALSE; old.len()]);
    for node in 1..old.len() as u32 {
        if let Some(fanins) = old.fanins(node) {
            let [a, b] = fanins.map(|lit| map[lit.node() as usize].flip(lit.inverted()));
            map[node as usize] = aig.and(a, b);
        } else {
            let input = aig.copy_input(old, node, &map);
            map[node as usize] = constant(values[node as usize]).map_or(input, Lit::constant);
        }
    }
    let mut out = network.with_logic(aig, &map);
    out.flops.retain(|flop| flop.output.node() != 0);
    drop_unused(&mut out);
    out
}

fn constant(values: Values) -> Option<bool> {
    (values == ZERO || values == ONE).then_some(values == ONE)
}

/// Finds the values of all nodes that can occur, starting from none and adding what follows.
struct Search<'a> {
    network: &'a Network,
    values: Vec<Values>,
    /// The flip-flop of each node that is the output of one.
    flops: Vec<Option<u32>>,
    /// What reads each node, as a range of `readers`. Flip-flops are numbered after the nodes.
    starts: Vec<u32>,
    readers: Vec<u32>,
    /// Nodes with new values.
    changed: Vec<u32>,
}

impl<'a> Search<'a> {
    fn new(network: &'a Network) -> Self {
        let count = network.aig.len();
        let mut edges = Vec::new();
        for node in 1..count as u32 {
            let fanins = network.aig.fanins(node).into_iter().flatten();
            edges.extend(fanins.map(|lit| (lit.node(), node)));
        }
        let mut flops = vec![None; count];
        for (number, flop) in (0..).zip(&network.flops) {
            flops[flop.output.node() as usize] = Some(number);
            edges.extend(flop.inputs().map(|lit| (lit.node(), count as u32 + number)));
        }
        let mut starts = vec![0; count + 1];
        for &(from, _) in &edges {
            starts[from as usize + 1] += 1;
        }
        for at in 0..count {
            starts[at + 1] += starts[at];
        }
        let (mut next, mut readers) = (starts.clone(), vec![0; edges.len()]);
        for (from, to) in edges {
            let place = &mut next[from as usize];
            readers[*place as usize] = to;
            *place += 1;
        }
        Self { network, values: vec![0; count], flops, starts, readers, changed: Vec::new() }
    }

    fn run(mut self) -> Vec<Values> {
        self.add(0, ZERO);
        for &node in self.network.aig.inputs() {
            if self.flops[node as usize].is_none() {
                self.add(node, ZERO | ONE);
            }
        }
        for flop in &self.network.flops {
            self.load(flop);
        }
        self.follow();
        // What has no value yet depends on registers that nothing ever sets.
        for flop in &self.network.flops {
            if self.values[flop.output.node() as usize] == 0 {
                self.add(flop.output.node(), ZERO);
                self.follow();
            }
        }
        self.values
    }

    fn of(&self, lit: Lit) -> Values {
        let values = self.values[lit.node() as usize];
        if lit.inverted() { values >> 1 | (values & 1) << 1 } else { values }
    }

    fn add(&mut self, node: u32, values: Values) {
        let known = &mut self.values[node as usize];
        if *known | values != *known {
            *known |= values;
            self.changed.push(node);
        }
    }

    fn follow(&mut self) {
        let network = self.network;
        let count = network.aig.len();
        while let Some(node) = self.changed.pop() {
            let (start, end) = (self.starts[node as usize], self.starts[node as usize + 1]);
            for at in start..end {
                let reader = self.readers[at as usize];
                if let Some(flop) = (reader as usize).checked_sub(count) {
                    self.load(&network.flops[flop]);
                } else if let Some([a, b]) = network.aig.fanins(reader) {
                    let (a, b) = (self.of(a), self.of(b));
                    self.add(reader, (a | b) & ZERO | a & b & ONE);
                }
            }
        }
    }

    /// Adds all values that a flip-flop can get.
    fn load(&mut self, flop: &Flop) {
        let value = |bit: bool| if bit { ONE } else { ZERO };
        let mut values = flop.initial.map_or(0, value);
        for (active, reset) in [flop.async_reset, flop.sync_reset].into_iter().flatten() {
            if self.of(active) & ONE != 0 {
                values |= value(reset);
            }
        }
        if flop.enable.is_none_or(|enable| self.of(enable) & ONE != 0) {
            values |= self.of(flop.data);
        }
        self.add(flop.output.node(), values);
    }
}

/// Drops flip-flops and blocks that no output depends on.
fn drop_unused(network: &mut Network) {
    let mut flops = vec![None; network.aig.len()];
    for (number, flop) in network.flops.iter().enumerate() {
        flops[flop.output.node() as usize] = Some(number);
    }
    let mut blocks = vec![None; network.aig.len()];
    for (number, block) in network.blocks.iter().enumerate() {
        for output in block.outputs.iter().flat_map(|(_, bits)| bits) {
            blocks[output.node() as usize] = Some(number);
        }
    }
    let mut used = vec![false; network.aig.len()];
    let outputs = network.ports.iter().filter(|port| port.direction == Direction::Output);
    let mut stack: Vec<Lit> = outputs.flat_map(|port| port.bits.iter().copied()).collect();
    while let Some(lit) = stack.pop() {
        let node = lit.node();
        if std::mem::replace(&mut used[node as usize], true) {
            continue;
        }
        stack.extend(network.aig.fanins(node).into_iter().flatten());
        if let Some(number) = flops[node as usize] {
            stack.extend(network.flops[number].inputs());
        }
        if let Some(number) = blocks[node as usize] {
            stack.extend(network.blocks[number].sinks());
        }
        stack.extend(network.aig.adder_of(node).into_iter().flat_map(|adder| adder.inputs));
    }
    network.flops.retain(|flop| used[flop.output.node() as usize]);
    network.blocks.retain(|block| {
        let mut outputs = block.outputs.iter().flat_map(|(_, bits)| bits);
        outputs.any(|output| used[output.node() as usize])
    });
}
