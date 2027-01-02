//! Finds the gates of a library that compute a truth table.

use ferrite_liberty::{Gate, Library};
use rustc_hash::FxHashMap;

use ferrite_cut::truth::{flip_input, swap};

/// The most inputs of a gate, as truth tables have 64 bits.
pub(crate) const MAX_INPUTS: usize = 6;

/// A way to connect a gate.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Match {
    /// Number of the gate in the library.
    pub(crate) gate: u32,
    /// For each leaf the input of the gate.
    pub(crate) pins: [u8; MAX_INPUTS],
    /// One bit for each leaf that the gate needs inverted.
    pub(crate) inverted: u8,
    pub(crate) area: f32,
}

/// All ways to connect the gates of a library, by the function that results.
pub(crate) struct Matcher {
    matches: Vec<Match>,
    /// Ranges in `matches`, by truth table and number of leaves.
    index: FxHashMap<(u64, u8), (u32, u32)>,
    /// The smallest inverter, and the smallest buffer.
    pub(crate) inverter: Option<u32>,
}

impl Matcher {
    pub(crate) fn new(library: &Library) -> Self {
        let mut best: FxHashMap<(u64, u8, u8), Match> = FxHashMap::default();
        for (number, gate) in smallest_gates(library) {
            add_variants(&mut best, number, gate);
        }
        let mut all: Vec<_> = best.into_iter().collect();
        all.sort_unstable_by_key(|(key, _)| *key);
        let mut matches: Vec<Match> = Vec::with_capacity(all.len());
        let mut index: FxHashMap<(u64, u8), (u32, u32)> = FxHashMap::default();
        for ((table, leaves, _), found) in all {
            let at = matches.len() as u32;
            index.entry((table, leaves)).or_insert((at, at)).1 = at + 1;
            matches.push(found);
        }
        let inverter = library
            .gates
            .iter()
            .enumerate()
            .filter(|(_, gate)| gate.inputs.len() == 1 && gate.table & 0b11 == 0b01)
            .min_by(|(_, a), (_, b)| a.area.total_cmp(&b.area))
            .map(|(number, _)| number as u32);
        Self { matches, index, inverter }
    }

    /// The matches of a function that depends on each of its leaves.
    pub(crate) fn find(&self, table: u64, leaves: usize) -> std::ops::Range<u32> {
        let (start, end) = self.index.get(&(table, leaves as u8)).copied().unwrap_or((0, 0));
        start..end
    }

    pub(crate) fn get(&self, number: u32) -> &Match {
        &self.matches[number as usize]
    }
}

/// The smallest gate for each function. Libraries have each gate in several strengths.
fn smallest_gates(library: &Library) -> Vec<(u32, &Gate)> {
    let mut list: Vec<(u32, &Gate)> = Vec::new();
    let mut places: FxHashMap<(u64, usize), usize> = FxHashMap::default();
    for (number, gate) in library.gates.iter().enumerate() {
        let place = *places.entry((gate.table, gate.inputs.len())).or_insert(list.len());
        if place == list.len() {
            list.push((number as u32, gate));
        } else if gate.area < list[place].1.area {
            list[place] = (number as u32, gate);
        }
    }
    list
}

fn add_variants(best: &mut FxHashMap<(u64, u8, u8), Match>, number: u32, gate: &Gate) {
    let count = gate.inputs.len();
    for_permutations(gate.table, count, &mut |table, pins| {
        for inverted in 0..1u8 << count {
            let table = (0..count).filter(|at| inverted >> at & 1 == 1).fold(table, flip_input);
            let found = Match { gate: number, pins, inverted, area: gate.area as f32 };
            let entry = best.entry((table, count as u8, inverted)).or_insert(found);
            if found.area < entry.area {
                *entry = found;
            }
        }
    });
}

/// Calls `f` with the table for every order of the inputs, by Heap's algorithm.
fn for_permutations(table: u64, count: usize, f: &mut impl FnMut(u64, [u8; MAX_INPUTS])) {
    let mut pins = [0, 1, 2, 3, 4, 5];
    let mut counters = [0; MAX_INPUTS];
    let mut table = table;
    f(table, pins);
    let mut at = 1;
    while at < count {
        if counters[at] < at {
            let other = if at % 2 == 0 { 0 } else { counters[at] };
            pins.swap(other, at);
            table = swap(table, other, at);
            f(table, pins);
            counters[at] += 1;
            at = 1;
        } else {
            counters[at] = 0;
            at += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrite_cut::truth::INPUTS;

    #[test]
    fn finds_every_order_and_inversion() {
        let gate = Gate {
            name: "aoi21".into(),
            area: 2.0,
            inputs: ["A", "B", "C"].map(String::from).to_vec(),
            output: "Y".into(),
            table: !(INPUTS[0] & INPUTS[1] | INPUTS[2]),
        };
        let library = Library { gates: vec![gate.clone()], ..Library::default() };
        let matcher = Matcher::new(&library);
        // !(!x & z | y), with the leaves x, y and z.
        let wanted = !(!INPUTS[0] & INPUTS[2] | INPUTS[1]);
        let range = matcher.find(wanted, 3);
        assert_eq!(range.len(), 1);
        let found = matcher.get(range.start);
        assert_eq!(found.inverted, 0b001);
        // Connect the gate as the match says, and compare.
        for place in 0..8 {
            let mut input = 0;
            for leaf in 0..3 {
                let value = place >> leaf & 1 ^ u32::from(found.inverted >> leaf & 1);
                input |= value << found.pins[leaf];
            }
            assert_eq!(gate.table >> input & 1, wanted >> place & 1);
        }
    }
}
