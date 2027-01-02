//! Cells of iCE40 FPGAs.

#![allow(clippy::expect_used, reason = "a failure is the result of the test")]

use std::collections::BTreeSet;

use ferrite_synth::{Netlist, Options, Settings, Target, compile, count_cells, synthesize};

fn build(source: &str) -> Netlist {
    let files = vec![("test.v".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
    let module = compiled.module.expect("the source has no errors");
    let result = synthesize(module, Settings::new(Target::Ice40), &mut |_| {});
    result.expect("the design is valid").netlist
}

fn kinds(source: &str) -> BTreeSet<String> {
    count_cells(&build(source)).into_keys().collect()
}

#[test]
fn flip_flops_have_the_right_type() {
    for (event, body, kind) in [
        ("posedge c", "q <= d;", "SB_DFF"),
        ("negedge c", "q <= d;", "SB_DFFN"),
        ("posedge c", "if (e) q <= d;", "SB_DFFE"),
        ("posedge c", "if (r) q <= 0; else q <= d;", "SB_DFFSR"),
        ("posedge c", "if (r) q <= 255; else q <= d;", "SB_DFFSS"),
        ("posedge c or posedge r", "if (r) q <= 0; else q <= d;", "SB_DFFR"),
        ("posedge c or posedge r", "if (r) q <= 255; else if (e) q <= d;", "SB_DFFES"),
        ("negedge c or posedge r", "if (r) q <= 0; else if (e) q <= d;", "SB_DFFNER"),
    ] {
        let source = format!(
            "module top(input c, r, e, input [7:0] d, output reg [7:0] q);
             always @({event}) {body} endmodule"
        );
        assert_eq!(kinds(&source), BTreeSet::from([kind.to_owned()]), "{event}: {body}");
    }
}

/// A synchronous reset acts only with the enable in this FPGA, so the reset must enable too.
#[test]
fn resets_act_without_the_enable() {
    let source = "module top(input c, r, e, input [7:0] d, output reg [7:0] q);
                  always @(posedge c) if (r) q <= 0; else if (e) q <= d; endmodule";
    let wanted = ["SB_DFFESR", "SB_LUT4"].map(str::to_owned);
    assert_eq!(kinds(source), BTreeSet::from(wanted));
}

/// All flip-flops are 0 at power-on, so one that must be 1 stores the inverse.
#[test]
fn registers_with_one_at_power_on_store_the_inverse() {
    let source = "module top(input c, r, d, output q); reg s = 1; assign q = s;
                  always @(posedge c or posedge r) if (r) s <= 0; else s <= d; endmodule";
    let netlist = build(source);
    assert!(netlist.names.iter().any(|(name, _)| name == "s$inverse"), "{:?}", netlist.names);
    assert!(count_cells(&netlist).contains_key("SB_DFFS"), "the reset value must be inverted too");
}

#[test]
fn adders_are_carry_chains() {
    let source = "module top(input [15:0] a, b, output [15:0] y); assign y = a + b; endmodule";
    let netlist = build(source);
    let counts = count_cells(&netlist);
    // The highest bit has no carry to give away.
    assert_eq!((counts["SB_LUT4"], counts["SB_CARRY"]), (16, 15));
    assert!(netlist.depth <= 4, "{} levels", netlist.depth);
}

/// What only an unused bit of a sum depends on must go, and the bits below it must stay.
#[test]
fn unused_bits_of_a_sum_take_no_cells() {
    let source = "module top(input [15:0] a, b, output [3:0] y); wire [15:0] s = a + b;
                  assign y = s[3:0]; endmodule";
    let counts = count_cells(&build(source));
    assert_eq!((counts["SB_LUT4"], counts["SB_CARRY"]), (4, 3));
}
