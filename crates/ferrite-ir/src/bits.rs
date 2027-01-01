//! Constant words whose bits are 0, 1, unknown (`x`) or high impedance (`z`).

use std::cmp::Ordering;
use std::fmt;

/// A constant. Bit 0 is the least significant one.
///
/// Two planes hold the bits: an unknown bit has 1 in `unknown`, and then `value` is 0 for `x` and 1
/// for `z`. Operations other than [`Bits::slice`] and [`Bits::concat`] treat `z` as `x`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Bits {
    width: u32,
    value: Vec<u64>,
    unknown: Vec<u64>,
}

fn limbs(width: u32) -> usize {
    (width as usize).div_ceil(64)
}

impl Bits {
    fn build(width: u32, value: Vec<u64>, unknown: Vec<u64>) -> Self {
        let mut bits = Self { width, value, unknown };
        bits.value.resize(limbs(width), 0);
        bits.unknown.resize(limbs(width), 0);
        if width % 64 != 0 {
            let mask = (1u64 << (width % 64)) - 1;
            for plane in [&mut bits.value, &mut bits.unknown] {
                if let Some(last) = plane.last_mut() {
                    *last &= mask;
                }
            }
        }
        bits
    }

    /// All bits 0.
    #[must_use]
    pub fn zero(width: u32) -> Self {
        Self::build(width, Vec::new(), Vec::new())
    }

    /// All bits 1.
    #[must_use]
    pub fn ones(width: u32) -> Self {
        Self::build(width, vec![u64::MAX; limbs(width)], Vec::new())
    }

    /// All bits unknown.
    #[must_use]
    pub fn unknown(width: u32) -> Self {
        Self::build(width, Vec::new(), vec![u64::MAX; limbs(width)])
    }

    /// The low bits of a number.
    #[must_use]
    pub fn from_u64(width: u32, number: u64) -> Self {
        Self::build(width, vec![number], Vec::new())
    }

    /// The two's complement of a number.
    #[must_use]
    pub fn from_i64(width: u32, number: i64) -> Self {
        let mut value = vec![if number < 0 { u64::MAX } else { 0 }; limbs(width).max(1)];
        value[0] = number as u64;
        Self::build(width, value, Vec::new())
    }

    /// Number of bits.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// A bit: `Some` when it is known. Positions outside are unknown.
    #[must_use]
    pub fn get(&self, index: u32) -> Option<bool> {
        if index >= self.width || self.plane_bit(&self.unknown, index) {
            return None;
        }
        Some(self.plane_bit(&self.value, index))
    }

    /// Whether a bit is `z`.
    #[must_use]
    pub fn is_z(&self, index: u32) -> bool {
        index < self.width
            && self.plane_bit(&self.unknown, index)
            && self.plane_bit(&self.value, index)
    }

    fn plane_bit(&self, plane: &[u64], index: u32) -> bool {
        plane[index as usize / 64] >> (index % 64) & 1 == 1
    }

    /// Sets a bit to a known value, or to `x`.
    pub fn set(&mut self, index: u32, bit: Option<bool>) {
        self.set_planes(index, bit == Some(true), bit.is_none());
    }

    /// Sets a bit to `z`.
    pub fn set_z(&mut self, index: u32) {
        self.set_planes(index, true, true);
    }

    fn set_planes(&mut self, index: u32, value: bool, unknown: bool) {
        if index >= self.width {
            return;
        }
        let (limb, shift) = (index as usize / 64, index % 64);
        self.value[limb] = self.value[limb] & !(1 << shift) | u64::from(value) << shift;
        self.unknown[limb] = self.unknown[limb] & !(1 << shift) | u64::from(unknown) << shift;
    }

    /// Whether no bit is unknown.
    #[must_use]
    pub fn is_known(&self) -> bool {
        self.unknown.iter().all(|&limb| limb == 0)
    }

    /// Whether every bit is unknown. A word without bits is not.
    #[must_use]
    pub fn is_all_unknown(&self) -> bool {
        self.width > 0 && (0..self.width).all(|index| self.get(index).is_none())
    }

    /// Whether every bit is known to be 0.
    #[must_use]
    pub fn is_zero(&self) -> bool {
        self.is_known() && self.value.iter().all(|&limb| limb == 0)
    }

    /// Whether every bit is known to be 1.
    #[must_use]
    pub fn is_ones(&self) -> bool {
        *self == Self::ones(self.width)
    }

    /// The value as an unsigned number, if it is known and fits.
    #[must_use]
    pub fn to_u64(&self) -> Option<u64> {
        let fits = self.value.iter().skip(1).all(|&limb| limb == 0);
        (self.is_known() && fits).then(|| self.value.first().copied().unwrap_or(0))
    }

    /// The value as a number, if it is known and fits.
    #[must_use]
    pub fn to_i64(&self, signed: bool) -> Option<i64> {
        if signed && self.width > 0 && self.get(self.width - 1)? {
            let magnitude = self.neg().to_u64()?;
            return 0i64.checked_sub_unsigned(magnitude);
        }
        i64::try_from(self.to_u64()?).ok()
    }

    /// Bits from `lo` on. Those outside are unknown.
    #[must_use]
    pub fn slice(&self, lo: u32, width: u32) -> Self {
        if lo == 0 && width <= self.width {
            return Self::build(
                width,
                self.value[..limbs(width)].to_vec(),
                self.unknown[..limbs(width)].to_vec(),
            );
        }
        let mut out = Self::unknown(width);
        for index in 0..width.min(self.width.saturating_sub(lo)) {
            out.set_planes(
                index,
                self.plane_bit(&self.value, lo + index),
                self.plane_bit(&self.unknown, lo + index),
            );
        }
        out
    }

    /// Joins words, the least significant first.
    #[must_use]
    pub fn concat<'a>(parts: impl IntoIterator<Item = &'a Self> + Clone) -> Self {
        let mut out = Self::zero(parts.clone().into_iter().map(Self::width).sum());
        let mut at = 0;
        for part in parts {
            for index in 0..part.width {
                let value = part.plane_bit(&part.value, index);
                out.set_planes(at + index, value, part.plane_bit(&part.unknown, index));
            }
            at += part.width;
        }
        out
    }

    /// Cuts or extends, with copies of the highest bit if `signed`.
    #[must_use]
    pub fn resize(&self, width: u32, signed: bool) -> Self {
        let mut out = Self::build(width, self.value.clone(), self.unknown.clone());
        if signed && self.width > 0 {
            let top = self.width - 1;
            let (value, unknown) =
                (self.plane_bit(&self.value, top), self.plane_bit(&self.unknown, top));
            for index in self.width..width {
                out.set_planes(index, value, unknown);
            }
        }
        out
    }

    fn zip(&self, other: &Self, f: impl Fn(u64, u64, u64, u64) -> (u64, u64)) -> Self {
        let planes = (0..self.value.len()).map(|i| {
            let (x, y) = (self.unknown[i], other.unknown[i]);
            f(self.value[i] & !x, x, other.value[i] & !y, y)
        });
        let (value, unknown) = planes.unzip();
        Self::build(self.width, value, unknown)
    }

    /// Bitwise NOT.
    #[must_use]
    pub fn not(&self) -> Self {
        self.zip(self, |a, x, _, _| (!a & !x, x))
    }

    /// Bitwise AND of two words of one width.
    #[must_use]
    pub fn and(&self, other: &Self) -> Self {
        self.zip(other, |a, x, b, y| (a & b, (x | y) & (a | x) & (b | y)))
    }

    /// Bitwise OR of two words of one width.
    #[must_use]
    pub fn or(&self, other: &Self) -> Self {
        self.zip(other, |a, x, b, y| (a | b, (x | y) & !a & !b))
    }

    /// Bitwise XOR of two words of one width.
    #[must_use]
    pub fn xor(&self, other: &Self) -> Self {
        self.zip(other, |a, x, b, y| ((a ^ b) & !(x | y), x | y))
    }

    fn arithmetic(&self, other: &Self, f: impl FnOnce(&[u64], &[u64]) -> Vec<u64>) -> Self {
        if self.is_known() && other.is_known() {
            Self::build(self.width, f(&self.value, &other.value), Vec::new())
        } else {
            Self::unknown(self.width)
        }
    }

    /// Sum without carry out.
    #[must_use]
    pub fn add(&self, other: &Self) -> Self {
        self.arithmetic(other, |a, b| {
            let mut carry = false;
            let sum = a.iter().zip(b).map(|(&a, &b)| {
                let (sum, first) = a.overflowing_add(b);
                let (sum, second) = sum.overflowing_add(u64::from(carry));
                carry = first | second;
                sum
            });
            sum.collect()
        })
    }

    /// Two's complement.
    #[must_use]
    pub fn neg(&self) -> Self {
        self.not().add(&Self::from_u64(self.width, 1))
    }

    /// Difference without borrow.
    #[must_use]
    pub fn sub(&self, other: &Self) -> Self {
        self.add(&other.neg())
    }

    /// Low half of the product.
    #[must_use]
    pub fn mul(&self, other: &Self) -> Self {
        self.arithmetic(other, |a, b| {
            let mut out = vec![0u64; a.len()];
            for (i, &x) in a.iter().enumerate() {
                let mut carry = 0u128;
                for (j, &y) in b.iter().enumerate().take(a.len() - i) {
                    let sum = u128::from(x) * u128::from(y) + u128::from(out[i + j]) + carry;
                    out[i + j] = sum as u64;
                    carry = sum >> 64;
                }
            }
            out
        })
    }

    /// Unsigned quotient and remainder, unknown for a divisor of zero.
    #[must_use]
    pub fn divide(&self, divisor: &Self) -> (Self, Self) {
        if !self.is_known() || !divisor.is_known() || divisor.is_zero() {
            return (Self::unknown(self.width), Self::unknown(self.width));
        }
        let wide = divisor.resize(self.width + 1, false);
        let mut rest = Self::zero(self.width + 1);
        let mut quotient = Self::zero(self.width);
        for index in (0..self.width).rev() {
            rest = rest.shift_left(1);
            rest.set(0, self.get(index));
            if rest.compare(&wide) != Some(Ordering::Less) {
                rest = rest.sub(&wide);
                quotient.set(index, Some(true));
            }
        }
        (quotient, rest.resize(self.width, false))
    }

    /// Shifts left, filling with 0.
    #[must_use]
    pub fn shift_left(&self, amount: u32) -> Self {
        let mut out = Self::zero(self.width);
        for index in amount..self.width {
            out.set(index, self.get(index - amount));
        }
        out
    }

    /// Unsigned comparison, if both are known.
    #[must_use]
    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        (self.is_known() && other.is_known())
            .then(|| self.value.iter().rev().cmp(other.value.iter().rev()))
    }
}

/// Binary digits, the most significant first.
impl fmt::Display for Bits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for index in (0..self.width).rev() {
            let digit = match self.get(index) {
                Some(bit) => char::from(b'0' + u8::from(bit)),
                None if self.is_z(index) => 'z',
                None => 'x',
            };
            write!(f, "{digit}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Bits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}'b{self}", self.width)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn wide(number: u128) -> Bits {
        Bits::build(100, vec![number as u64, (number >> 64) as u64], Vec::new())
    }

    const MASK: u128 = (1 << 100) - 1;

    proptest! {
        #[test]
        fn arithmetic_matches_u128(a in any::<u128>(), b in any::<u128>()) {
            let (a, b) = (a & MASK, (b & MASK) >> (b % 97));
            prop_assert_eq!(wide(a).add(&wide(b)), wide(a.wrapping_add(b)));
            prop_assert_eq!(wide(a).sub(&wide(b)), wide(a.wrapping_sub(b)));
            prop_assert_eq!(wide(a).mul(&wide(b)), wide(a.wrapping_mul(b)));
            prop_assert_eq!(wide(a).compare(&wide(b)), Some(a.cmp(&b)));
            if b != 0 {
                prop_assert_eq!(wide(a).divide(&wide(b)), (wide(a / b), wide(a % b)));
            }
        }
    }

    #[test]
    fn unknown_bits_spread_only_where_they_matter() {
        let mut half = Bits::unknown(2);
        half.set(0, Some(false));
        assert_eq!(half.and(&Bits::zero(2)), Bits::zero(2));
        assert_eq!(half.or(&Bits::ones(2)), Bits::ones(2));
        assert_eq!(half.not().to_string(), "x1");
        assert_eq!(half.add(&Bits::zero(2)).to_string(), "xx");
    }

    #[test]
    fn signed_numbers() {
        assert_eq!(Bits::from_i64(70, -5).to_i64(true), Some(-5));
        assert_eq!(Bits::from_i64(4, -5).resize(80, true).to_i64(true), Some(-5));
        assert_eq!(Bits::from_i64(4, -5).to_i64(false), Some(11));
    }
}
