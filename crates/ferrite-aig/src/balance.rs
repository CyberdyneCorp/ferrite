//! Rebuilds chains of ANDs as trees that join the shallowest signals first.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::{Aig, Lit, Network};

/// Reduces the depth of the logic without adding gates.
#[must_use]
pub fn balance(network: &Network) -> Network {
    let old = &network.aig;
    let fanouts = count_fanouts(network);
    let mut aig = Aig::default();
    let mut map = vec![Lit::FALSE; old.len()];
    // The inputs keep their order, which ports and flip-flops rely on.
    for &node in old.inputs() {
        map[node as usize] = aig.add_input();
    }
    let inner = find_inner(old, &fanouts);
    let mut leaves = Vec::new();
    for node in 1..old.len() as u32 {
        if old.fanins(node).is_none() || inner[node as usize] || fanouts[node as usize] == 0 {
            continue;
        }
        leaves.clear();
        collect_leaves(old, &inner, node, &mut leaves);
        map[node as usize] = join(&mut aig, leaves.iter().map(|leaf| translate(&map, *leaf)));
    }
    let mut out = Network {
        name: network.name.clone(),
        aig,
        ports: network.ports.clone(),
        flops: network.flops.clone(),
    };
    for bit in out.ports.iter_mut().flat_map(|port| &mut port.bits) {
        *bit = translate(&map, *bit);
    }
    for flop in &mut out.flops {
        flop.output = translate(&map, flop.output);
        flop.map_inputs(|lit| translate(&map, lit));
    }
    out
}

fn translate(map: &[Lit], lit: Lit) -> Lit {
    map[lit.node() as usize].flip(lit.inverted())
}

fn count_fanouts(network: &Network) -> Vec<u32> {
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
