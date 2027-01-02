//! Designs that must not become deeper.

#![allow(clippy::expect_used, reason = "a failure is the result of the test")]

use ferrite_synth::{Library, Options, Settings, Target, compile, synthesize};

fn depth(source: &str, target: Target<'_>) -> u32 {
    let files = vec![("test.v".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
    let module = compiled.module.expect("the source has no errors");
    let result = synthesize(module, Settings::new(target), &mut |_| {});
    result.expect("the design is valid").netlist.depth
}

/// Regression: all cuts but one were chosen by area, which made the results one level deeper.
#[test]
fn multipliers_stay_shallow() {
    for (width, inputs, deepest) in [(8, 4, 9), (8, 5, 7), (8, 6, 6), (16, 6, 8)] {
        let source = format!(
            "module top(input [{width}-1:0] a, b, output [2*{width}-1:0] y); assign y = a * b;
             endmodule"
        );
        let found = depth(&source, Target::Luts(inputs));
        assert!(found <= deepest, "{width} bits: {found} levels of LUTs with {inputs} inputs");
    }
}

/// Regression: cells were chosen for area only, whatever depth that gave.
#[test]
fn cells_stay_shallow() {
    let library = Library::parse(include_str!("../../../tests/liberty/tiny.lib"), &|_| false)
        .expect("the library is valid");
    let source = "module top(input [7:0] a, b, output [15:0] y); assign y = a * b; endmodule";
    let found = depth(source, Target::Cells(&library));
    assert!(found <= 20, "{found} cells");
}

/// Regression: a loop that looks for an entry became a chain as long as the loop.
#[test]
fn loops_that_search_stay_shallow() {
    let source = "module top(input [31:0] hit, input [255:0] words, output reg [7:0] y);
                  integer i;
                  always @* begin y = 0;
                    for (i = 0; i < 32; i = i + 1) if (hit[i]) y = words[8*i +: 8]; end
                  endmodule";
    let found = depth(source, Target::Luts(4));
    assert!(found <= 7, "{found} levels");
}

/// Regression: arms shared the logic only if all of their bits were equal.
#[test]
fn arms_that_agree_in_a_bit_share_its_logic() {
    let source = "module top(input [2:0] s, input a, b, output reg [7:0] y);
                  always @* case (s)
                    0: y = {7'd1, a}; 1: y = {7'd2, a}; 2: y = {7'd4, a}; 3: y = {7'd8, a};
                    4: y = {7'd16, b}; 5: y = {7'd32, b}; 6: y = {7'd64, b}; 7: y = {7'd0, b};
                  endcase endmodule";
    let files = vec![("test.v".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
    let module = compiled.module.expect("the source has no errors");
    let result =
        synthesize(module, Settings { sweep: None, ..Settings::new(Target::Luts(4)) }, &mut |_| {});
    // One LUT for each bit, as the lowest one is `s[2] ? b : a`.
    assert_eq!(result.expect("the design is valid").netlist.cells.len(), 8);
}
