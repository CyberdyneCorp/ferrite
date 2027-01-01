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

/// `a + b + carry`, cut to the width of `a`.
pub(crate) fn add(aig: &mut Aig, a: &[Lit], b: &[Lit], carry: Lit) -> Vec<Lit> {
    let half: Vec<Lit> = a.iter().zip(b).map(|(&a, &b)| aig.xor(a, b)).collect();
    let mut carries = vec![(carry, Lit::FALSE)];
    for ((&a, &b), &half) in a.iter().zip(b).zip(&half).take(a.len().saturating_sub(1)) {
        carries.push((aig.and(a, b), half));
    }
    let carries = prefixes(aig, &carries);
    half.iter().zip(carries).map(|(&half, (carry, _))| aig.xor(half, carry)).collect()
}

/// `a - b`.
pub(crate) fn sub(aig: &mut Aig, a: &[Lit], b: &[Lit]) -> Vec<Lit> {
    let inverted: Vec<Lit> = b.iter().map(|&b| !b).collect();
    add(aig, a, &inverted, Lit::TRUE)
}

/// Unsigned `a < b`.
pub(crate) fn less(aig: &mut Aig, a: &[Lit], b: &[Lit]) -> Lit {
    let mut row: Vec<Carry> =
        a.iter().zip(b).map(|(&a, &b)| (aig.and(!a, b), !aig.xor(a, b))).collect();
    while row.len() > 1 {
        row = row
            .chunks(2)
            .map(|pair| if let [low, high] = *pair { join(aig, low, high) } else { pair[0] })
            .collect();
    }
    row.first().map_or(Lit::FALSE, |bit| bit.0)
}

/// Bits that may be added in one column, the shallowest first. The number keeps the order fixed.
type Column = BinaryHeap<Reverse<(u32, u32, Lit)>>;

struct Columns {
    columns: Vec<Column>,
    count: u32,
}

impl Columns {
    fn push(&mut self, aig: &Aig, column: usize, bit: Lit) {
        if bit != Lit::FALSE
            && let Some(heap) = self.columns.get_mut(column)
        {
            heap.push(Reverse((aig.lit_level(bit), self.count, bit)));
            self.count += 1;
        }
    }

    /// Adds all columns with the Dadda scheme. Each stage takes every column down to the same
    /// height, so that no carry has to pass through all columns, and an adder joins the last two
    /// rows.
    fn sum(mut self, aig: &mut Aig) -> Vec<Lit> {
        let highest = self.columns.iter().map(BinaryHeap::len).max().unwrap_or(0);
        let mut heights = vec![2];
        while let Some(&last) = heights.last().filter(|last| **last < highest) {
            heights.push(last * 3 / 2);
        }
        for &height in heights.iter().rev() {
            for column in 0..self.columns.len() {
                // Carries of this stage are the deepest bits of a column, so they wait.
                while self.columns[column].len() > height {
                    let full = self.columns[column].len() > height + 1;
                    self.compress(aig, column, full);
                }
            }
        }
        let first: Vec<Lit> = (0..self.columns.len()).map(|column| self.pop(column)).collect();
        let second: Vec<Lit> = (0..self.columns.len()).map(|column| self.pop(column)).collect();
        add(aig, &first, &second, Lit::FALSE)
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

/// Low half of `a * b`. Operands that were sign-extended are multiplied in their original width,
/// with the Baugh-Wooley scheme: a product of weight -2^k is added inverted, and 2^k is subtracted.
pub(crate) fn mul(aig: &mut Aig, a: &[Lit], b: &[Lit]) -> Vec<Lit> {
    let width = a.len();
    if a.iter().chain(b).any(|&bit| bit == Lit::UNKNOWN) {
        return vec![Lit::UNKNOWN; width];
    }
    let (wide_a, wide_b) = (significant(a), significant(b));
    let mut columns = Columns { columns: vec![Column::new(); width], count: 0 };
    let mut correction = vec![0u32; width];
    for (i, &x) in a.iter().enumerate().take(wide_a) {
        let sign_a = wide_a < width && i + 1 == wide_a;
        for (j, &y) in b.iter().enumerate().take(wide_b.min(width - i)) {
            let sign_b = wide_b < width && j + 1 == wide_b;
            let product = aig.and(x, y);
            if sign_a != sign_b && product != Lit::FALSE {
                columns.push(aig, i + j, !product);
                correction[i + j] += 1;
            } else {
                columns.push(aig, i + j, product);
            }
        }
    }
    let mut borrow = 0i64;
    for (column, &count) in correction.iter().enumerate() {
        borrow -= i64::from(count);
        if borrow & 1 == 1 {
            columns.push(aig, column, Lit::TRUE);
        }
        borrow >>= 1;
    }
    columns.sum(aig)
}

/// Unsigned quotient and remainder by subtracting and restoring.
pub(crate) fn divide(aig: &mut Aig, a: &[Lit], b: &[Lit]) -> (Vec<Lit>, Vec<Lit>) {
    let width = a.len();
    let mut divisor = b.to_vec();
    divisor.push(Lit::FALSE);
    let mut rest = vec![Lit::FALSE; width + 1];
    let mut quotient = vec![Lit::FALSE; width];
    for index in (0..width).rev() {
        rest.pop();
        rest.insert(0, a[index]);
        let fits = !less(aig, &rest, &divisor);
        let reduced = sub(aig, &rest, &divisor);
        for (old, new) in rest.iter_mut().zip(reduced) {
            *old = aig.mux(fits, new, *old);
        }
        quotient[index] = fits;
    }
    rest.pop();
    (quotient, rest)
}
