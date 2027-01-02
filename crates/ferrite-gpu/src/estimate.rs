//! Whether a device is worth its start.

use ferrite_sim::{BATCH_WORDS, LevelGraph, MAX_BATCHES};

/// Times in nanoseconds, from the benchmark in `examples/crossover.rs`.
///
/// For one word of one node, on one thread of the processor.
const CPU_WORD: f64 = 0.75;
/// More threads do not help beyond this, as the memory is shared.
const MAX_SPEEDUP: f64 = 3.0;
/// The same on a device.
const GPU_WORD: f64 = 0.1;
/// For each level of each batch, however small.
const GPU_LEVEL: f64 = 4e3;
/// To find and open a device.
const GPU_START: f64 = 250e6;

/// Whether a device that is not open yet would probably finish before `threads` threads.
#[must_use]
pub fn is_worth_it(graph: &LevelGraph, batches: u32, threads: usize) -> bool {
    let batches = f64::from(batches.clamp(1, MAX_BATCHES));
    let words = graph.len() as f64 * batches * f64::from(BATCH_WORDS);
    let cpu = words * CPU_WORD / (threads as f64).clamp(1.0, MAX_SPEEDUP);
    let gpu = GPU_START + words * GPU_WORD + graph.levels().len() as f64 * batches * GPU_LEVEL;
    gpu < cpu
}

#[cfg(test)]
mod tests {
    use ferrite_aig::Aig;

    use super::*;

    /// A tree over many inputs.
    fn tree(inputs: usize) -> LevelGraph {
        let mut aig = Aig::default();
        let bits: Vec<_> = (0..inputs).map(|_| aig.add_input()).collect();
        aig.reduce(&bits, ferrite_aig::Lit::TRUE, Aig::and);
        LevelGraph::new(&aig)
    }

    #[test]
    fn only_large_work_opens_a_device() {
        let (small, large) = (tree(1000), tree(500_000));
        assert!(!is_worth_it(&small, 1000, 1));
        assert!(!is_worth_it(&large, 1, 1));
        assert!(is_worth_it(&large, 64, 1));
        assert!(is_worth_it(&large, 64, 16));
    }
}
