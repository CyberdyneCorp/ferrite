//! Checks the logic of every word operation against arithmetic on numbers.

#![allow(clippy::unwrap_used, reason = "a failure is the result of the test")]

use ferrite_aig::{Aig, Lit, LowerError, Network, Reads, Style, balance, lower};
use ferrite_ir::{Direction, Driver, Graph, Module, Op, Port, Value, Wire, WireId};
use proptest::prelude::*;

fn port(name: &str, direction: Direction, width: u32, value: Option<Value>) -> Port {
    Port { name: name.into(), direction, width, offset: 0, ascending: false, value }
}

/// A module with inputs of the given widths and one output.
fn module(widths: &[u32], build: impl FnOnce(&mut Graph, &[Value]) -> Value) -> Module {
    let mut module = Module::default();
    let mut inputs = Vec::new();
    for (index, &width) in widths.iter().enumerate() {
        module.ports.push(port(&format!("i{index}"), Direction::Input, width, None));
        inputs.push(module.graph.input(index as u32, width));
    }
    let out = build(&mut module.graph, &inputs);
    let width = module.graph.width(out);
    module.ports.push(port("o", Direction::Output, width, Some(out)));
    module
}

fn run(network: &Network, inputs: &[u64]) -> u64 {
    let mut words = Vec::new();
    for (port, &input) in network.ports.iter().zip(inputs) {
        words.extend((0..port.bits.len()).map(|bit| input >> bit & 1));
    }
    let values = network.aig.evaluate(&words);
    let out = &network.ports[inputs.len()].bits;
    out.iter().enumerate().map(|(at, &bit)| (Aig::value(&values, bit) & 1) << at).sum()
}

fn check(
    widths: &[u32],
    inputs: &[u64],
    want: u64,
    build: impl FnOnce(&mut Graph, &[Value]) -> Value,
) {
    let module = module(widths, build);
    let decoded = (1..6).map(|index_bits| Reads::Decoded { index_bits });
    for (at, reads) in decoded.chain([Reads::Tree]).enumerate() {
        let style = Style { reads, compare_group: 2 + at, shortest_chain: None };
        let network = lower(&module, style).unwrap();
        assert_eq!(run(&network, inputs), want, "lowered with {style:?}");
        let balanced = balance(&network);
        assert_eq!(run(&balanced, inputs), want, "balanced with {style:?}");
        assert!(balanced.depth() <= network.depth());
        let chained = lower(&module, Style { shortest_chain: Some(1 + at), ..style }).unwrap();
        assert_eq!(run(&chained, inputs), want, "lowered with carry chains");
        assert_eq!(run(&balance(&chained), inputs), want, "balanced with carry chains");
        // Other operations do not depend on this.
        if !module
            .graph
            .nodes()
            .iter()
            .any(|node| matches!(node.op, Op::Select { .. } | Op::Less(..)))
        {
            break;
        }
    }
}

const STYLE: Style = Style { reads: Reads::Tree, compare_group: 2, shortest_chain: None };

fn mask(width: u32) -> u64 {
    (1 << width) - 1
}

fn signed(value: u64, width: u32) -> i64 {
    (value << (64 - width)) as i64 >> (64 - width)
}

proptest! {
    #[test]
    fn arithmetic(width in 1u32..24, a: u64, b: u64) {
        let (m, widths) = (mask(width), [width, width]);
        let (a, b) = (a & m, (b & m) >> (b >> 60));
        let inputs = [a, b];
        check(&widths, &inputs, (a + b) & m, |g, i| g.add(i[0], i[1]));
        check(&widths, &inputs, a.wrapping_sub(b) & m, |g, i| g.sub(i[0], i[1]));
        check(&widths, &inputs, (a * b) & m, |g, i| g.mul(i[0], i[1]));
        check(&widths, &inputs, u64::from(a < b), |g, i| g.less(i[0], i[1]));
        check(&widths, &inputs, u64::from(a == b), |g, i| g.equal(i[0], i[1]));
        let less = u64::from(signed(a, width) < signed(b, width));
        check(&widths, &inputs, less, |g, i| g.less_signed(i[0], i[1]));
        #[allow(clippy::manual_checked_ops, reason = "both results need the check")]
        if b != 0 {
            check(&widths, &inputs, a / b, |g, i| g.divide(i[0], i[1]));
            check(&widths, &inputs, a % b, |g, i| g.remainder(i[0], i[1]));
        }
    }

    #[test]
    fn products_of_extended_words(
        wide_a in 1u32..14, wide_b in 1u32..14, a: u64, b: u64, sign_a: bool, sign_b: bool,
    ) {
        let (a, b) = (a & mask(wide_a), b & mask(wide_b));
        let number = |value, width, sign| if sign { signed(value, width) } else { value as i64 };
        let want = number(a, wide_a, sign_a) * number(b, wide_b, sign_b);
        check(&[wide_a, wide_b], &[a, b], want as u64 & mask(28), |g, i| {
            let (a, b) = (g.extend(i[0], 28, sign_a), g.extend(i[1], 28, sign_b));
            g.mul(a, b)
        });
    }

    #[test]
    fn shifts(width in 1u32..40, wide_by in 1u32..9, a: u64, by: u64) {
        let (a, by, widths) = (a & mask(width), by & mask(wide_by), [width, wide_by]);
        let inputs = [a, by];
        let amount = by.min(63) as u32;
        check(&widths, &inputs, (a << amount) & mask(width), |g, i| g.shift_left(i[0], i[1]));
        check(&widths, &inputs, a >> amount, |g, i| g.shift_right(i[0], i[1], false));
        let want = (signed(a, width) >> amount) as u64 & mask(width);
        check(&widths, &inputs, want, |g, i| g.shift_right(i[0], i[1], true));
    }

    #[test]
    fn choices(select in 0u64..8, a: u64, b: u64, c: u64, or: u64) {
        let [a, b, c, or] = [a, b, c, or].map(|word| word & 0xff);
        let want = match select { 1 => a, 2 => b, 4 => c, _ => or };
        prop_assume!(select.count_ones() < 2);
        check(&[3, 8, 8, 8, 8], &[select, a, b, c, or], want, |g, i| {
            let arms = [0, 1, 2].map(|at| (g.slice(i[0], at, 1), i[1 + at as usize]));
            g.one_hot_mux(i[4], &arms)
        });
        check(&[3, 8, 8], &[select, a, b], if select == 1 { a } else { b }, |g, i| {
            let one = g.number(3, 1);
            let hit = g.equal(i[0], one);
            g.mux(hit, i[1], i[2])
        });
        check(&[8], &[a], u64::from(a != 0), |g, i| g.reduce_or(i[0]));
        check(&[8], &[a], u64::from(a == 0xff), |g, i| g.reduce_and(i[0]));
        check(&[8], &[a], u64::from(a.count_ones() % 2 == 1), |g, i| g.reduce_xor(i[0]));
    }

    /// Comparisons share the differences of their operands with other logic.
    #[test]
    fn comparisons_of_the_same_words(width in 2u32..24, a: u64, b: u64, near: bool) {
        let a = a & mask(width);
        let b = if near { a ^ 1 << (b % u64::from(width)) } else { b & mask(width) };
        let less = signed(a, width) < signed(b, width);
        let want = u64::from(a < b) | u64::from(less) << 1 | u64::from(a == b) << 2;
        check(&[width, width], &[a, b], want, |g, i| {
            let parts = [g.less(i[0], i[1]), g.less_signed(i[0], i[1]), g.equal(i[0], i[1])];
            g.concat(&parts)
        });
    }

    #[test]
    fn sums_of_several_terms(width in 1u32..20, a: u64, b: u64, c: u64, carry: bool) {
        let m = mask(width);
        let (a, b, c, t) = (a & m, b & m, c & m, u64::from(carry));
        let widths = [width, width, width, 1];
        let inputs = [a, b, c, t];
        let extend = |g: &mut Graph, bit: Value| {
            let zero = g.number(width - 1, 0);
            g.concat(&[bit, zero])
        };
        let want = a.wrapping_add(b).wrapping_add(t) & m;
        check(&widths, &inputs, want, |g, i| {
            let (sum, carry) = (g.add(i[0], i[1]), extend(g, i[3]));
            g.add(sum, carry)
        });
        // Signs that cancel out, and a product that is subtracted.
        let want = a.wrapping_sub(b.wrapping_sub(a.wrapping_mul(c))).wrapping_sub(c) & m;
        check(&widths, &inputs, want, |g, i| {
            let product = g.mul(i[0], i[2]);
            let inner = g.sub(i[1], product);
            let sum = g.sub(i[0], inner);
            g.sub(sum, i[2])
        });
        let want = b.wrapping_sub(a.wrapping_mul(c)) & m;
        check(&widths, &inputs, want, |g, i| {
            let product = g.mul(i[0], i[2]);
            g.sub(i[1], product)
        });
        // A sum with two uses stays a word of its own.
        let sum = a.wrapping_add(b);
        check(&widths, &inputs, sum.wrapping_add(c).wrapping_mul(sum) & m, |g, i| {
            let sum = g.add(i[0], i[1]);
            let more = g.add(sum, i[2]);
            g.mul(more, sum)
        });
    }

    /// Each step has a condition, the value of it that counts, and a word. Some words are shared, some
    /// conditions are late, and one step in the middle may be used elsewhere too.
    #[test]
    fn chains_of_choices(
        steps in prop::collection::vec((0u32..8, any::<bool>(), 0usize..4, any::<bool>()), 1..14),
        conditions in 0u64..256, words: [u64; 4], tap in 0usize..14,
    ) {
        let width = 7;
        let words = words.map(|word| word & mask(width));
        let late = |at: u32| conditions >> at & 1 & (conditions >> ((at + 1) % 8) | conditions >> 7);
        let (mut want, mut tapped) = (words[0], 0);
        for (number, &(at, wanted, word, slow)) in steps.iter().enumerate() {
            let condition = if slow { late(at) } else { conditions >> at & 1 };
            if condition == u64::from(wanted) {
                want = words[word];
            }
            if number == tap {
                tapped = want;
            }
        }
        let inputs = [conditions, words[0], words[1], words[2], words[3]];
        check(&[8, width, width, width, width], &inputs, want | tapped << width, |g, i| {
            let (mut value, mut tapped) = (i[1], g.number(width, 0));
            for (number, &(at, wanted, word, slow)) in steps.iter().enumerate() {
                let mut condition = g.slice(i[0], at, 1);
                if slow {
                    let (next, last) = (g.slice(i[0], (at + 1) % 8, 1), g.slice(i[0], 7, 1));
                    let either = g.or(next, last);
                    condition = g.and(condition, either);
                }
                value = if wanted {
                    g.mux(condition, i[1 + word], value)
                } else {
                    g.mux(condition, value, i[1 + word])
                };
                if number == tap {
                    tapped = value;
                }
            }
            g.concat(&[value, tapped])
        });
    }

    #[test]
    fn choices_between_sums(width in 1u32..20, a: u64, b: u64, c: u64, select: bool) {
        let m = mask(width);
        let (a, b, c) = (a & m, b & m, c & m);
        let widths = [width, width, width, 1];
        let inputs = [a, b, c, u64::from(select)];
        // Each with the sums to choose from: both signs, one sign, and a term on both sides.
        let want = if select { a.wrapping_sub(b) } else { a.wrapping_add(b) } & m;
        check(&widths, &inputs, want, |g, i| {
            let (sub, add) = (g.sub(i[0], i[1]), g.add(i[0], i[1]));
            g.mux(i[3], sub, add)
        });
        let want = if select { c.wrapping_sub(a) } else { b.wrapping_sub(a) } & m;
        check(&widths, &inputs, want, |g, i| {
            let (high, low) = (g.sub(i[2], i[0]), g.sub(i[1], i[0]));
            g.mux(i[3], high, low)
        });
        let product = a.wrapping_mul(b);
        let want = if select { c.wrapping_add(product) } else { c.wrapping_sub(a) } & m;
        check(&widths, &inputs, want, |g, i| {
            let product = g.mul(i[0], i[1]);
            let (high, low) = (g.add(i[2], product), g.sub(i[2], i[0]));
            g.mux(i[3], high, low)
        });
        let want = if select { a.wrapping_add(b) } else { a.wrapping_sub(b).wrapping_sub(c) } & m;
        check(&widths, &inputs, want, |g, i| {
            let (high, low) = (g.add(i[0], i[1]), g.sub(i[0], i[1]));
            let low = g.sub(low, i[2]);
            g.mux(i[3], high, low)
        });
    }

    #[test]
    fn variable_positions(
        word: u64, data: u64, index in -16i64..16, stride in 1u32..5, width in 1u32..9,
        lo in 0u32..3,
    ) {
        let (word, data) = (word & mask(20), data & mask(width));
        let at = index * i64::from(stride);
        if index >= 0 && at + i64::from(width) <= 20 {
            let want = word >> at & mask(width);
            check(&[20, 5], &[word, index as u64], want, |g, i| {
                g.select(i[0], i[1], stride, width)
            });
        }
        let mut want = word;
        for bit in 0..i64::from(width) {
            let to = at + i64::from(lo) + bit;
            if (0..20).contains(&to) {
                want = want & !(1 << to) | (data >> bit & 1) << to;
            }
        }
        let inputs = [word, index as u64 & mask(5), data];
        check(&[20, 5, width], &inputs, want, |g, i| g.insert(i[0], i[1], stride, lo, i[2]));
    }
}

/// A module with one wire of `width` bits that is driven by what `build` makes of it.
fn through_wire(width: u32, build: impl FnOnce(&mut Graph, &[Value], Value) -> Value) -> Module {
    let mut driver = None;
    let mut module = module(&[1], |graph, inputs| {
        let wire = graph.wire(WireId(0), width);
        driver = Some(build(graph, inputs, wire));
        wire
    });
    let drivers = vec![Driver { lo: 0, value: driver.unwrap() }];
    module.wires.push(Wire { name: "w".into(), width, drivers });
    module
}

#[test]
fn a_word_may_depend_on_its_lower_bits() {
    let module = through_wire(8, |graph, inputs, wire| {
        let low = graph.slice(wire, 0, 7);
        let shifted = graph.concat(&[inputs[0], low]);
        graph.not(shifted)
    });
    assert_eq!(run(&lower(&module, STYLE).unwrap(), &[0]), 0x55);
}

#[test]
fn reports_loops() {
    let module = through_wire(1, |graph, inputs, wire| graph.and(inputs[0], wire));
    let error = lower(&module, STYLE).unwrap_err();
    assert_eq!(error, LowerError::Loop { names: vec!["`w`".into()] });
}

#[test]
fn undriven_outputs_are_zero() {
    let mut module = module(&[1], |graph, _| graph.wire(WireId(0), 1));
    module.wires.push(Wire { name: "w".into(), width: 1, drivers: Vec::new() });
    assert_eq!(lower(&module, STYLE).unwrap().ports[1].bits, [Lit::FALSE]);
}
