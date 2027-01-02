//! Logic synthesis from Verilog to netlists.
//!
//! The crate works on texts in memory. It uses neither files nor clocks nor threads, so it also runs
//! as WebAssembly. Progress and time are the business of the caller, see [`synthesize`].
//!
//! ```
//! use ferrite_synth::{Options, Target, compile, synthesize, write_json};
//!
//! let source = "module top(input a, b, output y); assign y = a ^ b; endmodule";
//! let files = vec![("top.v".to_owned(), source.to_owned())];
//! let options = Options { top: None, defines: &[], include: &|_| None };
//! let compiled = compile(files, &options);
//! let module = compiled.module.expect("the source has no errors");
//! let result = synthesize(module, &Target::Luts(4), &mut |_| {})?;
//! assert_eq!(result.netlist.cells.len(), 1);
//! assert!(write_json(&result.netlist).contains("$lut"));
//! # Ok::<(), ferrite_synth::SynthError>(())
//! ```

use std::collections::BTreeMap;
use std::fmt;

pub use ferrite_base::{Diagnostic, Diagnostics, Severity, SourceMap};
pub use ferrite_export::{VerilogError, write_json, write_verilog};
pub use ferrite_ir::Module;
pub use ferrite_liberty::{LibertyError, Library};
pub use ferrite_map::{Cell, CellKind, Net, Netlist};
pub use ferrite_verilog::{Compiled, Options, compile};

use ferrite_aig::{LowerError, balance, lower};
use ferrite_ir::infer_controls;
use ferrite_map::{MapError, adapt_flops, map_cells, map_luts};

/// Cuts kept for each node. More take longer and rarely help.
const MAX_CUTS: usize = 12;

/// What to build a design from.
#[derive(Clone, Copy, Debug)]
pub enum Target<'a> {
    /// LUTs of up to this many inputs, from 3 to 6, and flip-flops with enable and reset.
    Luts(usize),
    /// The cells of a library.
    Cells(&'a Library),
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
}

impl fmt::Display for SynthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lower(error) => error.fmt(f),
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
    /// Registers with an initial value that the cells of the library cannot have.
    pub lost_initial_values: usize,
}

/// Steps of [`synthesize`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// From words to bits.
    Lower,
    /// Restructuring.
    Optimize,
    /// To LUTs or cells.
    Map,
}

impl Stage {
    /// Name of the step.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Lower => "lower",
            Self::Optimize => "optimize",
            Self::Map => "map",
        }
    }
}

/// Optimizes a design and maps it. `done` is called after each step.
///
/// # Errors
///
/// When the design has a combinational loop, or needs a cell that the library lacks.
pub fn synthesize(
    mut module: Module,
    target: &Target<'_>,
    done: &mut dyn FnMut(Stage),
) -> Result<Synthesized, SynthError> {
    if let Target::Luts(size) = *target
        && !(3..=6).contains(&size)
    {
        return Err(SynthError::LutSize(size));
    }
    infer_controls(&mut module);
    let mut network = lower(&module).map_err(SynthError::Lower)?;
    drop(module);
    if let Target::Cells(library) = target {
        adapt_flops(&mut network, library);
    }
    done(Stage::Lower);
    let network = balance(&network);
    done(Stage::Optimize);
    let (netlist, lost_initial_values) = match target {
        Target::Luts(size) => (map_luts(&network, *size, MAX_CUTS), 0),
        Target::Cells(library) => {
            let lost = network.flops.iter().filter(|flop| flop.initial.is_some()).count();
            (map_cells(&network, library, MAX_CUTS).map_err(SynthError::Map)?, lost)
        }
    };
    done(Stage::Map);
    Ok(Synthesized {
        netlist,
        ands: network.aig.and_count(),
        and_depth: network.depth(),
        lost_initial_values,
    })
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
        };
        *counts.entry(kind).or_insert(0) += 1;
    }
    counts
}
