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
