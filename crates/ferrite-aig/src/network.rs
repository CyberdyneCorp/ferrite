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
        [self.data, self.clock].into_iter().chain(self.controls())
    }

    /// The resets and the enable.
    pub fn controls(&self) -> impl Iterator<Item = Lit> + use<> {
        let resets = [self.async_reset, self.sync_reset].map(|reset| reset.map(|reset| reset.0));
        resets.into_iter().chain([self.enable]).flatten()
    }
}

/// A cell of the target that the logic does not look into. Its outputs change only with a clock, unless the
/// logic has it as a [`Passage`](crate::Passage) too.
#[derive(Clone, Debug)]
pub struct Block {
    /// Type of the cell.
    pub kind: &'static str,
    /// Name of the cell.
    pub name: String,
    /// Names of the parameters with their bits, the most significant first.
    pub parameters: Vec<(&'static str, String)>,
    /// Notes for other tools, by name.
    pub attributes: Vec<(&'static str, String)>,
    /// Names of the inputs with their bits.
    pub inputs: Vec<(&'static str, Vec<Lit>)>,
    /// Names of the outputs with their bits, which are inputs of the logic.
    pub outputs: Vec<(&'static str, Vec<Lit>)>,
    /// Names for bits of the outputs, each with the number of the output and the bit.
    pub names: Vec<(u32, u32, String)>,
}

impl Block {
    /// Every literal that the cell reads.
    pub fn sinks(&self) -> impl Iterator<Item = Lit> + '_ {
        self.inputs.iter().flat_map(|(_, bits)| bits.iter().copied())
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
    /// Other cells of the target.
    pub blocks: Vec<Block>,
}

impl Network {
    /// Every literal that leaves the logic, through output ports and into flip-flops and blocks.
    pub fn sinks(&self) -> impl Iterator<Item = Lit> + '_ {
        let outputs = self.ports.iter().filter(|port| port.direction == Direction::Output);
        let outputs = outputs.flat_map(|port| port.bits.iter().copied());
        let blocks = self.blocks.iter().flat_map(Block::sinks);
        outputs.chain(self.flops.iter().flat_map(Flop::inputs)).chain(blocks)
    }

    /// The same design with other logic. `map` has the place of each old node in the new logic.
    #[must_use]
    pub fn with_logic(&self, aig: Aig, map: &[Lit]) -> Self {
        let translate = |lit: Lit| map[lit.node() as usize].flip(lit.inverted());
        let (mut ports, mut flops) = (self.ports.clone(), self.flops.clone());
        for bit in ports.iter_mut().flat_map(|port| &mut port.bits) {
            *bit = translate(*bit);
        }
        for flop in &mut flops {
            flop.output = translate(flop.output);
            flop.map_inputs(translate);
        }
        let mut blocks = self.blocks.clone();
        for block in &mut blocks {
            let pins = block.inputs.iter_mut().chain(&mut block.outputs);
            for bit in pins.flat_map(|(_, bits)| bits) {
                *bit = translate(*bit);
            }
        }
        Self { name: self.name.clone(), aig, ports, flops, blocks }
    }

    /// Number of gates on the longest path.
    #[must_use]
    pub fn depth(&self) -> u32 {
        self.sinks().map(|lit| self.aig.lit_level(lit)).max().unwrap_or(0)
    }
}
