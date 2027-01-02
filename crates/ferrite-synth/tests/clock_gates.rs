//! Clocks that stop for registers that keep their values.

#![allow(clippy::unwrap_used, reason = "a failure is the result of the test")]

use ferrite_synth::{
    Library, MapError, Options, Settings, SynthError, Synthesized, Target, compile, count_cells,
    synthesize, write_verilog,
};

const TINY: &str = include_str!("../../../tests/liberty/tiny.lib");

fn run(source: &str, library: &str, clock_gates: Option<usize>) -> Result<Synthesized, SynthError> {
    let library = Library::parse(library, &|_| false).unwrap();
    let options = Options { top: None, defines: &[], include: &|_| None };
    let module = compile(vec![("top.v".to_owned(), source.to_owned())], &options).module.unwrap();
    let settings = Settings { clock_gates, ..Settings::new(Target::Cells(&library)) };
    synthesize(module, settings, &mut |_| {})
}

fn count(result: &Synthesized, cell: &str) -> usize {
    count_cells(&result.netlist).get(cell).copied().unwrap_or(0)
}

/// Eight bits with one enable, two with another, and one without.
const GROUPS: &str = "module top(input clk, a, b, input [7:0] d, output reg [7:0] q,
        output reg [1:0] r, output reg s);
    always @(posedge clk) begin if (a) q <= d; if (b) r <= d[1:0]; s <= a; end
endmodule";

#[test]
fn registers_with_one_enable_share_a_gate() {
    let plain = run(GROUPS, TINY, None).unwrap();
    assert_eq!(count(&plain, "ICG"), 0);
    let gated = run(GROUPS, TINY, Some(4)).unwrap();
    assert_eq!(count(&gated, "ICG"), 1);
    assert!(gated.netlist.area < plain.netlist.area);
    let all = run(GROUPS, TINY, Some(1)).unwrap();
    assert_eq!(count(&all, "ICG"), 2);
    // No register needs logic for its enable now.
    assert_eq!(count(&all, "MUX2") + count(&all, "DFFE"), 0);
}

#[test]
fn a_synchronous_reset_lets_the_clock_pass() {
    let source = "module top(input clk, rst, en, input [3:0] d, output reg [3:0] q);
        always @(posedge clk) if (rst) q <= 0; else if (en) q <= d;
    endmodule";
    let text = write_verilog(&run(source, TINY, Some(4)).unwrap().netlist).unwrap();
    let gate = text.lines().find(|line| line.contains("ICG")).unwrap();
    // The enable is `rst | en`, and so not the port itself.
    assert!(!gate.contains(".E(en)") && gate.contains(".CP(clk)"), "{gate}");
}

#[test]
fn a_falling_edge_gets_an_inverted_clock() {
    let source = "module top(input clk, en, input [3:0] d, output reg [3:0] q);
        always @(negedge clk) if (en) q <= d;
    endmodule";
    let text = write_verilog(&run(source, TINY, Some(4)).unwrap().netlist).unwrap();
    let gate = text.lines().find(|line| line.contains("ICG")).unwrap();
    assert!(!gate.contains(".CP(clk)") && text.contains(".A(clk)"), "{text}");
}

#[test]
fn a_library_without_gates_is_an_error() {
    let library = TINY.replace("clock_gating_integrated_cell : \"latch_posedge\";", "");
    let error = run(GROUPS, &library, Some(4)).unwrap_err();
    assert_eq!(error, SynthError::Map(MapError::NoClockGate));
}
