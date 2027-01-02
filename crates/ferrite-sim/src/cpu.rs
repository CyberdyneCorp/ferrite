//! Simulation on the processor.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::{BATCH_WORDS, LevelGraph, MAX_BATCHES, Signature, Simulator, factors, pattern};

/// Words that one pass over the graph computes: small enough for the values of a design to stay in
/// the cache, and a multiple of what vector instructions handle.
const BLOCK: usize = 16;
type Block = [u32; BLOCK];

/// Most memory for the values and sums of all threads, in bytes.
const MAX_MEMORY: usize = 1 << 30;

/// Simulates on the processor.
#[derive(Clone, Copy, Debug)]
pub struct CpuSimulator {
    threads: usize,
}

impl Default for CpuSimulator {
    /// One thread.
    fn default() -> Self {
        Self { threads: 1 }
    }
}

impl CpuSimulator {
    /// Uses up to this many threads.
    #[cfg(feature = "threads")]
    #[must_use]
    pub fn with_threads(threads: usize) -> Self {
        Self { threads: threads.max(1) }
    }

    /// Number of threads that a graph gets.
    #[must_use]
    pub fn threads_for(&self, graph: &LevelGraph, batches: u32) -> usize {
        let each = graph.len() * (size_of::<Block>() + size_of::<u64>());
        self.threads.min(MAX_MEMORY / each).min(blocks_of(batches) as usize).max(1)
    }
}

fn blocks_of(batches: u32) -> u32 {
    batches.clamp(1, MAX_BATCHES) * (BATCH_WORDS / BLOCK as u32)
}

impl Simulator for CpuSimulator {
    fn signatures(&mut self, graph: &LevelGraph, batches: u32) -> Result<Vec<Signature>, String> {
        let mut values = vec![[0; BLOCK]; graph.len()];
        simulate(graph, 0, &mut values);
        let inverted: Vec<bool> = values.iter().map(|value| value[0] & 1 == 1).collect();
        let next = AtomicU32::new(0);
        let work = Work { graph, inverted: &inverted, next: &next, blocks: blocks_of(batches) };
        let sums = work.run(self.threads_for(graph, batches), values);
        let signatures = sums.into_iter().zip(&inverted);
        let signatures: Vec<Signature> =
            signatures.map(|(sum, &inverted)| Signature { sum: join(sum), inverted }).collect();
        Ok(graph.in_node_order(&signatures))
    }
}

fn join([low, high]: [u32; 2]) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

struct Work<'a> {
    graph: &'a LevelGraph,
    inverted: &'a [bool],
    /// The next block that nobody computes yet.
    next: &'a AtomicU32,
    blocks: u32,
}

impl Work<'_> {
    #[cfg(feature = "threads")]
    fn run(&self, threads: usize, values: Vec<Block>) -> Vec<[u32; 2]> {
        std::thread::scope(|scope| {
            // If the system refuses a thread, the others do its work.
            let start = || {
                let work = || self.sums(vec![[0; BLOCK]; self.graph.len()]);
                std::thread::Builder::new().spawn_scoped(scope, work).ok()
            };
            let others: Vec<_> = (1..threads).map_while(|_| start()).collect();
            let mut total = self.sums(values);
            for other in others {
                let part = other.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                for (sum, part) in total.iter_mut().zip(part) {
                    *sum = [sum[0].wrapping_add(part[0]), sum[1].wrapping_add(part[1])];
                }
            }
            total
        })
    }

    #[cfg(not(feature = "threads"))]
    fn run(&self, _threads: usize, values: Vec<Block>) -> Vec<[u32; 2]> {
        self.sums(values)
    }

    /// Adds up blocks until none is left.
    fn sums(&self, mut values: Vec<Block>) -> Vec<[u32; 2]> {
        let mut sums = vec![[0u32; 2]; values.len()];
        loop {
            let block = self.next.fetch_add(1, Ordering::Relaxed);
            if block >= self.blocks {
                return sums;
            }
            simulate(self.graph, block, &mut values);
            let first = block * BLOCK as u32;
            let factors: [[u32; 2]; BLOCK] = std::array::from_fn(|at| factors(first + at as u32));
            for ((sum, value), &inverted) in sums.iter_mut().zip(&values).zip(self.inverted) {
                let flip = if inverted { u32::MAX } else { 0 };
                let [mut low, mut high] = *sum;
                for (word, [a, b]) in value.iter().zip(&factors) {
                    low = low.wrapping_add((word ^ flip).wrapping_mul(*a));
                    high = high.wrapping_add((word ^ flip).wrapping_mul(*b));
                }
                *sum = [low, high];
            }
        }
    }
}

/// Computes one block of patterns for all places.
fn simulate(graph: &LevelGraph, block: u32, values: &mut [Block]) {
    let first = block * BLOCK as u32;
    for input in 0..graph.inputs() {
        values[input as usize + 1] = std::array::from_fn(|at| pattern(input, first + at as u32));
    }
    for place in graph.inputs() as usize + 1..graph.len() {
        let [a, b] = graph.fanins()[place];
        let (flip_a, flip_b) = (0u32.wrapping_sub(a & 1), 0u32.wrapping_sub(b & 1));
        let (a, b) = (values[a as usize / 2], values[b as usize / 2]);
        values[place] = std::array::from_fn(|at| (a[at] ^ flip_a) & (b[at] ^ flip_b));
    }
}
