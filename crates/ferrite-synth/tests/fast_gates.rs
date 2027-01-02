//! Gates that are chosen for their delay.

#![allow(clippy::unwrap_used, reason = "a failure is the result of the test")]

use ferrite_synth::{Library, Options, Settings, Target, compile, count_cells, synthesize};

/// A gate whose delay does not depend on the load or the slope.
fn gate(name: &str, area: u32, delay: f32, inputs: &[&str], function: &str) -> String {
    let pins = inputs
        .iter()
        .map(|pin| format!("pin ({pin}) {{ direction : input; capacitance : 0.001; }}"));
    let pins: String = pins.collect();
    let arcs = inputs.iter().map(|pin| {
        let table = |kind: &str, value: f32| format!("{kind} (scalar) {{ values (\"{value}\"); }}");
        let tables = [
            table("cell_rise", delay),
            table("cell_fall", delay),
            table("rise_transition", 0.01),
            table("fall_transition", 0.01),
        ];
        format!("timing () {{ related_pin : \"{pin}\"; {} }}", tables.concat())
    });
    let arcs: String = arcs.collect();
    format!(
        "cell ({name}) {{ area : {area}; {pins}
            pin (Y) {{ direction : output; function : \"{function}\"; {arcs} }} }}"
    )
}

fn uses_wide_gate(delay: f32) -> bool {
    let text = [
        gate("inv", 1, 0.1, &["A"], "!A"),
        gate("nand2", 2, 0.1, &["A", "B"], "!(A & B)"),
        gate("and4", 3, delay, &["A", "B", "C", "D"], "A & B & C & D"),
    ];
    let text = format!("library (test) {{ {} }}", text.concat());
    let library = Library::parse(&text, &|_| false).unwrap();
    let source = "module top(input a, b, c, d, output y); assign y = a & b & c & d; endmodule";
    let options = Options { top: None, defines: &[], include: &|_| None };
    let module = compile(vec![("top.v".to_owned(), source.to_owned())], &options).module.unwrap();
    let settings = Settings::new(Target::Cells(&library));
    let result = synthesize(module, settings, &mut |_| {}).unwrap();
    count_cells(&result.netlist).contains_key("and4")
}

#[test]
fn a_slow_gate_is_not_used_on_the_longest_path() {
    // Four steps of 0.1 ns do the same.
    assert!(uses_wide_gate(0.3));
    assert!(!uses_wide_gate(0.9));
}
