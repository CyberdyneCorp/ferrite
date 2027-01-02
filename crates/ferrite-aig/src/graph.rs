//! The and-inverter graph.

use std::fmt;
use std::ops::Not;

/// A node of an [`Aig`], possibly inverted. The lowest bit holds the inversion.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Lit(u32);

impl Lit {
    /// Constant 0.
    pub const FALSE: Self = Self(0);
    /// Constant 1.
    pub const TRUE: Self = Self(1);
    /// A bit that may take any value.
    pub const UNKNOWN: Self = Self(u32::MAX);

    /// A node without inversion.
    #[must_use]
    pub fn new(node: u32) -> Self {
        Self(node << 1)
    }

    /// The constant of a bit.
    #[must_use]
    pub fn constant(bit: bool) -> Self {
        Self(u32::from(bit))
    }

    /// The node.
    #[must_use]
    pub fn node(self) -> u32 {
        self.0 >> 1
    }

    /// Whether the node is inverted.
    #[must_use]
    pub fn inverted(self) -> bool {
        self.0 & 1 == 1
    }

    /// The literal, inverted if `invert`.
    #[must_use]
    pub fn flip(self, invert: bool) -> Self {
        if self == Self::UNKNOWN { self } else { Self(self.0 ^ u32::from(invert)) }
    }

    /// The literal without its inversion.
    #[must_use]
    pub fn positive(self) -> Self {
        Self(self.0 & !1)
    }
}

impl Not for Lit {
    type Output = Self;

    fn not(self) -> Self {
        self.flip(true)
    }
}

impl fmt::Debug for Lit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::FALSE => write!(f, "0"),
            Self::TRUE => write!(f, "1"),
            Self::UNKNOWN => write!(f, "x"),
            _ => write!(f, "{}n{}", if self.inverted() { "!" } else { "" }, self.node()),
        }
    }
}

/// One bit of a carry chain: a cell that adds three bits. Its two outputs are inputs of the logic, which
/// come directly after one another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Adder {
    /// The bits to add, of which the last is the carry from the bit before.
    pub inputs: [Lit; 3],
    /// The node of the sum.
    pub sum: u32,
}

impl Adder {
    /// The node of the carry. Only the next bit reads it, as its last input: a chain that gives its carry to other
    /// logic has one more bit, which adds 0 and 0.
    #[must_use]
    pub fn carry(&self) -> u32 {
        self.sum + 1
    }
}

/// A cell without a clock that the logic does not look into. Its outputs are inputs of the logic, which come
/// directly after one another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passage {
    /// Everything that the outputs depend on.
    pub inputs: Vec<Lit>,
    /// The node of the first output.
    pub first: u32,
    /// Number of outputs.
    pub width: u32,
    /// Levels from any input to any output.
    pub levels: u32,
}

impl Passage {
    /// The nodes of the outputs.
    #[must_use]
    pub fn outputs(&self) -> std::ops::Range<u32> {
        self.first..self.first + self.width
    }
}

/// AND gates with two inputs, and inverters on the edges. Node 0 is the constant 0, and fan-ins
/// always come before the nodes that use them. The same holds for the inputs of adders and passages, and
/// their outputs.
#[derive(Clone, Debug)]
pub struct Aig {
    /// The fan-ins of each AND. An input has [`Lit::UNKNOWN`] first.
    fanins: Vec<[Lit; 2]>,
    levels: Vec<u32>,
    inputs: Vec<u32>,
    /// In the order of their nodes.
    adders: Vec<Adder>,
    /// In the order of their nodes.
    passages: Vec<Passage>,
    /// Open-addressing table of AND nodes, 0 where empty.
    table: Vec<u32>,
}

impl Default for Aig {
    fn default() -> Self {
        Self {
            fanins: vec![[Lit::FALSE; 2]],
            levels: vec![0],
            inputs: Vec::new(),
            adders: Vec::new(),
            passages: Vec::new(),
            table: vec![0; 1024],
        }
    }
}

impl Aig {
    /// Number of nodes, with the constant and the inputs.
    #[must_use]
    pub fn len(&self) -> usize {
        self.fanins.len()
    }

    /// Whether there are neither gates nor inputs.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fanins.len() == 1
    }

    /// Number of AND gates.
    #[must_use]
    pub fn and_count(&self) -> usize {
        self.fanins.len() - 1 - self.inputs.len()
    }

    /// The input nodes in the order they were added, with the outputs of adders.
    #[must_use]
    pub fn inputs(&self) -> &[u32] {
        &self.inputs
    }

    /// The fan-ins of an AND gate, or `None` for an input or the constant.
    #[must_use]
    pub fn fanins(&self, node: u32) -> Option<[Lit; 2]> {
        let fanins = self.fanins[node as usize];
        (node != 0 && fanins[0] != Lit::UNKNOWN).then_some(fanins)
    }

    /// Number of gates on the longest path to a node.
    #[must_use]
    pub fn level(&self, node: u32) -> u32 {
        self.levels[node as usize]
    }

    /// Level of the node of a literal, 0 for an unknown bit.
    #[must_use]
    pub fn lit_level(&self, lit: Lit) -> u32 {
        if lit == Lit::UNKNOWN { 0 } else { self.level(lit.node()) }
    }

    /// The adders, each after those that its inputs depend on.
    #[must_use]
    pub fn adders(&self) -> &[Adder] {
        &self.adders
    }

    /// The adder that a node is an output of.
    #[must_use]
    pub fn adder_of(&self, node: u32) -> Option<&Adder> {
        let after = self.adders.partition_point(|adder| adder.sum <= node);
        let adder = self.adders.get(after.checked_sub(1)?)?;
        (node <= adder.carry()).then_some(adder)
    }

    /// Adds an adder, and returns its sum and its carry. Within a chain, the carry costs no level.
    pub fn add_adder(&mut self, inputs: [Lit; 3]) -> [Lit; 2] {
        let [a, b, carry] = inputs.map(|lit| self.lit_level(lit));
        let entry = a.max(b) + 2;
        let outputs = [self.add_input(), self.add_input()];
        self.adders.push(Adder { inputs, sum: outputs[0].node() });
        self.levels[outputs[0].node() as usize] = entry.max(carry + 2);
        self.levels[outputs[1].node() as usize] = entry.max(carry);
        outputs
    }

    /// The passage of which a node is the first output.
    #[must_use]
    pub fn passage_at(&self, node: u32) -> Option<&Passage> {
        self.passage_of(node).filter(|passage| passage.first == node)
    }

    fn passage_of(&self, node: u32) -> Option<&Passage> {
        let after = self.passages.partition_point(|passage| passage.first <= node);
        let passage = self.passages.get(after.checked_sub(1)?)?;
        passage.outputs().contains(&node).then_some(passage)
    }

    /// Adds a passage, and returns its first output. The others follow.
    pub fn add_passage(&mut self, inputs: Vec<Lit>, width: u32, levels: u32) -> Lit {
        let level = levels + inputs.iter().map(|&lit| self.lit_level(lit)).max().unwrap_or(0);
        let first = self.fanins.len() as u32;
        for _ in 0..width {
            self.add_late_input(level);
        }
        self.passages.push(Passage { inputs, first, width, levels });
        Lit::new(first)
    }

    /// Copies an input from a graph whose nodes before it have their new places in `map`. An adder is
    /// copied with its sum, and a passage with its first output.
    pub fn copy_input(&mut self, from: &Self, node: u32, map: &[Lit]) -> Lit {
        let place = |lit: Lit| map[lit.node() as usize].flip(lit.inverted());
        if let Some(passage) = from.passage_of(node) {
            if node > passage.first {
                return Lit::new(map[passage.first as usize].node() + node - passage.first);
            }
            let inputs = passage.inputs.iter().map(|&lit| place(lit)).collect();
            return self.add_passage(inputs, passage.width, passage.levels);
        }
        match from.adder_of(node) {
            Some(adder) if adder.sum == node => self.add_adder(adder.inputs.map(place))[0],
            Some(adder) => Lit::new(map[adder.sum as usize].node() + 1),
            None => self.add_late_input(from.level(node)),
        }
    }

    /// Adds an input that is ready after the time of some levels.
    pub fn add_late_input(&mut self, level: u32) -> Lit {
        let input = self.add_input();
        self.levels[input.node() as usize] = level;
        input
    }

    /// Adds an input.
    pub fn add_input(&mut self) -> Lit {
        let node = self.fanins.len() as u32;
        self.fanins.push([Lit::UNKNOWN; 2]);
        self.levels.push(0);
        self.inputs.push(node);
        Lit::new(node)
    }

    /// AND.
    pub fn and(&mut self, a: Lit, b: Lit) -> Lit {
        let (a, b) = (a.min(b), a.max(b));
        if let Some(lit) = Self::trivial_and(a, b) {
            return lit;
        }
        if let Some(lit) = self.simplify(a, b).or_else(|| self.simplify(b, a)) {
            return lit;
        }
        self.find_or_add(a, b)
    }

    fn trivial_and(a: Lit, b: Lit) -> Option<Lit> {
        match (a, b) {
            (Lit::FALSE, _) => Some(Lit::FALSE),
            (Lit::TRUE, _) => Some(b),
            _ if a == b => Some(a),
            (_, Lit::UNKNOWN) => Some(Lit::FALSE),
            _ if a == !b => Some(Lit::FALSE),
            _ => None,
        }
    }

    /// Simplifies `a & b` with the fan-ins of `b`.
    fn simplify(&mut self, a: Lit, b: Lit) -> Option<Lit> {
        let [first, second] = self.fanins(b.node())?;
        if !b.inverted() {
            if a == first || a == second {
                return Some(b);
            }
            return (a == !first || a == !second).then_some(Lit::FALSE);
        }
        if a == !first || a == !second {
            return Some(a);
        }
        if a == first {
            return Some(self.and(a, !second));
        }
        (a == second).then(|| self.and(a, !first))
    }

    fn slot(&self, a: Lit, b: Lit) -> usize {
        let key = u64::from(a.0) << 32 | u64::from(b.0);
        let hash = key.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        (hash >> 32) as usize & (self.table.len() - 1)
    }

    fn find_or_add(&mut self, a: Lit, b: Lit) -> Lit {
        if (self.fanins.len() + 1) * 2 > self.table.len() {
            self.grow();
        }
        let mut slot = self.slot(a, b);
        while self.table[slot] != 0 {
            let node = self.table[slot];
            if self.fanins[node as usize] == [a, b] {
                return Lit::new(node);
            }
            slot = (slot + 1) & (self.table.len() - 1);
        }
        let node = self.fanins.len() as u32;
        self.table[slot] = node;
        self.levels.push(1 + self.level(a.node()).max(self.level(b.node())));
        self.fanins.push([a, b]);
        Lit::new(node)
    }

    /// Forgets the gates that were added last, so that `len` nodes remain.
    pub fn truncate(&mut self, len: usize) {
        for node in (len.max(1) as u32..self.fanins.len() as u32).rev() {
            let Some([a, b]) = self.fanins(node) else {
                self.inputs.pop();
                continue;
            };
            let mut slot = self.slot(a, b);
            while self.table[slot] != node {
                slot = (slot + 1) & (self.table.len() - 1);
            }
            // No other node was placed after this one, so none is found through its place.
            self.table[slot] = 0;
        }
        self.fanins.truncate(len.max(1));
        self.levels.truncate(len.max(1));
    }

    fn grow(&mut self) {
        self.table = vec![0; self.table.len() * 2];
        for node in 1..self.fanins.len() as u32 {
            let Some([a, b]) = self.fanins(node) else { continue };
            let mut slot = self.slot(a, b);
            while self.table[slot] != 0 {
                slot = (slot + 1) & (self.table.len() - 1);
            }
            self.table[slot] = node;
        }
    }

    /// OR.
    pub fn or(&mut self, a: Lit, b: Lit) -> Lit {
        !self.and(!a, !b)
    }

    /// XOR.
    pub fn xor(&mut self, a: Lit, b: Lit) -> Lit {
        if a == Lit::UNKNOWN || b == Lit::UNKNOWN {
            return Lit::UNKNOWN;
        }
        let both = self.and(a, b);
        let neither = self.and(!a, !b);
        self.and(!both, !neither)
    }

    /// `when_true` if `select`, else `when_false`.
    pub fn mux(&mut self, select: Lit, when_true: Lit, when_false: Lit) -> Lit {
        // Before unknown values, as choosing the other one would keep logic that is not needed.
        if select == Lit::TRUE {
            return when_true;
        }
        if select == Lit::FALSE {
            return when_false;
        }
        if when_true == when_false || when_false == Lit::UNKNOWN {
            return when_true;
        }
        if when_true == Lit::UNKNOWN || select == Lit::UNKNOWN {
            return when_false;
        }
        if when_true == !when_false {
            return self.xor(select, when_false);
        }
        let high = self.and(select, when_true);
        let low = self.and(!select, when_false);
        self.or(high, low)
    }

    /// Joins many bits with an operation as a balanced tree.
    pub fn reduce(
        &mut self,
        bits: &[Lit],
        empty: Lit,
        mut f: impl FnMut(&mut Self, Lit, Lit) -> Lit,
    ) -> Lit {
        let mut row = bits.to_vec();
        while row.len() > 1 {
            row = row
                .chunks(2)
                .map(|pair| if let [a, b] = *pair { f(self, a, b) } else { pair[0] })
                .collect();
        }
        row.first().copied().unwrap_or(empty)
    }

    /// The value of every node for 64 patterns of the inputs that are not outputs of adders.
    #[must_use]
    pub fn evaluate(&self, inputs: &[u64]) -> Vec<u64> {
        let (mut values, mut words) = (vec![0u64; self.fanins.len()], inputs.iter());
        for node in 1..self.fanins.len() as u32 {
            let at = node as usize;
            if let Some([a, b]) = self.fanins(node) {
                values[at] = Self::value(&values, a) & Self::value(&values, b);
            } else if let Some(adder) = self.adder_of(node) {
                let [a, b, c] = adder.inputs.map(|lit| Self::value(&values, lit));
                values[at] = if node == adder.sum { a ^ b ^ c } else { a & b | c & (a | b) };
            } else {
                values[at] = words.next().copied().unwrap_or(0);
            }
        }
        values
    }

    /// The value of every node for 64 input patterns at once. Outputs of adders are inputs here.
    #[must_use]
    pub fn simulate(&self, inputs: &[u64]) -> Vec<u64> {
        let mut values = vec![0u64; self.fanins.len()];
        for (&node, &word) in self.inputs.iter().zip(inputs) {
            values[node as usize] = word;
        }
        for node in 1..self.fanins.len() as u32 {
            if let Some([a, b]) = self.fanins(node) {
                values[node as usize] = Self::value(&values, a) & Self::value(&values, b);
            }
        }
        values
    }

    /// The value of a literal in the result of [`Aig::simulate`]. An unknown bit reads as 0.
    #[must_use]
    pub fn value(values: &[u64], lit: Lit) -> u64 {
        if lit == Lit::UNKNOWN {
            return 0;
        }
        values[lit.node() as usize] ^ if lit.inverted() { u64::MAX } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_and_simplifies() {
        let mut aig = Aig::default();
        let (a, b) = (aig.add_input(), aig.add_input());
        let both = aig.and(a, b);
        assert_eq!(aig.and(b, a), both);
        assert_eq!(aig.and(a, both), both);
        assert_eq!(aig.and(!a, both), Lit::FALSE);
        assert_eq!(aig.and(!a, !both), !a);
        let only_a = aig.and(a, !b);
        assert_eq!(aig.and(a, !both), only_a);
        assert_eq!(aig.and_count(), 2);
    }

    #[test]
    fn forgets_the_last_gates() {
        let mut aig = Aig::default();
        let inputs: Vec<Lit> = (0..60).map(|_| aig.add_input()).collect();
        let kept: Vec<Lit> = inputs.windows(2).map(|pair| aig.and(pair[0], pair[1])).collect();
        let len = aig.len();
        for round in 1..4 {
            for &a in &inputs {
                for &b in &inputs {
                    aig.and(a, b.flip(round % 2 == 1));
                }
            }
            aig.truncate(len);
            assert_eq!(aig.len(), len);
            let again: Vec<Lit> = inputs.windows(2).map(|pair| aig.and(pair[0], pair[1])).collect();
            assert_eq!(again, kept);
            assert_eq!(aig.len(), len);
        }
    }

    #[test]
    fn survives_growth_of_the_table() {
        let mut aig = Aig::default();
        let inputs: Vec<Lit> = (0..100).map(|_| aig.add_input()).collect();
        let pairs = |aig: &mut Aig| -> Vec<Lit> {
            let mut out = Vec::new();
            for &a in &inputs {
                for &b in &inputs {
                    out.push(aig.and(a, !b));
                }
            }
            out
        };
        let first = pairs(&mut aig);
        assert_eq!(first, pairs(&mut aig));
        assert_eq!(aig.and_count(), 9900);
    }
}
