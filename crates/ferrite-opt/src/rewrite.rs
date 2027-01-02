//! Replaces small pieces of logic by better structures.

use ferrite_aig::{Adder, Aig, Lit, Network, count_live_fanouts, is_needed};
use ferrite_cut::Cut;

use crate::cone::Cone;
use crate::factor::{self, MAX_INPUTS};
use crate::shapes::Shapes;

/// Products of the largest sums that are tried.
const MAX_PRODUCTS: usize = 32;
/// Levels by which a sum may be deeper than what it replaces.
const MAX_DEEPER: u32 = 2;
/// Gates that a sum must replace to be tried. Fewer hardly become less.
const MIN_GATES: u32 = 3;

/// Bounds on the work for each node.
#[derive(Clone, Copy, Debug)]
pub struct RewriteLimits {
    /// Inputs of a piece of logic, from 2 to 6.
    pub leaves: usize,
    /// Pieces that are tried. May be 0.
    pub cuts: usize,
    /// Inputs of one more piece that is rebuilt from a sum of products, up to 8, or 0 for none.
    pub cone: usize,
}

/// Rebuilds the logic from inputs to outputs, with the smallest structure found for each node. The
/// depth of the whole design does not grow.
#[must_use]
pub fn rewrite(network: &Network, limits: RewriteLimits) -> Network {
    let old = &network.aig;
    let fanouts = count_live_fanouts(network);
    let required = required_levels(network, &fanouts);
    let mut rewriter = Rewriter {
        limits,
        shapes: Shapes::default(),
        aig: Aig::default(),
        uses: vec![0; old.len()],
        cuts: Vec::new(),
        ranges: vec![(0, 0); old.len()],
        cone: Cone::default(),
    };
    let mut map = vec![Lit::FALSE; old.len()];
    for node in 1..old.len() as u32 {
        let uses = fanouts[node as usize];
        let Some(fanins) = old.fanins(node) else {
            if is_needed(old, &fanouts, node) {
                let input = rewriter.aig.copy_input(old, node, &map);
                rewriter.make_room();
                rewriter.uses[input.node() as usize] = uses;
                map[node as usize] = input;
            }
            continue;
        };
        if uses == 0 {
            continue;
        }
        let fanins = fanins.map(|lit| map[lit.node() as usize].flip(lit.inverted()));
        map[node as usize] = rewriter.add(fanins, uses, required[node as usize]);
    }
    network.with_logic(rewriter.aig, &map)
}

/// The highest level that each node may have without making the design deeper.
fn required_levels(network: &Network, fanouts: &[u32]) -> Vec<u32> {
    let aig = &network.aig;
    let mut required = vec![network.depth(); aig.len()];
    for node in (1..aig.len() as u32).rev() {
        if let Some(adder) = aig.adder_of(node).filter(|adder| adder.sum == node) {
            limit_inputs(adder, &mut required);
        }
        if let Some(passage) = aig.passage_at(node) {
            let outputs = passage.outputs().map(|output| required[output as usize]);
            let limit = outputs.min().unwrap_or(0).saturating_sub(passage.levels);
            for input in &passage.inputs {
                let input = &mut required[input.node() as usize];
                *input = limit.min(*input);
            }
        }
        if fanouts[node as usize] == 0 {
            continue;
        }
        for fanin in aig.fanins(node).into_iter().flatten() {
            let limit = required[node as usize].saturating_sub(1);
            let fanin = &mut required[fanin.node() as usize];
            *fanin = limit.min(*fanin);
        }
    }
    required
}

/// Gives the inputs of an adder the levels that its outputs need, as [`Aig::add_adder`] sets them.
fn limit_inputs(adder: &Adder, required: &mut [u32]) {
    let sum = required[adder.sum as usize].saturating_sub(2);
    let carry = required[adder.carry() as usize];
    let [a, b, chain] = adder.inputs.map(|lit| lit.node() as usize);
    for input in [a, b] {
        required[input] = required[input].min(sum).min(carry.saturating_sub(2));
    }
    required[chain] = required[chain].min(sum).min(carry);
}

/// A better structure for a node.
enum Piece {
    Cut(Cut),
    /// Inputs, a sum of products and whether that is the inverse.
    Sum(Vec<u32>, Vec<u32>, bool),
}

impl Piece {
    fn leaves(&self) -> &[u32] {
        match self {
            Self::Cut(cut) => cut.leaves(),
            Self::Sum(leaves, ..) => leaves,
        }
    }
}

struct Rewriter {
    limits: RewriteLimits,
    shapes: Shapes,
    /// The new logic. Gates that lost all uses stay, and may be used again.
    aig: Aig,
    /// How often each new node is used by gates that are in use themselves, and by old gates that
    /// still have to be rebuilt.
    uses: Vec<u32>,
    cuts: Vec<Cut>,
    /// Where the cuts of each new node are. Empty if nobody asked for them yet.
    ranges: Vec<(u32, u32)>,
    cone: Cone,
}

impl Rewriter {
    /// Builds an AND that `uses` old gates will read, and returns what takes its place.
    fn add(&mut self, fanins: [Lit; 2], uses: u32, required: u32) -> Lit {
        let plain = self.aig.and(fanins[0], fanins[1]);
        self.make_room();
        // The old gate no longer needs its fan-ins, but the new one does.
        let _ = self.occupy(plain.node());
        for fanin in fanins {
            let _ = self.release(fanin.node());
        }
        let best = if self.aig.fanins(plain.node()).is_some() {
            self.improve(plain, required)
        } else {
            plain
        };
        self.uses[best.node() as usize] += uses - 1;
        best
    }

    /// Replaces a literal that is used once by a better one.
    fn improve(&mut self, plain: Lit, required: u32) -> Lit {
        let node = plain.node();
        if self.limits.cuts > 0 {
            self.find_cuts(node);
        }
        let mut best = (0, self.aig.level(node), None);
        let (start, end) = self.ranges[node as usize];
        for at in start..end {
            let cut = self.cuts[at as usize];
            self.try_piece(node, Piece::Cut(cut), required, &mut best);
        }
        if let Some(sum) = self.find_sum(node) {
            self.try_piece(node, sum, required, &mut best);
        }
        let Some(piece) = best.2 else { return plain };
        let lit = self.build(&piece);
        let _ = self.occupy(lit.node());
        let _ = self.release(node);
        lit.flip(plain.inverted())
    }

    /// Compares the best piece so far with another one, by the gates that it saves and then by its
    /// level. Leaves the logic as it was.
    fn try_piece(
        &mut self,
        node: u32,
        piece: Piece,
        required: u32,
        best: &mut (i64, u32, Option<Piece>),
    ) {
        let freed = self.release_above(node, piece.leaves());
        let len = self.aig.len();
        let lit = self.build(&piece);
        let level = self.aig.lit_level(lit);
        // Much deeper sums spoil multipliers, whose carries look like control logic.
        let highest = match piece {
            Piece::Cut(_) => required,
            Piece::Sum(..) => required.min(self.aig.level(node) + MAX_DEEPER),
        };
        let fits = level <= highest && lit.node() != node;
        let saved = fits.then(|| {
            let added = self.occupy(lit.node());
            let _ = self.release(lit.node());
            i64::from(freed) - i64::from(added)
        });
        self.aig.truncate(len);
        self.occupy_above(node, piece.leaves());
        if let Some(saved) = saved
            && (saved > best.0 || saved == best.0 && level < best.1)
        {
            *best = (saved, level, Some(piece));
        }
    }

    /// Removes a use of a node, and returns how many gates above the leaves lose all of theirs.
    fn release_above(&mut self, node: u32, leaves: &[u32]) -> u32 {
        // Another use of the leaves keeps the work above them, however large the logic below is.
        for &leaf in leaves {
            self.uses[leaf as usize] += 1;
        }
        self.release(node)
    }

    /// Takes back what [`Self::release_above`] did.
    fn occupy_above(&mut self, node: u32, leaves: &[u32]) {
        let _ = self.occupy(node);
        for &leaf in leaves {
            self.uses[leaf as usize] -= 1;
        }
    }

    fn build(&mut self, piece: &Piece) -> Lit {
        let lit = match piece {
            Piece::Cut(cut) => {
                let mut inputs = [Lit::FALSE; 6];
                for (input, &leaf) in inputs.iter_mut().zip(cut.leaves()) {
                    *input = Lit::new(leaf);
                }
                self.shapes.build(&mut self.aig, cut.table, inputs)
            }
            Piece::Sum(leaves, sum, inverted) => {
                let inputs: Vec<Lit> = leaves.iter().map(|&leaf| Lit::new(leaf)).collect();
                factor::build(&mut self.aig, sum, &inputs).flip(*inverted)
            }
        };
        self.make_room();
        lit
    }

    /// Writes the logic above a node as a sum of products, if it has more inputs than the cuts.
    fn find_sum(&mut self, node: u32) -> Option<Piece> {
        let most = self.limits.cone.min(MAX_INPUTS);
        if most <= self.limits.leaves {
            return None;
        }
        self.cone.find(&self.aig, node, most);
        let leaves = self.cone.leaves.clone();
        if leaves.len() <= self.limits.leaves {
            return None;
        }
        let freed = self.release_above(node, &leaves);
        self.occupy_above(node, &leaves);
        if freed < MIN_GATES {
            return None;
        }
        let table = self.cone.table(&self.aig)?;
        let (sum, inverted) = factor::products(table, leaves.len(), MAX_PRODUCTS)?;
        Some(Piece::Sum(leaves, sum, inverted))
    }

    fn make_room(&mut self) {
        if self.uses.len() < self.aig.len() {
            self.uses.resize(self.aig.len() * 2, 0);
            self.ranges.resize(self.aig.len() * 2, (0, 0));
        }
    }

    /// Adds a use. Returns the number of gates that are in use because of it.
    fn occupy(&mut self, node: u32) -> u32 {
        self.uses[node as usize] += 1;
        let Some(fanins) = self.aig.fanins(node).filter(|_| self.uses[node as usize] == 1) else {
            return 0;
        };
        1 + fanins.map(|lit| self.occupy(lit.node())).iter().sum::<u32>()
    }

    /// Removes a use. Returns the number of gates that are no longer in use.
    fn release(&mut self, node: u32) -> u32 {
        self.uses[node as usize] -= 1;
        let Some(fanins) = self.aig.fanins(node).filter(|_| self.uses[node as usize] == 0) else {
            return 0;
        };
        1 + fanins.map(|lit| self.release(lit.node())).iter().sum::<u32>()
    }

    /// Finds the cuts of a gate, and first those of its fan-ins.
    fn find_cuts(&mut self, node: u32) {
        let Some([a, b]) = self.aig.fanins(node) else { return };
        if self.ranges[node as usize] != (0, 0) {
            return;
        }
        self.find_cuts(a.node());
        self.find_cuts(b.node());
        let own = [Cut::trivial(a.node()), Cut::trivial(b.node())];
        let range = |lit: Lit| {
            let (start, end) = self.ranges[lit.node() as usize];
            start as usize..end as usize
        };
        let mut found: Vec<Cut> = Vec::with_capacity(self.limits.cuts * 2);
        for first in self.cuts[range(a)].iter().chain(&own[..1]) {
            for second in self.cuts[range(b)].iter().chain(&own[1..]) {
                let fanins = [(first, a.inverted()), (second, b.inverted())];
                let Some(cut) = Cut::and(fanins, self.limits.leaves) else { continue };
                if !found.iter().any(|other| other.is_within(&cut)) {
                    found.retain(|other| !cut.is_within(other));
                    found.push(cut);
                }
            }
        }
        found.sort_by_key(|cut| cut.leaves().len());
        found.truncate(self.limits.cuts);
        let start = self.cuts.len() as u32;
        self.cuts.extend(found);
        self.ranges[node as usize] = (start, self.cuts.len() as u32);
    }
}
