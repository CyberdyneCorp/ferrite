//! Writes functions of up to eight inputs as sums of products, and takes out common factors.

use ferrite_aig::{Aig, Lit};

/// Inputs of the largest functions.
pub(crate) const MAX_INPUTS: usize = 8;
const WORDS: usize = 1 << (MAX_INPUTS - 6);
/// Where each of the first six inputs is 1, in one word.
const SMALL: [u64; 6] = [
    0xaaaa_aaaa_aaaa_aaaa,
    0xcccc_cccc_cccc_cccc,
    0xf0f0_f0f0_f0f0_f0f0,
    0xff00_ff00_ff00_ff00,
    0xffff_0000_ffff_0000,
    0xffff_ffff_0000_0000,
];

/// The value of a function for each combination of its inputs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Table([u64; WORDS]);

impl Table {
    /// The function that equals one input.
    pub(crate) fn input(number: usize) -> Self {
        Self(std::array::from_fn(|word| match SMALL.get(number) {
            Some(&pattern) => pattern,
            None if word >> (number - 6) & 1 == 1 => u64::MAX,
            None => 0,
        }))
    }

    pub(crate) fn not(self) -> Self {
        Self(self.0.map(|word| !word))
    }

    pub(crate) fn and(self, other: Self) -> Self {
        Self(std::array::from_fn(|at| self.0[at] & other.0[at]))
    }

    fn or(self, other: Self) -> Self {
        Self(std::array::from_fn(|at| self.0[at] | other.0[at]))
    }

    /// The function with one input above the sixth fixed.
    fn fix(self, input: usize, value: bool) -> Self {
        let bit = 1 << (input - 6);
        Self(std::array::from_fn(|at| self.0[if value { at | bit } else { at & !bit }]))
    }
}

/// The function in one word with one of its six inputs fixed.
fn fix_small(table: u64, input: usize, value: bool) -> u64 {
    let (mask, shift) = (SMALL[input], 1 << input);
    if value {
        (table & mask) | (table & mask) >> shift
    } else {
        (table & !mask) | (table & !mask) << shift
    }
}

/// A product of inputs. Bit `2 * i` stands for input `i`, and the next one for its inverse.
type Product = u32;

/// Collects products, up to a limit.
struct Sum {
    products: Vec<Product>,
    limit: usize,
}

impl Sum {
    fn add_one(&mut self) -> Option<()> {
        self.products.push(0);
        (self.products.len() <= self.limit).then_some(())
    }

    /// Runs `add`, and multiplies what it adds by a literal.
    fn times<T>(
        &mut self,
        literal: Product,
        add: impl FnOnce(&mut Self) -> Option<T>,
    ) -> Option<T> {
        let start = self.products.len();
        let sum = add(self)?;
        self.products[start..].iter_mut().for_each(|product| *product |= literal);
        Some(sum)
    }

    /// Adds products whose sum is between two functions, and in which none can be left out. Returns
    /// the sum. This is the algorithm of Minato and Morreale. Returns nothing at the limit.
    fn add(&mut self, must: Table, may: Table, inputs: usize) -> Option<Table> {
        let Some(input) = inputs.checked_sub(1).filter(|&input| input >= 6) else {
            // Without the inputs above, all words are equal.
            return Some(Table([self.add_small(must.0[0], may.0[0], inputs)?; WORDS]));
        };
        let [must0, must1] = [false, true].map(|value| must.fix(input, value));
        let [may0, may1] = [false, true].map(|value| may.fix(input, value));
        if must0 == must1 && may0 == may1 {
            return self.add(must, may, input);
        }
        let low =
            self.times(literal(input, false), |sum| sum.add(must0.and(may1.not()), may0, input))?;
        let high =
            self.times(literal(input, true), |sum| sum.add(must1.and(may0.not()), may1, input))?;
        let rest = must0.and(low.not()).or(must1.and(high.not()));
        let both = self.add(rest, may0.and(may1), input)?;
        let select = Table::input(input);
        Some(low.and(select.not()).or(high.and(select)).or(both))
    }

    /// The same for functions of up to six inputs.
    fn add_small(&mut self, must: u64, may: u64, inputs: usize) -> Option<u64> {
        if must == 0 {
            return Some(0);
        }
        if may == u64::MAX {
            self.add_one()?;
            return Some(may);
        }
        let input = inputs.checked_sub(1)?;
        let [must0, must1] = [false, true].map(|value| fix_small(must, input, value));
        let [may0, may1] = [false, true].map(|value| fix_small(may, input, value));
        if must0 == must1 && may0 == may1 {
            return self.add_small(must, may, input);
        }
        let low =
            self.times(literal(input, false), |sum| sum.add_small(must0 & !may1, may0, input))?;
        let high =
            self.times(literal(input, true), |sum| sum.add_small(must1 & !may0, may1, input))?;
        let both = self.add_small(must0 & !low | must1 & !high, may0 & may1, input)?;
        Some(low & !SMALL[input] | high & SMALL[input] | both)
    }
}

fn literal(input: usize, value: bool) -> Product {
    if value { 1 << (2 * input) } else { 2 << (2 * input) }
}

/// The products of a function, if they are not more than `limit`.
fn sum_of(table: Table, inputs: usize, limit: usize) -> Option<Vec<Product>> {
    let mut sum = Sum { products: Vec::new(), limit };
    sum.add(table, table, inputs)?;
    Some(sum.products)
}

/// The products of a function or of its inverse, whichever has fewer, and whether it is the inverse.
pub(crate) fn products(table: Table, inputs: usize, limit: usize) -> Option<(Vec<Product>, bool)> {
    let plain = sum_of(table, inputs, limit);
    let limit = plain.as_ref().map_or(limit, Vec::len);
    let inverse = sum_of(table.not(), inputs, limit);
    let size = |list: &Vec<Product>| (list.len(), list.iter().map(|p| p.count_ones()).sum::<u32>());
    match (plain, inverse) {
        (Some(plain), Some(inverse)) if size(&plain) <= size(&inverse) => Some((plain, false)),
        (_, Some(inverse)) => Some((inverse, true)),
        (plain, None) => plain.map(|plain| (plain, false)),
    }
}

/// Builds a sum of products with its common factors taken out.
pub(crate) fn build(aig: &mut Aig, sum: &[Product], inputs: &[Lit]) -> Lit {
    let common = common_factor(sum);
    if sum.is_empty() {
        return Lit::FALSE;
    }
    if common != 0 {
        let rest: Vec<Product> = sum.iter().map(|product| product & !common).collect();
        let rest = build(aig, &rest, inputs);
        let common = build_product(aig, common, inputs);
        return aig.and(common, rest);
    }
    if sum.contains(&0) {
        return Lit::TRUE;
    }
    let Some(divisor) = simple_divisor(sum) else {
        let products: Vec<Lit> =
            sum.iter().map(|&product| build_product(aig, product, inputs)).collect();
        return aig.reduce(&products, Lit::FALSE, Aig::or);
    };
    let (mut quotient, _) = divide(sum, &divisor);
    let extra = common_factor(&quotient);
    if quotient.len() > 1 {
        quotient.iter_mut().for_each(|product| *product &= !extra);
        let (divisor, rest) = divide(sum, &quotient);
        if common_factor(&divisor) == 0 {
            return build_parts(aig, [&quotient, &divisor, &rest], inputs);
        }
        return build_by_literal(aig, sum, common_factor(&divisor), inputs);
    }
    build_by_literal(aig, sum, extra, inputs)
}

/// Divides by that one of some literals that the most products have.
fn build_by_literal(aig: &mut Aig, sum: &[Product], literals: Product, inputs: &[Lit]) -> Lit {
    let best = literals_of(literals).max_by_key(|&literal| count(sum, literal)).unwrap_or(1);
    let (quotient, rest) = divide(sum, &[best]);
    build_parts(aig, [&[best], &quotient, &rest], inputs)
}

/// `a * b + rest`
fn build_parts(aig: &mut Aig, [a, b, rest]: [&[Product]; 3], inputs: &[Lit]) -> Lit {
    let (a, b) = (build(aig, a, inputs), build(aig, b, inputs));
    let rest = build(aig, rest, inputs);
    let product = aig.and(a, b);
    aig.or(product, rest)
}

fn build_product(aig: &mut Aig, product: Product, inputs: &[Lit]) -> Lit {
    let literals: Vec<Lit> = literals_of(product)
        .map(|literal| {
            let number = literal.trailing_zeros() as usize;
            inputs[number / 2].flip(number % 2 == 1)
        })
        .collect();
    aig.reduce(&literals, Lit::TRUE, Aig::and)
}

fn literals_of(mut product: Product) -> impl Iterator<Item = Product> {
    std::iter::from_fn(move || {
        let lowest = product & product.wrapping_neg();
        product ^= lowest;
        (lowest != 0).then_some(lowest)
    })
}

/// The literals that all products have.
fn common_factor(sum: &[Product]) -> Product {
    sum.iter().copied().reduce(|a, b| a & b).unwrap_or(0)
}

fn count(sum: &[Product], literal: Product) -> usize {
    sum.iter().filter(|&product| product & literal != 0).count()
}

/// A sum that no literal divides, and that divides this one, or nothing if no literal occurs twice.
fn simple_divisor(sum: &[Product]) -> Option<Vec<Product>> {
    let mut divisor = sum.to_vec();
    let mut found = false;
    loop {
        let all = divisor.iter().fold(0, |all, product| all | product);
        let repeated = literals_of(all).map(|literal| (count(&divisor, literal), literal));
        let Some((_, literal)) = repeated.filter(|(count, _)| *count > 1).min() else {
            return found.then_some(divisor);
        };
        divisor.retain(|product| product & literal != 0);
        let common = common_factor(&divisor);
        divisor.iter_mut().for_each(|product| *product &= !common);
        found = true;
    }
}

/// Quotient and rest, if products are only split and never multiplied out.
fn divide(sum: &[Product], divisor: &[Product]) -> (Vec<Product>, Vec<Product>) {
    let by = |part: Product| {
        sum.iter()
            .filter(move |&product| product & part == part)
            .map(move |product| product & !part)
    };
    let Some((&first, others)) = divisor.split_first() else { return (Vec::new(), sum.to_vec()) };
    let quotient: Vec<Product> = by(first)
        .filter(|&product| others.iter().all(|&other| by(other).any(|found| found == product)))
        .collect();
    let covered = |product: Product| {
        quotient.iter().any(|&q| divisor.iter().any(|&part| q | part == product))
    };
    let rest = sum.iter().copied().filter(|&product| !covered(product)).collect();
    (quotient, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(aig: &Aig, lit: Lit, inputs: usize, row: usize) -> bool {
        let words: Vec<u64> = (0..inputs).map(|input| (row >> input & 1) as u64).collect();
        Aig::value(&aig.simulate(&words), lit) & 1 == 1
    }

    /// Functions of random tables, and some with only few products.
    #[test]
    fn factored_functions_are_equal() {
        let mut state = 1u64;
        let mut random = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for round in 0..60 {
            let inputs = 2 + round % 6;
            let mut table = Table([0; WORDS]);
            for _ in 0..=round % 5 {
                let mut product = Table([0; WORDS]).not();
                for input in 0..inputs {
                    match random() % 3 {
                        0 => product = product.and(Table::input(input)),
                        1 => product = product.and(Table::input(input).not()),
                        _ => {}
                    }
                }
                table = table.or(product);
            }
            let Some((sum, inverted)) = products(table, inputs, 100) else {
                unreachable!("there are few products")
            };
            let mut aig = Aig::default();
            let literals: Vec<Lit> = (0..inputs).map(|_| aig.add_input()).collect();
            let lit = build(&mut aig, &sum, &literals).flip(inverted);
            for row in 0..1 << inputs {
                let wanted = table.0[row / 64] >> (row % 64) & 1 == 1;
                assert_eq!(value(&aig, lit, inputs, row), wanted, "round {round}, row {row}");
            }
        }
    }

    #[test]
    fn common_factors_are_built_once() {
        // a*c + a*d + b*c + b*d = (a + b) * (c + d)
        let [a, b, c, d] = [0, 1, 2, 3].map(Table::input);
        let table = a.or(b).and(c.or(d));
        let (sum, inverted) = products(table, 4, 10).unwrap_or_default();
        let mut aig = Aig::default();
        let inputs: Vec<Lit> = (0..4).map(|_| aig.add_input()).collect();
        let _ = build(&mut aig, &sum, &inputs).flip(inverted);
        assert_eq!(aig.and_count(), 3);
    }
}
