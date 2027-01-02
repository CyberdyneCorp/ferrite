//! When each signal arrives.

use ferrite_liberty::{Arc, CellTiming, Library, Sense};
use ferrite_map::Netlist;

use crate::Conditions;
use crate::design::{Design, Node};

/// A signal on the longest path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// Number of the cell that drives it. `None` for an input of the design.
    pub cell: Option<usize>,
    /// Number of the wire.
    pub wire: u32,
    /// Whether it rises.
    pub rising: bool,
    /// When it has changed, in nanoseconds after the clock.
    pub time: f32,
    /// How long the change itself takes, as the library defines it.
    pub slope: f32,
    /// The load in picofarads.
    pub load: f32,
}

/// How fast a netlist is.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// The shortest period of the clock, in nanoseconds.
    pub period: f32,
    /// How long the input at the end of the longest path must be stable before the clock. 0 if that is an output
    /// of the design.
    pub setup: f32,
    /// The cell that stores the signal at the end of the longest path, if one does.
    pub end: Option<usize>,
    /// The signals on the longest path, the first one first.
    pub path: Vec<Step>,
    /// Number of cells with a load above their limit.
    pub overloaded: usize,
    /// What was assumed outside of the design.
    pub conditions: Conditions,
}

/// One edge of a signal.
#[derive(Clone, Copy)]
pub(crate) struct Edge {
    pub(crate) time: f32,
    pub(crate) slope: f32,
    /// The wire and edge that it follows.
    pub(crate) from: Option<(u32, usize)>,
}

const NEVER: Edge = Edge { time: f32::NEG_INFINITY, slope: 0.0, from: None };
pub(crate) const START: Edge = Edge { time: 0.0, slope: 0.0, from: None };

/// Finds the longest path. Returns `None` if the library does not say how long a cell takes, or if there is
/// no path.
#[must_use]
pub fn analyze(netlist: &Netlist, library: &Library, conditions: Conditions) -> Option<Report> {
    let design = Design::new(netlist, library, conditions.output_load)?;
    let edges = arrivals(&design);
    let end = latest_end(&design, &edges)?;
    let mut driver = vec![None; netlist.wires as usize];
    for (number, node) in design.nodes.iter().enumerate() {
        driver[node.output as usize] = Some(number);
    }
    let mut path = Vec::new();
    let mut next = Some(end.signal);
    while let Some((wire, edge)) = next {
        let Edge { time, slope, from } = edges[wire as usize][edge];
        let (cell, load) = (driver[wire as usize], design.loads[wire as usize][edge]);
        path.push(Step { cell, wire, rising: edge == 1, time, slope, load });
        next = from;
    }
    path.reverse();
    Some(Report {
        period: end.time,
        setup: end.setup,
        end: end.cell,
        path,
        overloaded: design.overloaded(),
        conditions,
    })
}

/// Where a path ends.
pub(crate) struct End {
    /// When the signal is there, with the time that it must be stable before the clock.
    pub(crate) time: f32,
    setup: f32,
    /// The wire and edge.
    signal: (u32, usize),
    /// The flip-flop. `None` at an output of the design.
    cell: Option<usize>,
}

pub(crate) fn latest_end(design: &Design<'_>, edges: &[[Edge; 2]]) -> Option<End> {
    let mut last: Option<End> = None;
    let mut consider = |signal: (u32, usize), setup: f32, cell: Option<usize>| {
        let time = edges[signal.0 as usize][signal.1].time + setup;
        if time.is_finite() && last.as_ref().is_none_or(|last| time > last.time) {
            last = Some(End { time, setup, signal, cell });
        }
    };
    for &wire in &design.outputs {
        (0..2).for_each(|edge| consider((wire, edge), 0.0, None));
    }
    for (number, node) in design.nodes.iter().enumerate() {
        for check in &node.timing.checks {
            let Some(wire) = node.wire_of(check.input) else { continue };
            for (edge, table) in check.time.iter().enumerate() {
                let setup = table.at(START.slope, edges[wire as usize][edge].slope);
                consider((wire, edge), setup, Some(number));
            }
        }
    }
    last
}

/// The falling and the rising edge of each wire.
pub(crate) fn arrivals(design: &Design<'_>) -> Vec<[Edge; 2]> {
    // Wires without a cell are inputs of the design.
    let mut edges = vec![[START; 2]; design.loads.len()];
    for &number in &design.order {
        let node = &design.nodes[number as usize];
        edges[node.output as usize] =
            output_edges(node, node.timing, design.loads[node.output as usize], &edges);
    }
    edges
}

pub(crate) fn output_edges(
    node: &Node<'_>,
    timing: &CellTiming,
    loads: [f32; 2],
    edges: &[[Edge; 2]],
) -> [Edge; 2] {
    let mut result = [NEVER; 2];
    for arc in timing.arcs.iter().filter(|arc| arc.output == node.pin) {
        let Some(wire) = node.wire_of(arc.input) else { continue };
        for (edge, result) in result.iter_mut().enumerate() {
            for &before in causes(arc, edge) {
                // All clocks are ideal.
                let clocked = node.is_clocked();
                let input = if clocked { START } else { edges[wire as usize][before] };
                let (delay, slope) = arc.at(edge, input.slope, loads[edge]);
                let time = input.time + delay;
                if time > result.time {
                    result.time = time;
                    result.from = (!clocked).then_some((wire, before));
                }
                if input.time.is_finite() {
                    result.slope = result.slope.max(slope);
                }
            }
        }
    }
    result
}

/// The edges of the input that lead to an edge of the output.
pub(crate) fn causes(arc: &Arc, edge: usize) -> &'static [usize] {
    match (arc.sense, edge) {
        (Sense::Any, _) => &[0, 1],
        (Sense::Same, 0) | (Sense::Opposite, 1) => &[0],
        _ => &[1],
    }
}
