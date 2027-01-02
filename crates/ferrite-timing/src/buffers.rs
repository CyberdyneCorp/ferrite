//! Trees of buffers for signals that drive much.

use ferrite_liberty::Library;

use crate::analysis::{arrivals, latest_end};
use crate::design::{Design, Node};
use crate::families::Stage;
use crate::slacks::Slacks;

/// What reads a signal.
#[derive(Clone, Copy)]
enum Reader {
    /// A cell, and the place in its list of inputs.
    Cell(usize, usize),
    /// The place in the list of outputs of the design.
    Output(usize),
}

#[derive(Clone, Copy)]
struct Branch {
    /// How late the signal may come.
    required: f32,
    load: f32,
    reader: Reader,
}

/// Puts buffers behind all signals with a larger load than suits a buffer. Returns the number of wires afterwards.
pub(crate) fn add_buffers<'a>(
    design: &mut Design<'a>,
    stage: Stage<'a>,
    library: &'a Library,
) -> Option<usize> {
    let limit = stage.load;
    let slacks = slacks_with_buffers(design, limit)?;
    let mut wires = design.loads.len();
    let mut branches: Vec<Vec<Branch>> = vec![Vec::new(); wires];
    let mut is_clock = vec![false; wires];
    for (number, node) in design.nodes.iter().enumerate() {
        for (place, &(input, wire)) in node.inputs.iter().enumerate() {
            is_clock[wire as usize] |=
                node.is_clocked() && node.timing.arcs.iter().any(|arc| arc.input == input);
            if design.loads[wire as usize][1] > limit {
                let load = node.timing.inputs[input].load;
                branches[wire as usize].push(Branch {
                    required: slacks.required_at(design, number, input),
                    load: load[0].max(load[1]),
                    reader: Reader::Cell(number, place),
                });
            }
        }
    }
    for (place, wire) in movable_outputs(design, stage.load) {
        let (required, load) = (slacks.period, design.output_load);
        branches[wire as usize].push(Branch { required, load, reader: Reader::Output(place) });
    }
    for (wire, branches) in branches.into_iter().enumerate() {
        // Clocks get their own trees after placement.
        if design.loads[wire][1] > limit && !is_clock[wire] {
            wires = build_tree(design, stage, (wire as u32, branches), wires);
        }
    }
    design.update(wires, library).then_some(wires)
}

/// Outputs of the design that share a signal with so many others that only buffers can drive them, with their wires.
/// Elsewhere outputs keep their wires, and so does a register, which may have the name of the output.
fn movable_outputs(design: &Design<'_>, limit: f32) -> Vec<(usize, u32)> {
    let mut loads = vec![0.0; design.loads.len()];
    for &wire in &design.outputs {
        loads[wire as usize] += design.output_load;
    }
    for node in design.nodes.iter().filter(|node| node.is_clocked()) {
        loads[node.output as usize] = 0.0;
    }
    let outputs = design.outputs.iter().copied().enumerate();
    outputs.filter(|&(_, wire)| loads[wire as usize] > limit).collect()
}

/// How much time signals have if none has a large load.
fn slacks_with_buffers(design: &mut Design<'_>, limit: f32) -> Option<Slacks> {
    let small = design.loads.iter().map(|load| load.map(|load| load.min(limit))).collect();
    let loads = std::mem::replace(&mut design.loads, small);
    let edges = arrivals(design);
    let period = latest_end(design, &edges)?.time;
    let slacks = Slacks::new(design, edges, period);
    design.loads = loads;
    Some(slacks)
}

/// Groups the readers that have the most time until the rest is a load that suits the driver.
fn build_tree<'a>(
    design: &mut Design<'a>,
    stage: Stage<'a>,
    (wire, mut branches): (u32, Vec<Branch>),
    mut wires: usize,
) -> usize {
    let input = stage.buffer.timing.inputs[0].load;
    let input = input[0].max(input[1]);
    branches.sort_by(|a, b| a.required.total_cmp(&b.required));
    let mut total: f32 = branches.iter().map(|branch| branch.load).sum();
    while total > stage.load {
        let mut load = 0.0;
        let mut first = branches.len();
        while first > 0 && (load == 0.0 || load + branches[first - 1].load <= stage.load) {
            first -= 1;
            load += branches[first].load;
        }
        let group = branches.split_off(first);
        if group.len() < 2 {
            break;
        }
        let (output, buffer) = (wires as u32, design.nodes.len());
        wires += 1;
        for branch in &group {
            match branch.reader {
                Reader::Cell(cell, place) => design.nodes[cell].inputs[place].1 = output,
                Reader::Output(place) => design.outputs[place] = output,
            }
        }
        let node = Node {
            name: stage.buffer.name,
            timing: stage.buffer.timing,
            inputs: vec![(0, wire)],
            pin: stage.pins.1,
            output,
        };
        design.nodes.push(node);
        let required = group.iter().map(|branch| branch.required).fold(f32::INFINITY, f32::min);
        let branch = Branch {
            required: required - stage.delay,
            load: input,
            reader: Reader::Cell(buffer, 0),
        };
        let place = branches.partition_point(|other| other.required <= branch.required);
        branches.insert(place, branch);
        total += input - load;
    }
    wires
}
