//! Finds chains of choices, as of `else if` or of loops that look for an entry, and builds them as
//! trees.

use ferrite_ir::{Graph, Op, Value};

use crate::sums::Sums;
use crate::{Aig, Lit};

/// Multiplexers in a chain from which on it becomes a tree.
const SHORTEST: u32 = 3;

/// One step of a chain: if `select` has the value `wanted`, the result is `value`.
pub(crate) struct Step {
    pub(crate) select: Value,
    pub(crate) wanted: bool,
    pub(crate) value: Value,
}

/// Multiplexers that only feed another one.
pub(crate) struct Chains<'a> {
    graph: &'a Graph,
    /// The number of multiplexers in the chain from each value on. 0 for values that are none, or that
    /// something else builds.
    lengths: Vec<u32>,
    inner: Vec<bool>,
    uses: &'a [u32],
}

impl<'a> Chains<'a> {
    pub(crate) fn new(graph: &'a Graph, uses: &'a [u32], sums: &Sums<'_>) -> Self {
        let count = uses.len();
        let mut chains = Self { graph, lengths: vec![0; count], inner: vec![false; count], uses };
        // Operands come before their users.
        for index in (0..count).filter(|&index| uses[index] > 0) {
            let value = Value(index as u32);
            if let Op::Mux { when_true, .. } = graph.node(value).op
                && !(sums.is_inner(when_true) && sums.choice(value).is_some())
            {
                let next = chains.next(value).map_or(0, |(_, next)| chains.length(next));
                chains.lengths[index] = next + 1;
            }
        }
        for index in (0..count).rev() {
            let value = Value(index as u32);
            if chains.lengths[index] >= SHORTEST && !chains.inner[index] {
                let mut at = value;
                while let Some((_, next)) = chains.next(at) {
                    chains.inner[next.0 as usize] = true;
                    at = next;
                }
            }
        }
        chains
    }

    fn length(&self, value: Value) -> u32 {
        self.lengths[value.0 as usize]
    }

    /// Whether the user of a value builds it on the way.
    pub(crate) fn is_inner(&self, value: Value) -> bool {
        self.inner[value.0 as usize]
    }

    /// The step of a multiplexer, and the next multiplexer of its chain: the one with more to come.
    fn next(&self, value: Value) -> Option<(Step, Value)> {
        let Op::Mux { select, when_true, when_false } = self.graph.node(value).op else {
            return None;
        };
        let open = |arm: Value| self.uses[arm.0 as usize] == 1 && self.length(arm) > 0;
        let more = |arm: Value| if open(arm) { self.length(arm) } else { 0 };
        if more(when_false) >= more(when_true) {
            let step = Step { select, wanted: true, value: when_true };
            open(when_false).then_some((step, when_false))
        } else {
            Some((Step { select, wanted: false, value: when_false }, when_true))
        }
    }

    /// The steps of a chain with the first that counts in front, and the value if none applies. `None` if
    /// the multiplexer stands alone.
    pub(crate) fn steps(&self, mux: Value) -> Option<(Vec<Step>, Value)> {
        let mut steps = Vec::new();
        let mut at = mux;
        while let Some((step, next)) = self.next(at).filter(|(_, next)| self.is_inner(*next)) {
            steps.push(step);
            at = next;
        }
        let Op::Mux { select, when_true, when_false } = self.graph.node(at).op else { return None };
        steps.push(Step { select, wanted: true, value: when_true });
        (steps.len() > 1).then_some((steps, when_false))
    }
}

/// A part of a chain: whether any of its steps applies, and the value if one does.
pub(crate) struct Part {
    pub(crate) applies: Lit,
    pub(crate) word: Vec<Lit>,
}

impl Part {
    fn level(&self, aig: &Aig) -> u32 {
        let word = self.word.iter().map(|&bit| aig.lit_level(bit));
        word.max().unwrap_or(0).max(aig.lit_level(self.applies))
    }

    /// Joins two neighbours, of which this one counts first.
    fn join(&self, aig: &mut Aig, other: &Self) -> Self {
        let bits = self.word.iter().zip(&other.word);
        let word = bits.map(|(&first, &second)| aig.mux(self.applies, first, second)).collect();
        Self { applies: aig.or(self.applies, other.applies), word }
    }
}

/// Builds a chain. Neighbours that are ready first are joined first, which gives the least depth.
pub(crate) fn choose(aig: &mut Aig, parts: Vec<Part>) -> Vec<Lit> {
    let mut parts: Vec<(u32, Part)> =
        parts.into_iter().map(|part| (part.level(aig), part)).collect();
    while parts.len() > 1 {
        let earliest = parts.iter().map(|part| part.0).min().unwrap_or(0);
        let mut joined: Vec<(u32, Part)> = Vec::with_capacity(parts.len());
        let mut rest = parts.into_iter().peekable();
        while let Some((level, part)) = rest.next() {
            let after = rest.peek().map(|next| next.0);
            if level > earliest {
                joined.push((level, part));
                continue;
            }
            // Join with the neighbour that is ready first.
            let before = joined.last().map(|last| last.0);
            let take_after = match (before, after) {
                (Some(before), Some(after)) => after <= before,
                (_, after) => after.is_some(),
            };
            let pair = if take_after {
                rest.next().map(|next| (part, next.1))
            } else {
                joined.pop().map(|last| (last.1, part))
            };
            if let Some((first, second)) = pair {
                let both = first.join(aig, &second);
                joined.push((both.level(aig).max(earliest + 1), both));
            }
        }
        parts = joined;
    }
    parts.pop().map_or_else(Vec::new, |(_, part)| part.word)
}
