//! Sets of bits of a word.

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mask {
    None,
    All,
    /// One bit for each bit of the word.
    Some(Vec<u64>),
}

impl Mask {
    /// The bits from `lo` to before `hi` of a word.
    pub(crate) fn range(lo: u32, hi: u32, width: u32) -> Self {
        if lo >= hi {
            return Self::None;
        }
        if lo == 0 && hi >= width {
            return Self::All;
        }
        let mut limbs = vec![0u64; (width as usize).div_ceil(64)];
        for (at, limb) in limbs.iter_mut().enumerate() {
            let start = at as u32 * 64;
            let (from, to) = (lo.max(start), hi.min(start + 64));
            if from < to {
                *limb = (u64::MAX >> (64 - (to - from))) << (from - start);
            }
        }
        Self::Some(limbs)
    }

    fn combine(&self, other: &Self, width: u32, f: impl Fn(u64, u64) -> u64) -> Self {
        let count = (width as usize).div_ceil(64);
        let limbs: Vec<u64> =
            (0..count).map(|at| f(self.limb(at, width), other.limb(at, width))).collect();
        if limbs.iter().all(|&limb| limb == 0) {
            return Self::None;
        }
        if (0..count).all(|at| limbs[at] == Self::All.limb(at, width)) {
            return Self::All;
        }
        Self::Some(limbs)
    }

    fn limb(&self, at: usize, width: u32) -> u64 {
        match self {
            Self::None => 0,
            Self::Some(limbs) => limbs[at],
            Self::All => {
                let left = width - at as u32 * 64;
                if left >= 64 { u64::MAX } else { (1 << left) - 1 }
            }
        }
    }

    pub(crate) fn union(&self, other: &Self, width: u32) -> Self {
        match (self, other) {
            (Self::None, mask) | (mask, Self::None) => mask.clone(),
            (Self::All, _) | (_, Self::All) => Self::All,
            _ => self.combine(other, width, |a, b| a | b),
        }
    }

    pub(crate) fn intersect(&self, other: &Self, width: u32) -> Self {
        match (self, other) {
            (Self::None, _) | (_, Self::None) => Self::None,
            (Self::All, mask) | (mask, Self::All) => mask.clone(),
            _ => self.combine(other, width, |a, b| a & b),
        }
    }

    pub(crate) fn minus(&self, other: &Self, width: u32) -> Self {
        match (self, other) {
            (Self::None, _) | (_, Self::All) => Self::None,
            (_, Self::None) => self.clone(),
            _ => self.combine(other, width, |a, b| a & !b),
        }
    }

    pub(crate) fn is_none(&self) -> bool {
        *self == Self::None
    }

    fn contains(&self, bit: u32, width: u32) -> bool {
        self.limb(bit as usize / 64, width) >> (bit % 64) & 1 == 1
    }

    /// Runs of neighboring bits, as first bit and length, that do not cross multiples of `step`.
    pub(crate) fn runs(&self, width: u32, step: u32) -> Vec<(u32, u32)> {
        let mut runs: Vec<(u32, u32)> = Vec::new();
        if *self == Self::All {
            let starts = (0..width).step_by(step.max(1) as usize);
            return starts.map(|lo| (lo, step.min(width - lo))).collect();
        }
        for bit in (0..width).filter(|&bit| self.contains(bit, width)) {
            match runs.last_mut() {
                Some((lo, len)) if *lo + *len == bit && bit % step != 0 => *len += 1,
                _ => runs.push((bit, 1)),
            }
        }
        runs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_of_bits() {
        let low = Mask::range(0, 70, 100);
        let high = Mask::range(60, 100, 100);
        assert_eq!(low.union(&high, 100), Mask::All);
        assert_eq!(low.intersect(&high, 100), Mask::range(60, 70, 100));
        assert_eq!(Mask::All.minus(&low, 100).runs(100, 100), [(70, 30)]);
        assert_eq!(low.runs(100, 32), [(0, 32), (32, 32), (64, 6)]);
        assert_eq!(Mask::range(0, 64, 64), Mask::All);
        assert!(low.minus(&low, 100).is_none());
    }
}
