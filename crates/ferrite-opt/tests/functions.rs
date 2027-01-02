//! Optimization keeps what a design does.

use ferrite_aig::{Aig, Flop, Lit, Network, NetworkPort, count_live_fanouts};
use ferrite_ir::Direction;
use ferrite_opt::{RewriteLimits, remove_registers, rewrite};
use proptest::prelude::*;

const INPUTS: usize = 5;
const FLOPS: usize = 6;

fn network(aig: Aig, inputs: Vec<Lit>, outputs: Vec<Lit>, flops: Vec<Flop>) -> Network {
    let port = |name: &str, direction, bits| NetworkPort {
        name: name.into(),
        direction,
        offset: 0,
        ascending: false,
        bits,
    };
    let ports = vec![port("i", Direction::Input, inputs), port("o", Direction::Output, outputs)];
    Network { name: "t".into(), aig, ports, flops, blocks: Vec::new() }
}

fn flop(name: &str, output: Lit, data: Lit, initial: Option<bool>) -> Flop {
    Flop {
        name: name.into(),
        output,
        data,
        clock: Lit::FALSE,
        falling: false,
        async_reset: None,
        sync_reset: None,
        enable: None,
        initial,
    }
}

/// A network from random numbers. All registers have a value at power-on.
fn build(gates: &[(u32, u32)], flops: &[(u32, u32, u32, u8)], outputs: &[u32]) -> Network {
    let mut aig = Aig::default();
    let inputs: Vec<Lit> = (0..INPUTS).map(|_| aig.add_input()).collect();
    let states: Vec<Lit> = (0..FLOPS).map(|_| aig.add_input()).collect();
    let mut lits = vec![Lit::FALSE];
    lits.extend(inputs.iter().chain(&states));
    let pick =
        |lits: &[Lit], number: u32| lits[(number / 2) as usize % lits.len()].flip(number % 2 == 1);
    for &(a, b) in gates {
        // Recent gates are likelier, so that the logic gets deep.
        let recent = &lits[lits.len().saturating_sub(12)..];
        let lit = aig.and(pick(recent, a), pick(&lits, b));
        lits.push(lit);
    }
    let registers = flops.iter().zip(&states).enumerate();
    let registers = registers.map(|(at, (&(data, enable, reset, kind), &output))| {
        // Constants as data make constant registers likely.
        let data = if kind & 1 == 0 { pick(&lits, data) } else { Lit::constant(data % 2 == 1) };
        let mut flop = flop(&format!("r{at}"), output, data, Some(kind & 2 != 0));
        flop.enable = (kind & 4 != 0).then(|| pick(&lits, enable));
        flop.sync_reset = (kind & 8 != 0).then(|| (pick(&lits, reset), kind & 16 != 0));
        flop
    });
    let flops = registers.collect();
    let outputs = outputs.iter().map(|&number| pick(&lits, number)).collect();
    network(aig, inputs, outputs, flops)
}

/// The outputs in each cycle, for 64 runs at once.
fn run(network: &Network, cycles: &[[u64; INPUTS]]) -> Vec<Vec<u64>> {
    let spread = |bit: bool| if bit { u64::MAX } else { 0 };
    let mut state: Vec<u64> =
        network.flops.iter().map(|flop| spread(flop.initial.unwrap_or(false))).collect();
    let mut seen = Vec::new();
    for cycle in cycles {
        let mut words = vec![0; network.aig.len()];
        for (lit, &word) in network.ports[0].bits.iter().zip(cycle) {
            words[lit.node() as usize] = word;
        }
        for (flop, &word) in network.flops.iter().zip(&state) {
            words[flop.output.node() as usize] = word;
        }
        let inputs: Vec<u64> =
            network.aig.inputs().iter().map(|&node| words[node as usize]).collect();
        let values = network.aig.simulate(&inputs);
        let value = |lit: Lit| Aig::value(&values, lit);
        seen.push(network.ports[1].bits.iter().map(|&lit| value(lit)).collect());
        for (flop, word) in network.flops.iter().zip(&mut state) {
            let enable = flop.enable.map_or(u64::MAX, value);
            let next = value(flop.data) & enable | *word & !enable;
            *word = flop.sync_reset.map_or(next, |(active, reset)| {
                let active = value(active);
                spread(reset) & active | next & !active
            });
        }
    }
    seen
}

fn live_gates(network: &Network) -> usize {
    let fanouts = count_live_fanouts(network);
    (1..network.aig.len() as u32)
        .filter(|&node| fanouts[node as usize] > 0 && network.aig.fanins(node).is_some())
        .count()
}

proptest! {
    #[test]
    fn designs_behave_as_before(
        gates in prop::collection::vec(any::<(u32, u32)>(), 1..120),
        flops in prop::collection::vec(any::<(u32, u32, u32, u8)>(), FLOPS),
        outputs in prop::collection::vec(any::<u32>(), 1..6),
        cycles in prop::collection::vec(any::<[u64; INPUTS]>(), 1..12),
        leaves in 2..=6_usize,
        cuts in 0..=8_usize,
        cone in 0..=8_usize,
    ) {
        let network = build(&gates, &flops, &outputs);
        let expected = run(&network, &cycles);
        let smaller = remove_registers(&network);
        prop_assert_eq!(&run(&smaller, &cycles), &expected);
        prop_assert!(smaller.flops.len() <= network.flops.len());
        let rewritten = rewrite(&network, RewriteLimits { leaves, cuts, cone });
        prop_assert_eq!(&run(&rewritten, &cycles), &expected);
        prop_assert!(rewritten.depth() <= network.depth());
        prop_assert!(live_gates(&rewritten) <= live_gates(&network));
    }
}

/// Registers that depend on each other, and registers without a value at power-on.
#[test]
fn registers_with_one_value_go() {
    let mut aig = Aig::default();
    let input = aig.add_input();
    let states: Vec<Lit> = (0..5).map(|_| aig.add_input()).collect();
    let both = aig.and(states[1], input);
    let flops = vec![
        flop("loads_itself", states[0], states[0], None),
        flop("ring1", states[1], states[2], Some(false)),
        flop("ring2", states[2], both, Some(false)),
        flop("one", states[3], Lit::TRUE, None),
        flop("rises", states[4], Lit::TRUE, Some(false)),
    ];
    let small = remove_registers(&network(aig, vec![input], states, flops));
    assert_eq!(small.flops.len(), 1);
    assert_eq!(small.flops[0].name.to_string(), "rises");
    let constants = [Lit::FALSE, Lit::FALSE, Lit::FALSE, Lit::TRUE];
    assert_eq!(small.ports[1].bits[..4], constants);
}

#[test]
fn registers_that_only_feed_themselves_go() {
    let mut aig = Aig::default();
    let input = aig.add_input();
    let (unused, used) = (aig.add_input(), aig.add_input());
    let next = aig.xor(unused, input);
    let flops = vec![flop("unused", unused, next, Some(false)), flop("used", used, input, None)];
    let small = remove_registers(&network(aig, vec![input], vec![used], flops));
    assert_eq!(small.flops.len(), 1);
    assert_eq!(small.flops[0].name.to_string(), "used");
}

/// The work for each gate must not depend on the size of the logic below it. If it does, this test
/// takes minutes or overflows its stack.
#[test]
fn long_chains_are_no_problem() {
    let mut aig = Aig::default();
    let inputs: Vec<Lit> = (0..64).map(|_| aig.add_input()).collect();
    let mut lit = inputs[0];
    for at in 0..60_000_usize {
        lit = aig.and(lit, inputs[at * 7 % 64].flip(at % 3 == 0)).flip(at % 2 == 0);
    }
    let chain = network(aig, inputs, vec![lit], Vec::new());
    let rewritten = rewrite(&chain, RewriteLimits { leaves: 4, cuts: 8, cone: 10 });
    assert!(rewritten.depth() <= chain.depth());
}

/// Regression: without cuts, a node never counted as done, and the search took exponential time.
#[test]
fn sums_alone_take_little_time() {
    let mut aig = Aig::default();
    let inputs: Vec<Lit> = (0..8).map(|_| aig.add_input()).collect();
    let mut row = inputs.clone();
    for _ in 0..40 {
        row = (0..8).map(|at| aig.and(row[at], !row[(at + 1) % 8])).map(|lit| !lit).collect();
    }
    let mesh = network(aig, inputs, row, Vec::new());
    let rewritten = rewrite(&mesh, RewriteLimits { leaves: 4, cuts: 0, cone: 8 });
    assert!(live_gates(&rewritten) <= live_gates(&mesh));
}
