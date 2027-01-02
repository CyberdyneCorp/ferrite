//! Buffers and stronger cells.

#![allow(clippy::unwrap_used, reason = "a failure is the result of the test")]

use ferrite_ir::Direction;
use ferrite_liberty::Library;
use ferrite_map::{Cell, CellKind, Net, Netlist, NetlistPort};
use ferrite_timing::{Conditions, analyze, improve};

/// A cell with one input. Its delay is 0.1 ns and the load times the resistance.
fn cell(name: &str, function: &str, [area, load, resistance, limit]: [f32; 4]) -> String {
    let sense = if function == "A" { "positive_unate" } else { "negative_unate" };
    let delays = format!("\"0.1, {}\"", 0.1 + resistance);
    format!(
        r#"cell ("{name}") {{ area : {area};
        pin ("A") {{ direction : "input"; capacitance : {load}; }}
        pin ("Y") {{ direction : "output"; function : "{function}"; max_capacitance : {limit};
          timing () {{ related_pin : "A"; timing_sense : "{sense}";
            cell_fall ("load") {{ values ({delays}); }}
            cell_rise ("load") {{ values ({delays}); }}
            fall_transition ("scalar") {{ values ("0"); }}
            rise_transition ("scalar") {{ values ("0"); }} }} }} }}
        "#
    )
}

fn library() -> Library {
    let cells = [
        cell("inv_1", "!A", [1.0, 0.01, 10.0, 0.2]),
        cell("inv_4", "!A", [3.0, 0.04, 2.5, 0.8]),
        cell("buf_2", "A", [2.0, 0.01, 5.0, 0.4]),
    ];
    let text = format!(
        r#"library ("sizes") {{ time_unit : "1ns"; capacitive_load_unit (1, "pf");
        lu_table_template ("load") {{ variable_1 : "total_output_net_capacitance"; index_1 ("0, 1"); }}
        {} }}"#,
        cells.concat()
    );
    Library::parse(&text, &|_| false).unwrap()
}

/// An inverter that drives `readers` others, whose outputs are those of the design.
fn fan(readers: u32) -> Netlist {
    let port = |name: &str, direction, bits: Vec<Net>| NetlistPort {
        name: name.to_owned(),
        direction,
        offset: 0,
        ascending: false,
        bits,
    };
    let inverter = |from, to| {
        let inputs = vec![("A".into(), Net::Wire(from))];
        let kind =
            CellKind::Library { cell: "inv_1".into(), inputs, output: ("Y".into(), Net::Wire(to)) };
        Cell { name: format!("c{to}"), kind }
    };
    let outputs = (2..2 + readers).map(Net::Wire).collect();
    let mut cells = vec![inverter(0, 1)];
    cells.extend((2..2 + readers).map(|wire| inverter(1, wire)));
    Netlist {
        ports: vec![
            port("in", Direction::Input, vec![Net::Wire(0)]),
            port("out", Direction::Output, outputs),
        ],
        cells,
        wires: 2 + readers,
        ..Netlist::default()
    }
}

fn names(netlist: &Netlist) -> Vec<&str> {
    let name = |cell: &Cell| match &cell.kind {
        CellKind::Library { cell, .. } => cell.to_string(),
        _ => String::new(),
    };
    let known = ["inv_1", "inv_4", "buf_2"];
    netlist
        .cells
        .iter()
        .map(|cell| *known.iter().find(|known| **known == name(cell)).unwrap())
        .collect()
}

const CONDITIONS: Conditions = Conditions { output_load: 0.01, period: None, max_readers: None };

#[test]
fn buffers_share_a_large_load() {
    let library = library();
    let mut netlist = fan(500);
    let before = analyze(&netlist, &library, CONDITIONS).unwrap();
    assert_eq!(before.overloaded, 1);
    let improvement = improve(&mut netlist, &library, CONDITIONS).unwrap();
    let after = analyze(&netlist, &library, CONDITIONS).unwrap();
    assert!(after.period < before.period / 10.0, "{} and {}", before.period, after.period);
    assert_eq!(after.overloaded, 0);
    assert_eq!(
        names(&netlist).iter().filter(|name| **name == "buf_2").count(),
        improvement.buffers
    );
    // Each output still follows the input through two inverters and any number of buffers.
    let driver = |wire: Net| {
        netlist.cells.iter().find_map(|cell| match &cell.kind {
            CellKind::Library { cell, inputs, output } if output.1 == wire => {
                Some((cell.starts_with("inv"), inputs[0].1))
            }
            _ => None,
        })
    };
    for &bit in &netlist.ports[1].bits {
        let (mut wire, mut inverters) = (bit, 0);
        while let Some((inverts, next)) = driver(wire) {
            inverters += u32::from(inverts);
            wire = next;
        }
        assert_eq!((wire, inverters), (Net::Wire(0), 2));
    }
}

#[test]
fn only_critical_cells_become_stronger() {
    let mut netlist = fan(3);
    improve(
        &mut netlist,
        &library(),
        Conditions { output_load: 0.01, period: None, max_readers: None },
    )
    .unwrap();
    assert_eq!(names(&netlist), ["inv_4", "inv_1", "inv_1", "inv_1"]);
    assert!((netlist.area - 6.0).abs() < 1e-6);
}

#[test]
fn a_load_limit_counts_more_than_speed() {
    // The load of the outputs is too large for the smallest inverter.
    let mut netlist = fan(1);
    let conditions = Conditions { output_load: 0.3, period: Some(100.0), max_readers: None };
    improve(&mut netlist, &library(), conditions).unwrap();
    assert_eq!(names(&netlist), ["inv_1", "inv_4"]);
    assert_eq!(analyze(&netlist, &library(), conditions).unwrap().overloaded, 0);
}

#[test]
fn outputs_that_share_a_signal_get_buffers() {
    let mut netlist = fan(1);
    netlist.ports[1].bits = vec![Net::Wire(2); 100];
    improve(&mut netlist, &library(), CONDITIONS).unwrap();
    assert_eq!(analyze(&netlist, &library(), CONDITIONS).unwrap().overloaded, 0);
    assert!(names(&netlist).contains(&"buf_2"));
}

/// The largest number of inputs of cells that one signal reaches, and the most buffers between an output and the input.
fn shape(netlist: &Netlist) -> (usize, usize) {
    let cells = netlist.cells.iter().filter_map(|cell| match &cell.kind {
        CellKind::Library { cell, inputs, output } => Some((&**cell, inputs[0].1, output.1)),
        _ => None,
    });
    let cells: Vec<_> = cells.collect();
    let readers = |wire| cells.iter().filter(|(_, input, _)| *input == wire).count();
    let most = cells.iter().map(|(_, _, output)| readers(*output)).max().unwrap();
    let depth = netlist.ports[1].bits.iter().map(|&bit| {
        let (mut wire, mut buffers) = (bit, 0);
        while let Some((cell, input, _)) = cells.iter().find(|(_, _, output)| *output == wire) {
            buffers += usize::from(cell.starts_with("buf"));
            wire = *input;
        }
        buffers
    });
    (most, depth.max().unwrap())
}

#[test]
fn trees_are_shallow_and_keep_the_limit_of_readers() {
    let mut netlist = fan(500);
    let conditions = Conditions { output_load: 0.01, period: None, max_readers: Some(5) };
    improve(&mut netlist, &library(), conditions).unwrap();
    let (most, depth) = shape(&netlist);
    assert!(most <= 5, "{most} readers");
    // Three levels of five reach 125 groups of four.
    assert!(depth <= 4, "{depth} buffers in a row");
}

#[test]
fn time_to_spare_makes_cells_smaller() {
    let mut netlist = fan(500);
    let area = |period, netlist: &mut Netlist| {
        improve(netlist, &library(), Conditions { output_load: 0.01, period, max_readers: None })
            .unwrap();
        netlist.area
    };
    let fast = area(None, &mut netlist);
    assert!(area(Some(1000.0), &mut fan(500)) < fast);
}

#[test]
fn a_long_period_needs_no_stronger_cells() {
    let mut netlist = fan(3);
    let conditions = Conditions { output_load: 0.01, period: Some(5.0), max_readers: None };
    let improvement = improve(&mut netlist, &library(), conditions).unwrap();
    assert_eq!((improvement.buffers, improvement.resized), (0, 0));
}
