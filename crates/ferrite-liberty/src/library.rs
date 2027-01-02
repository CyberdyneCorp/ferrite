//! Cells that the mapper can use.

use std::collections::BTreeMap;

use crate::LibertyError;
use crate::function::truth_table;
use crate::syntax::{Group, Reader};
use crate::timing::{CellTiming, Units, WireLoad};

/// An output that always has the same value.
#[derive(Clone, Debug, PartialEq)]
pub struct Tie {
    /// Name of the cell.
    pub name: String,
    /// Area in the unit of the library.
    pub area: f64,
    /// Name of the output.
    pub output: String,
    /// Its value.
    pub value: bool,
}

/// A cell with one output and no memory.
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    /// Name of the cell.
    pub name: String,
    /// Area in the unit of the library.
    pub area: f64,
    /// Names of the inputs, at most six.
    pub inputs: Vec<String>,
    /// Name of the output.
    pub output: String,
    /// The output for all 64 combinations of six inputs, where bit `i` of the position is input `i`.
    pub table: u64,
}

/// A flip-flop with one data input.
#[derive(Clone, Debug, PartialEq)]
pub struct FlipFlop {
    /// Name of the cell.
    pub name: String,
    /// Area in the unit of the library.
    pub area: f64,
    /// Name of the clock input.
    pub clock: String,
    /// Whether the falling edge stores.
    pub falling: bool,
    /// Name of the data input.
    pub data: String,
    /// Names of the outputs, and whether each is inverted.
    pub outputs: Vec<(String, bool)>,
    /// Input that stores 0 at once, and whether it does so while it is low.
    pub clear: Option<(String, bool)>,
    /// Input that stores 1 at once, and whether it does so while it is low.
    pub preset: Option<(String, bool)>,
    /// Input that lets the clock store data, and whether it does so while it is low.
    pub enable: Option<(String, bool)>,
}

/// A cell that passes a clock only if an input was 1 while the clock was low.
#[derive(Clone, Debug, PartialEq)]
pub struct ClockGate {
    /// Name of the cell.
    pub name: String,
    /// Area in the unit of the library.
    pub area: f64,
    /// Name of the clock input.
    pub clock: String,
    /// Name of the input that lets the clock pass.
    pub enable: String,
    /// Name of the output.
    pub output: String,
}

/// A cell library.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    /// Name of the library.
    pub name: String,
    /// Gates.
    pub gates: Vec<Gate>,
    /// Flip-flops.
    pub flip_flops: Vec<FlipFlop>,
    /// Cells that stop a clock.
    pub clock_gates: Vec<ClockGate>,
    /// Cells that give a constant.
    pub ties: Vec<Tie>,
    /// How long the gates and flip-flops take, by name. Cells without such data are missing.
    pub timing: BTreeMap<String, CellTiming>,
    /// What wires add to a load, if the library says so.
    pub wires: Option<WireLoad>,
}

impl Library {
    /// Reads a library. Cells that it marks `dont_use` are left out, as are those that
    /// `exclude` names.
    ///
    /// # Errors
    ///
    /// When the text is not in the Liberty format.
    pub fn parse(text: &str, exclude: &dyn Fn(&str) -> bool) -> Result<Self, LibertyError> {
        let group = Reader::new(text).file()?;
        let name = group.names.first().map(|&name| name.to_owned()).unwrap_or_default();
        let mut library = Self { name, ..Self::default() };
        let units = Units::new(&group);
        library.wires = WireLoad::of(&group, units);
        for cell in group.groups_of("cell") {
            let Some(name) = cell.names.first() else { continue };
            let forbidden = cell.attribute("dont_use").is_some_and(|value| value == "true");
            if !forbidden && !exclude(name) {
                let known = library.timed_cells();
                library.add_cell(name, cell);
                if library.timed_cells() > known
                    && let Some(timing) = CellTiming::of(cell, &group, units)
                {
                    library.timing.insert((*name).to_owned(), timing);
                }
            }
        }
        Ok(library)
    }

    fn timed_cells(&self) -> usize {
        self.gates.len() + self.flip_flops.len() + self.clock_gates.len()
    }

    fn add_cell(&mut self, name: &str, cell: &Group) {
        let area = cell.attribute("area").and_then(|area| area.parse().ok()).unwrap_or(0.0);
        if let Some(kind) = cell.attribute("clock_gating_integrated_cell") {
            // Others have inputs for tests, or keep the clock high while they stop it.
            if kind == "latch_posedge" {
                self.clock_gates.extend(clock_gate(name, area, cell));
            }
            return;
        }
        let special = ["latch", "statetable", "ff_bank", "bus"];
        if cell.groups.iter().any(|group| special.contains(&group.kind)) {
            return;
        }
        let of_direction = |direction: &'static str| {
            cell.groups_of("pin").filter(move |pin| pin.attribute("direction") == Some(direction))
        };
        let inputs: Vec<String> = of_direction("input")
            .filter_map(|pin| pin.names.first().map(|&name| name.to_owned()))
            .collect();
        let outputs: Vec<&Group> = of_direction("output").collect();
        if inputs.is_empty() {
            self.ties.extend(outputs.iter().filter_map(|pin| tie(name, area, pin)));
            return;
        }
        let mut memories = cell.groups_of("ff");
        match (memories.next(), memories.next()) {
            (Some(memory), None) => {
                self.flip_flops.extend(flip_flop(name, area, memory, &inputs, &outputs));
            }
            (None, _) => self.gates.extend(gate(name, area, inputs, &outputs)),
            _ => {}
        }
    }
}

fn tie(name: &str, area: f64, pin: &Group) -> Option<Tie> {
    let value = match pin.attribute("function")?.trim() {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    Some(Tie { name: name.to_owned(), area, output: (*pin.names.first()?).to_owned(), value })
}

fn clock_gate(name: &str, area: f64, cell: &Group) -> Option<ClockGate> {
    let pin = |role| {
        let mut pins = cell.groups_of("pin").filter(|pin| pin.attribute(role) == Some("true"));
        pins.next()?.names.first().map(|&name| name.to_owned())
    };
    let inputs = cell.groups_of("pin").filter(|pin| pin.attribute("direction") == Some("input"));
    // An input without a known role could not be connected.
    if inputs.count() != 2 {
        return None;
    }
    Some(ClockGate {
        name: name.to_owned(),
        area,
        clock: pin("clock_gate_clock_pin")?,
        enable: pin("clock_gate_enable_pin")?,
        output: pin("clock_gate_out_pin")?,
    })
}

fn gate(name: &str, area: f64, inputs: Vec<String>, outputs: &[&Group]) -> Option<Gate> {
    let [output] = outputs else { return None };
    if output.attribute("three_state").is_some() || inputs.is_empty() || inputs.len() > 6 {
        return None;
    }
    let table = truth_table(output.attribute("function")?, &inputs)?;
    let output = (*output.names.first()?).to_owned();
    Some(Gate { name: name.to_owned(), area, inputs, output, table })
}

/// Finds the input that an expression consists of, and whether it is inverted.
fn single_input(text: &str, inputs: &[String]) -> Option<(String, bool)> {
    inputs.iter().find_map(|input| {
        let one = std::slice::from_ref(input);
        let plain = truth_table(input, one)?;
        let table = truth_table(text, one)?;
        (table == plain || table == !plain).then(|| (input.clone(), table != plain))
    })
}

/// Finds the data input, and the enable if there is one.
fn next_state(
    text: &str,
    inputs: &[String],
    state: &str,
) -> Option<(String, Option<(String, bool)>)> {
    if let Some((data, inverted)) = single_input(text, inputs) {
        return (!inverted).then_some((data, None));
    }
    for data in inputs {
        for enable in inputs.iter().filter(|enable| *enable != data) {
            let names = [data.clone(), enable.clone(), state.to_owned()];
            let Some(table) = truth_table(text, &names) else { continue };
            for (low, wanted) in [(false, "(D & E) | (Q & !E)"), (true, "(D & !E) | (Q & E)")] {
                if truth_table(wanted, &["D", "E", "Q"].map(String::from)) == Some(table) {
                    return Some((data.clone(), Some((enable.clone(), low))));
                }
            }
        }
    }
    None
}

fn flip_flop(
    name: &str,
    area: f64,
    memory: &Group,
    inputs: &[String],
    outputs: &[&Group],
) -> Option<FlipFlop> {
    let (clock, falling) = single_input(memory.attribute("clocked_on")?, inputs)?;
    let states = [*memory.names.first()?, *memory.names.get(1)?].map(str::to_owned);
    let (data, enable) = next_state(memory.attribute("next_state")?, inputs, &states[0])?;
    let control = |attribute| match memory.attribute(attribute) {
        None => Some(None),
        Some(text) => single_input(text, inputs).map(Some),
    };
    let (clear, preset) = (control("clear")?, control("preset")?);
    let controls = [&clear, &preset, &enable].into_iter().flatten().count();
    // An input without a known role could not be connected.
    if 2 + controls != inputs.len() {
        return None;
    }
    let outputs: Vec<(String, bool)> = outputs
        .iter()
        .filter_map(|pin| {
            let (state, inverted) = single_input(pin.attribute("function")?, &states)?;
            Some(((*pin.names.first()?).to_owned(), inverted != (state == states[1])))
        })
        .collect();
    (!outputs.is_empty()).then(|| FlipFlop {
        name: name.to_owned(),
        area,
        clock,
        falling,
        data,
        outputs,
        clear,
        preset,
        enable,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = r#"
/* A comment */
library ("demo") {
  time_unit : "1ns";
  lu_table_template (t) { index_1 ("1, 2"); }
  cell ("nand2") {
    area : 3.5;
    pin ("A") { direction : "input"; capacitance : 0.1; }
    pin ("B") { direction : "input"; }
    pin ("Y") {
      direction : "output"; function : "(!A) | (!B)";
      timing () { related_pin : "A"; cell_rise (t) { values ("1, 2", \
        "3, 4"); } }
    }
  }
  cell (slow) { dont_use : true; area : 1;
    pin (A) { direction : input; } pin (Y) { direction : output; function : "A"; } }
  cell (dffr) {
    area : 20;
    ff ("IQ", "IQN") { clocked_on : "!CK"; next_state : "D"; clear : "!RB"; }
    pin (CK) { direction : input; clock : true; }
    pin (D) { direction : input; }
    pin (RB) { direction : input; }
    pin (Q) { direction : output; function : "IQ"; }
    pin (QN) { direction : output; function : "IQN"; }
  }
  cell (dffe) {
    ff (IQ, IQN) { clocked_on : "CK"; next_state : "(D&!EN) | (IQ&EN)"; }
    pin (CK) { direction : input; }
    pin (D) { direction : input; }
    pin (EN) { direction : input; }
    pin (Q) { direction : output; function : "IQ"; }
  }
  cell (scan) {
    ff (IQ, IQN) { clocked_on : "CK"; next_state : "SE ? SI : D"; }
    pin (CK) { direction : input; }
    pin (Q) { direction : output; function : "IQ"; }
  }
  cell (icg) {
    area : 17; clock_gating_integrated_cell : "latch_posedge";
    pin (CK) { direction : input; clock_gate_clock_pin : "true"; }
    pin (E) { direction : input; clock_gate_enable_pin : true; }
    pin (G) { direction : output; clock_gate_out_pin : true; state_function : "CK * M0"; }
  }
  cell (icg_scan) {
    area : 20; clock_gating_integrated_cell : "latch_posedge";
    pin (CK) { direction : input; clock_gate_clock_pin : true; }
    pin (E) { direction : input; clock_gate_enable_pin : true; }
    pin (SE) { direction : input; }
    pin (G) { direction : output; clock_gate_out_pin : true; }
  }
}
"#;

    #[test]
    fn reads_gates_and_flip_flops() {
        let library = Library::parse(TEXT, &|_| false).unwrap();
        assert_eq!(library.name, "demo");
        let [gate] = &library.gates[..] else { unreachable!("one gate can be used") };
        assert_eq!((gate.name.as_str(), gate.area), ("nand2", 3.5));
        assert_eq!(gate.table & 0xf, 0b0111);
        let [flop, enabled] = &library.flip_flops[..] else { unreachable!("two can be used") };
        assert!(flop.falling);
        assert_eq!(flop.clear, Some(("RB".into(), true)));
        assert_eq!((enabled.data.as_str(), &enabled.enable), ("D", &Some(("EN".into(), true))));
        assert_eq!(flop.outputs, [("Q".into(), false), ("QN".into(), true)]);
        let [gate] = &library.clock_gates[..] else { unreachable!("one can be used") };
        let pins = [&gate.name, &gate.clock, &gate.enable, &gate.output].map(String::as_str);
        assert_eq!(pins, ["icg", "CK", "E", "G"]);
    }

    #[test]
    fn leaves_out_cells_by_name() {
        let library = Library::parse(TEXT, &|name| name.starts_with("nand")).unwrap();
        assert!(library.gates.is_empty());
    }

    #[test]
    fn reports_the_line_of_a_problem() {
        let error = Library::parse("library (a) {\n cell (b) {\n", &|_| false).unwrap_err();
        assert_eq!(error.line, 3);
        assert!(Library::parse("", &|_| false).is_err());
    }
}
