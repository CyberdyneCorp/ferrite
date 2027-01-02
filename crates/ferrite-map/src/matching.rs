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
    /// For each leaf how long the output takes to follow, see [`Delays`].
    pub(crate) delays: [u16; MAX_INPUTS],
}

/// All ways to connect the gates of a library, by the function that results.
pub(crate) struct Matcher {
    matches: Vec<Match>,
    /// Ranges in `matches`, by truth table and number of leaves.
    index: FxHashMap<(u64, u8), (u32, u32)>,
    /// The smallest inverter, and the smallest buffer.
    pub(crate) inverter: Option<u32>,
    pub(crate) inverter_delay: u32,
}

impl Matcher {
    pub(crate) fn new(library: &Library) -> Self {
        let inverters = library.gates.iter().enumerate();
        let inverter = inverters
            .filter(|(_, gate)| gate.inputs.len() == 1 && gate.table & 0b11 == 0b01)
            .min_by(|(_, a), (_, b)| a.area.total_cmp(&b.area));
        let delays = Delays::new(library, inverter.map(|(_, gate)| gate));
        let mut best: FxHashMap<(u64, u8, u8), Match> = FxHashMap::default();
        for (number, gate) in smallest_gates(library) {
            add_variants(&mut best, number, gate, delays.of(gate));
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
        Self {
            matches,
            index,
            inverter: inverter.map(|(number, _)| number as u32),
            inverter_delay: inverter.map_or(1, |(_, gate)| delays.of(gate)[0].into()),
        }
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

/// How long gates take, in picoseconds. Each step takes 1 if the library does not say it for all gates.
///
/// The load is the same everywhere, as strengths and buffers that suit the real one are chosen later.
struct Delays<'a> {
    library: &'a Library,
    /// Slope of the inputs and the load of the output. `None` without data.
    conditions: Option<(f32, f32)>,
}

/// Small inverters that each gate drives. With twice as many, designs take 7 % longer, as gates then seem slower than
/// they are after the choice of their strengths.
const LOAD: f32 = 2.5;

impl<'a> Delays<'a> {
    fn new(library: &'a Library, inverter: Option<&Gate>) -> Self {
        let known = library.gates.iter().all(|gate| library.timing.contains_key(&gate.name));
        let timing = inverter.filter(|_| known).and_then(|gate| library.timing.get(&gate.name));
        let conditions = timing.map(|timing| {
            let input = timing.inputs[0].load;
            let load = input[0].max(input[1]) * LOAD;
            // The slope in a long chain of inverters with this load.
            let slope = (0..4).fold(0.0, |slope, _| {
                let slopes = timing
                    .arcs
                    .iter()
                    .flat_map(|arc| [0, 1].map(|edge| arc.at(edge, slope, load).1));
                slopes.fold(0.0, f32::max)
            });
            (slope, load)
        });
        Self { library, conditions }
    }

    /// The delay from each input.
    fn of(&self, gate: &Gate) -> [u16; MAX_INPUTS] {
        let mut delays = [1; MAX_INPUTS];
        let timing = self.library.timing.get(&gate.name);
        let Some((timing, (slope, load))) = timing.zip(self.conditions) else { return delays };
        for (delay, name) in delays.iter_mut().zip(&gate.inputs) {
            let arcs = timing.arcs.iter().filter(|arc| timing.inputs[arc.input].name == *name);
            let worst = arcs.map(|arc| {
                let [fall, rise] = [0, 1].map(|edge| arc.at(edge, slope, load).0);
                // On a path, slow and fast edges take turns in part.
                0.75 * fall.max(rise) + 0.25 * fall.min(rise)
            });
            // Every step takes some time, so that more steps are never as good.
            *delay = (worst.fold(0.0, f32::max) * 1e3).max(1.0) as u16;
        }
        delays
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

fn add_variants(
    best: &mut FxHashMap<(u64, u8, u8), Match>,
    number: u32,
    gate: &Gate,
    by_pin: [u16; MAX_INPUTS],
) {
    let count = gate.inputs.len();
    for_permutations(gate.table, count, &mut |table, pins| {
        let delays = pins.map(|pin| by_pin[usize::from(pin)]);
        for inverted in 0..1u8 << count {
            let table = (0..count).filter(|at| inverted >> at & 1 == 1).fold(table, flip_input);
            let found = Match { gate: number, pins, inverted, area: gate.area as f32, delays };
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
