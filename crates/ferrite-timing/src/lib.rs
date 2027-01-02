//! Finds out how fast a netlist of library cells is, with the tables of the library.
//!
//! Every signal has a time and a slope for its falling and for its rising edge. The slowest way to each counts,
//! also if no input of the design can ever use it. The clock reaches all flip-flops at once, without a slope.

mod analysis;
mod buffers;
mod design;
mod families;
mod improve;
mod slacks;

pub use analysis::{Report, Step, analyze};
pub use improve::{Improvement, improve};

use ferrite_liberty::Library;

/// What is assumed outside of the design. Inputs change at the clock edge, without a slope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conditions {
    /// The load of each output in picofarads. The estimate for the wire comes on top.
    pub output_load: f32,
    /// The period of the clock that is enough, in nanoseconds. `None` for the shortest one.
    pub period: Option<f32>,
    /// How many cells one signal may drive, at least 2. `None` if only the load counts. Clocks may drive any number.
    pub max_readers: Option<usize>,
}

impl Conditions {
    /// Each output drives as much as four of the smallest inverters.
    #[must_use]
    pub fn new(library: &Library) -> Self {
        let inverters =
            library.gates.iter().filter(|gate| gate.inputs.len() == 1 && gate.table & 0b11 == 0b01);
        let sizes = inverters.filter_map(|gate| {
            let [fall, rise] = library.timing.get(&gate.name)?.inputs.first()?.load;
            Some((gate.area, fall.max(rise)))
        });
        let smallest = sizes.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        Self {
            output_load: 4.0 * smallest.map_or(0.0, |(_, load)| load),
            period: None,
            max_readers: None,
        }
    }
}
