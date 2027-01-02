//! How much time signals have.

use ferrite_liberty::Arc;

use crate::analysis::{Edge, START, causes};
use crate::design::{Design, Node};

/// When signals must arrive.
pub(crate) struct Slacks {
    /// For the falling and the rising edge of each wire.
    pub(crate) required: Vec<[f32; 2]>,
    pub(crate) edges: Vec<[Edge; 2]>,
    pub(crate) period: f32,
}

impl Slacks {
    pub(crate) fn new(design: &Design<'_>, edges: Vec<[Edge; 2]>, period: f32) -> Self {
        let mut slacks = Self { required: vec![[f32::INFINITY; 2]; edges.len()], edges, period };
        for &wire in &design.outputs {
            slacks.required[wire as usize] = [period; 2];
        }
        for node in &design.nodes {
            slacks.require_setup(node);
        }
        for &number in design.order.iter().rev() {
            let node = &design.nodes[number as usize];
            if node.is_clocked() {
                continue;
            }
            let load = design.loads[node.output as usize];
            for arc in &node.timing.arcs {
                let Some(wire) = node.wire_of(arc.input) else { continue };
                let times = slacks.through(arc, wire, slacks.required[node.output as usize], load);
                let required = &mut slacks.required[wire as usize];
                *required = [required[0].min(times[0]), required[1].min(times[1])];
            }
        }
        slacks
    }

    /// The time to spare on a wire.
    pub(crate) fn of(&self, wire: u32) -> f32 {
        let (required, edges) = (self.required[wire as usize], self.edges[wire as usize]);
        (required[0] - edges[0].time).min(required[1] - edges[1].time)
    }

    fn require_setup(&mut self, node: &Node<'_>) {
        for check in &node.timing.checks {
            let Some(wire) = node.wire_of(check.input) else { continue };
            for (edge, table) in check.time.iter().enumerate() {
                let setup = table.at(START.slope, self.edges[wire as usize][edge].slope);
                let required = &mut self.required[wire as usize][edge];
                *required = required.min(self.period - setup);
            }
        }
    }

    /// When the input of a cell must change for an output in time.
    fn through(&self, arc: &Arc, wire: u32, output: [f32; 2], load: [f32; 2]) -> [f32; 2] {
        let mut times = [f32::INFINITY; 2];
        for (edge, &required) in output.iter().enumerate() {
            for &before in causes(arc, edge) {
                let slope = self.edges[wire as usize][before].slope;
                times[before] = times[before].min(required - arc.delay[edge].at(slope, load[edge]));
            }
        }
        times
    }

    /// When an input of a cell must be there.
    pub(crate) fn required_at(&self, design: &Design<'_>, number: usize, input: usize) -> f32 {
        let node = &design.nodes[number];
        let mut required = f32::INFINITY;
        for check in node.timing.checks.iter().filter(|check| check.input == input) {
            let setup = check.time.iter().map(|table| table.at(0.0, 0.0)).fold(0.0, f32::max);
            required = required.min(self.period - setup);
        }
        if node.is_clocked() {
            return required;
        }
        let Some(wire) = node.wire_of(input) else { return required };
        let output = node.output as usize;
        for arc in node.timing.arcs.iter().filter(|arc| arc.input == input) {
            let times = self.through(arc, wire, self.required[output], design.loads[output]);
            required = required.min(times[0]).min(times[1]);
        }
        required
    }
}
