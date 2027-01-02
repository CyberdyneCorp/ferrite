//! Cuts: sets of at most six nodes that determine a node, with the function in between.

use ferrite_aig::{Aig, Lit};

use crate::truth::{INPUTS, depends_on, swap};

/// Nodes that determine another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    leaves: [u32; 6],
    len: u8,
    /// One bit for each leaf, by the low bits of its number. Shows quickly that a union is too large.
    signature: u64,
    /// The node for all combinations of the leaves. Bit `i` of the position is leaf `i`.
    pub table: u64,
}

impl Cut {
    /// The cut of a node that is the node itself.
    #[must_use]
    pub fn trivial(node: u32) -> Self {
        let mut leaves = [0; 6];
        leaves[0] = node;
        Self { leaves, len: 1, signature: 1 << (node % 64), table: INPUTS[0] }
    }

    /// The nodes, in rising order.
    #[must_use]
    pub fn leaves(&self) -> &[u32] {
        &self.leaves[..self.len as usize]
    }

    /// Joins two cuts, if the result has at most `max` leaves. The table is that of neither.
    fn union(&self, other: &Self, max: usize) -> Option<Self> {
        let signature = self.signature | other.signature;
        if signature.count_ones() as usize > max {
            return None;
        }
        let (a, b) = (self.leaves(), other.leaves());
        let mut leaves = [0; 6];
        let (mut i, mut j, mut len) = (0, 0, 0);
        while i < a.len() || j < b.len() {
            if len == max {
                return None;
            }
            let (x, y) =
                (a.get(i).copied().unwrap_or(u32::MAX), b.get(j).copied().unwrap_or(u32::MAX));
            leaves[len] = x.min(y);
            i += usize::from(x <= y);
            j += usize::from(y <= x);
            len += 1;
        }
        Some(Self { leaves, len: len as u8, signature, table: 0 })
    }

    /// Joins the cuts of both fan-ins of an AND, if the result has at most `max` leaves.
    #[must_use]
    pub fn and(fanins: [(&Self, bool); 2], max: usize) -> Option<Self> {
        let mut cut = fanins[0].0.union(fanins[1].0, max)?;
        cut.complete(fanins);
        Some(cut)
    }

    /// Computes the table of a union for an AND of two cuts, each possibly inverted.
    fn complete(&mut self, fanins: [(&Self, bool); 2]) {
        let [a, b] = fanins
            .map(|(cut, inverted)| cut.table_over(self) ^ if inverted { u64::MAX } else { 0 });
        self.table = a & b;
        self.reduce();
    }

    /// The table of this cut over the leaves of a larger one.
    fn table_over(&self, larger: &Self) -> u64 {
        let mut table = self.table;
        let mut place = larger.len as usize;
        for at in (0..self.len as usize).rev() {
            place -= 1;
            while larger.leaves[place] != self.leaves[at] {
                place -= 1;
            }
            table = swap(table, at, place);
        }
        table
    }

    /// The node and phase that this cut is a copy of, if it is one. Node 0 is the constant 0.
    #[must_use]
    pub fn copy_of(&self) -> Option<Lit> {
        (self.len == 1).then(|| Lit::new(self.leaves[0]).flip(self.table != INPUTS[0]))
    }

    /// Drops leaves that do not matter. A constant becomes a copy of node 0.
    fn reduce(&mut self) {
        let used = (0..self.len as usize).filter(|&at| depends_on(self.table, at)).count();
        if used == self.len as usize {
            return;
        }
        if used == 0 {
            let table = if self.table == 0 { INPUTS[0] } else { !INPUTS[0] };
            *self = Self { table, ..Self::trivial(0) };
            return;
        }
        let mut to = 0;
        for at in 0..self.len as usize {
            if depends_on(self.table, at) {
                self.table = swap(self.table, to, at);
                self.leaves[to] = self.leaves[at];
                to += 1;
            }
        }
        self.leaves[to..].fill(0);
        self.len = to as u8;
        self.signature = self.leaves().iter().fold(0, |all, leaf| all | 1 << (leaf % 64));
    }

    /// Whether every leaf of this cut is in the other one.
    #[must_use]
    pub fn is_within(&self, other: &Self) -> bool {
        self.len <= other.len
            && self.signature & !other.signature == 0
            && self.leaves().iter().all(|leaf| other.leaves().contains(leaf))
    }
}

/// The cuts of all nodes of a graph.
#[derive(Clone, Debug)]
pub struct CutSet {
    cuts: Vec<Cut>,
    /// Where the cuts of each node start in `cuts`.
    starts: Vec<u32>,
}

/// A cut with what it costs to build the node with it.
struct Ranked {
    cut: Cut,
    depth: u32,
    flow: f32,
}

struct Builder<'a> {
    max_leaves: usize,
    max_cuts: usize,
    /// Depth in cuts of each node, and its area shared among those who use it.
    depth: Vec<u32>,
    flow: Vec<f32>,
    fanouts: &'a [u32],
    out: CutSet,
}

impl CutSet {
    /// Finds up to `max_cuts` cuts for each node, with at most `max_leaves` leaves, from 2 to 6.
    /// `fanouts` has the number of uses of each node.
    #[must_use]
    pub fn new(aig: &Aig, max_leaves: usize, max_cuts: usize, fanouts: &[u32]) -> Self {
        let mut builder = Builder {
            max_leaves: max_leaves.clamp(2, 6),
            max_cuts: max_cuts.max(1),
            depth: vec![0; aig.len()],
            flow: vec![0.0; aig.len()],
            fanouts,
            out: Self { cuts: Vec::new(), starts: vec![0] },
        };
        let mut found = Vec::new();
        for node in 0..aig.len() as u32 {
            if let Some([a, b]) = aig.fanins(node) {
                builder.find(a, b, &mut found);
                builder.keep(node, [a.node(), b.node()], &mut found);
            }
            builder.out.starts.push(builder.out.cuts.len() as u32);
        }
        builder.out
    }

    /// The cuts of a node, without the node itself. An input has none.
    #[must_use]
    pub fn of(&self, node: u32) -> &[Cut] {
        let (start, end) = (self.starts[node as usize], self.starts[node as usize + 1]);
        &self.cuts[start as usize..end as usize]
    }
}

impl Builder<'_> {
    fn find(&self, a: Lit, b: Lit, found: &mut Vec<Ranked>) {
        let own = [Cut::trivial(a.node()), Cut::trivial(b.node())];
        let (cuts_a, cuts_b) = (self.out.of(a.node()), self.out.of(b.node()));
        for first in cuts_a.iter().chain(&own[..1]) {
            for second in cuts_b.iter().chain(&own[1..]) {
                let Some(mut cut) = first.union(second, self.max_leaves) else { continue };
                if found.iter().any(|other| other.cut.is_within(&cut)) {
                    continue;
                }
                cut.complete([(first, a.inverted()), (second, b.inverted())]);
                found.retain(|other| !cut.is_within(&other.cut));
                let leaves = cut.leaves().iter().map(|&leaf| leaf as usize);
                let depth = leaves.clone().map(|leaf| self.depth[leaf]).max().unwrap_or(0) + 1;
                let flow = 1.0 + leaves.map(|leaf| self.flow[leaf]).sum::<f32>();
                found.push(Ranked { cut, depth, flow });
            }
        }
    }

    /// Stores the best cuts: the fastest one first, then those with the least area. The cut of the
    /// two fan-ins is always among them, as even the smallest library has a gate for it.
    fn keep(&mut self, node: u32, fanins: [u32; 2], found: &mut Vec<Ranked>) {
        let by_area = |a: &Ranked, b: &Ranked| {
            a.flow.total_cmp(&b.flow).then(a.depth.cmp(&b.depth)).then(a.cut.len.cmp(&b.cut.len))
        };
        let fastest = (0..found.len())
            .min_by(|&a, &b| {
                let (a, b) = (&found[a], &found[b]);
                a.depth.cmp(&b.depth).then(by_area(a, b))
            })
            .map(|at| found.swap_remove(at));
        found.sort_by(by_area);
        if let Some(fastest) = fastest {
            let uses = self.fanouts[node as usize].max(1) as f32;
            self.depth[node as usize] = fastest.depth;
            self.flow[node as usize] = fastest.flow / uses;
            self.out.cuts.push(fastest.cut);
        }
        if let Some(at) = found.iter().position(|ranked| ranked.cut.leaves() == fanins) {
            let last = self.max_cuts.saturating_sub(2);
            if at > last {
                found.swap(at, last);
            }
        }
        self.out.cuts.extend(found.drain(..).take(self.max_cuts - 1).map(|ranked| ranked.cut));
        found.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_match_simulation() {
        let mut aig = Aig::default();
        let inputs: Vec<Lit> = (0..8).map(|_| aig.add_input()).collect();
        let mut last = inputs[0];
        for (at, &input) in inputs.iter().enumerate().skip(1) {
            last =
                if at % 2 == 0 { aig.xor(last, input) } else { aig.mux(input, last, !inputs[0]) };
        }
        let words: Vec<u64> = (1u64..9)
            .map(|seed| seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(17))
            .collect();
        let values = aig.simulate(&words);
        let cuts = CutSet::new(&aig, 5, 12, &vec![1; aig.len()]);
        let mut count = 0;
        for node in 0..aig.len() as u32 {
            for cut in cuts.of(node) {
                count += 1;
                assert!(cut.leaves().len() <= 5);
                for bit in 0..64 {
                    let place = cut.leaves().iter().enumerate().fold(0, |place, (at, &leaf)| {
                        place | (values[leaf as usize] >> bit & 1) << at
                    });
                    assert_eq!(cut.table >> place & 1, values[node as usize] >> bit & 1);
                }
            }
        }
        assert!(count > 30);
    }
}
