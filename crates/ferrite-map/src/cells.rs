//! Covers logic with the gates of a library, for small area on paths close to the shortest.
//!
//! Each node can be built in two phases, itself and its inverse. A match of a cut with a gate asks
//! for some leaves inverted, and an inverter turns one phase into the other.

use std::fmt;
use std::sync::Arc;

use ferrite_aig::{Aig, Block, Lit, Network};
use ferrite_ir::Direction;
use ferrite_liberty::Library;

use crate::clock_gates::CLOCK_GATE;
use crate::flops::{ChosenFlop, choose_flop};
use crate::luts::count_fanouts;
use crate::matching::{MAX_INPUTS, Match, Matcher};
use crate::netlist::{Cell, CellKind, Net, Netlist, NetlistPort};
use ferrite_cut::{Cut, CutSet};

const FLOW_ROUNDS: usize = 3;
const EXACT_ROUNDS: usize = 3;

/// How much slower than necessary a result may be to save area, in percent. The last steps cost the
/// most: without tolerance, multipliers take 5 % more area for a path that is 3 % shorter.
const DEPTH_TOLERANCE: u32 = 10;

/// Why a design cannot be built with a library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapError {
    /// The library has no inverter.
    NoInverter,
    /// The library cannot build an AND of two signals.
    NoAnd,
    /// The library has no buffer.
    NoBuffer,
    /// The library has no cell that gives a constant.
    NoTie,
    /// The library has no clock gate.
    NoClockGate,
    /// The library has no flip-flop for a register.
    NoFlipFlop {
        /// Name of the register.
        register: String,
        /// What is missing.
        kind: &'static str,
    },
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoInverter => write!(f, "the library has no inverter that can be used"),
            Self::NoAnd => write!(f, "the library has no gate that can build an AND"),
            Self::NoBuffer => {
                write!(f, "the library has no buffer, which outputs for a layout need")
            }
            Self::NoTie => write!(f, "the library has no cell for constants, which a layout needs"),
            Self::NoClockGate => write!(f, "the library has no clock gate that can be used"),
            Self::NoFlipFlop { register, kind } => {
                write!(f, "the library has no flip-flop {kind}, which `{register}` needs")
            }
        }
    }
}

impl std::error::Error for MapError {}

/// Maps a design to the cells of a library, after [`adapt_flops`](crate::adapt_flops).
///
/// # Errors
///
/// When the library lacks a kind of cell that the design needs.
pub fn map_cells(
    network: &Network,
    library: &Library,
    max_cuts: usize,
) -> Result<Netlist, MapError> {
    let matcher = Matcher::new(library);
    let inverter = matcher.inverter.ok_or(MapError::NoInverter)?;
    let inverter_area = library.gates[inverter as usize].area;
    let mut flops = Vec::with_capacity(network.flops.len());
    for flop in &network.flops {
        let chosen = choose_flop(library, flop, inverter_area);
        flops.push(chosen.ok_or_else(|| MapError::NoFlipFlop {
            register: flop.name.clone(),
            kind: match flop.async_reset {
                None => "without reset",
                Some(_) => "with asynchronous set or reset",
            },
        })?);
    }
    let fanouts = count_fanouts(network);
    let cuts = CutSet::new(&network.aig, MAX_INPUTS, max_cuts, &fanouts);
    let mut mapper = Mapper::new(network, &cuts, &matcher, &flops, inverter_area as f32, &fanouts);
    mapper.choose_by_flow(true)?;
    let fastest = mapper.sinks().into_iter().map(|lit| mapper.arrival[phase(lit)]).max();
    let depth = fastest.unwrap_or(0) * (100 + DEPTH_TOLERANCE) / 100;
    for _ in 0..FLOW_ROUNDS {
        mapper.update_cover();
        mapper.update_required(depth);
        mapper.choose_by_flow(false)?;
    }
    mapper.update_cover();
    for _ in 0..EXACT_ROUNDS {
        mapper.update_required(depth);
        mapper.choose_exactly();
    }
    Ok(Writer::new(&mapper, library, inverter).write())
}

/// How one phase of a node is built.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Choice {
    /// It comes from a port or flip-flop, or is not built.
    Given,
    Inverter,
    /// It equals another phase, by its number.
    Copy(u32),
    Gate {
        cut: u32,
        found: u32,
    },
}

struct Mapper<'a> {
    network: &'a Network,
    aig: &'a Aig,
    cuts: &'a CutSet,
    matcher: &'a Matcher,
    flops: &'a [ChosenFlop],
    inverter_area: f32,
    /// The values below are for each phase of each node, see [`phase`].
    choice: Vec<Choice>,
    flow: Vec<f32>,
    /// When each phase is ready, as [`Match::delays`] count.
    arrival: Vec<u32>,
    /// When each phase must be ready.
    required: Vec<u32>,
    uses: Vec<u32>,
    expected: Vec<f32>,
}

/// The place of a literal in lists with two entries for each node.
fn phase(lit: Lit) -> usize {
    lit.node() as usize * 2 + usize::from(lit.inverted())
}

/// The phases of the leaves that a match needs.
fn leaves<'a>(cut: &'a Cut, found: &Match) -> impl Iterator<Item = usize> + use<'a> {
    let inverted = found.inverted;
    let leaves = cut.leaves().iter().enumerate();
    leaves.map(move |(at, &leaf)| leaf as usize * 2 + usize::from(inverted >> at & 1))
}

impl<'a> Mapper<'a> {
    fn new(
        network: &'a Network,
        cuts: &'a CutSet,
        matcher: &'a Matcher,
        flops: &'a [ChosenFlop],
        inverter_area: f32,
        fanouts: &[u32],
    ) -> Self {
        let count = network.aig.len() * 2;
        let mut mapper = Self {
            network,
            aig: &network.aig,
            cuts,
            matcher,
            flops,
            inverter_area,
            choice: vec![Choice::Given; count],
            flow: vec![0.0; count],
            arrival: vec![0; count],
            required: vec![u32::MAX; count],
            uses: vec![0; count],
            expected: (0..count).map(|at| fanouts[at / 2].max(1) as f32).collect(),
        };
        for &node in network.aig.inputs() {
            mapper.choice[phase(!Lit::new(node))] = Choice::Inverter;
        }
        for (flop, chosen) in network.flops.iter().zip(flops) {
            if chosen.inverted {
                mapper.choice[phase(flop.output)] = Choice::Inverter;
                mapper.choice[phase(!flop.output)] = Choice::Given;
            }
        }
        for at in 0..count {
            if mapper.choice[at] == Choice::Inverter {
                (mapper.flow[at], mapper.arrival[at]) = (inverter_area, matcher.inverter_delay);
            }
        }
        mapper
    }

    /// Everything that leaves the logic.
    fn sinks(&self) -> Vec<Lit> {
        let outputs = self.network.ports.iter().filter(|p| p.direction == Direction::Output);
        let outputs = outputs.flat_map(|port| port.bits.iter().copied());
        let flops = self.flops.iter().flat_map(ChosenFlop::inputs);
        outputs.chain(flops).chain(self.network.blocks.iter().flat_map(Block::sinks)).collect()
    }

    fn nodes(&self) -> impl DoubleEndedIterator<Item = u32> + use<'a> {
        let aig = self.aig;
        (1..aig.len() as u32).filter(|&node| aig.fanins(node).is_some())
    }

    /// What a phase of a node is a copy of, if anything.
    fn copy_of(&self, at: usize) -> Option<usize> {
        let copy = self.cuts.of((at / 2) as u32).iter().find_map(Cut::copy_of)?;
        Some(phase(copy.flip(at % 2 == 1)))
    }

    /// Calls `f` with every gate that can build a phase of a node.
    fn for_options(&self, at: usize, mut f: impl FnMut(Choice, &'a Cut, &'a Match)) {
        for (number, cut) in self.cuts.of((at / 2) as u32).iter().enumerate() {
            let table = if at % 2 == 1 { !cut.table } else { cut.table };
            for found in self.matcher.find(table, cut.leaves().len()) {
                let choice = Choice::Gate { cut: number as u32, found };
                f(choice, cut, self.matcher.get(found));
            }
        }
    }

    fn arrival_of(&self, cut: &Cut, found: &Match) -> u32 {
        let leaves = leaves(cut, found).zip(found.delays);
        leaves.map(|(leaf, delay)| self.arrival[leaf] + u32::from(delay)).max().unwrap_or(0)
    }

    fn choose_by_flow(&mut self, fastest: bool) -> Result<(), MapError> {
        for node in self.nodes() {
            let first = node as usize * 2;
            if self.copy_of(first).is_some() {
                for at in [first, first + 1] {
                    let Some(source) = self.copy_of(at) else { continue };
                    self.choice[at] = Choice::Copy(source as u32);
                    (self.arrival[at], self.flow[at]) = (self.arrival[source], self.flow[source]);
                }
                continue;
            }
            let better = |at: usize, new: (f32, u32), old: (f32, u32)| {
                if fastest {
                    (new.1, new.0) < (old.1, old.0)
                } else {
                    new.1 <= self.required[at] && new < old
                }
            };
            let mut best = [(f32::INFINITY, u32::MAX, Choice::Given); 2];
            for (side, best) in best.iter_mut().enumerate() {
                let at = first + side;
                self.for_options(at, |choice, cut, found| {
                    let inputs = leaves(cut, found).map(|leaf| self.flow[leaf]);
                    let flow = found.area + inputs.sum::<f32>();
                    let arrival = self.arrival_of(cut, found);
                    if better(at, (flow, arrival), (best.0, best.1)) {
                        *best = (flow, arrival, choice);
                    }
                });
            }
            for side in [0, 1] {
                let (flow, arrival, _) = best[1 - side];
                let inverted = (
                    flow + self.inverter_area,
                    arrival.saturating_add(self.matcher.inverter_delay),
                );
                if better(first + side, inverted, (best[side].0, best[side].1)) {
                    best[side] = (inverted.0, inverted.1, Choice::Inverter);
                }
            }
            if !best[0].0.is_finite() {
                return Err(MapError::NoAnd);
            }
            for (side, (flow, arrival, choice)) in best.into_iter().enumerate() {
                let at = first + side;
                self.choice[at] = choice;
                self.arrival[at] = arrival;
                self.flow[at] = flow / self.expected[at];
            }
        }
        Ok(())
    }

    fn update_cover(&mut self) {
        self.uses.fill(0);
        let mut stack = Vec::new();
        for lit in self.sinks() {
            self.occupy(phase(lit), &mut stack);
        }
        for (expected, &uses) in self.expected.iter_mut().zip(&self.uses) {
            *expected = ((2.0 * *expected + uses as f32) / 3.0).max(1.0);
        }
    }

    /// Finds when each phase must be ready, so that the cover takes at most `depth`.
    fn update_required(&mut self, depth: u32) {
        self.required.fill(u32::MAX);
        for lit in self.sinks() {
            self.required[phase(lit)] = depth;
        }
        for node in self.nodes().rev() {
            for at in self.inverter_last(node).into_iter().rev() {
                if self.uses[at] == 0 {
                    continue;
                }
                let choice = self.choice[at];
                let ready = self.required[at];
                let mut required = std::mem::take(&mut self.required);
                self.for_inputs(at, choice, |input, delay| {
                    required[input] = required[input].min(ready.saturating_sub(delay));
                });
                self.required = required;
            }
        }
    }

    /// Calls `f` with what the choice for a phase reads, and the delay from there. Returns its area.
    fn for_inputs(&self, at: usize, choice: Choice, mut f: impl FnMut(usize, u32)) -> f32 {
        match choice {
            Choice::Given => 0.0,
            Choice::Copy(source) => {
                f(source as usize, 0);
                0.0
            }
            Choice::Inverter => {
                f(at ^ 1, self.matcher.inverter_delay);
                self.inverter_area
            }
            Choice::Gate { cut, found } => {
                let cut = &self.cuts.of((at / 2) as u32)[cut as usize];
                let found = self.matcher.get(found);
                let leaves = leaves(cut, found).zip(found.delays);
                leaves.for_each(|(leaf, delay)| f(leaf, delay.into()));
                found.area
            }
        }
    }

    /// Adds a use of a phase. Returns the area that this brings into the cover.
    fn occupy(&mut self, at: usize, stack: &mut Vec<usize>) -> f32 {
        let mut area = 0.0;
        stack.push(at);
        while let Some(at) = stack.pop() {
            self.uses[at] += 1;
            if self.uses[at] == 1 {
                area += self.for_inputs(at, self.choice[at], |input, _| stack.push(input));
            }
        }
        area
    }

    fn release(&mut self, at: usize, stack: &mut Vec<usize>) {
        stack.push(at);
        while let Some(at) = stack.pop() {
            self.uses[at] -= 1;
            if self.uses[at] == 0 {
                self.for_inputs(at, self.choice[at], |input, _| stack.push(input));
            }
        }
    }

    /// The area that a choice brings into the cover, which stays as it was.
    fn cost(&mut self, at: usize, choice: Choice, stack: &mut Vec<usize>) -> f32 {
        let mut inputs = [0; MAX_INPUTS];
        let mut count = 0;
        let mut area = self.for_inputs(at, choice, |input, _| {
            inputs[count] = input;
            count += 1;
        });
        for &input in &inputs[..count] {
            area += self.occupy(input, stack);
        }
        for &input in &inputs[..count] {
            self.release(input, stack);
        }
        area
    }

    fn choose_exactly(&mut self) {
        let mut stack = Vec::new();
        let mut options = Vec::new();
        for node in self.nodes() {
            self.update_arrival(node);
            for at in self.inverter_last(node) {
                if self.uses[at] > 0 && !matches!(self.choice[at], Choice::Copy(_)) {
                    self.choose_phase(at, &mut options, &mut stack);
                }
            }
            self.update_arrival(node);
        }
    }

    /// The phases of a node. An inverter reads the other phase, and so comes after it.
    fn inverter_last(&self, node: u32) -> [usize; 2] {
        let first = node as usize * 2;
        let inverter = usize::from(self.choice[first] == Choice::Inverter);
        [first + inverter, first + 1 - inverter]
    }

    fn update_arrival(&mut self, node: u32) {
        for at in self.inverter_last(node) {
            self.arrival[at] = self.arrival_by(at, self.choice[at]).0;
        }
    }

    /// Takes the choice for a phase in use that adds the least area and is ready in time.
    fn choose_phase(&mut self, at: usize, options: &mut Vec<Choice>, stack: &mut Vec<usize>) {
        let uses = std::mem::replace(&mut self.uses[at], 1);
        self.release(at, stack);
        options.clear();
        self.for_options(at, |choice, _, _| options.push(choice));
        if self.choice[at ^ 1] != Choice::Inverter {
            options.push(Choice::Inverter);
        }
        let mut best = (f32::INFINITY, u32::MAX, self.choice[at]);
        for &choice in options.iter() {
            let (arrival, own_area) = self.arrival_by(at, choice);
            // Counting all of the area takes long, and the gate alone may already have too much.
            if arrival > self.required[at] || own_area > best.0 {
                continue;
            }
            let area = self.cost(at, choice, stack);
            if (area, arrival) < (best.0, best.1) {
                best = (area, arrival, choice);
            }
        }
        (self.choice[at], self.arrival[at]) = (best.2, best.1);
        if best.2 == Choice::Inverter {
            let before = self.required[at].saturating_sub(self.matcher.inverter_delay);
            self.required[at ^ 1] = self.required[at ^ 1].min(before);
        }
        self.occupy(at, stack);
        self.uses[at] = uses;
    }

    /// When a phase is ready with a choice, and the area of the gate.
    fn arrival_by(&self, at: usize, choice: Choice) -> (u32, f32) {
        let mut latest = 0;
        let area = self.for_inputs(at, choice, |input, delay| {
            latest = latest.max(self.arrival[input] + delay)
        });
        (latest, area)
    }
}

struct Writer<'a> {
    mapper: &'a Mapper<'a>,
    library: &'a Library,
    inverter: u32,
    nets: Vec<Net>,
    out: Netlist,
}

impl<'a> Writer<'a> {
    fn new(mapper: &'a Mapper<'a>, library: &'a Library, inverter: u32) -> Self {
        let out = Netlist { name: mapper.network.name.clone(), ..Netlist::default() };
        let mut nets = vec![Net::Constant(false); mapper.choice.len()];
        nets[1] = Net::Constant(true);
        Self { mapper, library, inverter, nets, out }
    }

    fn write(mut self) -> Netlist {
        for &node in self.mapper.aig.inputs() {
            self.nets[node as usize * 2] = self.out.add_wire();
        }
        for at in 2..self.nets.len() {
            let input = at % 2 == 0 && self.mapper.aig.fanins((at / 2) as u32).is_none();
            if let Choice::Copy(source) = self.mapper.choice[at] {
                self.nets[at] = self.nets[source as usize];
            } else if self.mapper.uses[at] > 0 && !input {
                self.nets[at] = self.out.add_wire();
            }
        }
        // Flip-flops that store the inverse drive the other phase, even if nothing else reads it.
        for (flop, chosen) in self.mapper.network.flops.iter().zip(self.mapper.flops) {
            if chosen.inverted && self.mapper.uses[phase(!flop.output)] == 0 {
                self.nets[phase(!flop.output)] = self.out.add_wire();
            }
        }
        for at in 2..self.nets.len() {
            if self.mapper.uses[at] > 0 {
                self.add_gate(at);
            }
        }
        self.add_flops();
        self.add_clock_gates();
        for port in &self.mapper.network.ports {
            self.out.ports.push(NetlistPort {
                name: port.name.clone(),
                direction: port.direction,
                offset: port.offset,
                ascending: port.ascending,
                bits: port.bits.iter().map(|&bit| self.nets[phase(bit)]).collect(),
            });
        }
        self.out.depth = self.depth();
        self.out
    }

    fn push(&mut self, kind: &str, cell: CellKind, area: f64) {
        let name = format!("{kind}${}", self.out.cells.len());
        self.out.cells.push(Cell { name, kind: cell });
        self.out.area += area;
    }

    fn add_gate(&mut self, at: usize) {
        let (gate, inputs) = match self.mapper.choice[at] {
            Choice::Given | Choice::Copy(_) => return,
            Choice::Inverter => (self.inverter, vec![(0, self.nets[at ^ 1])]),
            Choice::Gate { cut, found } => {
                let cut = &self.mapper.cuts.of((at / 2) as u32)[cut as usize];
                let found = self.mapper.matcher.get(found);
                let nets = leaves(cut, found).map(|leaf| self.nets[leaf]);
                let mut inputs: Vec<_> =
                    found.pins.iter().map(|&pin| usize::from(pin)).zip(nets).collect();
                inputs.sort_unstable_by_key(|(pin, _)| *pin);
                (found.gate, inputs)
            }
        };
        let gate = &self.library.gates[gate as usize];
        let inputs = inputs.into_iter().map(|(pin, net)| (gate.inputs[pin].as_str().into(), net));
        let kind = CellKind::Library {
            cell: gate.name.as_str().into(),
            inputs: inputs.collect(),
            output: (gate.output.as_str().into(), self.nets[at]),
        };
        self.push("g", kind, gate.area);
    }

    fn add_flops(&mut self) {
        for (flop, chosen) in self.mapper.network.flops.iter().zip(self.mapper.flops) {
            let cell = &self.library.flip_flops[chosen.cell];
            let net = |lit| self.nets[phase(lit)];
            let mut inputs: Vec<(Arc<str>, Net)> = vec![
                (cell.clock.as_str().into(), net(chosen.clock)),
                (cell.data.as_str().into(), net(chosen.data)),
            ];
            let controls = [
                (&cell.clear, chosen.clear),
                (&cell.preset, chosen.preset),
                (&cell.enable, chosen.enable),
            ];
            for (pin, lit) in controls {
                if let (Some((pin, _)), Some(lit)) = (pin, lit) {
                    inputs.push((pin.as_str().into(), net(lit)));
                }
            }
            let output = net(flop.output.flip(chosen.inverted));
            // The name belongs to the value itself, which may have no wire.
            self.out.names.push(if !chosen.inverted || self.mapper.uses[phase(flop.output)] > 0 {
                (flop.name.clone(), net(flop.output))
            } else {
                (format!("{}$inverse", flop.name), output)
            });
            let kind = CellKind::Library {
                cell: cell.name.as_str().into(),
                inputs,
                output: (cell.outputs[chosen.output].0.as_str().into(), output),
            };
            self.push("ff", kind, cell.area);
        }
    }

    fn add_clock_gates(&mut self) {
        let gates = &self.library.clock_gates;
        let Some(gate) = gates.iter().min_by(|a, b| a.area.total_cmp(&b.area)) else { return };
        for block in self.mapper.network.blocks.iter().filter(|block| block.kind == CLOCK_GATE) {
            let (inputs, outputs) = (&block.inputs, &block.outputs);
            let net = |pins: &[(&str, Vec<Lit>)], at: usize| self.nets[phase(pins[at].1[0])];
            let kind = CellKind::Library {
                cell: gate.name.as_str().into(),
                inputs: vec![
                    (gate.clock.as_str().into(), net(inputs, 0)),
                    (gate.enable.as_str().into(), net(inputs, 1)),
                ],
                output: (gate.output.as_str().into(), net(outputs, 0)),
            };
            self.out.cells.push(Cell { name: block.name.clone(), kind });
            self.out.area += gate.area;
        }
    }

    /// Number of gates on the longest path of the final cover.
    fn depth(&self) -> u32 {
        let mut arrival = vec![0u32; self.nets.len()];
        for node in 1..self.mapper.aig.len() {
            let mut sides = [node * 2, node * 2 + 1];
            // An inverter needs the other side first.
            if self.mapper.choice[sides[0]] == Choice::Inverter {
                sides.reverse();
            }
            for at in sides {
                let mut latest = None;
                self.mapper.for_inputs(at, self.mapper.choice[at], |input, _| {
                    latest = latest.max(Some(arrival[input]));
                });
                let own = u32::from(!matches!(self.mapper.choice[at], Choice::Copy(_)));
                arrival[at] = latest.map_or(0, |latest| latest + own);
            }
        }
        self.mapper.sinks().iter().map(|&lit| arrival[phase(lit)]).max().unwrap_or(0)
    }
}
