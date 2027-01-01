//! Values of literal numbers.

use ferrite_ir::Bits;

/// Widest literal.
const MAX_WIDTH: u32 = 1 << 16;

/// The value of decimal digits, in the 32 bits of an integer or more if needed.
pub(crate) fn decimal(digits: &str) -> Option<Bits> {
    let mut width = 32;
    // A decimal digit has less than 4 bits.
    if digits.len() > 9 {
        width = u32::try_from(digits.len()).ok()?.checked_mul(4).filter(|&w| w <= MAX_WIDTH)?;
    }
    let ten = Bits::from_u64(width, 10);
    let mut value = Bits::zero(width);
    for digit in digits.bytes() {
        let digit = Bits::from_u64(width, u64::from(digit.checked_sub(b'0').filter(|d| *d < 10)?));
        value = value.mul(&ten).add(&digit);
    }
    let used = (0..width).rev().find(|&at| value.get(at) == Some(true)).map_or(0, |at| at + 1);
    // One bit more keeps a large number positive.
    Some(value.resize(if used < 32 { 32 } else { used + 1 }, false))
}

/// The value of digits with a base, cut or extended to the size.
pub(crate) fn based(size: Option<u32>, base: u8, digits: &str) -> Option<Bits> {
    if size.is_some_and(|size| size == 0 || size > MAX_WIDTH) {
        return None;
    }
    let shift = match base {
        b'b' => 1,
        b'o' => 3,
        b'h' => 4,
        _ => return decimal_based(size, digits),
    };
    let natural = u32::try_from(digits.len()).ok()?.checked_mul(shift)?;
    if natural > MAX_WIDTH {
        return None;
    }
    let mut bits = Bits::zero(natural);
    for (place, digit) in digits.bytes().rev().enumerate() {
        let lo = place as u32 * shift;
        match digit {
            b'x' => (lo..lo + shift).for_each(|at| bits.set(at, None)),
            b'z' | b'?' => (lo..lo + shift).for_each(|at| bits.set_z(at)),
            _ => {
                let value = char::from(digit).to_digit(1 << shift)?;
                (0..shift).for_each(|at| bits.set(lo + at, Some(value >> at & 1 == 1)));
            }
        }
    }
    let width = size.unwrap_or(natural.max(32));
    // An unknown first digit fills what is missing.
    let unknown = bits.get(natural - 1).is_none();
    Some(bits.resize(width, unknown))
}

fn decimal_based(size: Option<u32>, digits: &str) -> Option<Bits> {
    let fill = |f: fn(&mut Bits, u32)| {
        let mut bits = Bits::zero(size.unwrap_or(32));
        (0..bits.width()).for_each(|at| f(&mut bits, at));
        bits
    };
    match digits {
        "x" => Some(fill(|bits, at| bits.set(at, None))),
        "z" | "?" => Some(fill(Bits::set_z)),
        _ => decimal(digits).map(|bits| bits.resize(size.unwrap_or(bits.width()), false)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_all_bases() {
        assert_eq!(decimal("4294967295").unwrap().to_u64(), Some(0xffff_ffff));
        assert_eq!(based(Some(8), b'h', "1f").unwrap().to_u64(), Some(0x1f));
        assert_eq!(based(Some(4), b'd', "18").unwrap().to_u64(), Some(2));
        assert_eq!(based(Some(6), b'b', "x0").unwrap().to_string(), "xxxxx0");
        assert_eq!(based(Some(4), b'b', "1?").unwrap().to_string(), "001z");
        assert_eq!(based(Some(3), b'd', "x").unwrap().to_string(), "xxx");
        assert_eq!(based(None, b'o', "17").unwrap(), Bits::from_u64(32, 15));
        assert_eq!(based(Some(4), b'b', "12"), None);
        assert_eq!(based(Some(0), b'b', "1"), None);
    }
}
