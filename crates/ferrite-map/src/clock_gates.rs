//! Stops the clock of flip-flops that keep their values, which saves power and the logic for it.

use ferrite_aig::{Block, Lit, Network};
use ferrite_liberty::Library;
use rustc_hash::FxHashMap;

use crate::cells::MapError;
use crate::flops::reset_in_logic;

/// The block for a clock gate, and its pins. [`map_cells`](crate::map_cells) takes a cell of the library for it.
pub(crate) const CLOCK_GATE: &str = "$clock_gate";
pub(crate) const CLOCK: &str = "clock";
pub(crate) const ENABLE: &str = "enable";
const OUTPUT: &str = "output";

/// Puts one clock gate before all flip-flops that share a clock and an enable, if there are at least `smallest`.
/// These flip-flops then need no enable. Returns the number of gates.
///
/// # Errors
///
/// When the library has no clock gate.
pub fn add_clock_gates(
    network: &mut Network,
    library: &Library,
    smallest: usize,
) -> Result<usize, MapError> {
    if library.clock_gates.is_empty() {
        return Err(MapError::NoClockGate);
    }
    // In the order of the first flip-flop, so that the result is always the same.
    let mut groups: Vec<((Lit, Lit), Vec<usize>)> = Vec::new();
    let mut known: FxHashMap<(Lit, Lit), usize> = FxHashMap::default();
    for (number, flop) in network.flops.iter_mut().enumerate() {
        if flop.enable.is_none() {
            continue;
        }
        // A synchronous reset acts without the enable, and so needs the clock too.
        reset_in_logic(&mut network.aig, flop);
        // The gate keeps its output low, so what follows must store with the rising edge.
        let clock = flop.clock.flip(flop.falling);
        if let Some(enable) = flop.enable.filter(|enable| enable.node() != 0) {
            let group = *known.entry((clock, enable)).or_insert(groups.len());
            if group == groups.len() {
                groups.push(((clock, enable), Vec::new()));
            }
            groups[group].1.push(number);
        }
    }
    groups.retain(|(_, flops)| flops.len() >= smallest);
    for (number, ((clock, enable), flops)) in groups.iter().enumerate() {
        let output = network.aig.add_input();
        for &flop in flops {
            let flop = &mut network.flops[flop];
            (flop.clock, flop.falling, flop.enable) = (output, false, None);
        }
        network.blocks.push(Block {
            kind: CLOCK_GATE,
            name: format!("_g{number}_"),
            parameters: Vec::new(),
            attributes: Vec::new(),
            inputs: vec![(CLOCK, vec![*clock]), (ENABLE, vec![*enable])],
            outputs: vec![(OUTPUT, vec![output])],
            names: Vec::new(),
        });
    }
    Ok(groups.len())
}
