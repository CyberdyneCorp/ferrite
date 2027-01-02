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

const PORTS: &str = "input c, we, re, input [1:0] lanes, input [8:0] wa, ra, input [15:0] d";

/// Number of block RAMs and flip-flops of a module with the ports above.
fn memory_cells(output: &str, body: &str) -> (usize, usize) {
    let source = format!("module top({PORTS}, output reg {output}); {body} endmodule");
    let cells = count_cells(&build(&source));
    let count =
        |kind: &str| cells.iter().filter(|(name, _)| name.starts_with(kind)).map(|c| *c.1).sum();
    (count("SB_RAM40_4K"), count("SB_DFF"))
}

#[test]
fn memories_use_block_ram() {
    // A write that waits needs 1 + 8 + 9 bits, and the read 1 + 8.
    let plain =
        "reg [7:0] m [0:511]; always @(posedge c) begin if (we) m[wa] <= d; q <= m[ra]; end";
    assert_eq!(memory_cells("[7:0] q", plain), (1, 27));
    // Nothing waits if a write never meets a read, or if its result does not matter.
    let apart = "reg [7:0] m [0:511]; always @(posedge c) if (we) m[wa] <= d; else q <= m[wa];";
    assert_eq!(memory_cells("[7:0] q", apart), (1, 0));
    let any = format!("(* no_rw_check *) {plain}");
    assert_eq!(memory_cells("[7:0] q", &any), (1, 0));
    let wire = "reg [7:0] m [0:511]; wire [7:0] r = m[wa];
                always @(posedge c) if (we) m[wa] <= d; else q <= r;";
    assert_eq!(memory_cells("[7:0] q", wire), (1, 0));
    let rom =
        "reg [7:0] m [0:511]; integer i; initial for (i = 0; i < 512; i = i + 1) m[i] = i * 3;
               always @(posedge c) q <= m[ra];";
    assert_eq!(memory_cells("[7:0] q", rom), (1, 0));
    let wide = "(* no_rw_check *) reg [15:0] m [0:511];
                always @(posedge c) begin if (we) m[wa] <= d; q <= m[ra]; end";
    assert_eq!(memory_cells("[15:0] q", wide), (2, 0));
}

/// The block RAM reads what the address register gets next, and a write at that moment is forwarded.
#[test]
fn reads_may_follow_an_address_register() {
    let register = "reg [7:0] m [0:511]; reg [8:0] a, b;
                    always @(posedge c) begin if (we) m[wa] <= d; a <= ra; if (re) b <= ra; end";
    // One register tells where the last write went, and 8 what it was. `a` is not needed any more.
    let one = format!("{register} always @* q = m[a];");
    assert_eq!(memory_cells("[7:0] q", &one), (1, 9));
    // Another port shares what was written, and `b` is needed to keep its value.
    let two = format!("{register} always @* q = m[a] ^ m[b];");
    assert_eq!(memory_cells("[7:0] q", &two), (2, 19));
    let rom = "reg [7:0] m [0:511]; reg [8:0] a; integer i;
               initial for (i = 0; i < 512; i = i + 1) m[i] = i * 3;
               always @(posedge c) a <= ra; always @* q = m[a];";
    assert_eq!(memory_cells("[7:0] q", rom), (1, 0));
    // The cell could not show element 0 at power-on.
    let starts = rom.replace("integer i;", "integer i; initial a = 0;");
    assert_eq!(memory_cells("[7:0] q", &starts).0, 0);
}

/// What a block RAM cannot do stays in flip-flops.
#[test]
fn other_memories_stay_registers() {
    for (body, flops) in [
        // Read at any time.
        (
            "reg [7:0] m [0:63]; always @(posedge c) if (we) m[wa[5:0]] <= d; always @* q = m[ra[5:0]];",
            512,
        ),
        // The address changes with another edge than the array.
        (
            "reg [7:0] m [0:63]; reg [5:0] a; always @(posedge c) if (we) m[wa[5:0]] <= d;
          always @(negedge c) a <= ra; always @* q = m[a];",
            518,
        ),
        // The result has a reset.
        (
            "reg [7:0] m [0:63]; always @(posedge c) begin if (we) m[wa[5:0]] <= d;
          if (re) q <= 0; else q <= m[ra[5:0]]; end",
            520,
        ),
        // Two elements are written at once.
        (
            "reg [7:0] m [0:63]; always @(posedge c) begin if (we) m[wa[5:0]] <= d;
          if (re) m[ra[5:0]] <= d; q <= m[ra[5:0]]; end",
            520,
        ),
        // Too small to be worth a cell.
        (
            "reg [7:0] m [0:15]; always @(posedge c) begin if (we) m[wa[3:0]] <= d; q <= m[ra[3:0]]; end",
            136,
        ),
    ] {
        assert_eq!(memory_cells("[7:0] q", body), (0, flops), "{body}");
    }
}

/// Two names of one clock do not make the ports independent.
#[test]
fn clocks_are_compared_behind_names() {
    let source =
        "module ports(input a, b, we, input [5:0] wa, ra, input [7:0] d, output reg [7:0] q);
                      reg [7:0] m [0:63];
                      always @(posedge a) if (we) m[wa] <= d;
                      always @(posedge b) q <= m[ra];
                  endmodule
                  module top(input c, we, input [5:0] wa, ra, input [7:0] d, output [7:0] q);
                      ports p(c, c, we, wa, ra, d, q);
                  endmodule";
    let netlist = build(source);
    assert!(netlist.names.iter().any(|(name, _)| name == "p.q[0]$forward"), "{:?}", netlist.names);
}

/// Cells of each kind for the UltraPlus.
fn cells_with_multipliers(source: &str) -> std::collections::BTreeMap<String, usize> {
    let files = vec![("test.v".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
    let module = compiled.module.expect("the source has no errors");
    let result = synthesize(module, Settings::new(Target::Ice40Up), &mut |_| {});
    count_cells(&result.expect("the design is valid").netlist)
}

#[test]
fn products_use_multipliers() {
    let count = |ports: &str, product: &str| {
        let source =
            format!("module top(input {ports}, output [63:0] y); assign y = {product}; endmodule");
        let cells = cells_with_multipliers(&source);
        let of = |kind: &str| cells.get(kind).copied().unwrap_or(0);
        (of("SB_MAC16"), of("SB_LUT4"))
    };
    assert_eq!(count("[15:0] a, b", "a * b"), (1, 0));
    assert_eq!(count("signed [15:0] a, b", "a * b"), (1, 0));
    assert_eq!(count("[31:0] a, b", "a * b").0, 4);
    // A product of few bits is no work for a multiplier.
    assert_eq!(count("[3:0] a, b", "a * b").0, 0);
    // Only three parts reach the low half of the result.
    assert_eq!(count("[31:0] a, b", "{32'd0, a * b}").0, 3);
}

/// The FPGA has eight. Products that would need more of them stay in LUTs.
#[test]
fn multipliers_are_limited() {
    let source = "module top(input [159:0] a, b, output [319:0] y); genvar i;
                  generate for (i = 0; i < 10; i = i + 1) begin : g
                      assign y[32 * i +: 32] = a[16 * i +: 16] * b[16 * i +: 16];
                  end endgenerate endmodule";
    assert_eq!(cells_with_multipliers(source)["SB_MAC16"], 8);
}

/// An array that is only read for a product is still in use.
#[test]
fn products_read_memories() {
    let source = "module top(input c, we, input [5:0] a, input [15:0] d, output [31:0] y);
                  reg [15:0] m [0:63]; always @(posedge c) if (we) m[a] <= d;
                  assign y = m[a] * d; endmodule";
    let cells = cells_with_multipliers(source);
    assert_eq!((cells["SB_MAC16"], cells["SB_DFFE"]), (1, 1024));
}

/// Logic can run through a multiplier, so a loop through one is an error as well.
#[test]
fn loops_through_multipliers_are_errors() {
    let source =
        "module top(input [7:0] a, output [15:0] y); assign y = a * (y[7:0] ^ a); endmodule";
    let files = vec![("test.v".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
    let module = compiled.module.expect("the source has no errors");
    let error = synthesize(module, Settings::new(Target::Ice40Up), &mut |_| {}).unwrap_err();
    assert!(error.to_string().contains("combinational loop"), "{error}");
}

/// The other iCE40 FPGAs have no multipliers.
#[test]
fn products_without_multipliers() {
    let source = "module top(input [15:0] a, b, output [31:0] y); assign y = a * b; endmodule";
    let files = vec![("test.v".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
    let module = compiled.module.expect("the source has no errors");
    let result = synthesize(module, Settings::new(Target::Ice40), &mut |_| {});
    let cells = count_cells(&result.expect("the design is valid").netlist);
    assert!(!cells.contains_key("SB_MAC16"));
}
