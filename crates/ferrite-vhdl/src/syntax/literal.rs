//! Numbers and bit strings.

/// Bits of the largest decimal bit string.
const MAX_DECIMAL: usize = 127;
/// Characters of the largest bit string that a number before it asks for.
const MAX_LENGTH: i64 = 1 << 20;

/// The value of digits with a base from 2 to 16, and an exponent. `None` if it is too large or a
/// digit is not below the base.
pub(super) fn integer(digits: &str, base: u32, exponent: u32) -> Option<i64> {
    let mut value = 0i64;
    for digit in digits.chars().filter(|&c| c != '_') {
        let digit = digit.to_digit(base)?;
        value = value.checked_mul(base.into())?.checked_add(digit.into())?;
    }
    if value == 0 {
        return Some(0);
    }
    value.checked_mul(i64::from(base).checked_pow(exponent)?)
}

/// Writes a bit string out. `base` is one of `b`, `o`, `x`, `d`, perhaps after `u` or `s`.
pub(super) fn bit_string(length: Option<i64>, base: &str, text: &str) -> Result<String, String> {
    let (signed, base) = match base.as_bytes() {
        [b's', _] => (true, &base[1..]),
        [b'u', _] => (false, &base[1..]),
        _ => (false, base),
    };
    let digits: String = text.chars().filter(|&c| c != '_').collect();
    let bits = match base {
        "b" => expand(&digits, 1)?,
        "o" => expand(&digits, 3)?,
        "x" => expand(&digits, 4)?,
        _ => decimal(&digits)?,
    };
    let Some(length) = length else { return Ok(bits) };
    if !(0..=MAX_LENGTH).contains(&length) {
        return Err("this bit string is too long".to_owned());
    }
    resize(&bits, length as usize, signed)
}

fn expand(digits: &str, bits: u32) -> Result<String, String> {
    let mut out = String::new();
    for c in digits.chars() {
        if let Some(value) = c.to_digit(1 << bits) {
            out.extend((0..bits).rev().map(|at| if value >> at & 1 == 1 { '1' } else { '0' }));
        } else if "UXZWLH-".contains(c.to_ascii_uppercase()) {
            out.extend((0..bits).map(|_| c.to_ascii_uppercase()));
        } else {
            return Err(format!("{c:?} is not a digit of this bit string"));
        }
    }
    Ok(out)
}

fn decimal(digits: &str) -> Result<String, String> {
    let value: u128 =
        digits.parse().map_err(|_| "this is not a decimal number of moderate size".to_owned())?;
    let bits = format!("{value:b}");
    if bits.len() > MAX_DECIMAL { Err("this number is too large".to_owned()) } else { Ok(bits) }
}

/// Gives a bit string another length. Only digits without meaning may be dropped.
fn resize(bits: &str, length: usize, signed: bool) -> Result<String, String> {
    let fill = if signed { bits.chars().next().unwrap_or('0') } else { '0' };
    if let Some(missing) = length.checked_sub(bits.len()) {
        return Ok(std::iter::repeat_n(fill, missing).chain(bits.chars()).collect());
    }
    // All characters are ASCII.
    let (dropped, kept) = bits.split_at(bits.len() - length);
    let fill = if signed { kept.chars().next().unwrap_or('0') } else { '0' };
    if dropped.chars().any(|c| c != fill) {
        return Err("this bit string does not fit its length".to_owned());
    }
    Ok(kept.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_have_a_base_and_an_exponent() {
        assert_eq!(integer("1_000", 10, 0), Some(1000));
        assert_eq!(integer("ff", 16, 1), Some(4080));
        assert_eq!(integer("12", 2, 0), None);
        assert_eq!(integer("99999999999999999999", 10, 0), None);
    }

    #[test]
    fn bit_strings_are_written_out() {
        let text = |length, base, text| bit_string(length, base, text).unwrap();
        assert_eq!(text(None, "x", "1_F"), "00011111");
        assert_eq!(text(None, "o", "7-"), "111---");
        assert_eq!(text(Some(6), "x", "1F"), "011111");
        assert_eq!(text(Some(6), "sx", "F"), "111111");
        assert_eq!(text(None, "d", "10"), "1010");
        assert!(bit_string(Some(4), "x", "1F").is_err());
        assert!(bit_string(None, "b", "12").is_err());
    }
}
