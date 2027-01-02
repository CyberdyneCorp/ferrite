// Products of mixed signs and widths, and by constants.
module multiply(input [4:0] a, input [3:0] b, input signed [4:0] sa, input signed [3:0] sb,
    output [8:0] mul, output signed [8:0] smul, output signed [9:0] mixed, output [4:0] cut,
    output [9:0] by_ten, output signed [8:0] by_minus_three, output [7:0] square);
    assign mul = a * b;
    assign smul = sa * sb;
    assign mixed = sa * $signed({1'b0, b});
    assign cut = a * b;
    assign by_ten = a * 10;
    assign by_minus_three = sa * -3;
    assign square = b * b;
endmodule
