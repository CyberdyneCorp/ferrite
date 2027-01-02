//! Finds the size from which a GPU simulates faster than the processor.
//!
//! Prints the shortest of several runs in milliseconds. The time to open a device is given apart.

#![allow(clippy::unwrap_used, clippy::print_stdout, reason = "a benchmark")]

use std::time::Instant;

use ferrite_aig::{Aig, Lit};
use ferrite_gpu::{GpuSimulator, adapters, is_worth_it};
use ferrite_sim::{CpuSimulator, LevelGraph, Simulator, mix};

const LEVELS: usize = 50;

/// A graph of about the given size, whose gates read from the two levels before them.
fn graph(nodes: usize) -> LevelGraph {
    let width = nodes / (LEVELS + 1);
    let mut aig = Aig::default();
    let mut last: Vec<Lit> = (0..width).map(|_| aig.add_input()).collect();
    let mut number = 0;
    for _ in 0..LEVELS {
        let mut next = Vec::with_capacity(width);
        for at in 0..width {
            number += 1;
            // Real designs are local, so most fan-ins are close.
            let near = (at + mix(number) as usize % 64) % width;
            next.push(!aig.and(last[at], last[near].flip(mix(number ^ 0x55) & 1 == 1)));
        }
        last = next;
    }
    LevelGraph::new(&aig)
}

fn shortest(runs: u32, mut work: impl FnMut()) -> f64 {
    let times = (0..runs).map(|_| {
        let start = Instant::now();
        work();
        start.elapsed().as_secs_f64() * 1e3
    });
    times.fold(f64::INFINITY, f64::min)
}

fn main() {
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    let mut devices = Vec::new();
    let start = Instant::now();
    let found = adapters();
    println!("find devices: {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
    for adapter in found.iter().filter(|adapter| !adapter.software) {
        let start = Instant::now();
        devices.push(GpuSimulator::with_adapter(adapter).unwrap());
        println!("open {}: {:.0} ms", adapter.name, start.elapsed().as_secs_f64() * 1e3);
    }
    let names: Vec<&str> = devices.iter().map(GpuSimulator::name).collect();
    println!(
        "nodes | patterns | 1 thread | up to {threads} threads (used) | {} | auto",
        names.join(" | ")
    );
    for nodes in [10_000, 100_000, 1_000_000, 3_000_000] {
        let graph = graph(nodes);
        for batches in [1, 8, 32] {
            if nodes * batches as usize > 32_000_000 {
                continue;
            }
            let runs = if nodes * batches as usize > 2_000_000 { 1 } else { 3 };
            let mut row = format!("{} | {}", graph.len(), batches * 2048);
            for threads in [1, threads] {
                let mut processor = CpuSimulator::with_threads(threads);
                let time = shortest(runs, || drop(processor.signatures(&graph, batches).unwrap()));
                row += &format!(" | {time:.1} ({})", processor.threads_for(&graph, batches));
            }
            for device in &mut devices {
                let time = shortest(runs + 1, || drop(device.signatures(&graph, batches).unwrap()));
                row += &format!(" | {time:.1}");
            }
            let choice = if is_worth_it(&graph, batches, threads) { "GPU" } else { "CPU" };
            println!("{row} | {choice}");
        }
    }
}
