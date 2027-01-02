//! Covers logic with LUTs or with the cells of a library.
//!
//! [`CutSet`] finds small pieces of logic below every node. [`map_luts`] and [`map_cells`] both
//! choose from these pieces.

mod cells;
mod cuts;
mod flops;
mod luts;
mod matching;
mod netlist;
mod truth;

pub use cells::{MapError, map_cells};
pub use cuts::{Cut, CutSet};
pub use flops::adapt_flops;
pub use luts::map_luts;
pub use netlist::{Cell, CellKind, Control, Net, Netlist, NetlistPort};
