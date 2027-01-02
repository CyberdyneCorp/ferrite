//! Covers logic with LUTs: as shallow as possible, and then as small as possible at that depth.

use ferrite_aig::{Adder, Aig, Block, Lit, Network, Passage};
use ferrite_ir::Direction;

use crate::netlist::{AdderBit, Cell, CellKind, Control, Net, Netlist, NetlistPort, Primitive};
use crate::{ecp5, ice40};
use ferrite_cut::{Cut, CutSet};

/// Rounds that choose by shared area, and then by what each node really adds.
const FLOW_ROUNDS: usize = 3;
const EXACT_ROUNDS: usize = 3;

/// Time through a LUT and the wire to it. One bit of a carry chain has no such wire, and neither has the switch
/// that joins two LUTs of an ECP5.
const LUT_DELAY: u32 = 8;
const CARRY_DELAY: u32 = 1;
const SWITCH_DELAY: u32 = 1;

/// Maps a design to LUTs of up to `inputs` inputs, from 2 to 6, and flip-flops.
#[must_use]
pub fn map_luts(network: &Network, inputs: usize, max_cuts: usize) -> Netlist {
    map(network, inputs, max_cuts, Cells::Generic)
}

/// Maps a design to the cells of iCE40 FPGAs, after [`adapt_to_ice40`](crate::adapt_to_ice40).
#[must_use]
pub fn map_ice40(network: &Network, max_cuts: usize) -> Netlist {
    let mut netlist = map(network, 4, max_cuts, Cells::Ice40);
    ice40::name_cells(&mut netlist);
    netlist
}

/// Maps a design to the cells of ECP5 FPGAs, after [`adapt_to_ecp5`](crate::adapt_to_ecp5).
#[must_use]
pub fn map_ecp5(network: &Network, max_cuts: usize) -> Netlist {
    let mut netlist = map(network, ecp5::LUT_INPUTS, max_cuts, Cells::Ecp5);
    ecp5::name_cells(&mut netlist);
    netlist
}

/// What LUTs, adders and flip-flops become.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cells {
    Generic,
    Ice40,
    Ecp5,
}

impl Cells {
    /// Whether a LUT with some inputs consists of two.
    fn is_double(self, inputs: usize) -> bool {
        self == Self::Ecp5 && inputs > 4
    }
}

fn map(network: &Network, inputs: usize, max_cuts: usize, cells: Cells) -> Netlist {
    let fanouts = count_fanouts(network);
    let cuts = CutSet::new(&network.aig, inputs, max_cuts, &fanouts);
    let mut mapper = Mapper::new(network, &cuts, &fanouts, cells);
    mapper.choose_by_flow(true);
    for _ in 0..FLOW_ROUNDS {
        mapper.update_cover();
        mapper.choose_by_flow(false);
    }
    mapper.update_cover();
    for _ in 0..EXACT_ROUNDS {
        mapper.choose_exactly();
        mapper.update_cover();
    }
    Writer::new(network, &mapper).write()
}

/// Number of uses of each node.
pub(crate) fn count_fanouts(network: &Network) -> Vec<u32> {
    let mut fanouts = vec![0; network.aig.len()];
    for sink in network.sinks() {
        fanouts[sink.node() as usize] += 1;
    }
    for node in 1..network.aig.len() as u32 {
        for fanin in network.aig.fanins(node).into_iter().flatten() {
            fanouts[fanin.node() as usize] += 1;
        }
    }
    for input in network.aig.adders().iter().flat_map(|adder| adder.inputs) {
        fanouts[input.node() as usize] += 1;
    }
    fanouts
}

/// When the inputs of the logic are ready. Blocks take about as long as a LUT.
fn block_arrivals(network: &Network) -> Vec<u32> {
    let mut arrival = vec![0; network.aig.len()];
    let outputs = network.blocks.iter().flat_map(|block| &block.outputs);
    for bit in outputs.flat_map(|(_, bits)| bits) {
        arrival[bit.node() as usize] = LUT_DELAY;
    }
    arrival
}

/// A LUT takes as long as two levels of logic.
fn passage_delay(passage: &Passage) -> u32 {
    passage.levels * LUT_DELAY / 2
}

struct Mapper<'a> {
    network: &'a Network,
    aig: &'a Aig,
    cuts: &'a CutSet,
    cells: Cells,
    /// The chosen cut of each node, by its number among the cuts of the node.
    choice: Vec<u32>,
    arrival: Vec<u32>,
    required: Vec<u32>,
    flow: Vec<f32>,
    /// Uses of each node in the current cover.
    uses: Vec<u32>,
    /// Uses to expect, from the covers so far.
    expected: Vec<f32>,
}

impl<'a> Mapper<'a> {
    fn new(network: &'a Network, cuts: &'a CutSet, fanouts: &[u32], cells: Cells) -> Self {
        let count = network.aig.len();
        Self {
            network,
            aig: &network.aig,
            cuts,
            cells,
            choice: vec![0; count],
            arrival: block_arrivals(network),
            required: vec![u32::MAX; count],
            flow: vec![0.0; count],
            uses: vec![0; count],
            expected: fanouts.iter().map(|&uses| uses.max(1) as f32).collect(),
        }
    }

    fn cut(&self, node: u32) -> &'a Cut {
        &self.cuts.of(node)[self.choice[node as usize] as usize]
    }

    fn nodes(&self) -> impl DoubleEndedIterator<Item = u32> + use<'a> {
        let aig = self.aig;
        (1..aig.len() as u32).filter(|&node| aig.fanins(node).is_some())
    }

    fn arrival_of(&self, cut: &Cut) -> u32 {
        cut.leaves().iter().map(|&leaf| self.arrival[leaf as usize]).max().unwrap_or(0)
            + self.delay_of(cut)
    }

    fn delay_of(&self, cut: &Cut) -> u32 {
        LUT_DELAY + if self.cells.is_double(cut.leaves().len()) { SWITCH_DELAY } else { 0 }
    }

    fn area_of(&self, cut: &Cut) -> u32 {
        1 + u32::from(self.cells.is_double(cut.leaves().len()))
    }

    /// Updates when the outputs of an adder or a passage are ready, at the first of them. Other nodes stay as
    /// they are.
    fn pass_cell(&mut self, node: u32) {
        if let Some(passage) = self.aig.passage_at(node) {
            let ready = passage.inputs.iter().map(|lit| self.arrival[lit.node() as usize]).max();
            let ready = ready.unwrap_or(0) + passage_delay(passage);
            self.arrival[passage.first as usize..][..passage.width as usize].fill(ready);
        }
        if let Some(adder) = self.aig.adder_of(node).filter(|adder| adder.sum == node) {
            let [a, b, carry] = adder.inputs.map(|lit| self.arrival[lit.node() as usize]);
            let entry = a.max(b) + LUT_DELAY;
            self.arrival[adder.sum as usize] = entry.max(carry + LUT_DELAY);
            self.arrival[adder.carry() as usize] = entry.max(carry + CARRY_DELAY);
        }
    }

    /// Gives the inputs of a passage the time that its outputs leave. They count as uses already.
    fn require_passage(&mut self, passage: &Passage) {
        let outputs = passage.outputs().map(|node| self.required[node as usize]);
        let limit = outputs.min().unwrap_or(0).saturating_sub(passage_delay(passage));
        for input in &passage.inputs {
            let required = &mut self.required[input.node() as usize];
            *required = limit.min(*required);
        }
    }

    /// Counts an adder as a use of its inputs, and gives them the time that its outputs leave.
    fn require_inputs(&mut self, adder: &Adder) {
        let sum = self.required[adder.sum as usize].saturating_sub(LUT_DELAY);
        let carry = self.required[adder.carry() as usize];
        let through = sum.min(carry.saturating_sub(LUT_DELAY));
        let limits = [through, through, sum.min(carry.saturating_sub(CARRY_DELAY))];
        for (input, limit) in adder.inputs.into_iter().zip(limits) {
            let at = input.node() as usize;
            self.uses[at] += 1;
            self.required[at] = self.required[at].min(limit);
        }
    }

    fn choose_by_flow(&mut self, fastest: bool) {
        for node in 1..self.aig.len() as u32 {
            if self.aig.fanins(node).is_none() {
                self.pass_cell(node);
                continue;
            }
            let at = node as usize;
            let mut best = (u32::MAX, f32::INFINITY, 0);
            for (number, cut) in self.cuts.of(node).iter().enumerate() {
                let arrival = self.arrival_of(cut);
                let leaves = cut.leaves().iter().map(|&leaf| self.flow[leaf as usize]);
                let flow = self.area_of(cut) as f32 + leaves.sum::<f32>();
                let better = if fastest {
                    (arrival, flow) < (best.0, best.1)
                } else {
                    arrival <= self.required[at] && (flow, arrival) < (best.1, best.0)
                };
                if better {
                    best = (arrival, flow, number as u32);
                }
            }
            self.choice[at] = best.2;
            self.arrival[at] = self.arrival_of(self.cut(node));
            self.flow[at] = best.1.min(1e30) / self.expected[at];
        }
    }

    /// Finds which nodes are in use, and when each must be ready.
    fn update_cover(&mut self) {
        self.uses.fill(0);
        self.required.fill(u32::MAX);
        let sinks: Vec<u32> = self.network.sinks().map(Lit::node).collect();
        let depth = sinks.iter().map(|&node| self.arrival[node as usize]).max().unwrap_or(0);
        for node in sinks {
            self.uses[node as usize] += 1;
            self.required[node as usize] = depth;
        }
        for node in (1..self.aig.len() as u32).rev() {
            let at = node as usize;
            if self.aig.fanins(node).is_none() {
                if let Some(adder) = self.aig.adder_of(node).filter(|adder| adder.sum == node) {
                    self.require_inputs(adder);
                }
                if let Some(passage) = self.aig.passage_at(node) {
                    self.require_passage(passage);
                }
            } else if self.uses[at] > 0 {
                let cut = self.cut(node);
                let before = self.required[at].saturating_sub(self.delay_of(cut));
                for &leaf in cut.leaves() {
                    self.uses[leaf as usize] += 1;
                    let required = &mut self.required[leaf as usize];
                    *required = (*required).min(before);
                }
            }
        }
        for (expected, &uses) in self.expected.iter_mut().zip(&self.uses) {
            *expected = ((2.0 * *expected + uses as f32) / 3.0).max(1.0);
        }
    }

    fn choose_exactly(&mut self) {
        let mut stack = Vec::new();
        for node in 1..self.aig.len() as u32 {
            if self.aig.fanins(node).is_none() {
                self.pass_cell(node);
                continue;
            }
            let at = node as usize;
            if self.uses[at] == 0 {
                self.arrival[at] = self.arrival_of(self.cut(node));
                continue;
            }
            self.release(self.cut(node), &mut stack);
            let mut best = (u32::MAX, u32::MAX, self.choice[at]);
            for (number, cut) in self.cuts.of(node).iter().enumerate() {
                let arrival = self.arrival_of(cut);
                if arrival > self.required[at] {
                    continue;
                }
                let area = self.occupy(cut, &mut stack);
                self.release(cut, &mut stack);
                if (area, arrival) < (best.0, best.1) {
                    best = (area, arrival, number as u32);
                }
            }
            self.choice[at] = best.2;
            self.occupy(self.cut(node), &mut stack);
            self.arrival[at] = self.arrival_of(self.cut(node));
        }
    }

    /// Adds the uses of a cut. Returns the area that this brings into the cover.
    fn occupy(&mut self, cut: &Cut, stack: &mut Vec<u32>) -> u32 {
        let mut area = self.area_of(cut);
        stack.extend_from_slice(cut.leaves());
        while let Some(node) = stack.pop() {
            self.uses[node as usize] += 1;
            if self.uses[node as usize] == 1 && self.aig.fanins(node).is_some() {
                let cut = self.cut(node);
                area += self.area_of(cut);
                stack.extend_from_slice(cut.leaves());
            }
        }
        area
    }

    fn release(&mut self, cut: &Cut, stack: &mut Vec<u32>) {
        stack.extend_from_slice(cut.leaves());
        while let Some(node) = stack.pop() {
            self.uses[node as usize] -= 1;
            if self.uses[node as usize] == 0 && self.aig.fanins(node).is_some() {
                stack.extend_from_slice(self.cut(node).leaves());
            }
        }
    }
}

/// Writes the chosen cover as a netlist.
struct Writer<'a> {
    network: &'a Network,
    mapper: &'a Mapper<'a>,
    /// The wire of each node, and of its inverse.
    nets: Vec<[Option<Net>; 2]>,
    out: Netlist,
}

impl<'a> Writer<'a> {
    fn new(network: &'a Network, mapper: &'a Mapper<'a>) -> Self {
        let mut nets = vec![[None; 2]; network.aig.len()];
        nets[0] = [Some(Net::Constant(false)), Some(Net::Constant(true))];
        let out = Netlist { name: network.name.clone(), ..Netlist::default() };
        Self { network, mapper, nets, out }
    }

    /// Whether enables and resets of flip-flops must act while they are high.
    fn active_high(&self) -> bool {
        self.mapper.cells == Cells::Ice40
    }

    fn write(mut self) -> Netlist {
        for &node in self.network.aig.inputs() {
            self.nets[node as usize][0] = Some(self.out.add_wire());
        }
        self.choose_phases();
        for node in self.mapper.nodes().filter(|&node| self.mapper.uses[node as usize] > 0) {
            for inverted in [false, true] {
                if let Some(output) = self.nets[node as usize][usize::from(inverted)] {
                    self.add_lut(self.mapper.cut(node), inverted, output);
                }
            }
        }
        self.add_adders();
        self.add_flops();
        self.add_blocks();
        self.add_ports();
        let sinks = self.network.sinks();
        let arrival = sinks.map(|lit| self.mapper.arrival[lit.node() as usize]);
        self.out.depth = arrival.max().unwrap_or(0).div_ceil(LUT_DELAY);
        self.out
    }

    /// Gives a wire to each node in use. Where only the inverse leaves the logic, the LUT computes
    /// that instead, as the LUTs that read it can absorb the inversion.
    fn choose_phases(&mut self) {
        let mut wanted = vec![[false; 2]; self.nets.len()];
        for lit in self.data_sinks() {
            wanted[lit.node() as usize][usize::from(lit.inverted())] = true;
        }
        for flop in &self.network.flops {
            // Flip-flops take both edges of the clock, and may take both polarities of the others.
            wanted[flop.clock.node() as usize][0] = true;
            for lit in flop.controls() {
                wanted[lit.node() as usize][usize::from(lit.inverted() && self.active_high())] =
                    true;
            }
        }
        for node in self.mapper.nodes() {
            let at = node as usize;
            if self.mapper.uses[at] > 0 {
                let [plain, inverted] = wanted[at];
                let plain = (plain || !inverted).then(|| self.out.add_wire());
                let inverted = inverted.then(|| self.out.add_wire());
                self.nets[at] = [plain, inverted];
            }
        }
        for &node in self.network.aig.inputs() {
            if wanted[node as usize][1] {
                let (input, output) = (self.net(Lit::new(node)), self.out.add_wire());
                self.nets[node as usize][1] = Some(output);
                let kind = CellKind::Lut { inputs: vec![input], table: 0b01, output };
                self.push("lut", kind);
            }
        }
    }

    fn data_sinks(&self) -> impl Iterator<Item = Lit> + use<'a> {
        let outputs = self.network.ports.iter().filter(|p| p.direction == Direction::Output);
        let outputs = outputs.flat_map(|port| port.bits.iter().copied());
        let adders = self.network.aig.adders().iter().flat_map(|adder| adder.inputs);
        outputs
            .chain(self.network.flops.iter().map(|flop| flop.data))
            .chain(adders)
            .chain(self.network.blocks.iter().flat_map(Block::sinks))
    }

    fn net(&self, lit: Lit) -> Net {
        let net = self.nets[lit.node() as usize][usize::from(lit.inverted())];
        net.unwrap_or(Net::Constant(false))
    }

    fn push(&mut self, kind_name: &str, kind: CellKind) {
        let name = format!("{kind_name}${}", self.out.cells.len());
        self.out.cells.push(Cell { name, kind });
    }

    fn add_lut(&mut self, cut: &Cut, inverted: bool, output: Net) {
        let mut table = if inverted { !cut.table } else { cut.table };
        let mut inputs = Vec::with_capacity(cut.leaves().len());
        for (at, &leaf) in cut.leaves().iter().enumerate() {
            let [plain, other] = self.nets[leaf as usize];
            if plain.is_none() && other.is_some() {
                table = ferrite_cut::truth::flip_input(table, at);
            }
            inputs.push(plain.or(other).unwrap_or(Net::Constant(false)));
        }
        if inputs.len() < 6 {
            table &= (1 << (1 << inputs.len())) - 1;
        }
        self.push("lut", CellKind::Lut { inputs, table, output });
    }

    fn control(&self, lit: Lit) -> Control {
        if lit.node() == 0 || self.active_high() {
            return Control { net: self.net(lit), high: true };
        }
        Control { net: self.net(lit.positive()), high: !lit.inverted() }
    }

    fn add_adders(&mut self) {
        let mut bits = Vec::new();
        for adder in self.network.aig.adders() {
            let inputs = adder.inputs.map(|lit| self.net(lit));
            let [sum, carry] = [adder.sum, adder.carry()].map(|node| {
                (self.mapper.uses[node as usize] > 0).then(|| self.net(Lit::new(node)))
            });
            if sum.is_some() || carry.is_some() {
                bits.push(AdderBit { inputs, sum, carry });
            }
        }
        if self.mapper.cells == Cells::Ecp5 {
            let carries = self.network.aig.adders().iter().map(Adder::carry);
            assert!(carries.into_iter().all(|node| self.mapper.uses[node as usize] <= 1));
            ecp5::add_chains(&mut self.out, &bits);
            return;
        }
        for primitive in bits.into_iter().flat_map(ice40::adder) {
            self.push("add", CellKind::Primitive(primitive));
        }
    }

    fn add_flops(&mut self) {
        for flop in &self.network.flops {
            let clock = Control {
                net: self.net(flop.clock.positive()),
                high: flop.clock.inverted() == flop.falling,
            };
            let output = self.net(flop.output);
            let kind = CellKind::Flop {
                clock,
                data: self.net(flop.data),
                output,
                async_reset: flop.async_reset.map(|(lit, value)| (self.control(lit), value)),
                sync_reset: flop.sync_reset.map(|(lit, value)| (self.control(lit), value)),
                enable: flop.enable.map(|lit| self.control(lit)),
                initial: flop.initial,
            };
            self.push("ff", kind);
            self.out.names.push((flop.name.clone(), output));
        }
    }

    fn add_blocks(&mut self) {
        for block in &self.network.blocks {
            let nets = |pins: &[(&'static str, Vec<Lit>)]| {
                let pins = pins.iter().map(|(name, bits)| {
                    (*name, bits.iter().map(|&bit| self.net(bit)).collect::<Vec<_>>())
                });
                pins.collect::<Vec<_>>()
            };
            let (inputs, outputs) = (nets(&block.inputs), nets(&block.outputs));
            for (output, bit, name) in &block.names {
                self.out.names.push((name.clone(), outputs[*output as usize].1[*bit as usize]));
            }
            let kind = CellKind::Primitive(Primitive {
                kind: block.kind.into(),
                parameters: block.parameters.clone(),
                attributes: block.attributes.clone(),
                inputs,
                outputs,
            });
            self.out.cells.push(Cell { name: block.name.clone(), kind });
        }
    }

    fn add_ports(&mut self) {
        for port in &self.network.ports {
            self.out.ports.push(NetlistPort {
                name: port.name.clone(),
                direction: port.direction,
                offset: port.offset,
                ascending: port.ascending,
                bits: port.bits.iter().map(|&bit| self.net(bit)).collect(),
            });
        }
    }
}
