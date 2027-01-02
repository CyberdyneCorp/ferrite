//! Simulates graphs through WebGPU.
//!
//! [`GpuSimulator`] gives the same signatures as the processor. Opening it takes longer than the
//! whole synthesis of a small design, so [`is_worth_it`] estimates whether that pays off.

mod device;
mod estimate;
mod simulator;

pub use device::{Adapter, adapters};
pub use estimate::is_worth_it;
pub use simulator::GpuSimulator;
