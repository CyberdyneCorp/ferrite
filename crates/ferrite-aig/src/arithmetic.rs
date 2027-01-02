//! Adders, comparators, multipliers and dividers.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::{Aig, Lit};

/// Whether a group of bits makes a carry, and whether it passes one on.
type Carry = (Lit, Lit);

fn join(aig: &mut Aig, low: Carry, high: Carry) -> Carry {
    let passed = aig.and(high.1, low.0);
    (aig.or(high.0, passed), aig.and(high.1, low.1))
}

/// The carry of every prefix, with the Brent-Kung scheme: about two joins for each bit, and a depth
/// that grows with the logarithm of the width.
fn prefixes(aig: &mut Aig, bits: &[Carry]) -> Vec<Carry> {
    if bits.len() < 2 {
        return bits.to_vec();
    }
    let pairs: Vec<Carry> =
        bits.as_chunks::<2>().0.iter().map(|pair| join(aig, pair[0], pair[1])).collect();
    let pairs = prefixes(aig, &pairs);
    let mut out = Vec::with_capacity(bits.len());
    for (index, &bit) in bits.iter().enumerate() {
        out.push(match index {
            0 => bit,
            _ if index % 2 == 1 => pairs[index / 2],
            _ => join(aig, pairs[index / 2 - 1], bit),
        });
    }
    out
}

/// The least number of bits for which an adder is a carry chain, or `None` if there are no such cells.
pub(crate) type ShortestChain = Option<usize>;

/// `a + b + carry`, cut to the width of `a`.
pub(crate) fn add(
    aig: &mut Aig,
    a: &[Lit],
    b: &[Lit],
    carry: Lit,
    chain: ShortestChain,
) -> Vec<Lit> {
    // Nothing is added in the lowest bits, where one operand is 0.
    let low = a.iter().zip(b).take_while(|&(&a, &b)| a == Lit::FALSE || b == Lit::FALSE).count();
    let low = if carry == Lit::FALSE { low } else { 0 };
    if chain.is_some_and(|shortest| a.len() - low >= shortest) {
        let mut sum: Vec<Lit> = a.iter().zip(b).take(low).map(|(&a, &b)| aig.or(a, b)).collect();
        sum.extend(add_in_chain(aig, &a[low..], &b[low..], carry));
        return sum;
    }
    let half: Vec<Lit> = a.iter().zip(b).map(|(&a, &b)| aig.xor(a, b)).collect();
    let mut carries = vec![(carry, Lit::FALSE)];
    for ((&a, &b), &half) in a.iter().zip(b).zip(&half).take(a.len().saturating_sub(1)) {
        carries.push((aig.and(a, b), half));
    }
    let carries = prefixes(aig, &carries);
    half.iter().zip(carries).map(|(&half, (carry, _))| aig.xor(half, carry)).collect()
}

fn add_in_chain(aig: &mut Aig, a: &[Lit], b: &[Lit], mut carry: Lit) -> Vec<Lit> {
    let mut sum = Vec::with_capacity(a.len());
    for (&a, &b) in a.iter().zip(b) {
        if [a, b, carry].contains(&Lit::UNKNOWN) {
            carry = Lit::UNKNOWN;
            sum.push(carry);
            continue;
        }
        let [bit, next] = aig.add_adder([a, b, carry]);
        sum.push(bit);
        carry = next;
    }
    sum
}

/// `a - b`.
pub(crate) fn sub(aig: &mut Aig, a: &[Lit], b: &[Lit], chain: ShortestChain) -> Vec<Lit> {
    let inverted: Vec<Lit> = b.iter().map(|&b| !b).collect();
    add(aig, a, &inverted, Lit::TRUE, chain)
}

/// How to build a comparison.
#[derive(Clone, Copy)]
pub(crate) struct Comparison {
    /// How many neighbours each step joins, at least 2.
    pub(crate) group: usize,
    /// Whether the logic also finds where the operands differ, for another purpose.
    pub(crate) differences: bool,
}

/// Unsigned `a < b`.
pub(crate) fn less(aig: &mut Aig, a: &[Lit], b: &[Lit], how: Comparison) -> Lit {
    let bits = a.iter().zip(b);
    let mut row: Vec<Carry> = bits
        .map(|(&a, &b)| {
            // Lower bits decide where the operands are equal. It does no harm to let them where `a`
            // is less as well, and that is smaller unless the differences exist anyway.
            let passes = if how.differences { !aig.xor(a, b) } else { !aig.and(a, !b) };
            (aig.and(!a, b), passes)
        })
        .collect();
    while row.len() > 1 {
        let groups = row.chunks(how.group.max(2));
        row = groups
            .filter_map(|group| group.iter().copied().reduce(|low, high| join(aig, low, high)))
            .collect();
    }
    row.first().map_or(Lit::FALSE, |bit| bit.0)
}

/// Bits that may be added in one column, the shallowest first. The number keeps the order fixed.
type Column = BinaryHeap<Reverse<(u32, u32, Lit)>>;

/// The bits of several words and products to add up, by their weight.
pub(crate) struct Columns {
    columns: Vec<Column>,
    count: u32,
    /// How often each power of two has to be subtracted at the end.
    excess: Vec<u32>,
    /// The lowest column with an unknown bit. All of the sum from there on is unknown.
    unknown: usize,
}

impl Columns {
    /// For a sum of `width` bits.
    pub(crate) fn new(width: usize) -> Self {
        Self {
            columns: vec![Column::new(); width],
            count: 0,
            excess: vec![0; width],
            unknown: width,
        }
    }

    /// Adds `bit * 2^column`, or subtracts it. As `-x` is `!x - 1`, the inverse is added then.
    pub(crate) fn add_bit(&mut self, aig: &Aig, column: usize, bit: Lit, negative: bool) {
        if bit == Lit::FALSE || column >= self.columns.len() {
            return;
        }
        if bit == Lit::UNKNOWN {
            self.unknown = self.unknown.min(column);
            return;
        }
        self.excess[column] += u32::from(negative);
        self.push(aig, column, bit.flip(negative));
    }

    pub(crate) fn add_word(&mut self, aig: &Aig, word: &[Lit], negative: bool) {
        for (column, &bit) in word.iter().enumerate() {
            self.add_bit(aig, column, bit, negative);
        }
    }

    /// Adds the low half of `a * b`, or subtracts it. Operands that were sign-extended are
    /// multiplied in their original width, where the highest bit counts as negative.
    pub(crate) fn add_product(&mut self, aig: &mut Aig, a: &[Lit], b: &[Lit], negative: bool) {
        if a.iter().chain(b).any(|&bit| bit == Lit::UNKNOWN) {
            self.unknown = 0;
            return;
        }
        let width = self.columns.len();
        let (wide_a, wide_b) = (significant(a), significant(b));
        for (i, &x) in a.iter().enumerate().take(wide_a) {
            let sign_a = wide_a < width && i + 1 == wide_a;
            for (j, &y) in b.iter().enumerate().take(wide_b.min(width - i)) {
                let sign_b = wide_b < width && j + 1 == wide_b;
                let product = aig.and(x, y);
                self.add_bit(aig, i + j, product, negative ^ sign_a ^ sign_b);
            }
        }
    }

    fn push(&mut self, aig: &Aig, column: usize, bit: Lit) {
        if bit != Lit::FALSE
            && let Some(heap) = self.columns.get_mut(column)
        {
            heap.push(Reverse((aig.lit_level(bit), self.count, bit)));
            self.count += 1;
        }
    }

    fn subtract_excess(&mut self, aig: &Aig) {
        let mut borrow = 0i64;
        for column in 0..self.excess.len() {
            borrow -= i64::from(self.excess[column]);
            if borrow & 1 == 1 {
                self.push(aig, column, Lit::TRUE);
            }
            borrow >>= 1;
        }
    }

    /// Adds all columns with the Dadda scheme. Each stage takes every column down to the same
    /// height, so that no carry has to pass through all columns, and an adder joins the last two
    /// rows. Its carry input takes a third bit of the lowest column.
    pub(crate) fn sum(mut self, aig: &mut Aig, chain: ShortestChain) -> Vec<Lit> {
        self.subtract_excess(aig);
        let highest = self.columns.iter().map(BinaryHeap::len).max().unwrap_or(0);
        let mut heights = vec![2];
        while let Some(&last) = heights.last().filter(|last| **last < highest) {
            heights.push(last * 3 / 2);
        }
        for &height in heights.iter().rev() {
            for column in 0..self.columns.len() {
                let height = if (height, column) == (2, 0) { 3 } else { height };
                // Carries of this stage are the deepest bits of a column, so they wait.
                while self.columns[column].len() > height {
                    let full = self.columns[column].len() > height + 1;
                    self.compress(aig, column, full);
                }
            }
        }
        let width = self.columns.len();
        let first: Vec<Lit> = (0..width).map(|column| self.pop(column)).collect();
        let second: Vec<Lit> = (0..width).map(|column| self.pop(column)).collect();
        let carry = if width > 0 { self.pop(0) } else { Lit::FALSE };
        let mut sum = add(aig, &first, &second, carry, chain);
        sum[self.unknown..].fill(Lit::UNKNOWN);
        sum
    }

    /// Adds two bits of a column, or three.
    fn compress(&mut self, aig: &mut Aig, column: usize, full: bool) {
        let (a, b) = (self.pop(column), self.pop(column));
        let c = if full { self.pop(column) } else { Lit::FALSE };
        let half = aig.xor(a, b);
        let sum = aig.xor(half, c);
        let (both, passed) = (aig.and(a, b), aig.and(half, c));
        let carry = aig.or(both, passed);
        self.push(aig, column, sum);
        self.push(aig, column + 1, carry);
    }

    fn pop(&mut self, column: usize) -> Lit {
        self.columns[column].pop().map_or(Lit::FALSE, |Reverse((_, _, bit))| bit)
    }
}

/// Number of low bits that hold all information, when the rest repeats the highest of them.
fn significant(bits: &[Lit]) -> usize {
    let Some(&top) = bits.last() else { return 0 };
    bits.iter().rposition(|&bit| bit != top).map_or(1, |at| at + 2)
}

/// Unsigned quotient and remainder by subtracting and restoring.
pub(crate) fn divide(
    aig: &mut Aig,
    a: &[Lit],
    b: &[Lit],
    chain: ShortestChain,
) -> (Vec<Lit>, Vec<Lit>) {
    let width = a.len();
    let mut divisor = b.to_vec();
    divisor.push(Lit::FALSE);
    let mut rest = vec![Lit::FALSE; width + 1];
    let mut quotient = vec![Lit::FALSE; width];
    // The subtraction has the differences.
    let how = Comparison { group: 2, differences: true };
    for index in (0..width).rev() {
        rest.pop();
        rest.insert(0, a[index]);
        let fits = !less(aig, &rest, &divisor, how);
        let reduced = sub(aig, &rest, &divisor, chain);
        for (old, new) in rest.iter_mut().zip(reduced) {
            *old = aig.mux(fits, new, *old);
        }
        quotient[index] = fits;
    }
    rest.pop();
    (quotient, rest)
}
