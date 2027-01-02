//! Shifts and accesses at variable positions.

use crate::{Aig, Lit};

/// Direction of a shift.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shift {
    Left,
    Right,
}

/// Shifts by an amount, one stage for each of its bits that matters.
pub(crate) fn shift(
    aig: &mut Aig,
    word: &[Lit],
    amount: &[Lit],
    direction: Shift,
    fill: Lit,
) -> Vec<Lit> {
    let width = word.len();
    let stages = (width.next_power_of_two().trailing_zeros() as usize).min(amount.len());
    let mut row = word.to_vec();
    for (stage, &bit) in amount.iter().enumerate().take(stages) {
        let distance = 1usize << stage;
        row = (0..width)
            .map(|at| {
                let from = match direction {
                    Shift::Left => at.checked_sub(distance),
                    Shift::Right => Some(at + distance).filter(|&from| from < width),
                };
                aig.mux(bit, from.map_or(fill, |from| row[from]), row[at])
            })
            .collect();
    }
    let far = aig.reduce(&amount[stages..], Lit::FALSE, Aig::or);
    row.iter().map(|&bit| aig.mux(far, fill, bit)).collect()
}

/// How to build reads from many words, which takes much of the area of processors. Which form is
/// small depends on what the logic is mapped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// A tree of choices between two bits.
    Tree,
    /// One line for each value of some bits of the index, which all bits of the result share, and an
    /// AND for each line and bit.
    Decoded {
        /// Bits of the index for which there are lines. More of them need another step.
        index_bits: usize,
    },
}

/// Lines cost about as much as they save in reads that are narrower.
const MIN_DECODED_WIDTH: usize = 4;

/// Reads `width` bits at `index * stride`. What lies outside is unknown.
pub(crate) fn select(
    aig: &mut Aig,
    word: &[Lit],
    index: &[Lit],
    stride: usize,
    width: usize,
    reads: Reads,
) -> Vec<Lit> {
    let places = word.len().div_ceil(stride);
    let mut left = (places.next_power_of_two().trailing_zeros() as usize).min(index.len());
    let step = match reads {
        Reads::Decoded { index_bits } if width >= MIN_DECODED_WIDTH => index_bits.max(1),
        _ => 1,
    };
    let mut row = word.to_vec();
    while left > 0 {
        let index = &index[left - step.min(left)..left];
        left -= index.len();
        let distance = stride << left;
        let bit = |at: usize| row.get(at).copied().unwrap_or(Lit::UNKNOWN);
        let needed = 0..distance - stride + width;
        row = if let [index] = *index {
            needed.map(|at| aig.mux(index, bit(at + distance), bit(at))).collect()
        } else {
            let lines = decode(aig, index);
            needed.map(|at| read_line(aig, &lines, |line| bit(at + line * distance))).collect()
        };
    }
    row.resize(width, Lit::UNKNOWN);
    row
}

/// A literal for each value of an index, which holds for that value only.
fn decode(aig: &mut Aig, index: &[Lit]) -> Vec<Lit> {
    match *index {
        [] => vec![Lit::TRUE],
        [bit] => vec![!bit, bit],
        _ => {
            let (low, high) = index.split_at(index.len() / 2);
            let (low, high) = (decode(aig, low), decode(aig, high));
            let mut lines = Vec::with_capacity(low.len() * high.len());
            for &high in &high {
                lines.extend(low.iter().map(|&low| aig.and(high, low)));
            }
            lines
        }
    }
}

/// The bit whose line is on.
fn read_line(aig: &mut Aig, lines: &[Lit], bit: impl Fn(usize) -> Lit) -> Lit {
    let bits = lines.iter().enumerate().map(|(at, &line)| (line, bit(at)));
    let known = bits.filter(|(_, bit)| *bit != Lit::UNKNOWN);
    let terms: Vec<Lit> = known.map(|(line, bit)| aig.and(line, bit)).collect();
    aig.reduce(&terms, Lit::UNKNOWN, Aig::or)
}

/// Whether a word equals a number, in two's complement. The checks of nearby numbers share gates.
fn is_number(aig: &mut Aig, word: &[Lit], number: i64) -> Lit {
    let sign = word.len().clamp(1, 64) - 1;
    if number >> sign != 0 && number >> sign != -1 {
        return Lit::FALSE;
    }
    let mut all = Lit::TRUE;
    for (at, &bit) in word.iter().enumerate().rev() {
        let wanted = number >> at.min(63) & 1 == 1;
        all = aig.and(all, bit.flip(!wanted));
    }
    all
}

/// Writes `data` at `index * stride + lo`, with a signed index, and drops what lies outside.
pub(crate) fn insert(
    aig: &mut Aig,
    word: &[Lit],
    index: &[Lit],
    data: &[Lit],
    stride: usize,
    lo: usize,
) -> Vec<Lit> {
    let mut row = word.to_vec();
    let last = (word.len() / stride) as i64;
    let first = -((data.len() / stride) as i64) - 1;
    for place in first..=last {
        let start = place * stride as i64 + lo as i64;
        if start >= word.len() as i64 || start + data.len() as i64 <= 0 {
            continue;
        }
        let hit = is_number(aig, index, place);
        if hit == Lit::FALSE {
            continue;
        }
        for (at, &bit) in data.iter().enumerate() {
            let target = usize::try_from(start + at as i64).ok().and_then(|at| row.get_mut(at));
            if let Some(target) = target {
                *target = aig.mux(hit, bit, *target);
            }
        }
    }
    row
}
