//! Good structures for small functions.

use ferrite_aig::{Aig, Lit};
use ferrite_cut::truth::{INPUTS, depends_on, fix};
use rustc_hash::FxHashMap;

/// How the last step of a function is built. Tables are functions of the same inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// An input or constant.
    Plain,
    /// An input, possibly inverted, AND a function.
    And {
        input: u8,
        inverted: bool,
        rest: u64,
    },
    /// An input XOR a function.
    Xor {
        input: u8,
        rest: u64,
    },
    /// Joins two inputs, possibly inverted. The function of the result, which takes the place of
    /// the first input, is `rest`.
    JoinAnd {
        inputs: [u8; 2],
        inverted: [bool; 2],
        rest: u64,
    },
    JoinXor {
        inputs: [u8; 2],
        rest: u64,
    },
    /// `high` if the input is 1, else `low`.
    Mux {
        input: u8,
        high: u64,
        low: u64,
    },
    /// `always`, or `also` if the input has a value.
    Or {
        input: u8,
        inverted: bool,
        also: u64,
        always: u64,
    },
    /// `base`, inverted if both the input and `change` are 1.
    Toggle {
        input: u8,
        base: u64,
        change: u64,
    },
}

/// Finds structures, and remembers them.
#[derive(Debug, Default)]
pub(crate) struct Shapes {
    /// The last step and the number of gates, for functions that are 0 if all inputs are.
    known: FxHashMap<u64, (Shape, u32)>,
}

/// A function that is 0 if all inputs are, and whether that is the inverse.
fn normal(table: u64) -> (u64, bool) {
    if table & 1 == 1 { (!table, true) } else { (table, false) }
}

impl Shapes {
    /// Builds a function of some literals.
    pub(crate) fn build(&mut self, aig: &mut Aig, table: u64, inputs: [Lit; 6]) -> Lit {
        let (table, inverted) = normal(table);
        self.build_normal(aig, table, inputs).flip(inverted)
    }

    fn build_normal(&mut self, aig: &mut Aig, table: u64, mut inputs: [Lit; 6]) -> Lit {
        let of = |input: u8, inverted: bool| inputs[input as usize].flip(inverted);
        match self.find(table).0 {
            Shape::Plain => {
                INPUTS.iter().position(|&input| input == table).map_or(Lit::FALSE, |at| inputs[at])
            }
            Shape::And { input, inverted, rest } => {
                let rest = self.build(aig, rest, inputs);
                aig.and(of(input, inverted), rest)
            }
            Shape::Xor { input, rest } => {
                let rest = self.build(aig, rest, inputs);
                aig.xor(of(input, false), rest)
            }
            Shape::JoinAnd { inputs: [a, b], inverted, rest } => {
                inputs[a as usize] = aig.and(of(a, inverted[0]), of(b, inverted[1]));
                self.build(aig, rest, inputs)
            }
            Shape::JoinXor { inputs: [a, b], rest } => {
                inputs[a as usize] = aig.xor(of(a, false), of(b, false));
                self.build(aig, rest, inputs)
            }
            Shape::Mux { input, high, low } => {
                let (high, low) = (self.build(aig, high, inputs), self.build(aig, low, inputs));
                aig.mux(of(input, false), high, low)
            }
            Shape::Or { input, inverted, also, always } => {
                let (also, always) =
                    (self.build(aig, also, inputs), self.build(aig, always, inputs));
                let also = aig.and(of(input, inverted), also);
                aig.or(also, always)
            }
            Shape::Toggle { input, base, change } => {
                let (base, change) =
                    (self.build(aig, base, inputs), self.build(aig, change, inputs));
                let change = aig.and(of(input, false), change);
                aig.xor(base, change)
            }
        }
    }

    /// Number of gates for a function.
    fn cost(&mut self, table: u64) -> u32 {
        self.find(normal(table).0).1
    }

    /// The last step for a function that is 0 if all inputs are, and the number of gates.
    fn find(&mut self, table: u64) -> (Shape, u32) {
        if table == 0 || INPUTS.contains(&table) {
            return (Shape::Plain, 0);
        }
        if let Some(&known) = self.known.get(&table) {
            return known;
        }
        let used: Vec<u8> = (0..6u8).filter(|&at| depends_on(table, at as usize)).collect();
        let found = self.split_off(table, &used).or_else(|| self.join(table, &used));
        let found = found.unwrap_or_else(|| self.branch(table, &used));
        self.known.insert(table, found);
        found
    }

    /// Takes off one input that is joined with a function of the others by a single gate.
    fn split_off(&mut self, table: u64, used: &[u8]) -> Option<(Shape, u32)> {
        used.iter().find_map(|&input| {
            let [low, high] = [false, true].map(|value| fix(table, input as usize, value));
            // The function is 0 if all inputs are, so `low` is never all ones.
            if low == 0 {
                Some((Shape::And { input, inverted: false, rest: high }, 1 + self.cost(high)))
            } else if high == 0 {
                Some((Shape::And { input, inverted: true, rest: low }, 1 + self.cost(low)))
            } else if high == u64::MAX {
                let shape = Shape::Or { input, inverted: false, also: high, always: low };
                Some((shape, 1 + self.cost(low)))
            } else if high == !low {
                Some((Shape::Xor { input, rest: low }, 3 + self.cost(low)))
            } else {
                None
            }
        })
    }

    /// Joins two inputs that only matter together.
    fn join(&mut self, table: u64, used: &[u8]) -> Option<(Shape, u32)> {
        for (at, &b) in used.iter().enumerate() {
            for &a in &used[..at] {
                let part = |values: u8| {
                    let first = fix(table, a as usize, values & 1 == 1);
                    fix(first, b as usize, values & 2 == 2)
                };
                let parts = [0, 1, 2, 3].map(part);
                let rest = |one: u64, zero: u64| {
                    let input = INPUTS[a as usize];
                    one & input | zero & !input
                };
                if parts[0] == parts[3] && parts[1] == parts[2] {
                    let rest = rest(parts[1], parts[0]);
                    return Some((Shape::JoinXor { inputs: [a, b], rest }, 3 + self.cost(rest)));
                }
                // One combination differs from the three others.
                for one in 0..4 {
                    let others = parts[(one + 1) % 4];
                    if (0..4).all(|at| at == one || parts[at] == others) {
                        let rest = rest(parts[one], others);
                        let inverted = [one & 1 == 0, one & 2 == 0];
                        let shape = Shape::JoinAnd { inputs: [a, b], inverted, rest };
                        return Some((shape, 1 + self.cost(rest)));
                    }
                }
            }
        }
        None
    }

    /// Chooses the input whose value best divides the function.
    fn branch(&mut self, table: u64, used: &[u8]) -> (Shape, u32) {
        let mut best = (Shape::Plain, u32::MAX);
        for &input in used {
            let [low, high] = [false, true].map(|value| fix(table, input as usize, value));
            let (low_cost, high_cost) = (self.cost(low), self.cost(high));
            let mut options = [(Shape::Mux { input, high, low }, 3 + low_cost + high_cost); 2];
            if low & !high == 0 {
                let shape = Shape::Or { input, inverted: false, also: high, always: low };
                options[0] = (shape, 2 + low_cost + high_cost);
            } else if high & !low == 0 {
                let shape = Shape::Or { input, inverted: true, also: low, always: high };
                options[0] = (shape, 2 + low_cost + high_cost);
            }
            let change = low ^ high;
            let shape = Shape::Toggle { input, base: low, change };
            options[1] = (shape, 4 + low_cost + self.cost(change));
            for option in options {
                if option.1 < best.1 {
                    best = option;
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The gates and the function that a structure has.
    fn check(shapes: &mut Shapes, table: u64) -> usize {
        let mut aig = Aig::default();
        let inputs = [(); 6].map(|()| aig.add_input());
        let lit = shapes.build(&mut aig, table, inputs);
        assert_eq!(Aig::value(&aig.simulate(&INPUTS), lit), table, "{table:#x}");
        let count = aig.and_count();
        assert!(count as u32 <= shapes.cost(table), "{table:#x}");
        count
    }

    #[test]
    fn all_functions_of_four_inputs() {
        let mut shapes = Shapes::default();
        for table in 0..=u16::MAX {
            check(&mut shapes, u64::from(table) * 0x0001_0001_0001_0001);
        }
    }

    #[test]
    fn known_functions_are_small() {
        let [a, b, c, d, e, f] = INPUTS;
        let mut shapes = Shapes::default();
        assert_eq!(check(&mut shapes, a & b | !a & c), 3);
        assert_eq!(check(&mut shapes, a & b | a & c | b & c), 4);
        assert_eq!(check(&mut shapes, a ^ b ^ c ^ d ^ e ^ f), 15);
        assert_eq!(check(&mut shapes, (a | b) & (c | d) & (e | f)), 5);
    }

    proptest! {
        #[test]
        fn functions_of_six_inputs(table in any::<u64>()) {
            check(&mut Shapes::default(), table);
        }
    }
}
