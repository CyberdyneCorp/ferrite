//! A design as single bits.

use ferrite_ir::Direction;

use crate::{Aig, Lit};

/// A port. The bits of an input are inputs of the graph.
#[derive(Clone, Debug)]
pub struct NetworkPort {
    /// Name.
    pub name: String,
    /// Direction.
    pub direction: Direction,
    /// Index of the lowest bit in the source.
    pub offset: i64,
    /// Whether the indices rise to the right.
    pub ascending: bool,
    /// Bits, the least significant first.
    pub bits: Vec<Lit>,
}

/// A flip-flop.
#[derive(Clone, Debug)]
pub struct Flop {
    /// Name in the source, with its path.
    pub name: String,
    /// Output, an input of the graph.
    pub output: Lit,
    /// What is stored.
    pub data: Lit,
    /// Clock.
    pub clock: Lit,
    /// Whether the falling edge of the clock stores.
    pub falling: bool,
    /// Asynchronous reset: when it acts, and the value.
    pub async_reset: Option<(Lit, bool)>,
    /// Synchronous reset, which acts even without the enable: when it acts, and the value.
    pub sync_reset: Option<(Lit, bool)>,
    /// When data is stored.
    pub enable: Option<Lit>,
    /// Value at power-on, where known.
    pub initial: Option<bool>,
}

impl Flop {
    /// Replaces every literal that the flip-flop reads.
    pub fn map_inputs(&mut self, mut f: impl FnMut(Lit) -> Lit) {
        self.data = f(self.data);
        self.clock = f(self.clock);
        for reset in [&mut self.async_reset, &mut self.sync_reset].into_iter().flatten() {
            reset.0 = f(reset.0);
        }
        if let Some(enable) = &mut self.enable {
            *enable = f(*enable);
        }
    }

    /// Every literal that the flip-flop reads.
    pub fn inputs(&self) -> impl Iterator<Item = Lit> + use<> {
        let resets = [self.async_reset, self.sync_reset].map(|reset| reset.map(|reset| reset.0));
        [Some(self.data), Some(self.clock), resets[0], resets[1], self.enable].into_iter().flatten()
    }
}

/// Logic with its ports and flip-flops.
#[derive(Clone, Debug, Default)]
pub struct Network {
    /// Name of the module.
    pub name: String,
    /// Logic.
    pub aig: Aig,
    /// Ports in order.
    pub ports: Vec<NetworkPort>,
    /// Flip-flops.
    pub flops: Vec<Flop>,
}

impl Network {
    /// Every literal that leaves the logic, through output ports and into flip-flops.
    pub fn sinks(&self) -> impl Iterator<Item = Lit> + '_ {
        let outputs = self.ports.iter().filter(|port| port.direction == Direction::Output);
        let outputs = outputs.flat_map(|port| port.bits.iter().copied());
        outputs.chain(self.flops.iter().flat_map(Flop::inputs))
    }

    /// Number of gates on the longest path.
    #[must_use]
    pub fn depth(&self) -> u32 {
        self.sinks().map(|lit| self.aig.lit_level(lit)).max().unwrap_or(0)
    }
}
