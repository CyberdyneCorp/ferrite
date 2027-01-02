//! Rebuilds chains of ANDs as trees that join the shallowest signals first.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::{Aig, Lit, Network};

/// Reduces the depth of the logic without adding gates.
#[must_use]
pub fn balance(network: &Network) -> Network {
    let old = &network.aig;
    let fanouts = count_live_fanouts(network);
    let mut aig = Aig::default();
    let mut map = vec![Lit::FALSE; old.len()];
    let inner = find_inner(old, &fanouts);
    let mut leaves = Vec::new();
    for node in 1..old.len() as u32 {
        if old.fanins(node).is_none() {
            if is_needed(old, &fanouts, node) {
                map[node as usize] = aig.copy_input(old, node, &map);
            }
            continue;
        }
        if inner[node as usize] || fanouts[node as usize] == 0 {
            continue;
        }
        leaves.clear();
        collect_leaves(old, &inner, node, &mut leaves);
        map[node as usize] = join(&mut aig, leaves.iter().map(|leaf| translate(&map, *leaf)));
    }
    network.with_logic(aig, &map)
}

/// Whether to keep an input: always, unless it comes from an adder that nothing uses.
#[must_use]
pub fn is_needed(aig: &Aig, fanouts: &[u32], input: u32) -> bool {
    let used = |node: u32| fanouts[node as usize] > 0;
    aig.adder_of(input).is_none_or(|adder| used(adder.sum) || used(adder.carry()))
}

fn translate(map: &[Lit], lit: Lit) -> Lit {
    map[lit.node() as usize].flip(lit.inverted())
}

/// How often each node is used by logic that reaches an output or flip-flop.
#[must_use]
pub fn count_live_fanouts(network: &Network) -> Vec<u32> {
    let mut fanouts = vec![0u32; network.aig.len()];
    for sink in network.sinks() {
        fanouts[sink.node() as usize] += 1;
    }
    for node in (1..network.aig.len() as u32).rev() {
        if let Some(fanins) = network.aig.fanins(node).filter(|_| fanouts[node as usize] > 0) {
            for fanin in fanins {
                fanouts[fanin.node() as usize] += 1;
            }
        }
        // The carry has been visited before.
        let adder = network.aig.adder_of(node).filter(|adder| adder.sum == node);
        if let Some(adder) = adder.filter(|_| is_needed(&network.aig, &fanouts, node)) {
            for input in adder.inputs {
                fanouts[input.node() as usize] += 1;
            }
        }
    }
    fanouts
}

/// Marks the ANDs that only feed one other AND without inversion, and so can dissolve in it.
fn find_inner(aig: &Aig, fanouts: &[u32]) -> Vec<bool> {
    let mut inner = vec![false; aig.len()];
    for node in (1..aig.len() as u32).filter(|&node| fanouts[node as usize] > 0) {
        for fanin in aig.fanins(node).into_iter().flatten() {
            let index = fanin.node() as usize;
            if !fanin.inverted() && fanouts[index] == 1 && aig.fanins(fanin.node()).is_some() {
                inner[index] = true;
            }
        }
    }
    inner
}

fn collect_leaves(aig: &Aig, inner: &[bool], root: u32, leaves: &mut Vec<Lit>) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        for fanin in aig.fanins(node).into_iter().flatten() {
            if !fanin.inverted() && inner[fanin.node() as usize] {
                stack.push(fanin.node());
            } else {
                leaves.push(fanin);
            }
        }
    }
}

fn join(aig: &mut Aig, leaves: impl Iterator<Item = Lit>) -> Lit {
    let mut heap: BinaryHeap<_> = leaves.map(|lit| Reverse((aig.lit_level(lit), lit))).collect();
    while let Some(Reverse((_, first))) = heap.pop() {
        let Some(Reverse((_, second))) = heap.pop() else { return first };
        let both = aig.and(first, second);
        heap.push(Reverse((aig.lit_level(both), both)));
    }
    Lit::TRUE
}
