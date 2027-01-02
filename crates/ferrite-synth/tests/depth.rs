//! Designs that must not become deeper.

#![allow(clippy::expect_used, reason = "a failure is the result of the test")]

use ferrite_synth::{Options, Settings, Target, compile, synthesize};

/// Regression: all cuts but one were chosen by area, which made the results one level deeper.
#[test]
fn multipliers_stay_shallow() {
    for (width, inputs, deepest) in [(8, 4, 9), (8, 5, 7), (8, 6, 6), (16, 6, 8)] {
        let source = format!(
            "module top(input [{width}-1:0] a, b, output [2*{width}-1:0] y); assign y = a * b;
             endmodule"
        );
        let files = vec![("test.v".to_owned(), source)];
        let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
        let module = compiled.module.expect("the source has no errors");
        let result = synthesize(module, Settings::new(Target::Luts(inputs)), &mut |_| {})
            .expect("the design is valid");
        let depth = result.netlist.depth;
        assert!(depth <= deepest, "{width} bits: {depth} levels of LUTs with {inputs} inputs");
    }
}
