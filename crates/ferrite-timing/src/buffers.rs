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

/// What one signal may drive.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) load: f32,
    pub(crate) readers: usize,
}

/// Puts buffers behind all signals with a larger load than suits a buffer, or with more readers than allowed. Returns
/// the number of wires afterwards.
pub(crate) fn add_buffers<'a>(
    design: &mut Design<'a>,
    stage: Stage<'a>,
    max_readers: Option<usize>,
    library: &'a Library,
) -> Option<usize> {
    // A tree of buffers with one reader each would never end.
    let limits =
        Limits { load: stage.load, readers: max_readers.map_or(usize::MAX, |most| most.max(2)) };
    let slacks = slacks_with_buffers(design, limits.load)?;
    let mut wires = design.loads.len();
    let crowded = crowded_wires(design, limits);
    let mut branches: Vec<Vec<Branch>> = vec![Vec::new(); wires];
    for (number, node) in design.nodes.iter().enumerate() {
        for (place, &(input, wire)) in node.inputs.iter().enumerate() {
            if crowded[wire as usize] {
                let load = node.timing.inputs[input].load;
                branches[wire as usize].push(Branch {
                    required: slacks.required_at(design, number, input),
                    load: load[0].max(load[1]),
                    reader: Reader::Cell(number, place),
                });
            }
        }
    }
    for (place, wire) in movable_outputs(design, limits.load) {
        let (required, load) = (slacks.period, design.output_load);
        branches[wire as usize].push(Branch { required, load, reader: Reader::Output(place) });
    }
    for (wire, branches) in branches.into_iter().enumerate() {
        wires = build_tree(design, stage, limits, (wire as u32, branches), wires);
    }
    design.update(wires, library).then_some(wires)
}

/// Whether each wire needs buffers. Clocks get their own trees after placement.
fn crowded_wires(design: &Design<'_>, limits: Limits) -> Vec<bool> {
    let mut readers = vec![0usize; design.loads.len()];
    for node in &design.nodes {
        node.inputs.iter().for_each(|&(_, wire)| readers[wire as usize] += 1);
    }
    let wires = design.loads.iter().zip(readers);
    let mut crowded: Vec<bool> =
        wires.map(|(load, readers)| load[1] > limits.load || readers > limits.readers).collect();
    for node in design.nodes.iter().filter(|node| node.is_clocked()) {
        for &(input, wire) in &node.inputs {
            if node.timing.arcs.iter().any(|arc| arc.input == input) {
                crowded[wire as usize] = false;
            }
        }
    }
    crowded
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

/// Groups the readers that have the most time until the rest suits the driver. New buffers are grouped only after all
/// older readers, as chains of buffers would use up time that wires need later.
fn build_tree<'a>(
    design: &mut Design<'a>,
    stage: Stage<'a>,
    limits: Limits,
    (wire, mut branches): (u32, Vec<Branch>),
    mut wires: usize,
) -> usize {
    let load_of = |branches: &[Branch]| branches.iter().map(|branch| branch.load).sum::<f32>();
    let suits = |load: f32, readers: usize| load <= limits.load && readers <= limits.readers;
    let input = stage.buffer.timing.inputs[0].load;
    let input = input[0].max(input[1]);
    loop {
        let (mut total, mut count) = (load_of(&branches), branches.len());
        let before = count;
        branches.sort_by(|a, b| a.required.total_cmp(&b.required));
        let mut buffers = Vec::new();
        while !suits(total, count) {
            let group = take_group(&mut branches, limits);
            if group.len() < 2 {
                branches.extend(group);
                break;
            }
            total += input - load_of(&group);
            count -= group.len() - 1;
            let output = wires as u32;
            wires += 1;
            let required = group.iter().map(|branch| branch.required).fold(f32::INFINITY, f32::min);
            buffers.push(Branch {
                required: required - stage.delay,
                load: input,
                reader: Reader::Cell(design.nodes.len(), 0),
            });
            move_to_buffer(design, stage, &group, wire, output);
        }
        branches.extend(buffers);
        if suits(total, count) || count == before {
            return wires;
        }
    }
}

/// Takes readers from the end for one buffer.
fn take_group(branches: &mut Vec<Branch>, limits: Limits) -> Vec<Branch> {
    let (mut load, mut first) = (0.0, branches.len());
    while first > 0 && branches.len() - first < limits.readers {
        load += branches[first - 1].load;
        if load > limits.load && first < branches.len() {
            break;
        }
        first -= 1;
    }
    branches.split_off(first)
}

/// Adds a buffer that drives a group.
fn move_to_buffer<'a>(
    design: &mut Design<'a>,
    stage: Stage<'a>,
    group: &[Branch],
    input: u32,
    output: u32,
) {
    for branch in group {
        match branch.reader {
            Reader::Cell(cell, place) => design.nodes[cell].inputs[place].1 = output,
            Reader::Output(place) => design.outputs[place] = output,
        }
    }
    design.nodes.push(Node {
        name: stage.buffer.name,
        timing: stage.buffer.timing,
        inputs: vec![(0, input)],
        pin: stage.pins.1,
        output,
    });
}
