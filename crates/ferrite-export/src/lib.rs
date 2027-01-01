//! Writes mapped designs as text.

mod json;
mod verilog;

pub use json::write_json;
pub use verilog::{VerilogError, write_verilog};
