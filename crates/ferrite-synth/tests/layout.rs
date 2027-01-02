//! Netlists for placement and routing.

#![allow(clippy::unwrap_used, reason = "a failure is the result of the test")]

use ferrite_synth::{
    Library, Options, Settings, SynthError, Target, compile, synthesize, write_verilog,
};

const GATES: &str = r#"
  cell (inv) { area : 1; pin (A) { direction : input; } pin (Y) { direction : output; function : "!A"; } }
  cell (and2) { area : 2; pin (A) { direction : input; } pin (B) { direction : input; }
    pin (Y) { direction : output; function : "A & B"; } }
  cell (dff) { area : 5; ff (IQ, IQN) { clocked_on : "C"; next_state : "D"; }
    pin (C) { direction : input; } pin (D) { direction : input; }
    pin (Q) { direction : output; function : "IQ"; } }
"#;
const LAYOUT: &str = r#"
  cell (buffer) { area : 2; pin (A) { direction : input; } pin (Y) { direction : output; function : "A"; } }
  cell (tie) { area : 1; pin (H) { direction : output; function : "1"; }
    pin (L) { direction : output; function : "0"; } }
"#;

/// The register `state` drives two outputs, `held` is a register and an output, and `low` is constant.
const SOURCE: &str = "module top(input clk, a, b, output both, again, first, second, through, low,
        output reg [1:0] held);
    reg state;
    always @(posedge clk) begin state <= a & b; held <= {a, b}; end
    assign both = a & ~b, again = a & ~b, first = state, second = state, through = a, low = 0;
endmodule";

fn verilog(cells: &str, for_layout: bool) -> Result<String, SynthError> {
    let library = Library::parse(&format!("library (test) {{ {cells} }}"), &|_| false).unwrap();
    let options = Options { top: None, defines: &[], include: &|_| None };
    let module = compile(vec![("top.v".to_owned(), SOURCE.to_owned())], &options).module.unwrap();
    let settings = Settings { for_layout, ..Settings::new(Target::Cells(&library)) };
    let result = synthesize(module, settings, &mut |_| {})?;
    Ok(write_verilog(&result.netlist).unwrap())
}

#[test]
fn every_output_has_a_cell_of_its_own() {
    let text = verilog(&format!("{GATES}{LAYOUT}"), true).unwrap();
    assert!(!text.contains("assign") && !text.contains("1'b"), "{text}");
    // `first`, `second`, `through`, and one of `both` and `again`.
    assert_eq!(text.matches("  buffer ").count(), 4, "{text}");
    assert_eq!(text.matches("  tie ").count(), 1, "{text}");
    for output in [".Q(held[0])", ".Q(held[1])", ".L(low)", ".Q(state)"] {
        assert!(text.contains(output), "{output} is missing in {text}");
    }
}

#[test]
fn other_netlists_get_no_cells_for_it() {
    let text = verilog(GATES, false).unwrap();
    for line in ["assign first = state;", "assign through = a;", "assign low = 1'b0;"] {
        assert!(text.contains(line), "{line} is missing in {text}");
    }
    assert!(text.contains(".Q(held[0])") && !text.contains("assign held"), "{text}");
}

#[test]
fn a_library_without_such_cells_is_an_error() {
    let message = |cells: &str| verilog(cells, true).unwrap_err().to_string();
    assert!(message(GATES).contains("no buffer"));
    let buffer = &LAYOUT[..LAYOUT.find("cell (tie)").unwrap()];
    assert!(message(&format!("{GATES}{buffer}")).contains("no cell for constants"));
}

/// Regression: a register had no name if only its inverse had a wire.
#[test]
fn registers_that_exist_only_inverted_have_a_name() {
    let cells = r#"
      cell (inv) { area : 1; pin (A) { direction : input; } pin (Y) { direction : output; function : "!A"; } }
      cell (nand2) { area : 2; pin (A) { direction : input; } pin (B) { direction : input; }
        pin (Y) { direction : output; function : "!(A & B)"; } }
      cell (dffr) { area : 5; ff (IQ, IQN) { clocked_on : "C"; next_state : "D"; clear : "!R"; }
        pin (C) { direction : input; } pin (D) { direction : input; } pin (R) { direction : input; }
        pin (Q) { direction : output; function : "IQ"; } }"#;
    let library = Library::parse(&format!("library (test) {{ {cells} }}"), &|_| false).unwrap();
    let source = "module top(input c, r, d, output q); reg held; assign q = ~held;
        always @(posedge c or negedge r) if (!r) held <= 1; else held <= d; endmodule";
    let options = Options { top: None, defines: &[], include: &|_| None };
    let module = compile(vec![("top.v".to_owned(), source.to_owned())], &options).module.unwrap();
    let result = synthesize(module, Settings::new(Target::Cells(&library)), &mut |_| {}).unwrap();
    let names = &result.netlist.names;
    assert!(names.iter().any(|(name, _)| name == "held$inverse"), "{names:?}");
}
