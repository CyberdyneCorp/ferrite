//! Finds sums of several terms, so that one adder computes them together.

use ferrite_ir::{Graph, Op, Value};

/// A word that is added or subtracted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Term {
    pub(crate) value: Value,
    pub(crate) negative: bool,
}

/// Two sums of which one is chosen, and that differ in one term.
pub(crate) struct Choice {
    pub(crate) common: Vec<Term>,
    pub(crate) when_true: Term,
    pub(crate) when_false: Term,
}

/// Sums that are only a step of another operation, which computes them on the way.
pub(crate) struct Sums<'a> {
    graph: &'a Graph,
    /// Number of uses of each value.
    uses: &'a [u32],
    inner: Vec<bool>,
}

impl<'a> Sums<'a> {
    pub(crate) fn new(graph: &'a Graph, uses: &'a [u32]) -> Self {
        let mut sums = Self { graph, uses, inner: vec![false; uses.len()] };
        // Every user comes after its operands.
        for index in (0..uses.len()).rev().filter(|&index| uses[index] > 0) {
            let value = Value(index as u32);
            match graph.node(value).op {
                Op::Add(a, b) | Op::Sub(a, b) => {
                    for operand in [a, b] {
                        sums.inner[operand.0 as usize] |= sums.is_step(operand);
                    }
                }
                Op::Mux { when_true, when_false, .. } if sums.choice(value).is_some() => {
                    sums.inner[when_true.0 as usize] = true;
                    sums.inner[when_false.0 as usize] = true;
                }
                _ => {}
            }
        }
        sums
    }

    /// Whether the user of a value computes it on the way.
    pub(crate) fn is_inner(&self, value: Value) -> bool {
        self.inner[value.0 as usize]
    }

    /// Whether a value is a sum or product with a single use.
    fn is_step(&self, value: Value) -> bool {
        let op = self.graph.node(value).op;
        self.uses[value.0 as usize] == 1 && matches!(op, Op::Add(..) | Op::Sub(..) | Op::Mul(..))
    }

    /// The terms of a sum. A product among them is a term of its own.
    pub(crate) fn terms(&self, sum: Value) -> Vec<Term> {
        let mut terms = Vec::new();
        let mut stack = vec![(Term { value: sum, negative: false }, true)];
        while let Some((term, open)) = stack.pop() {
            let (a, b, subtract) = match self.graph.node(term.value).op {
                Op::Add(a, b) if open => (a, b, false),
                Op::Sub(a, b) if open => (a, b, true),
                _ => {
                    terms.push(term);
                    continue;
                }
            };
            for (value, negative) in [(b, term.negative ^ subtract), (a, term.negative)] {
                stack.push((Term { value, negative }, self.is_step(value)));
            }
        }
        terms
    }

    /// The sums that a multiplexer chooses from, if one adder can compute both.
    pub(crate) fn choice(&self, mux: Value) -> Option<Choice> {
        let Op::Mux { when_true, when_false, .. } = self.graph.node(mux).op else { return None };
        for arm in [when_true, when_false] {
            if !self.is_step(arm) || matches!(self.graph.node(arm).op, Op::Mul(..)) {
                return None;
            }
        }
        let mut others = self.terms(when_false);
        let (mut common, mut left) = (Vec::new(), Vec::new());
        for term in self.terms(when_true) {
            if let Some(at) = others.iter().position(|&other| other == term) {
                others.swap_remove(at);
                common.push(term);
            } else {
                left.push(term);
            }
        }
        match (&left[..], &others[..]) {
            // A product that is only a step has no word to choose.
            (&[when_true], &[when_false])
                if !common.is_empty()
                    && !self.is_step(when_true.value)
                    && !self.is_step(when_false.value) =>
            {
                Some(Choice { common, when_true, when_false })
            }
            _ => None,
        }
    }
}
