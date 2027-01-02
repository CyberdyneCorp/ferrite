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

/// Reads `width` bits at `index * stride`. What lies outside is unknown.
pub(crate) fn select(
    aig: &mut Aig,
    word: &[Lit],
    index: &[Lit],
    stride: usize,
    width: usize,
) -> Vec<Lit> {
    let places = word.len().div_ceil(stride);
    let stages = (places.next_power_of_two().trailing_zeros() as usize).min(index.len());
    let mut row = word.to_vec();
    for stage in (0..stages).rev() {
        let distance = stride << stage;
        let needed = distance - stride + width;
        row = (0..needed)
            .map(|at| {
                let near = row.get(at).copied().unwrap_or(Lit::UNKNOWN);
                let far = row.get(at + distance).copied().unwrap_or(Lit::UNKNOWN);
                aig.mux(index[stage], far, near)
            })
            .collect();
    }
    row.resize(width, Lit::UNKNOWN);
    row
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
