//! Sweeping must keep every function, whatever the signatures say.

#![allow(clippy::unwrap_used, reason = "a failure is the result of the test")]

use ferrite_aig::{Aig, Lit, Network, NetworkPort};
use ferrite_ir::Direction;
use ferrite_sat::{Limits, Swept, sweep};
use ferrite_sim::{CpuSimulator, LevelGraph, Signature, Simulator};
use proptest::prelude::*;

const INPUTS: usize = 6;

/// A network from random numbers, in which every gate is an output.
fn network(gates: &[(u32, u32, bool)]) -> Network {
    let mut aig = Aig::default();
    let mut lits: Vec<Lit> = (0..INPUTS).map(|_| aig.add_input()).collect();
    for &(a, b, exclusive) in gates {
        let pick = |from: u32| lits[from as usize / 2 % lits.len()].flip(from % 2 == 1);
        let (a, b) = (pick(a), pick(b));
        lits.push(if exclusive { aig.xor(a, b) } else { aig.and(a, b) });
    }
    let port = |name: &str, direction, bits: &[Lit]| NetworkPort {
        name: name.into(),
        direction,
        offset: 0,
        ascending: false,
        bits: bits.to_vec(),
    };
    let ports = vec![
        port("a", Direction::Input, &lits[..INPUTS]),
        port("y", Direction::Output, &lits[INPUTS..]),
    ];
    Network { name: "t".into(), aig, ports, flops: Vec::new(), blocks: Vec::new() }
}

/// All outputs for all 64 combinations of the inputs.
fn table(network: &Network) -> Vec<u64> {
    let words: Vec<u64> = (0..INPUTS)
        .map(|input| (0..64u64).fold(0, |word, at| word | (at >> input & 1) << at))
        .collect();
    let values = network.aig.simulate(&words);
    network.ports[1].bits.iter().map(|&bit| Aig::value(&values, bit)).collect()
}

fn swept(network: &Network) -> Swept {
    let graph = LevelGraph::new(&network.aig);
    let signatures = CpuSimulator::default().signatures(&graph, 1).unwrap();
    sweep(network, &signatures, Limits::default())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    #[test]
    fn keeps_all_functions(gates in prop::collection::vec(any::<(u32, u32, bool)>(), 1..60)) {
        let network = network(&gates);
        prop_assert_eq!(table(&swept(&network).network), table(&network));
    }

    /// Signatures that are wrong may only cost time. Few different ones make most nodes candidates.
    #[test]
    fn keeps_all_functions_with_false_candidates(
        gates in prop::collection::vec(any::<(u32, u32, bool)>(), 1..60),
        signatures in prop::collection::vec((0..3u64, any::<bool>()), 400),
        tiny in any::<bool>(),
    ) {
        // Small limits reach what only large designs reach otherwise.
        let limits = if tiny {
            Limits { conflicts: 2, few_conflicts: 1, patience: 1, cone: 20, examples: 2, splits: 3, solver: 5 }
        } else {
            Limits::default()
        };
        let network = network(&gates);
        let signatures: Vec<Signature> = signatures.into_iter()
            .map(|(sum, inverted)| Signature { sum, inverted })
            .cycle()
            .take(network.aig.len())
            .collect();
        prop_assert_eq!(table(&sweep(&network, &signatures, limits).network), table(&network));
    }
}

#[test]
fn merges_equal_inverse_and_constant_nodes() {
    let mut network = network(&[]);
    let inputs = network.ports[0].bits.clone();
    let (a, b, c) = (inputs[0], inputs[1], inputs[2]);
    let aig = &mut network.aig;
    let plain = aig.xor(a, b);
    let (either, both) = (aig.or(a, b), aig.and(a, b));
    let same = aig.and(either, !both);
    let parts = [aig.and(a, !b), aig.and(!a, b)];
    let inverse = !aig.or(parts[0], parts[1]);
    let guarded = aig.and(same, c);
    let never = aig.and(guarded, inverse);
    network.ports[1].bits = vec![plain, same, inverse, never, !never];
    let result = swept(&network);
    let bits = &result.network.ports[1].bits;
    assert_eq!(bits[0], bits[1]);
    assert_eq!(bits[2], !bits[0]);
    assert_eq!(bits[3..], [Lit::FALSE, Lit::TRUE]);
    assert!(result.merged > 0);
}

/// Regression: a deep node that came first kept later nodes from merging with each other.
#[test]
fn shallow_nodes_merge_although_a_deep_one_comes_first() {
    let mut network = network(&[]);
    let inputs = network.ports[0].bits.clone();
    let aig = &mut network.aig;
    let [a, b, c, d] = [0, 1, 2, 3].map(|at| inputs[at]);
    let pairs = [aig.xor(a, b), aig.xor(c, d), aig.xor(a, c), aig.xor(b, d)];
    let chain = aig.xor(pairs[0], c);
    let deep = aig.xor(chain, d);
    let shallow = [aig.xor(pairs[0], pairs[1]), aig.xor(pairs[2], pairs[3])];
    assert!(aig.lit_level(deep) > aig.lit_level(shallow[0]));
    network.ports[1].bits = vec![deep, shallow[0], shallow[1]];
    let bits = swept(&network).network.ports[1].bits.clone();
    assert_eq!(bits[1], bits[2]);
}

/// Regression: questions that were too large to ask counted as failed proofs, which then lowered the
/// limit for all others.
#[test]
fn large_cones_do_not_weaken_other_proofs() {
    let mut aig = Aig::default();
    let bits: Vec<Lit> = (0..8).map(|_| aig.add_input()).collect();
    let mut outputs = Vec::new();
    // Two long chains each, which are equal but too large for the limit below.
    for round in 0..20u32 {
        for order in [[1, 2, 3], [3, 1, 2]] {
            let mut chain = bits[0];
            for step in 0..30 {
                chain = aig.xor(chain, bits[order[step % 3]]);
                let gate = bits[4 + step % 4].flip(round >> (step % 5) & 1 == 1);
                chain = aig.and(chain, gate);
            }
            outputs.push(chain);
        }
    }
    let large = outputs.len();
    for shift in 0..4 {
        let fold = |aig: &mut Aig, order: &[usize]| {
            order.iter().fold(Lit::FALSE, |sum, &at| aig.xor(sum, bits[(at + shift) % 8]))
        };
        let pair = [fold(&mut aig, &[0, 1, 2, 3, 4, 5]), fold(&mut aig, &[5, 3, 1, 4, 2, 0])];
        outputs.extend(pair);
    }
    let port = |name: &str, direction, bits: &[Lit]| NetworkPort {
        name: name.into(),
        direction,
        offset: 0,
        ascending: false,
        bits: bits.to_vec(),
    };
    let ports = vec![port("a", Direction::Input, &bits), port("y", Direction::Output, &outputs)];
    let network = Network { name: "t".into(), aig, ports, flops: Vec::new(), blocks: Vec::new() };
    // Equal signatures for all outputs of a pair, and different ones for the rest.
    let mut signatures: Vec<Signature> =
        (0..network.aig.len() as u64).map(|sum| Signature { sum, inverted: false }).collect();
    for (pair, lits) in outputs.chunks(2).enumerate() {
        for lit in lits {
            let sum = u64::MAX - pair as u64;
            signatures[lit.node() as usize] = Signature { sum, inverted: lit.inverted() };
        }
    }
    let limits = Limits { cone: 60, few_conflicts: 0, ..Limits::default() };
    let result = sweep(&network, &signatures, limits);
    assert!(result.undecided > limits.patience, "{}", result.undecided);
    for pair in result.network.ports[1].bits[large..].chunks(2) {
        assert_eq!(pair[0], pair[1]);
    }
}

/// Regression: every few counterexamples simulated the whole graph, without a bound. Once there was
/// one, each node still took a proof that could not succeed. Here each of many nodes is 1 for one
/// pattern only, and a candidate for the constant 0.
#[test]
fn rare_signals_do_not_take_unbounded_work() {
    let mut aig = Aig::default();
    let bits: Vec<Lit> = (0..12).map(|_| aig.add_input()).collect();
    let outputs: Vec<Lit> = (0..4096u32)
        .map(|number| {
            (0..12).fold(Lit::TRUE, |all, at| {
                let bit = bits[at].flip(number >> at & 1 == 0);
                aig.and(all, bit)
            })
        })
        .collect();
    let signatures = vec![Signature::default(); aig.len()];
    let network =
        Network { name: "t".into(), aig, ports: Vec::new(), flops: Vec::new(), blocks: Vec::new() };
    let result = sweep(&network, &signatures, Limits { splits: 2, ..Limits::default() });
    assert!(result.different < outputs.len() / 8, "{}", result.different);
    assert_eq!(result.merged, 0);
    let tried = sweep(&network, &signatures, Limits { splits: 1000, ..Limits::default() });
    assert!(tried.different > result.different, "splits make no difference");
}
