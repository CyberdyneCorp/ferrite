//! Signatures against a plain simulation, and for any number of threads.

#![allow(clippy::unwrap_used, reason = "a failure is the result of the test")]

use ferrite_aig::{Aig, Lit};
use ferrite_sim::{BATCH_WORDS, CpuSimulator, LevelGraph, Simulator, factors, pattern};
use proptest::prelude::*;

/// A graph from random numbers: each picks two literals among those that exist.
fn graph(inputs: usize, gates: &[(u32, u32)]) -> Aig {
    let mut aig = Aig::default();
    let mut lits: Vec<Lit> = (0..inputs).map(|_| aig.add_input()).collect();
    for &(a, b) in gates {
        let pick = |from: u32| lits[from as usize / 2 % lits.len()].flip(from % 2 == 1);
        let gate = aig.and(pick(a), pick(b));
        lits.push(gate);
    }
    aig
}

/// The sum of each node, computed 64 patterns at a time by the graph itself.
fn expected(aig: &Aig, batches: u32) -> Vec<(u64, bool)> {
    let mut sums = vec![([0u32; 2], false); aig.len()];
    for pair in 0..batches * BATCH_WORDS / 2 {
        let words: Vec<u64> = (0..aig.inputs().len() as u32)
            .map(|input| {
                let [low, high] = [0, 1].map(|at| u64::from(pattern(input, pair * 2 + at)));
                high << 32 | low
            })
            .collect();
        for (value, (sum, inverted)) in aig.simulate(&words).into_iter().zip(&mut sums) {
            if pair == 0 {
                *inverted = value & 1 == 1;
            }
            let value = if *inverted { !value } else { value };
            for (at, word) in [value as u32, (value >> 32) as u32].into_iter().enumerate() {
                let factors = factors(pair * 2 + at as u32);
                for (sum, factor) in sum.iter_mut().zip(factors) {
                    *sum = sum.wrapping_add(word.wrapping_mul(factor));
                }
            }
        }
    }
    sums.into_iter()
        .map(|([low, high], flip)| (u64::from(high) << 32 | u64::from(low), flip))
        .collect()
}

proptest! {
    #[test]
    fn match_plain_simulation(
        inputs in 1..8usize,
        gates in prop::collection::vec(any::<(u32, u32)>(), 0..80),
        batches in 1..4u32,
    ) {
        let aig = graph(inputs, &gates);
        let found = CpuSimulator::default().signatures(&LevelGraph::new(&aig), batches).unwrap();
        let found: Vec<_> = found.iter().map(|one| (one.sum, one.inverted)).collect();
        prop_assert_eq!(found, expected(&aig, batches));
    }

    #[cfg(feature = "threads")]
    #[test]
    fn do_not_depend_on_threads(
        gates in prop::collection::vec(any::<(u32, u32)>(), 0..200),
        threads in 2..20usize,
    ) {
        let graph = LevelGraph::new(&graph(5, &gates));
        let one = CpuSimulator::default().signatures(&graph, 3).unwrap();
        prop_assert_eq!(one, CpuSimulator::with_threads(threads).signatures(&graph, 3).unwrap());
    }
}

/// Regression: so many batches became none, as their number did not fit into 32 bits.
#[test]
fn many_batches_do_not_overflow() {
    let signature = |batches| {
        let graph = LevelGraph::new(&graph(1, &[]));
        CpuSimulator::default().signatures(&graph, batches).unwrap()
    };
    assert_eq!(signature(1 << 30), signature(ferrite_sim::MAX_BATCHES));
    assert_eq!(signature(0), signature(1));
}

#[test]
fn equal_and_inverse_functions_share_a_sum() {
    let mut aig = Aig::default();
    let (a, b) = (aig.add_input(), aig.add_input());
    let first = aig.xor(a, b);
    let (left, right) = (aig.or(a, b), aig.and(a, b));
    let second = aig.and(left, !right);
    let either = [aig.and(a, !b), aig.and(!a, b)];
    let third = aig.or(either[0], either[1]);
    let signatures = CpuSimulator::default().signatures(&LevelGraph::new(&aig), 1).unwrap();
    let of = |lit: Lit| {
        let signature = signatures[lit.node() as usize];
        (signature.sum, signature.inverted != lit.inverted())
    };
    assert_eq!(of(first), of(second));
    assert_eq!(of(first), of(third));
    assert_ne!(of(first).0, of(left).0);
    assert_eq!(signatures[0].sum, 0, "the constant");
}
