//! The connections of a netlist, in the order in which signals pass.

use ferrite_ir::Direction;
use ferrite_liberty::{CellTiming, Library};
use ferrite_map::{CellKind, Net, Netlist};

/// A cell with the wires that it reads and drives.
pub(crate) struct Node<'a> {
    pub(crate) timing: &'a CellTiming,
    /// Number of the input in the timing of the cell, and the wire. Constants are left out.
    pub(crate) inputs: Vec<(usize, u32)>,
    /// Name of the output.
    pub(crate) pin: &'a str,
    pub(crate) output: u32,
}

impl Node<'_> {
    /// Whether the output waits for a clock.
    pub(crate) fn is_clocked(&self) -> bool {
        !self.timing.checks.is_empty()
    }

    pub(crate) fn wire_of(&self, input: usize) -> Option<u32> {
        self.inputs.iter().find(|(number, _)| *number == input).map(|(_, wire)| *wire)
    }
}

pub(crate) struct Design<'a> {
    /// In the order of the cells in the netlist.
    pub(crate) nodes: Vec<Node<'a>>,
    /// Flip-flops first, and then every cell after those that it reads.
    pub(crate) order: Vec<u32>,
    /// The load on each wire, while it falls and while it rises.
    pub(crate) loads: Vec<[f32; 2]>,
    /// Wires that leave the design.
    pub(crate) outputs: Vec<u32>,
}

impl<'a> Design<'a> {
    /// Returns `None` if the library does not say how long a cell takes, or if there is a loop.
    pub(crate) fn new(
        netlist: &'a Netlist,
        library: &'a Library,
        output_load: f32,
    ) -> Option<Self> {
        let nodes: Vec<Node<'a>> =
            netlist.cells.iter().map(|cell| node(&cell.kind, library)).collect::<Option<_>>()?;
        let ports = netlist.ports.iter().filter(|port| port.direction == Direction::Output);
        let outputs: Vec<u32> = ports.flat_map(|port| &port.bits).filter_map(wire).collect();

        let wires = netlist.wires as usize;
        let (mut loads, mut readers) = (vec![[0.0; 2]; wires], vec![0usize; wires]);
        for &wire in &outputs {
            add(&mut loads[wire as usize], [output_load; 2]);
            readers[wire as usize] += 1;
        }
        for node in &nodes {
            for &(input, wire) in &node.inputs {
                add(&mut loads[wire as usize], node.timing.inputs[input].load);
                readers[wire as usize] += 1;
            }
        }
        if let Some(model) = &library.wires {
            for (load, &readers) in loads.iter_mut().zip(&readers) {
                add(load, [model.load(readers); 2]);
            }
        }
        let order = order(&nodes, wires)?;
        Some(Self { nodes, order, loads, outputs })
    }
}

fn add(load: &mut [f32; 2], more: [f32; 2]) {
    load[0] += more[0];
    load[1] += more[1];
}

fn wire(net: &Net) -> Option<u32> {
    match *net {
        Net::Wire(wire) => Some(wire),
        Net::Constant(_) => None,
    }
}

fn node<'a>(kind: &'a CellKind, library: &'a Library) -> Option<Node<'a>> {
    let CellKind::Library { cell, inputs, output } = kind else { return None };
    let timing = library.timing.get(&**cell)?;
    let mut connected = Vec::with_capacity(inputs.len());
    for (name, net) in inputs {
        let input = timing.inputs.iter().position(|input| *input.name == **name)?;
        connected.extend(wire(net).map(|wire| (input, wire)));
    }
    Some(Node { timing, inputs: connected, pin: &output.0, output: wire(&output.1)? })
}

fn order(nodes: &[Node<'_>], wires: usize) -> Option<Vec<u32>> {
    let mut driver = vec![None; wires];
    for (number, node) in nodes.iter().enumerate().filter(|(_, node)| !node.is_clocked()) {
        driver[node.output as usize] = Some(number as u32);
    }
    // How many inputs still wait for another cell, and who waits for each wire.
    let mut waiting = vec![0u32; nodes.len()];
    let mut readers: Vec<Vec<u32>> = vec![Vec::new(); wires];
    for (number, node) in nodes.iter().enumerate().filter(|(_, node)| !node.is_clocked()) {
        for &(_, wire) in &node.inputs {
            if driver[wire as usize].is_some() {
                waiting[number] += 1;
                readers[wire as usize].push(number as u32);
            }
        }
    }
    let numbers = 0..nodes.len() as u32;
    let (mut order, first): (Vec<u32>, Vec<u32>) =
        numbers.partition(|&number| nodes[number as usize].is_clocked());
    order.extend(first.into_iter().filter(|&number| waiting[number as usize] == 0));
    let mut at = 0;
    while let Some(&number) = order.get(at) {
        at += 1;
        let node = &nodes[number as usize];
        if node.is_clocked() {
            continue;
        }
        for &reader in &readers[node.output as usize] {
            waiting[reader as usize] -= 1;
            if waiting[reader as usize] == 0 {
                order.push(reader);
            }
        }
    }
    (order.len() == nodes.len()).then_some(order)
}
