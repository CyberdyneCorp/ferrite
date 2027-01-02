//! Covers logic with LUTs or with the cells of a library.
//!
//! [`CutSet`](ferrite_cut::CutSet) finds small pieces of logic below every node. [`map_luts`] and [`map_cells`] both
//! choose from these pieces.

mod block_ram;
mod cells;
mod clock_gates;
mod ecp5;
mod ecp5_lut_ram;
mod ecp5_ram;
mod flops;
mod ice40;
mod ice40_ram;
mod layout;
mod luts;
mod matching;
mod multipliers;
mod netlist;

pub use block_ram::{BlockRam, use_block_ram};
pub use cells::{MapError, map_cells};
pub use clock_gates::add_clock_gates;
pub use ecp5::adapt_to_ecp5;
pub use ecp5_lut_ram::use_lut_memory;
pub use flops::adapt_flops;
pub use ice40::adapt_to_ice40;
pub use layout::{separate_outputs, tie_constants};
pub use luts::{map_ecp5, map_ice40, map_luts};
pub use multipliers::{Multiplier, use_multipliers};
pub use netlist::{Cell, CellKind, Control, Net, Netlist, NetlistPort, Primitive};
