//! Which device simulates.

use ferrite_synth::{CpuSimulator, LevelGraph, Signature, Simulator};

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum GpuChoice {
    /// Use the processor.
    Off,
    /// Use a GPU if it is probably faster, and the processor if it fails.
    Auto,
    /// Use a GPU, and fail without one.
    On,
}

/// Simulates on the processor or on a GPU, and knows which one it was.
pub(crate) struct ChosenSimulator {
    choice: GpuChoice,
    processor: CpuSimulator,
    threads: usize,
    used: String,
    warning: Option<String>,
}

impl ChosenSimulator {
    pub(crate) fn new(choice: GpuChoice, threads: usize) -> Self {
        let processor = CpuSimulator::with_threads(threads);
        Self { choice, processor, threads, used: String::new(), warning: None }
    }

    /// The device that simulated last.
    pub(crate) fn used(&self) -> &str {
        &self.used
    }

    /// Why no GPU was used although one seemed worth it.
    pub(crate) fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    fn on_processor(&mut self, graph: &LevelGraph, batches: u32) -> Result<Vec<Signature>, String> {
        "CPU".clone_into(&mut self.used);
        self.processor.signatures(graph, batches)
    }
}

impl Simulator for ChosenSimulator {
    fn signatures(&mut self, graph: &LevelGraph, batches: u32) -> Result<Vec<Signature>, String> {
        let wanted = match self.choice {
            GpuChoice::Off => false,
            GpuChoice::Auto => gpu::is_worth_it(graph, batches, self.threads),
            GpuChoice::On => true,
        };
        if !wanted {
            return self.on_processor(graph, batches);
        }
        match gpu::signatures(graph, batches, self.choice == GpuChoice::On) {
            Ok((signatures, name)) => {
                self.used = name;
                Ok(signatures)
            }
            Err(message) if self.choice == GpuChoice::Auto => {
                self.warning = Some(format!("warning: the GPU is not used: {message}\n"));
                self.on_processor(graph, batches)
            }
            Err(message) => Err(message),
        }
    }
}

#[cfg(feature = "gpu")]
mod gpu {
    use ferrite_gpu::GpuSimulator;
    use ferrite_synth::{LevelGraph, Signature, Simulator as _};

    pub(super) use ferrite_gpu::is_worth_it;

    /// The signatures, and the name of the device.
    pub(super) fn signatures(
        graph: &LevelGraph,
        batches: u32,
        software: bool,
    ) -> Result<(Vec<Signature>, String), String> {
        let mut device = GpuSimulator::open(software)?;
        let signatures = device.signatures(graph, batches)?;
        Ok((signatures, device.name().to_owned()))
    }
}

#[cfg(not(feature = "gpu"))]
mod gpu {
    use ferrite_synth::{LevelGraph, Signature};

    pub(super) fn is_worth_it(_: &LevelGraph, _: u32, _: usize) -> bool {
        false
    }

    pub(super) fn signatures(
        _: &LevelGraph,
        _: u32,
        _: bool,
    ) -> Result<(Vec<Signature>, String), String> {
        Err("this build of Ferrite has no support for GPUs".to_owned())
    }
}
