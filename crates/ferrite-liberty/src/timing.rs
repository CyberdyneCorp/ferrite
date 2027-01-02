//! How long cells take. Times are in nanoseconds and loads in picofarads.

use crate::syntax::Group;

/// Factors from the units of a library to those used here.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Units {
    time: f32,
    load: f32,
}

impl Units {
    pub(crate) fn new(library: &Group) -> Self {
        let time = library.attribute("time_unit").and_then(|text| {
            let split = text.find(|c: char| c.is_ascii_alphabetic())?;
            let unit = match &text[split..] {
                "ns" => 1.0,
                "ps" => 1e-3,
                _ => return None,
            };
            Some(text[..split].trim().parse::<f32>().ok()? * unit)
        });
        let load = library.attribute("capacitive_load_unit").and_then(|text| {
            let (number, unit) = text.split_once(',')?;
            let unit = match unit.trim_matches([' ', '"']) {
                "pf" => 1.0,
                "ff" => 1e-3,
                _ => return None,
            };
            Some(number.trim().parse::<f32>().ok()? * unit)
        });
        Self { time: time.unwrap_or(1.0), load: load.unwrap_or(1.0) }
    }
}

/// Values over one or two others, for example delays over the slope of the input and the load.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    first: Vec<f32>,
    second: Vec<f32>,
    /// A row for each entry of `first`.
    values: Vec<f32>,
}

impl Table {
    /// A table from its axes. Returns `None` if the number of values does not fit them.
    #[must_use]
    pub fn new(first: Vec<f32>, second: Vec<f32>, values: Vec<f32>) -> Option<Self> {
        let fits = values.len() == first.len().max(1) * second.len().max(1);
        fits.then_some(Self { first, second, values })
    }

    /// The value between the entries, or along the line of the last two outside of the table.
    #[must_use]
    pub fn at(&self, first: f32, second: f32) -> f32 {
        self.between(place(&self.first, first), place(&self.second, second))
    }

    fn between(&self, (row, down): (usize, f32), (column, right): (usize, f32)) -> f32 {
        let width = self.second.len().max(1);
        let in_row = |row: usize| {
            let value = self.values[row * width + column];
            match right {
                0.0 => value,
                _ => value + (self.values[row * width + column + 1] - value) * right,
            }
        };
        let value = in_row(row);
        if down == 0.0 { value } else { value + (in_row(row + 1) - value) * down }
    }

    fn of(group: &Group, kind: &str, library: &Group, units: [f32; 3]) -> Option<Self> {
        let table = group.groups_of(kind).next()?;
        let name = table.names.first();
        let template =
            library.groups_of("lu_table_template").find(|template| template.names.first() == name);
        let axis = |key: &str, unit: f32| {
            let text = table.attribute(key).or_else(|| template?.attribute(key));
            text.map_or_else(|| Some(Vec::new()), |text| numbers(text, unit))
        };
        // Loads and the slope of the signal itself come second here.
        let swapped =
            template.and_then(|template| template.attribute("variable_1")).is_some_and(|name| {
                ["total_output_net_capacitance", "constrained_pin_transition"].contains(&name)
            });
        let [first_unit, second_unit, value_unit] = units;
        let values = numbers(table.attribute("values")?, value_unit)?;
        if !swapped {
            return Self::new(axis("index_1", first_unit)?, axis("index_2", second_unit)?, values);
        }
        let (second, first) = (axis("index_1", second_unit)?, axis("index_2", first_unit)?);
        let (height, width) = (first.len().max(1), second.len().max(1));
        if values.len() != height * width {
            return None;
        }
        let turned = (0..height * width).map(|at| values[at % width * height + at / width]);
        Self::new(first, second, turned.collect())
    }
}

/// The entry of an axis below a value, and how far the value is on the way to the next one.
fn place(axis: &[f32], value: f32) -> (usize, f32) {
    if axis.len() < 2 {
        return (0, 0.0);
    }
    let at = axis.partition_point(|&entry| entry <= value).clamp(1, axis.len() - 1) - 1;
    (at, (value - axis[at]) / (axis[at + 1] - axis[at]))
}

fn numbers(text: &str, unit: f32) -> Option<Vec<f32>> {
    let between = |byte: &u8| byte.is_ascii_whitespace() || b",\"\\".contains(byte);
    let parts = text.as_bytes().split(between).filter(|part| !part.is_empty());
    parts.map(|part| number(part).map(|number| number * unit)).collect()
}

/// Libraries have millions of digits, nearly all in numbers like `-0.0123456789`, which this reads several times as
/// fast as the general way.
fn number(text: &[u8]) -> Option<f32> {
    let digits = text.strip_prefix(b"-").unwrap_or(text);
    let (mut value, mut places) = (0u64, None);
    for &byte in digits {
        match byte {
            b'0'..=b'9' if digits.len() <= 18 => value = value * 10 + u64::from(byte - b'0'),
            b'.' if places.is_none() => {
                places = Some(0);
                continue;
            }
            _ => return std::str::from_utf8(text).ok()?.parse().ok(),
        }
        places = places.map(|places| places + 1);
    }
    let value = (value as f64 / 10f64.powi(places.unwrap_or(0))) as f32;
    Some(if digits.len() < text.len() { -value } else { value })
}

/// How an output follows an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sense {
    /// It rises when the input rises.
    Same,
    /// It falls when the input rises.
    Opposite,
    /// Either may happen.
    Any,
}

/// The way from an input to the output.
#[derive(Clone, Debug, PartialEq)]
pub struct Arc {
    /// Number of the input.
    pub input: usize,
    /// Name of the output.
    pub output: String,
    /// How the output follows. For the clock of a flip-flop, either may happen.
    pub sense: Sense,
    /// Delays over the slope of the input and the load, for a falling and a rising output.
    pub delay: [Table; 2],
    /// The slopes of the output, in the same way.
    pub slope: [Table; 2],
}

impl Arc {
    /// Delay and slope of a falling or rising output, for the slope of the input and the load.
    #[must_use]
    pub fn at(&self, edge: usize, slope: f32, load: f32) -> (f32, f32) {
        let (delay, output) = (&self.delay[edge], &self.slope[edge]);
        let (row, column) = (place(&delay.first, slope), place(&delay.second, load));
        // Nearly all libraries use the same axes for both, and finding the place takes most of the time.
        let same = delay.first == output.first && delay.second == output.second;
        let output = if same { output.between(row, column) } else { output.at(slope, load) };
        (delay.between(row, column), output)
    }
}

/// How long an input must be stable before the clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// Number of the input.
    pub input: usize,
    /// Times over the slopes of the clock and the input, for a falling and a rising input.
    pub time: [Table; 2],
}

/// An input with its load.
#[derive(Clone, Debug, PartialEq)]
pub struct PinLoad {
    /// Name of the input.
    pub name: String,
    /// Its capacitance for a falling and a rising signal.
    pub load: [f32; 2],
}

/// The timing of a cell.
#[derive(Clone, Debug, PartialEq)]
pub struct CellTiming {
    /// The inputs.
    pub inputs: Vec<PinLoad>,
    /// Ways to the outputs. An input may have several, of which the slowest counts.
    pub arcs: Vec<Arc>,
    /// Times that inputs need before the clock.
    pub checks: Vec<Check>,
    /// The largest load of each output that has a limit.
    pub limits: Vec<(String, f32)>,
}

impl CellTiming {
    pub(crate) fn of(cell: &Group, library: &Group, units: Units) -> Option<Self> {
        let pins = |direction: &'static str| {
            cell.groups_of("pin").filter(move |pin| pin.attribute("direction") == Some(direction))
        };
        let number = |pin: &Group, key: &str| pin.attribute(key)?.parse::<f32>().ok();
        let mut inputs = Vec::new();
        for pin in pins("input") {
            let both = number(pin, "capacitance");
            let load = |key| Some(number(pin, key).or(both)? * units.load);
            let load = [load("fall_capacitance")?, load("rise_capacitance")?];
            inputs.push(PinLoad { name: (*pin.names.first()?).to_owned(), load });
        }
        let place = |group: &Group| {
            let name = group.attribute("related_pin")?;
            inputs.iter().position(|input| input.name == name)
        };
        let Units { time, load } = units;
        let pair = |group: &Group, [fall, rise]: [&str; 2], axes: [f32; 3]| {
            Some([Table::of(group, fall, library, axes)?, Table::of(group, rise, library, axes)?])
        };
        let (mut arcs, mut limits, mut checks) = (Vec::new(), Vec::new(), Vec::new());
        for pin in pins("output") {
            let output = *pin.names.first()?;
            limits.extend(
                number(pin, "max_capacitance").map(|limit| (output.to_owned(), limit * load)),
            );
            for way in pin.groups_of("timing") {
                let sense = match (way.attribute("timing_type"), way.attribute("timing_sense")) {
                    (Some("rising_edge" | "falling_edge"), _) => Sense::Any,
                    (Some("combinational") | None, Some("positive_unate")) => Sense::Same,
                    (Some("combinational") | None, Some("negative_unate")) => Sense::Opposite,
                    (Some("combinational") | None, _) => Sense::Any,
                    _ => continue,
                };
                let axes = [time, load, time];
                arcs.push(Arc {
                    input: place(way)?,
                    output: output.to_owned(),
                    sense,
                    delay: pair(way, ["cell_fall", "cell_rise"], axes)?,
                    slope: pair(way, ["fall_transition", "rise_transition"], axes)?,
                });
            }
        }
        for (input, pin) in pins("input").enumerate() {
            for check in pin.groups_of("timing") {
                let kind = check.attribute("timing_type").unwrap_or("");
                if kind.starts_with("setup_") {
                    let time =
                        pair(check, ["fall_constraint", "rise_constraint"], [time, time, time])?;
                    checks.push(Check { input, time });
                }
            }
        }
        (!arcs.is_empty()).then_some(Self { inputs, arcs, checks, limits })
    }
}

/// An estimate of what wires add to a load.
#[derive(Clone, Debug, PartialEq)]
pub struct WireLoad {
    /// Load for each unit of length.
    capacitance: f32,
    /// What each further input adds to the length behind the last entry.
    slope: f32,
    /// Lengths for numbers of inputs, in order.
    lengths: Vec<(f32, f32)>,
}

impl WireLoad {
    pub(crate) fn of(library: &Group, units: Units) -> Option<Self> {
        let name = library.attribute("default_wire_load")?;
        let mut models = library.groups_of("wire_load");
        let model = models.find(|model| model.names.first().is_some_and(|other| *other == name))?;
        let number = |key| model.attribute(key)?.parse::<f32>().ok();
        let entries = model.attributes.iter().filter(|(key, _)| *key == "fanout_length");
        let lengths = entries.map(|(_, text)| {
            let [inputs, length, ..] = numbers(text, 1.0)?[..] else { return None };
            Some((inputs, length))
        });
        let mut lengths = lengths.collect::<Option<Vec<_>>>()?;
        lengths.sort_by(|a, b| a.0.total_cmp(&b.0));
        (!lengths.is_empty()).then_some(Self {
            capacitance: number("capacitance")? * units.load,
            slope: number("slope")?,
            lengths,
        })
    }

    /// The load of a wire that reaches some inputs.
    #[must_use]
    pub fn load(&self, inputs: usize) -> f32 {
        let inputs = inputs as f32;
        let at = self.lengths.partition_point(|entry| entry.0 < inputs);
        let length = match (at.checked_sub(1).map(|at| self.lengths[at]), self.lengths.get(at)) {
            (Some(below), Some(above)) => {
                let share = (inputs - below.0) / (above.0 - below.0);
                below.1 + (above.1 - below.1) * share
            }
            (Some(last), None) => last.1 + (inputs - last.0) * self.slope,
            (None, Some(first)) => first.1,
            (None, None) => 0.0,
        };
        if inputs == 0.0 { 0.0 } else { length * self.capacitance }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_go_on_along_their_last_line() {
        let axis = |list: &[f32]| list.to_vec();
        let table =
            Table::new(axis(&[1.0, 2.0]), axis(&[0.0, 10.0]), axis(&[0.0, 10.0, 5.0, 25.0]));
        let table = table.unwrap();
        assert!((table.at(1.0, 5.0) - 5.0).abs() < 1e-6);
        assert!((table.at(1.5, 10.0) - 17.5).abs() < 1e-6);
        assert!((table.at(2.0, 20.0) - 45.0).abs() < 1e-6);
        assert!((table.at(0.0, 0.0) + 5.0).abs() < 1e-6);
        assert!(Table::new(axis(&[1.0, 2.0]), Vec::new(), axis(&[1.0])).is_none());
    }

    #[test]
    fn numbers_come_in_several_forms() {
        let text = "\"1, -0.5\", \\\n \"1e-3, .25, 12345678901234567890, 7.\"";
        let expected = [1.0, -0.5, 1e-3, 0.25, 1.234_567_9e19, 7.0];
        assert_eq!(numbers(text, 1.0).unwrap(), expected);
        assert!(numbers("1, x", 1.0).is_none() && numbers("1.2.3", 1.0).is_none());
    }

    #[test]
    fn wires_get_longer_with_each_input() {
        let wires =
            WireLoad { capacitance: 0.5, slope: 3.0, lengths: vec![(1.0, 4.0), (3.0, 8.0)] };
        let loads: Vec<f32> = [0, 1, 2, 3, 5].map(|inputs| wires.load(inputs)).to_vec();
        assert_eq!(loads, [0.0, 2.0, 3.0, 4.0, 7.0]);
    }
}
