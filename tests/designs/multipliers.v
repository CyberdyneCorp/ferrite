// top: multipliers
// targets: ice40up ecp5
// Products for the multipliers of an FPGA, small enough to be proven.
module multipliers (
    input [7:0] a, input [7:0] b, input [33:0] wide, input [3:0] few,
    output [15:0] plain, output [9:0] short, output [37:0] split, output [15:0] constant,
    output [15:0] chained
);
    assign plain = a * b;
    // Only the low bits of the result are in use.
    assign short = a * b;
    // Three parts, of which the last has two bits.
    assign split = wide * few;
    assign constant = a * 8'd183;
    // The result of one is an operand of the next.
    assign chained = (a[3:0] * b[6:0]) * few;
endmodule
