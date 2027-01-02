//! Designs without inputs, whose outputs must become the right constants.

#![allow(clippy::expect_used, reason = "a failure is the result of the test")]

use ferrite_synth::{Net, Options, Settings, Target, compile, synthesize};

/// The value of the only output, with the highest bit first.
fn output(source: &str) -> String {
    let files = vec![("test.v".to_owned(), source.to_owned())];
    let compiled = compile(files, &Options { top: None, defines: &[], include: &|_| None });
    let module = compiled.module.expect("the source has no errors");
    let result = synthesize(module, Settings::new(Target::Luts(4)), &mut |_| {})
        .expect("the design is valid");
    let port = &result.netlist.ports[0];
    let digit = |net: &Net| match net {
        Net::Constant(bit) => char::from(b'0' + u8::from(*bit)),
        Net::Wire(_) => '?',
    };
    port.bits.iter().rev().map(digit).collect()
}

/// Icarus Verilog gives the same values.
#[test]
fn writes_that_begin_before_an_ascending_range() {
    for (n, expected) in [(0, "0111"), (1, "0011"), (2, "0001"), (3, "0000")] {
        let source = format!(
            "module top(output reg [0:3] y); reg [3:0] n;
             always @* begin n = {n}; y = 4'b1111; y[n -: 4] = 4'b0000; end endmodule"
        );
        assert_eq!(output(&source), expected, "n = {n}");
    }
}

/// Regression: the whole slice was unknown when it began below the word.
#[test]
fn reads_that_begin_below_the_word() {
    let source = "module top(output [1:0] y); wire [7:0] a = 8'b0000_0011; wire [3:0] n = 1;
                  wire [3:0] part = a[n -: 4]; assign y = part[3:2]; endmodule";
    assert_eq!(output(source), "11");
}

/// Regression: numbers without a size made a complete case look incomplete.
#[test]
fn complete_case_with_unsized_numbers() {
    let source = "module top(output reg [1:0] y); wire [1:0] s = 2;
                  always @* case (s) 0: y = 3; 1: y = 2; 2: y = 1; 3: y = 0; endcase endmodule";
    assert_eq!(output(source), "01");
}

/// Regression: a constant choice of an unknown value took the other value, and kept its logic.
#[test]
fn unknown_values_that_are_chosen_need_no_logic() {
    let source = "module top(output y, input clk, input a);
                  parameter WITH = 0; reg q, r; assign y = q ^ r;
                  always @(posedge clk) begin
                    q <= WITH ? a : 1'bx;
                    if (a) r <= WITH ? 1'bx : 1'b1;
                  end endmodule";
    assert!(!output(source).contains('?'));
}

/// Regression: the digits of a number had to follow its base directly, so no macro could bring them.
#[test]
fn digits_from_macros() {
    let source = "`define TEN 10
                  `define MASK 0a_F
                  `define LETTERS Fe
                  `define SIZED(n) 4'd n
                  module top(output [27:0] y);
                  assign y = {8'd`TEN, 8'h `LETTERS, 8'h`MASK, `SIZED(7)}; endmodule";
    assert_eq!(output(source), "0000101011111110101011110111");
}

/// Regression: in a list, only the first parameter had the type that stands before it.
#[test]
fn parameters_in_a_list_share_their_type() {
    let source = "module top #(parameter [3:0] A = 1, B = 20) (output [7:0] y);
                  assign y = {A, B}; endmodule";
    assert_eq!(output(source), "00010100");
}
