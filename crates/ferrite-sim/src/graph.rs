//! Graphs in the order in which they are simulated.

use std::ops::Range;

use ferrite_aig::{Aig, Lit};

use crate::Signature;

/// A graph whose nodes are sorted by level, so that all gates of one level can be computed at once.
#[derive(Clone, Debug)]
pub struct LevelGraph {
    /// Fan-ins of each place as twice a place, plus one if inverted. Zero for inputs.
    fanins: Vec<[u32; 2]>,
    /// Places of the gates of each level. Place 0 is the constant 0, and inputs follow it.
    levels: Vec<Range<u32>>,
    inputs: u32,
    /// The place of each node of the original graph.
    places: Vec<u32>,
}

impl LevelGraph {
    /// Sorts a graph.
    #[must_use]
    pub fn new(aig: &Aig) -> Self {
        // Outputs of adders are inputs here, whatever their level is.
        let level = |node: u32| aig.fanins(node).map_or(0, |_| aig.level(node));
        let depth = (0..aig.len() as u32).map(level).max().unwrap_or(0) as usize;
        let mut ends = vec![0u32; depth + 2];
        for node in 0..aig.len() as u32 {
            ends[level(node) as usize + 1] += 1;
        }
        for at in 1..ends.len() {
            ends[at] += ends[at - 1];
        }
        let levels = (1..=depth).map(|level| ends[level]..ends[level + 1]);
        let levels = levels.filter(|places| !places.is_empty()).collect();
        let (mut next, mut places) = (ends, vec![0; aig.len()]);
        let mut fanins = vec![[0; 2]; aig.len()];
        for node in 0..aig.len() as u32 {
            let place = &mut next[level(node) as usize];
            places[node as usize] = *place;
            if let Some(gate) = aig.fanins(node) {
                let edge = |lit: Lit| places[lit.node() as usize] * 2 + u32::from(lit.inverted());
                fanins[*place as usize] = gate.map(edge);
            }
            *place += 1;
        }
        Self { fanins, levels, inputs: aig.inputs().len() as u32, places }
    }

    /// Fan-ins of each place.
    #[must_use]
    pub fn fanins(&self) -> &[[u32; 2]] {
        &self.fanins
    }

    /// Places of the gates of each level, the lowest first.
    #[must_use]
    pub fn levels(&self) -> &[Range<u32>] {
        &self.levels
    }

    /// Number of inputs, which have the places from 1 on.
    #[must_use]
    pub fn inputs(&self) -> u32 {
        self.inputs
    }

    /// Number of places.
    #[must_use]
    pub fn len(&self) -> usize {
        self.fanins.len()
    }

    /// Whether there is nothing but the constant.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 1
    }

    /// Brings signatures from the order of places to that of the original nodes.
    #[must_use]
    pub fn in_node_order(&self, signatures: &[Signature]) -> Vec<Signature> {
        self.places.iter().map(|&place| signatures[place as usize]).collect()
    }
}
