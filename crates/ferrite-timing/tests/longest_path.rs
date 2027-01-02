//! Longest paths in small netlists, with delays that are easy to add up.

#![allow(clippy::unwrap_used, reason = "a failure is the result of the test")]

use ferrite_ir::Direction;
use ferrite_liberty::Library;
use ferrite_map::{Cell, CellKind, Net, Netlist, NetlistPort};
use ferrite_timing::{Conditions, Report, analyze};

/// An inverter that takes 1 ns to fall and 2 ns to rise, and 10 ns more for each pF, and a flip-flop that takes
/// 3 ns and needs its input 0.5 ns before the clock.
const LIBRARY: &str = r#"
library ("steps") {
  time_unit : "1ns";
  capacitive_load_unit (1.0, "pf");
  lu_table_template ("load") {
    variable_1 : "input_net_transition";
    variable_2 : "total_output_net_capacitance";
    index_1 ("0, 1"); index_2 ("0, 1");
  }
  cell ("inv") {
    area : 1;
    pin ("A") {
      direction : "input"; capacitance : 0.1; fall_capacitance : 0.1; rise_capacitance : 0.2;
    }
    pin ("Y") {
      direction : "output"; function : "!A"; max_capacitance : 0.35;
      timing () {
        related_pin : "A"; timing_sense : "negative_unate";
        cell_fall ("load") { values ("1, 11", "1, 11"); }
        cell_rise ("load") { values ("2, 12", "2, 12"); }
        fall_transition ("load") { values ("0, 0", "0, 0"); }
        rise_transition ("load") { values ("0, 0", "0, 0"); }
      }
    }
  }
  cell ("dff") {
    area : 4;
    ff ("IQ", "IQN") { clocked_on : "CLK"; next_state : "D"; }
    pin ("CLK") { direction : "input"; clock : "true"; capacitance : 0; }
    pin ("D") {
      direction : "input"; capacitance : 0;
      timing () {
        related_pin : "CLK"; timing_type : "setup_rising";
        fall_constraint ("scalar") { values ("0.5"); }
        rise_constraint ("scalar") { values ("0.25"); }
      }
    }
    pin ("Q") {
      direction : "output"; function : "IQ";
      timing () {
        related_pin : "CLK"; timing_type : "rising_edge"; timing_sense : "non_unate";
        cell_fall ("scalar") { values ("3"); }
        cell_rise ("scalar") { values ("3"); }
        fall_transition ("scalar") { values ("0"); }
        rise_transition ("scalar") { values ("0"); }
      }
    }
  }
}
"#;

fn library() -> Library {
    Library::parse(LIBRARY, &|_| false).unwrap()
}

fn cell(kind: &str, inputs: &[(&str, u32)], output: (&str, u32)) -> Cell {
    let inputs = inputs.iter().map(|(name, wire)| ((*name).into(), Net::Wire(*wire))).collect();
    let output = (output.0.into(), Net::Wire(output.1));
    Cell {
        name: format!("c{output:?}"),
        kind: CellKind::Library { cell: kind.into(), inputs, output },
    }
}

fn inverter(from: u32, to: u32) -> Cell {
    cell("inv", &[("A", from)], ("Y", to))
}

/// Wire 0 is the clock, or the input if there is none. The last wire is the output.
fn netlist(cells: Vec<Cell>, wires: u32) -> Netlist {
    let port = |name: &str, direction, wire| NetlistPort {
        name: name.to_owned(),
        direction,
        offset: 0,
        ascending: false,
        bits: vec![Net::Wire(wire)],
    };
    let ports = vec![port("in", Direction::Input, 0), port("out", Direction::Output, wires - 1)];
    Netlist { ports, cells, wires, ..Netlist::default() }
}

fn report(netlist: &Netlist, output_load: f32) -> Report {
    analyze(netlist, &library(), Conditions { output_load, period: None, max_readers: None })
        .unwrap()
}

fn assert_close(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-4, "{a} is not {b}");
}

#[test]
fn inverters_take_turns_to_rise_and_fall() {
    // The cells are not in the order of the signals.
    let netlist = netlist(vec![inverter(1, 2), inverter(0, 1)], 3);
    let report = report(&netlist, 0.0);
    // The first one rises with a load of 0.2 pF in 4 ns, and the second one falls in 1 ns. The other way takes
    // 1 + 1 and 2 ns.
    assert_close(report.period, 5.0);
    let steps: Vec<_> =
        report.path.iter().map(|step| (step.cell, step.wire, step.rising)).collect();
    assert_eq!(steps, [(None, 0, false), (Some(1), 1, true), (Some(0), 2, false)]);
    assert_close(report.path[1].load, 0.2);
}

#[test]
fn outputs_have_a_load() {
    let netlist = netlist(vec![inverter(0, 1)], 2);
    assert_close(report(&netlist, 0.3).period, 5.0);
    assert_eq!(report(&netlist, 0.3).overloaded, 0);
    assert_eq!(report(&netlist, 0.4).overloaded, 1);
    // Four inverters with 0.2 pF each.
    assert_close(Conditions::new(&library()).output_load, 0.8);
}

#[test]
fn registers_start_and_end_paths() {
    let flop = cell("dff", &[("CLK", 0), ("D", 2)], ("Q", 1));
    let netlist = netlist(vec![flop, inverter(1, 2)], 3);
    let report = report(&netlist, 0.0);
    // 3 ns for the flip-flop, 2 ns to rise and 0.25 ns before the clock. Falling needs 3 + 1 + 0.5 ns.
    assert_close(report.period, 5.25);
    assert_close(report.setup, 0.25);
    assert_eq!(report.end, Some(0));
    assert_eq!(report.path.first().unwrap().cell, Some(0));
}

#[test]
fn nothing_is_reported_without_data_or_with_a_loop() {
    let unknown = netlist(vec![cell("other", &[("A", 0)], ("Y", 1))], 2);
    let conditions = Conditions { output_load: 0.0, period: None, max_readers: None };
    assert_eq!(analyze(&unknown, &library(), conditions), None);
    let circle = netlist(vec![inverter(1, 2), inverter(2, 1)], 3);
    assert_eq!(analyze(&circle, &library(), conditions), None);
}
