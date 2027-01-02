//! Netlists for ECP5 FPGAs.

#![allow(clippy::expect_used, reason = "a failure is the result of the test")]

use std::collections::BTreeMap;

use ferrite_synth::{
    CellKind, Net, Options, Primitive, Settings, Synthesized, Target, compile, count_cells,
    synthesize,
};

fn map(source: &str) -> Synthesized {
    let files = vec![("test.v".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
    let module = compiled.module.expect("the source has no errors");
    synthesize(module, Settings::new(Target::Ecp5), &mut |_| {}).expect("the design is valid")
}

fn cells(source: &str) -> BTreeMap<String, usize> {
    count_cells(&map(source).netlist)
}

fn primitives<'a>(result: &'a Synthesized, kind: &str) -> Vec<&'a Primitive> {
    let cells = result.netlist.cells.iter().filter_map(|cell| match &cell.kind {
        CellKind::Primitive(cell) => Some(cell),
        _ => None,
    });
    cells.filter(|cell| cell.kind == kind).collect()
}

fn parameter<'a>(cell: &'a Primitive, name: &str) -> &'a str {
    &cell.parameters.iter().find(|(other, _)| *other == name).expect("the parameter is there").1
}

#[test]
fn carry_cells_have_two_bits() {
    let source = "module top(input [15:0] a, b, output [15:0] y); assign y = a + b; endmodule";
    assert_eq!(cells(source), BTreeMap::from([("CCU2C".to_owned(), 8)]));
}

/// A carry cell takes its carry only from another one, so other logic needs a bit to enter.
#[test]
fn carries_enter_through_a_bit() {
    let source =
        "module top(input [6:0] a, b, input c, output [6:0] y); assign y = a + b + c; endmodule";
    let result = map(source);
    let cells = primitives(&result, "CCU2C");
    assert_eq!(cells.len(), 4);
    let input = |cell: &Primitive, pin: &str| {
        cell.inputs.iter().find(|(name, _)| *name == pin).expect("the pin is there").1[0]
    };
    let first = cells.iter().filter(|cell| input(cell, "CIN") == Net::Constant(false));
    assert_eq!(
        first.map(|cell| input(cell, "A0") == input(cell, "B0")).collect::<Vec<_>>(),
        [true]
    );
}

/// Two LUTs and a switch.
#[test]
fn functions_of_five_inputs() {
    let source = "module top(input [4:0] a, output y); assign y = ^a; endmodule";
    assert_eq!(cells(source), BTreeMap::from([("LUT4".to_owned(), 2), ("PFUMX".to_owned(), 1)]));
}

#[test]
fn controls_of_flip_flops() {
    let source = "module top(input clk, rst, en, input [3:0] d, output reg [3:0] q);
                  always @(negedge clk or negedge rst) if (!rst) q <= 15; else if (!en) q <= d; endmodule";
    let result = map(source);
    let flops = primitives(&result, "TRELLIS_FF");
    let expected = [
        ("CLKMUX", "INV"),
        ("CEMUX", "INV"),
        ("LSRMUX", "INV"),
        ("REGSET", "SET"),
        ("SRMODE", "ASYNC"),
    ];
    for (name, value) in expected {
        assert_eq!(parameter(flops[0], name), value, "{name}");
    }
    assert_eq!(result.netlist.cells.len(), 4);
}

/// A flip-flop has one value for power-on and reset. A synchronous reset to another value is logic.
#[test]
fn values_at_power_on() {
    let source = |edge: &str| {
        format!(
            "module top(input clk, rst, d, output reg q); initial q = 1;
             always @(posedge clk{edge}) if (rst) q <= 0; else q <= d; endmodule"
        )
    };
    let result = map(&source(""));
    assert_eq!(result.lost_initial_values, 0);
    assert_eq!(parameter(primitives(&result, "TRELLIS_FF")[0], "REGSET"), "SET");
    assert_eq!(primitives(&result, "LUT4").len(), 1);
    let result = map(&source(" or posedge rst"));
    assert_eq!(result.lost_initial_values, 1);
    assert_eq!(parameter(primitives(&result, "TRELLIS_FF")[0], "REGSET"), "RESET");
}

fn memory(depth: u32, width: u32, rest: &str) -> BTreeMap<String, usize> {
    cells(&format!(
        "module top(input clk, we, input [5:0] w, r, s, input [15:0] d, output [15:0] y, z);
         reg [{}:0] m [0:{}]; {rest} endmodule",
        width - 1,
        depth - 1,
    ))
}

#[test]
fn small_arrays_use_lut_memory() {
    let write = "always @(posedge clk) if (we) m[w] <= d;";
    let one = |rest: &str| format!("{write} assign y = {rest}, z = 0;");
    let count = |cells: BTreeMap<String, usize>| {
        let of = |kind: &str| cells.get(kind).copied().unwrap_or(0);
        (of("TRELLIS_DPR16X4"), of("TRELLIS_FF"))
    };
    assert_eq!(count(memory(16, 16, &one("m[r]"))), (4, 0));
    // One copy for each address, and one bank for 16 elements.
    assert_eq!(count(memory(16, 16, &one("m[r] ^ m[s] ^ m[r]"))), (8, 0));
    assert_eq!(count(memory(40, 16, &one("m[r]"))), (12, 0));
    // Registers are smaller.
    assert_eq!(count(memory(2, 1, &one("m[r]"))), (0, 2));
    // Constants are logic.
    assert_eq!(count(memory(16, 16, "initial m[0] = 1; assign y = m[r], z = 0;")), (0, 0));
}

/// Only the address of a read passes through the cell without a clock. So a write may depend on a read.
#[test]
fn arrays_that_change_their_own_elements() {
    let rest = "always @(posedge clk) if (we) m[w] <= m[w] ^ d; assign y = m[w], z = 0;";
    let cells = memory(16, 16, rest);
    // One LUT for each bit, and one that ignores writes outside of the array.
    assert_eq!((cells["TRELLIS_DPR16X4"], cells["LUT4"]), (4, 17));
}

/// Each multiplier takes operands of 18 bits. Their number is not limited, as the size of the FPGA is unknown.
#[test]
fn products_use_multipliers() {
    let multipliers = |ports: &str, product: &str| {
        let source =
            format!("module top(input {ports}, output [71:0] y); assign y = {product}; endmodule");
        cells(&source).get("MULT18X18D").copied().unwrap_or(0)
    };
    assert_eq!(multipliers("signed [17:0] a, b", "a * b"), 1);
    // One bit more than a multiplier has is cheaper in LUTs.
    assert_eq!(multipliers("[18:0] a, input [17:0] b", "a * b"), 1);
    assert_eq!(multipliers("[35:0] a, b", "a * b"), 4);
    assert_eq!(multipliers("[3:0] a, b", "a * b"), 0);
    let many = "{a[17:0] * b, a[35:18] * b, a[53:36] * b, a[71:54] * b, a[89:72] * b,
                 a[107:90] * b, a[125:108] * b, a[143:126] * b, a[161:144] * b}";
    let source = format!(
        "module top(input [161:0] a, input [17:0] b, output [161:0] y); assign y = {many}; endmodule"
    );
    assert_eq!(cells(&source)["MULT18X18D"], 9);
}

#[test]
fn signs_reach_the_multiplier() {
    let source = "module top(input signed [9:0] a, input [9:0] b, output signed [20:0] y);
                  assign y = a * $signed({1'b0, b}); endmodule";
    let result = map(source);
    let cells = primitives(&result, "MULT18X18D");
    let signed =
        |pin: &str| cells[0].inputs.iter().find(|(name, _)| *name == pin).map(|(_, nets)| nets[0]);
    assert_eq!(signed("SIGNEDA"), Some(Net::Constant(true)));
    assert_eq!(signed("SIGNEDB"), Some(Net::Constant(false)));
}
