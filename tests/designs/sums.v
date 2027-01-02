// Sums of several terms, and choices between sums.
module sums(input clk, input [7:0] a, b, c, input signed [5:0] p, q, input s, t,
            output [7:0] carry, mixed, updown, offset, output [8:0] wide,
            output reg [11:0] total, output compare, output [7:0] shared, twice);
  assign carry = a + b + t;
  assign mixed = a - (b - c) - 8'd3 + {8{t}};
  assign updown = s ? a - b : a + b;
  assign offset = s ? c - a : b - a;
  assign wide = a + b + c;
  always @(posedge clk) total <= s ? 0 : total - p * q + 1;
  wire [7:0] sum = a + b;
  assign shared = sum + c;
  assign twice = sum ^ c;
  assign compare = a + 1 < b + c;
endmodule
