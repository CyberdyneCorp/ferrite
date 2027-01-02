//! Every device must give the signatures of the processor. Without any device, nothing is tested,
//! unless `FERRITE_REQUIRE_GPU` is set as in CI.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a failure is the result of the test")]

use std::cell::RefCell;

use ferrite_aig::{Aig, Lit};
use ferrite_gpu::{GpuSimulator, adapters};
use ferrite_sim::{CpuSimulator, LevelGraph, Simulator};
use proptest::test_runner::{Config, TestRunner};
use proptest::{collection, prelude::any, prop_assert_eq};

fn devices() -> Vec<GpuSimulator> {
    let found: Vec<_> =
        adapters().iter().map(|adapter| GpuSimulator::with_adapter(adapter).unwrap()).collect();
    if found.is_empty() && std::env::var_os("FERRITE_REQUIRE_GPU").is_some() {
        panic!("there is no WebGPU device");
    }
    found
}

fn check(device: &mut GpuSimulator, graph: &LevelGraph, batches: u32) {
    let expected = CpuSimulator::with_threads(4).signatures(graph, batches).unwrap();
    let found = device.signatures(graph, batches).unwrap();
    assert!(found == expected, "{} differs", device.name());
}

#[test]
fn random_graphs() {
    for device in devices() {
        let device = RefCell::new(device);
        let mut runner =
            TestRunner::new(Config { cases: 40, failure_persistence: None, ..Config::default() });
        let gates = collection::vec(any::<(u32, u32)>(), 0..300);
        runner
            .run(&(0..70usize, gates, 1..4u32), |(inputs, gates, batches)| {
                let mut aig = Aig::default();
                let mut lits = vec![Lit::FALSE];
                lits.extend((0..inputs).map(|_| aig.add_input()));
                for (a, b) in gates {
                    let pick = |from: u32| lits[from as usize / 2 % lits.len()].flip(from % 2 == 1);
                    let gate = aig.and(pick(a), pick(b));
                    lits.push(gate);
                }
                let graph = LevelGraph::new(&aig);
                let expected = CpuSimulator::default().signatures(&graph, batches).unwrap();
                prop_assert_eq!(device.borrow_mut().signatures(&graph, batches).unwrap(), expected);
                Ok(())
            })
            .unwrap();
    }
}

/// One dispatch has at most 65535 workgroups in a direction.
#[test]
fn levels_that_need_two_directions() {
    let mut aig = Aig::default();
    let inputs: Vec<Lit> = (0..70_000).map(|_| aig.add_input()).collect();
    let gates: Vec<Lit> = inputs.windows(2).map(|pair| aig.and(pair[0], !pair[1])).collect();
    for pair in gates.windows(2) {
        aig.and(!pair[0], !pair[1]);
    }
    let graph = LevelGraph::new(&aig);
    assert!(graph.levels().iter().all(|level| level.len() > 65535));
    for mut device in devices() {
        check(&mut device, &graph, 2);
    }
}

#[test]
fn empty_and_deep_graphs() {
    let mut deep = Aig::default();
    let (mut last, other) = (deep.add_input(), deep.add_input());
    for at in 0..3000 {
        last = if at % 2 == 0 { deep.xor(last, other) } else { !deep.and(last, !other) };
        let input = deep.add_input();
        last = deep.and(!last, input);
    }
    for mut device in devices() {
        check(&mut device, &LevelGraph::new(&Aig::default()), 1);
        check(&mut device, &LevelGraph::new(&deep), 1);
    }
}

/// Devices that reach much memory are left out, as the graph would be huge.
#[test]
fn graphs_that_are_too_large_are_errors() {
    for mut device in devices().into_iter().filter(|device| device.max_nodes() < 1_000_000) {
        let mut aig = Aig::default();
        for _ in 0..device.max_nodes() {
            aig.add_input();
        }
        let message = device.signatures(&LevelGraph::new(&aig), 1).unwrap_err();
        assert!(message.contains("too many"), "{message}");
        check(&mut device, &LevelGraph::new(&Aig::default()), 1);
    }
}

/// Regression: the Vulkan loader crashed when one thread closed a device while another opened one.
#[test]
fn threads_may_open_and_close_devices() {
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| (0..2).for_each(|_| drop(devices())));
        }
    });
}
