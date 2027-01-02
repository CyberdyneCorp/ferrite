//! Simulates all nodes of an and-inverter graph with many input patterns.
//!
//! The result is one [`Signature`] for each node. Nodes with the same function, or with the inverse
//! one, always have equal sums. Nodes with equal sums are therefore candidates for merging, which
//! still needs a proof.
//!
//! Everything is integer arithmetic that wraps, patterns come from a counter, and signatures are sums
//! that can be split in any way. So every [`Simulator`] gives the same signatures, on any device.

mod cpu;
mod graph;

pub use cpu::CpuSimulator;
pub use graph::LevelGraph;

/// Words of 32 patterns that are simulated together.
pub const BATCH_WORDS: u32 = 64;

/// The most batches. Word numbers must fit into 32 bits on all devices.
pub const MAX_BATCHES: u32 = 1 << 20;

/// What is known of a node after simulation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signature {
    /// Equal for nodes with the same or the inverse function.
    pub sum: u64,
    /// Whether the node is 1 for the first pattern. Of two nodes with equal sums, one is the inverse
    /// of the other if this differs.
    pub inverted: bool,
}

/// Something that computes signatures.
pub trait Simulator {
    /// The signatures of all nodes, in the order of the original graph, from `batches` times
    /// 32 * [`BATCH_WORDS`] patterns. There is at least one batch, and at most [`MAX_BATCHES`].
    ///
    /// # Errors
    ///
    /// When the device cannot do it. The message is for the user.
    fn signatures(&mut self, graph: &LevelGraph, batches: u32) -> Result<Vec<Signature>, String>;
}

/// Spreads the bits of a number. The constants are those of a known integer hash.
#[must_use]
pub fn mix(number: u32) -> u32 {
    let mut x = number;
    for _ in 0..2 {
        x = (x ^ (x >> 16)).wrapping_mul(0x045d_9f3b);
    }
    x ^ (x >> 16)
}

/// Pattern word `word` of an input.
#[must_use]
pub fn pattern(input: u32, word: u32) -> u32 {
    mix(mix(input.wrapping_add(0x9e37_79b9)).wrapping_add(word))
}

/// The two factors of pattern word `word` in the sums.
#[must_use]
pub fn factors(word: u32) -> [u32; 2] {
    [mix(word.wrapping_add(1)) | 1, mix(word.wrapping_add(0x5bd1_e995)) | 1]
}
