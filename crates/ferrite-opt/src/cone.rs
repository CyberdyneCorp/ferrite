//! Finds pieces of logic with few inputs, and their functions.

use ferrite_aig::{Aig, Lit};

use crate::factor::Table;

/// Gates of the largest pieces.
const MAX_GATES: usize = 100;

/// Logic that ends in one gate. It is used again for the next one, to keep its memory.
#[derive(Default)]
pub(crate) struct Cone {
    pub(crate) leaves: Vec<u32>,
    gates: Vec<u32>,
    tables: Vec<Table>,
    /// For each node, the search that saw it last.
    seen: Vec<u32>,
    /// Where the table of each node is.
    places: Vec<u32>,
    search: u32,
}

impl Cone {
    /// Takes the logic above at most `most` inputs that ends in a gate. Paths that split and meet
    /// again are followed first, as they add no inputs.
    pub(crate) fn find(&mut self, aig: &Aig, end: u32, most: usize) {
        if self.seen.len() < aig.len() {
            self.seen.resize(aig.len() * 2, 0);
            self.places.resize(aig.len() * 2, 0);
        }
        self.search += 1;
        self.leaves.clear();
        self.gates.clear();
        let mut next = Some(end);
        while let Some(gate) = next.filter(|_| self.gates.len() < MAX_GATES) {
            self.leaves.retain(|&leaf| leaf != gate);
            self.gates.push(gate);
            for fanin in aig.fanins(gate).into_iter().flatten().map(Lit::node) {
                if self.seen[fanin as usize] != self.search {
                    self.seen[fanin as usize] = self.search;
                    self.leaves.push(fanin);
                }
            }
            let room = (most + 1).saturating_sub(self.leaves.len());
            let new = |leaf: u32| {
                let fanins = aig.fanins(leaf)?;
                Some(
                    fanins
                        .iter()
                        .filter(|lit| self.seen[lit.node() as usize] != self.search)
                        .count(),
                )
            };
            next = self
                .leaves
                .iter()
                .filter_map(|&leaf| Some((new(leaf)?, leaf)))
                .filter(|(new, _)| *new <= room)
                .min_by_key(|&(new, leaf)| (new, std::cmp::Reverse(leaf)))
                .map(|(_, leaf)| leaf);
        }
    }

    /// The function of the gate at the end.
    pub(crate) fn table(&mut self, aig: &Aig) -> Option<Table> {
        // Gates only read nodes with lower numbers.
        self.gates.sort_unstable();
        self.tables.clear();
        for (input, &leaf) in self.leaves.iter().enumerate() {
            self.places[leaf as usize] = input as u32;
            self.tables.push(Table::input(input));
        }
        for &gate in &self.gates {
            let [a, b] = aig.fanins(gate)?.map(|lit| {
                let table = self.tables[self.places[lit.node() as usize] as usize];
                if lit.inverted() { table.not() } else { table }
            });
            self.places[gate as usize] = self.tables.len() as u32;
            self.tables.push(a.and(b));
        }
        self.tables.last().copied()
    }
}
