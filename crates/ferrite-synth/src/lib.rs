//! Logic synthesis from Verilog or VHDL to netlists.
//!
//! The crate works on texts in memory. It uses neither files nor clocks nor threads, so it also runs
//! as WebAssembly. Progress and time are the business of the caller, see [`synthesize`].
//!
//! ```
//! use ferrite_synth::{Options, Settings, Target, compile, synthesize, write_json};
//!
//! let source = "module top(input a, b, output y); assign y = a ^ b; endmodule";
//! let files = vec![("top.v".to_owned(), source.to_owned())];
//! let options = Options { top: None, defines: &[], include: &|_| None };
//! let compiled = compile(files, &options);
//! let module = compiled.module.expect("the source has no errors");
//! let result = synthesize(module, Settings::new(Target::Luts(4)), &mut |_| {})?;
//! assert_eq!(result.netlist.cells.len(), 1);
//! assert!(write_json(&result.netlist).contains("$lut"));
//! # Ok::<(), ferrite_synth::SynthError>(())
//! ```

mod language;

use std::collections::BTreeMap;
use std::fmt;

pub use ferrite_base::{Diagnostic, Diagnostics, Severity, SourceMap};
pub use ferrite_export::{VerilogError, write_json, write_verilog};
pub use ferrite_ir::Module;
pub use ferrite_liberty::{LibertyError, Library};
pub use ferrite_map::{Cell, CellKind, MapError, Net, Netlist, Primitive};
pub use ferrite_sim::{CpuSimulator, LevelGraph, MAX_BATCHES, Signature, Simulator};
pub use ferrite_timing::{Conditions, Improvement, Report as TimingReport, Step as TimingStep};
pub use ferrite_verilog::{Compiled, Options};
pub use language::compile;

use ferrite_aig::{LowerError, Network, Reads, Style, balance, lower};
use ferrite_ir::infer_controls;
use ferrite_map::{
    BlockRam, Multiplier, adapt_flops, adapt_to_ecp5, adapt_to_ice40, add_clock_gates, map_cells,
    map_ecp5, map_ice40, map_luts, separate_outputs, tie_constants, use_block_ram, use_lut_memory,
    use_multipliers,
};
use ferrite_opt::{RewriteLimits, remove_registers, rewrite};
use ferrite_sat::{Limits, sweep};
use ferrite_timing::{analyze, improve};

/// Cuts kept for each node. More take longer and rarely help.
const MAX_CUTS: usize = 16;

/// Larger pieces of logic take several times as long, and make PicoRV32 no smaller.
const REWRITE_LIMITS: RewriteLimits = RewriteLimits { leaves: 4, cuts: 8, cone: 0 };

/// Before that, larger pieces are written as sums of products, which helps control logic most. More rounds
/// of both save up to one percent more, but make some multipliers a level deeper and take twice as long.
const SUM_LIMITS: RewriteLimits = RewriteLimits { leaves: 4, cuts: 0, cone: 8 };

/// What to build a design from.
#[derive(Clone, Copy, Debug)]
pub enum Target<'a> {
    /// LUTs of up to this many inputs, from 3 to 6, and flip-flops with enable and reset.
    Luts(usize),
    /// The cells of iCE40 FPGAs.
    Ice40,
    /// The cells of iCE40 UltraPlus FPGAs, with up to 8 multipliers.
    Ice40Up,
    /// The cells of ECP5 FPGAs.
    Ecp5,
    /// The cells of a library.
    Cells(&'a Library),
}

impl Target<'_> {
    fn is_ice40(self) -> bool {
        matches!(self, Self::Ice40 | Self::Ice40Up)
    }
}

/// Batches of patterns that find candidates for merging, if nothing else is asked for.
pub const DEFAULT_BATCHES: u32 = 8;

/// Cells that one signal drives in netlists for layout, if nothing else is asked for. LibreLane allows as many, and would
/// add buffers itself.
pub const LAYOUT_FANOUT: usize = 10;

/// How to build a design.
#[derive(Debug)]
pub struct Settings<'a> {
    /// What to build it from.
    pub target: Target<'a>,
    /// How to find logic that occurs twice in different forms, or `None` to skip this.
    pub sweep: Option<SweepSettings<'a>>,
    /// The load of each output in picofarads, for the longest path through library cells. `None` for that of four
    /// small inverters.
    pub output_load: Option<f32>,
    /// The period of the clock in nanoseconds that is enough for library cells. `None` for the shortest one.
    pub period: Option<f32>,
    /// How many cells one signal may drive. `None` for [`LAYOUT_FANOUT`] in netlists for layout, and for any number in
    /// others.
    pub max_fanout: Option<usize>,
    /// Stops the clock of flip-flops that share an enable, if there are at least this many. `None` for never. Only for
    /// library cells.
    pub clock_gates: Option<usize>,
    /// Whether tools for placement and routing read the netlist: each output then has a cell of its own, and
    /// constants come from cells. Only for library cells.
    pub for_layout: bool,
}

/// How to find equal logic.
pub struct SweepSettings<'a> {
    /// What simulates the design. The choice changes the time and never the result.
    pub simulator: &'a mut dyn Simulator,
    /// Batches of 2048 patterns. With more, fewer proofs are tried in vain.
    pub batches: u32,
}

impl fmt::Debug for SweepSettings<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SweepSettings").field("batches", &self.batches).finish_non_exhaustive()
    }
}

impl<'a> Settings<'a> {
    /// A target, without the search for equal logic.
    #[must_use]
    pub fn new(target: Target<'a>) -> Self {
        Self {
            target,
            sweep: None,
            output_load: None,
            period: None,
            max_fanout: None,
            clock_gates: None,
            for_layout: false,
        }
    }
}

/// Why synthesis failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SynthError {
    /// The design has no logic that can be built.
    Lower(LowerError),
    /// The library lacks a cell.
    Map(MapError),
    /// The number of inputs of a LUT is not from 3 to 6.
    LutSize(usize),
    /// The device that simulates failed.
    Simulator(String),
}

impl fmt::Display for SynthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lower(error) => error.fmt(f),
            Self::Simulator(message) => write!(f, "simulation failed: {message}"),
            Self::Map(error) => error.fmt(f),
            Self::LutSize(size) => {
                write!(f, "LUTs with {size} inputs are not supported, only 3 to 6")
            }
        }
    }
}

impl std::error::Error for SynthError {}

/// A mapped design and what is known of it.
#[derive(Clone, Debug)]
pub struct Synthesized {
    /// The design.
    pub netlist: Netlist,
    /// Number of AND gates before mapping.
    pub ands: usize,
    /// Number of AND gates on the longest path before mapping.
    pub and_depth: u32,
    /// Registers with an initial value that the cells cannot have.
    pub lost_initial_values: usize,
    /// What the search for equal logic did, if it ran.
    pub sweep: Option<SweepReport>,
    /// Buffers and stronger cells, if the library has the data for them.
    pub improvement: Option<Improvement>,
    /// How fast the design is, if the cells come from a library with such data.
    pub timing: Option<TimingReport>,
}

/// What the search for equal logic did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SweepReport {
    /// Nodes that were merged into others.
    pub merged: usize,
    /// Candidates that turned out to be different.
    pub different: usize,
    /// Candidates without an answer within the limit.
    pub undecided: usize,
}

/// Steps of [`synthesize`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// From words to bits.
    Lower,
    /// Simulation of all nodes.
    Simulate,
    /// Merging of equal nodes.
    Sweep,
    /// Restructuring.
    Optimize,
    /// To LUTs or cells.
    Map,
    /// Buffers and the strength of library cells.
    Size,
    /// Analysis of the longest path.
    Time,
}

impl Stage {
    /// Name of the step.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Lower => "lower",
            Self::Simulate => "simulate",
            Self::Sweep => "sweep",
            Self::Optimize => "optimize",
            Self::Map => "map",
            Self::Size => "size",
            Self::Time => "time",
        }
    }
}

/// Makes the logic smaller without making it deeper.
fn optimize(network: &Network) -> Network {
    let network = balance(&remove_registers(network));
    let network = balance(&rewrite(&network, SUM_LIMITS));
    balance(&rewrite(&network, REWRITE_LIMITS))
}

/// Optimizes a design and maps it. `done` is called after each step.
///
/// # Errors
///
/// When the design has a combinational loop, needs a cell that the library lacks, or the simulator
/// fails.
pub fn synthesize(
    mut module: Module,
    settings: Settings<'_>,
    done: &mut dyn FnMut(Stage),
) -> Result<Synthesized, SynthError> {
    let Settings { target, sweep, output_load, period, max_fanout, clock_gates, for_layout } =
        settings;
    if let Target::Luts(size) = target
        && !(3..=6).contains(&size)
    {
        return Err(SynthError::LutSize(size));
    }
    infer_controls(&mut module);
    if target.is_ice40() {
        use_block_ram(&mut module, BlockRam::Ice40);
    }
    if matches!(target, Target::Ecp5) {
        // What is too small for it goes to LUT memory.
        use_block_ram(&mut module, BlockRam::Ecp5);
        use_lut_memory(&mut module);
        use_multipliers(&mut module, Multiplier::Ecp5);
    }
    if matches!(target, Target::Ice40Up) {
        use_multipliers(&mut module, Multiplier::Ice40Up);
    }
    let mut network = lower(&module, style_for(target)).map_err(SynthError::Lower)?;
    drop(module);
    let mut lost_initial_values = 0;
    match target {
        Target::Luts(_) => {}
        Target::Ecp5 => lost_initial_values = adapt_to_ecp5(&mut network),
        Target::Ice40 | Target::Ice40Up => network = adapt_to_ice40(&network),
        Target::Cells(library) => adapt_to_cells(&mut network, library, clock_gates)?,
    }
    done(Stage::Lower);
    let report = match sweep {
        Some(settings) => Some(merge_equal(&mut network, settings, done)?),
        None => None,
    };
    let network = optimize(&network);
    done(Stage::Optimize);
    let mut netlist = match target {
        Target::Luts(size) => map_luts(&network, size, MAX_CUTS),
        Target::Ice40 | Target::Ice40Up => map_ice40(&network, MAX_CUTS),
        Target::Ecp5 => map_ecp5(&network, MAX_CUTS),
        Target::Cells(library) => {
            lost_initial_values =
                network.flops.iter().filter(|flop| flop.initial.is_some()).count();
            map_cells(&network, library, MAX_CUTS).map_err(SynthError::Map)?
        }
    };
    done(Stage::Map);
    let mut improvement = None;
    let timing = match target {
        Target::Cells(library) => {
            let max_readers = max_fanout.or(for_layout.then_some(LAYOUT_FANOUT));
            if for_layout {
                separate_outputs(&mut netlist, library).map_err(SynthError::Map)?;
            }
            let mut conditions = Conditions { period, max_readers, ..Conditions::new(library) };
            conditions.output_load = output_load.unwrap_or(conditions.output_load);
            improvement = improve(&mut netlist, library, conditions);
            done(Stage::Size);
            let timing = analyze(&netlist, library, conditions);
            if for_layout {
                tie_constants(&mut netlist, library).map_err(SynthError::Map)?;
            }
            timing
        }
        _ => None,
    };
    if timing.is_some() {
        done(Stage::Time);
    }
    Ok(Synthesized {
        netlist,
        improvement,
        timing,
        ands: network.aig.and_count(),
        and_depth: network.depth(),
        lost_initial_values,
        sweep: report,
    })
}

/// Gives flip-flops the form that a library has, with clock gates if they are asked for.
fn adapt_to_cells(
    network: &mut Network,
    library: &Library,
    clock_gates: Option<usize>,
) -> Result<(), SynthError> {
    if let Some(smallest) = clock_gates {
        add_clock_gates(network, library, smallest).map_err(SynthError::Map)?;
    }
    adapt_flops(network, library);
    Ok(())
}

/// The forms of logic that give the smallest result. Measured with memories of 8 to 256 words, with
/// comparisons of 8 to 64 bits, and with PicoRV32.
fn style_for(target: Target<'_>) -> Style {
    let (reads, compare_group) = match target {
        Target::Cells(_) => (Reads::Decoded { index_bits: 5 }, 2),
        Target::Luts(4) | Target::Ice40 | Target::Ice40Up | Target::Ecp5 => {
            (Reads::Decoded { index_bits: 4 }, 2)
        }
        Target::Luts(5) => (Reads::Decoded { index_bits: 3 }, 2),
        // One LUT with 6 inputs chooses from four bits, or compares three pairs of bits.
        Target::Luts(6) => (Reads::Tree, 3),
        Target::Luts(_) => (Reads::Tree, 2),
    };
    // With two bits, both forms take the same number of cells.
    let shortest_chain = match target {
        Target::Ice40 | Target::Ice40Up => Some(3),
        // Two bits take one cell, and a chain that starts or ends in other logic needs more.
        Target::Ecp5 => Some(4),
        Target::Luts(_) | Target::Cells(_) => None,
    };
    Style { reads, compare_group, shortest_chain }
}

fn merge_equal(
    network: &mut Network,
    settings: SweepSettings<'_>,
    done: &mut dyn FnMut(Stage),
) -> Result<SweepReport, SynthError> {
    let graph = LevelGraph::new(&network.aig);
    let signatures = settings.simulator.signatures(&graph, settings.batches);
    let signatures = signatures.map_err(SynthError::Simulator)?;
    done(Stage::Simulate);
    let swept = sweep(network, &signatures, Limits::default());
    *network = swept.network;
    done(Stage::Sweep);
    Ok(SweepReport { merged: swept.merged, different: swept.different, undecided: swept.undecided })
}

/// Number of cells of each type.
#[must_use]
pub fn count_cells(netlist: &Netlist) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for cell in &netlist.cells {
        let kind = match &cell.kind {
            CellKind::Lut { .. } => "LUT".to_owned(),
            CellKind::Flop { .. } => "flip-flop".to_owned(),
            CellKind::Library { cell, .. } => cell.to_string(),
            CellKind::Primitive(cell) => cell.kind.clone(),
        };
        *counts.entry(kind).or_insert(0) += 1;
    }
    counts
}
