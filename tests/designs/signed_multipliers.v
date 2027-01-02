// top: signed_multipliers
// targets: ice40up ecp5
// Products of signed numbers for the multipliers of an FPGA, small enough to be proven.
module signed_multipliers (
    input clk, input [6:0] a, input signed [5:0] c, input signed [5:0] d, input signed [16:0] deep,
    input signed [2:0] low, input signed [6:0] e,
    output signed [11:0] both, output signed [12:0] mixed, output signed [19:0] split,
    output signed [63:0] extended, output reg [13:0] total, output signed [12:0] more,
    output signed [9:0] last
);
    assign both = c * d;
    // One operand is signed, and the other is not.
    assign mixed = c * $signed({1'b0, a});
    // Two parts for operands of 16 bits, and one for 18.
    assign split = deep * low;
    // The result fills many more bits than the product has.
    assign extended = c * e;
    always @(posedge clk) total <= total + c * d;
    assign more = e * c;
    assign last = e * low;
endmodule
