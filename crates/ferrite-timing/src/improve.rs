//! Makes a netlist faster with buffers and stronger cells.

use ferrite_ir::Direction;
use ferrite_liberty::{Arc, CellTiming, Library};
use ferrite_map::{Cell, CellKind, Net, Netlist};

use crate::Conditions;
use crate::analysis::{START, arrivals, causes, latest_end};
use crate::buffers::add_buffers;
use crate::design::{Design, Node, overloads};
use crate::families::{Families, Member, Stage};
use crate::slacks::Slacks;

/// Rounds of analysis and new strengths. Few designs need more than five.
const MAX_ROUNDS: usize = 10;
/// Rounds without a better result before the end.
const PATIENCE: usize = 2;
/// What each round aims for, compared with the best result so far. A harder goal makes many more cells stronger
/// than necessary.
const GOAL: f32 = 0.98;
/// The time to spare that a cell may use up to become smaller. Others on the same path want to do so too.
const SHARE: f32 = 0.1;
/// How much a stronger cell must gain for its area, compared with a buffer. With less, multipliers grow by another
/// 2 % without being faster.
const PRICE: f32 = 0.15;

/// What [`improve`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Improvement {
    /// Buffers that it added.
    pub buffers: usize,
    /// Cells that it replaced by stronger or weaker ones.
    pub resized: usize,
}

/// Adds buffers and changes the strength of cells until the period of the conditions is met, or until nothing gets
/// faster. Returns `None` and changes nothing if the library lacks the data.
pub fn improve(
    netlist: &mut Netlist,
    library: &Library,
    conditions: Conditions,
) -> Option<Improvement> {
    let families = Families::new(library);
    let stage = families.stage?;
    let mut design = Design::new(netlist, library, conditions.output_load)?;
    let cells = design.nodes.len();
    let wires = add_buffers(&mut design, stage, conditions.max_readers, library)?;
    let members = choose_members(&mut design, &families, stage, conditions.period)?;
    let resized = write_back(netlist, &design, &members, cells);
    netlist.wires = wires as u32;
    let ports = netlist.ports.iter_mut().filter(|port| port.direction == Direction::Output);
    let bits = ports.flat_map(|port| &mut port.bits).filter(|bit| matches!(bit, Net::Wire(_)));
    for (bit, &wire) in bits.zip(&design.outputs) {
        *bit = Net::Wire(wire);
    }
    netlist.depth = design.depth();
    Some(Improvement { buffers: design.nodes.len() - cells, resized })
}

/// Finds the strength of each cell.
fn choose_members<'a>(
    design: &mut Design<'a>,
    families: &Families<'a>,
    stage: Stage<'a>,
    wanted: Option<f32>,
) -> Option<Vec<Member<'a>>> {
    let wanted = wanted.unwrap_or(0.0);
    let price = PRICE * stage.delay / stage.buffer.area as f32;
    let (mut best, mut best_members, mut since) = (Round::WORST, Vec::new(), 0);
    for _ in 0..MAX_ROUNDS {
        let edges = arrivals(design);
        let members = design.nodes.iter().map(|node| families.member(node.name));
        let members = members.collect::<Option<Vec<_>>>()?;
        let round = Round {
            overloaded: design.overloaded(),
            period: latest_end(design, &edges)?.time.max(wanted),
            area: members.iter().map(|member| member.area).sum(),
        };
        since += 1;
        if round.is_better(&best) {
            (best, best_members, since) = (round, members, 0);
        }
        if since == PATIENCE {
            break;
        }
        let slacks = Slacks::new(design, edges, wanted.max(best.period * GOAL));
        resize(design, families, &slacks, price);
    }
    Some(best_members)
}

/// How good the strengths of a round are.
struct Round {
    /// Cells with a larger load than they may have.
    overloaded: usize,
    /// The period, or the wanted one if that is longer.
    period: f32,
    area: f64,
}

impl Round {
    const WORST: Self = Self { overloaded: usize::MAX, period: f32::INFINITY, area: f64::INFINITY };

    /// The load counts first, then the period, and the area only among equally fast ones.
    fn is_better(&self, other: &Self) -> bool {
        let order = self.overloaded.cmp(&other.overloaded);
        let order = order.then(self.period.total_cmp(&other.period));
        order.then(self.area.total_cmp(&other.area)).is_lt()
    }
}

/// Gives each cell the smallest strength that is in time, or the one that gains most. Starts at the ends of the
/// paths, so that each cell knows its load.
fn resize<'a>(design: &mut Design<'a>, families: &Families<'a>, slacks: &Slacks, price: f32) {
    let mut driver = vec![None; design.loads.len()];
    for (number, node) in design.nodes.iter().enumerate() {
        driver[node.output as usize] = Some(number as u32);
    }
    for at in (0..design.order.len()).rev() {
        let number = design.order[at];
        let node = &design.nodes[number as usize];
        let members = families.of(node.name);
        let spare = slacks.of(node.output);
        let allowed = |member: &&Member<'a>| {
            !overloads(member.timing, node.pin, design.loads[node.output as usize])
        };
        let in_place = |member: &Member<'a>| member.name == node.name && allowed(&member);
        // Most cells are not critical, and as small as they can be.
        if members.len() < 2 || spare >= 0.0 && in_place(&members[0]) {
            continue;
        }
        let place = Place::new(design, slacks, &driver, node);
        let needed = place.slack(node.timing).max(0.0) * (1.0 - SHARE);
        let mut best: Option<(f32, &Member<'a>)> = None;
        for member in members.iter().filter(allowed) {
            let slack = place.slack(member.timing);
            if slack >= needed {
                best = Some((slack, member));
                break;
            }
            let worth = slack - price * member.area as f32;
            if best.is_none_or(|(other, _)| worth > other) {
                best = Some((worth, member));
            }
        }
        // If the load is too large for all, the largest one comes closest.
        let Some(member) = best.map(|(_, member)| member).or(members.last()) else { continue };
        let member = *member;
        design.replace(number, member);
    }
}

/// What a cell of a family finds at one place in the design.
struct Place<'b, 'a> {
    node: &'b Node<'a>,
    slacks: &'b Slacks,
    load: [f32; 2],
    /// For each connected input, how much later its edges come with more load.
    delays: Vec<[f32; 2]>,
}

impl<'b, 'a> Place<'b, 'a> {
    fn new(
        design: &'b Design<'a>,
        slacks: &'b Slacks,
        driver: &[Option<u32>],
        node: &'b Node<'a>,
    ) -> Self {
        let delay = |&(input, wire): &(usize, u32)| {
            let Some(driver) = driver[wire as usize] else { return [0.0; 2] };
            let driver = &design.nodes[driver as usize];
            let step = node.timing.inputs[input].load[0].max(f32::MIN_POSITIVE);
            [0, 1].map(|edge| {
                // Only the slowest way through the driver counts.
                let from = slacks.edges[wire as usize][edge].from;
                let slope =
                    from.map_or(0.0, |(wire, edge)| slacks.edges[wire as usize][edge].slope);
                let comes = |arc: &&Arc| {
                    from.is_none_or(|(wire, _)| driver.wire_of(arc.input) == Some(wire))
                };
                let arc =
                    driver.timing.arcs.iter().find(|arc| arc.output == driver.pin && comes(arc));
                let load = design.loads[wire as usize][edge];
                let delay = |arc: &Arc, load| arc.delay[edge].at(slope, load);
                arc.map_or(0.0, |arc| (delay(arc, load + step) - delay(arc, load)) / step)
            })
        };
        let delays = node.inputs.iter().map(delay).collect();
        Self { node, slacks, load: design.loads[node.output as usize], delays }
    }

    /// The time to spare at the output with this cell.
    fn slack(&self, timing: &CellTiming) -> f32 {
        let node = self.node;
        let required = self.slacks.required[node.output as usize];
        let mut slack = f32::INFINITY;
        for arc in timing.arcs.iter().filter(|arc| arc.output == node.pin) {
            let place = node.inputs.iter().position(|(input, _)| *input == arc.input);
            let Some(place) = place else { continue };
            let wire = node.inputs[place].1 as usize;
            let (new, old) = (timing.inputs[arc.input].load, node.timing.inputs[arc.input].load);
            for edge in 0..2 {
                for &before in causes(arc, edge) {
                    let mut input = START;
                    if !node.is_clocked() {
                        input = self.slacks.edges[wire][before];
                        input.time += self.delays[place][before] * (new[before] - old[before]);
                    }
                    let delay = arc.delay[edge].at(input.slope, self.load[edge]);
                    slack = slack.min(required[edge] - input.time - delay);
                }
            }
        }
        slack
    }
}

/// Puts new cells and connections into the netlist. Returns how many cells have another strength.
fn write_back(
    netlist: &mut Netlist,
    design: &Design<'_>,
    members: &[Member<'_>],
    cells: usize,
) -> usize {
    netlist.area = members.iter().map(|member| member.area).sum();
    let mut resized = 0;
    let nodes = design.nodes.iter().zip(members);
    for (cell, (node, member)) in netlist.cells.iter_mut().zip(nodes.clone()) {
        let CellKind::Library { cell, inputs, .. } = &mut cell.kind else { continue };
        if **cell != *member.name {
            *cell = member.name.into();
            resized += 1;
        }
        let connected = inputs.iter_mut().filter(|(_, net)| matches!(net, Net::Wire(_)));
        for ((_, net), (_, wire)) in connected.zip(&node.inputs) {
            *net = Net::Wire(*wire);
        }
    }
    for (number, (node, member)) in nodes.skip(cells).enumerate() {
        let pin = |name: &str, wire| (name.into(), Net::Wire(wire));
        let inputs = node.inputs.iter();
        let inputs = inputs.map(|&(input, wire)| pin(&node.timing.inputs[input].name, wire));
        let (inputs, output) = (inputs.collect(), pin(node.pin, node.output));
        let kind = CellKind::Library { cell: member.name.into(), inputs, output };
        netlist.cells.push(Cell { name: format!("_b{number}_"), kind });
    }
    resized
}
