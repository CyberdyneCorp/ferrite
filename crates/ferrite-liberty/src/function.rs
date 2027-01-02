//! Logic expressions such as `"(A1 & A2) | !B"`.

/// The value of each input for all 64 combinations of six inputs.
pub(crate) const INPUTS: [u64; 6] = [
    0xAAAA_AAAA_AAAA_AAAA,
    0xCCCC_CCCC_CCCC_CCCC,
    0xF0F0_F0F0_F0F0_F0F0,
    0xFF00_FF00_FF00_FF00,
    0xFFFF_0000_FFFF_0000,
    0xFFFF_FFFF_0000_0000,
];

/// Parentheses inside parentheses.
const MAX_DEPTH: usize = 64;

/// The truth table of an expression over named inputs, of which there are at most six.
pub(crate) fn truth_table(text: &str, inputs: &[String]) -> Option<u64> {
    let mut parser = Parser { rest: text.trim(), inputs, depth: 0 };
    let value = parser.or()?;
    parser.rest.is_empty().then_some(value)
}

struct Parser<'a> {
    rest: &'a str,
    inputs: &'a [String],
    depth: usize,
}

impl Parser<'_> {
    fn take(&mut self, options: &[char]) -> bool {
        match self.rest.strip_prefix(options) {
            Some(rest) => {
                self.rest = rest.trim_start();
                true
            }
            None => false,
        }
    }

    fn or(&mut self) -> Option<u64> {
        let mut value = self.and()?;
        while self.take(&['|', '+']) {
            value |= self.and()?;
        }
        Some(value)
    }

    fn and(&mut self) -> Option<u64> {
        let mut value = self.xor()?;
        loop {
            // Two operands without operator are an AND too.
            let operand = self.rest.starts_with(|c: char| c.is_alphanumeric() || "_(!".contains(c));
            if !self.take(&['&', '*']) && !operand {
                return Some(value);
            }
            value &= self.xor()?;
        }
    }

    fn xor(&mut self) -> Option<u64> {
        let mut value = self.unary()?;
        while self.take(&['^']) {
            value ^= self.unary()?;
        }
        Some(value)
    }

    fn unary(&mut self) -> Option<u64> {
        let mut invert = false;
        while self.take(&['!']) {
            invert = !invert;
        }
        let mut value = self.primary()?;
        while self.take(&['\'']) {
            invert = !invert;
        }
        if invert {
            value = !value;
        }
        Some(value)
    }

    fn primary(&mut self) -> Option<u64> {
        if self.take(&['(']) {
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return None;
            }
            let value = self.or()?;
            self.depth -= 1;
            return self.take(&[')']).then_some(value);
        }
        let end = self
            .rest
            .find(|c: char| !(c.is_alphanumeric() || "_[]".contains(c)))
            .unwrap_or(self.rest.len());
        let name = &self.rest[..end];
        self.rest = self.rest[end..].trim_start();
        match name {
            "" => None,
            "0" => Some(0),
            "1" => Some(u64::MAX),
            _ => {
                let at = self.inputs.iter().position(|input| input == name)?;
                INPUTS.get(at).copied()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_expressions() {
        let inputs = ["A".to_owned(), "B".to_owned(), "C".to_owned()];
        let [a, b, c] = [INPUTS[0], INPUTS[1], INPUTS[2]];
        let table = |text| truth_table(text, &inputs);
        assert_eq!(table("(A & B) | !C"), Some(a & b | !c));
        assert_eq!(table("A B + C'"), Some(a & b | !c));
        assert_eq!(table("A ^ B * C"), Some((a ^ b) & c));
        assert_eq!(table("!(A+B)"), Some(!(a | b)));
        assert_eq!(table("1"), Some(u64::MAX));
        assert_eq!(table("A & D"), None);
        assert_eq!(table("(A"), None);
        assert_eq!(table(""), None);
    }
}
