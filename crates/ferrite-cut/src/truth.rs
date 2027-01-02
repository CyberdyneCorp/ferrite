//! Truth tables of up to six inputs in 64 bits. Inputs that are not in use do not change the table.

/// The value of each input for all 64 combinations.
pub const INPUTS: [u64; 6] = [
    0xAAAA_AAAA_AAAA_AAAA,
    0xCCCC_CCCC_CCCC_CCCC,
    0xF0F0_F0F0_F0F0_F0F0,
    0xFF00_FF00_FF00_FF00,
    0xFFFF_0000_FFFF_0000,
    0xFFFF_FFFF_0000_0000,
];

/// Exchanges two inputs, where `a < b`.
#[must_use]
pub fn swap(table: u64, a: usize, b: usize) -> u64 {
    if a == b {
        return table;
    }
    let shift = (1u32 << b) - (1u32 << a);
    let only_a = INPUTS[a] & !INPUTS[b];
    let moved = (table & only_a) << shift | table >> shift & only_a;
    table & !(only_a | only_a << shift) | moved
}

/// Whether the table changes with an input.
#[must_use]
pub fn depends_on(table: u64, input: usize) -> bool {
    (table >> (1u32 << input) ^ table) & !INPUTS[input] != 0
}

/// Inverts an input.
#[must_use]
pub fn flip_input(table: u64, input: usize) -> u64 {
    let shift = 1u32 << input;
    (table & INPUTS[input]) >> shift | (table & !INPUTS[input]) << shift
}

/// The table with an input fixed to 0 or 1, which then no longer changes it.
#[must_use]
pub fn fix(table: u64, input: usize, value: bool) -> u64 {
    let shift = 1u32 << input;
    if value {
        let high = table & INPUTS[input];
        high | high >> shift
    } else {
        let low = table & !INPUTS[input];
        low | low << shift
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exchanges_and_inverts_inputs() {
        let [a, b, c, ..] = INPUTS;
        for (low, high) in [(0, 1), (0, 2), (1, 2)] {
            let table = a & !b | c;
            let mut inputs = [a, b, c];
            inputs.swap(low, high);
            assert_eq!(swap(table, low, high), inputs[0] & !inputs[1] | inputs[2]);
        }
        assert_eq!(flip_input(a & b, 1), a & !b);
        assert_eq!([fix(a & !b, 1, false), fix(a & !b, 1, true)], [a, 0]);
        assert!(depends_on(a & b, 0) && !depends_on(a & b, 2));
    }
}
