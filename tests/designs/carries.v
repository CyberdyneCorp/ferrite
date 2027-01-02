// Sums whose operands are constant, missing or late, and sums that feed themselves bit by bit.
module carries(input clk, s, input [7:0] a, b, output [8:0] wide, output [7:0] with_carry, up, down, shifted,
               output [7:0] feeds, output [4:0] middle, output [7:0] chosen, output reg [7:0] count = 8'hfe,
               output [15:0] both, output same);
  assign wide = a + b;
  assign with_carry = a + b + s;
  assign up = a + 1, down = a - 1;
  assign shifted = {a[4:0], 3'b0} + b;
  // Each bit of this sum depends on the bit below only.
  assign feeds = a + {feeds[6:0], s};
  wire [7:0] sum = (a ^ b) + {b[3:0], a[7:4]};
  assign middle = sum[6:2];
  assign chosen = s ? a + 8'h55 : b - a;
  always @(posedge clk) if (count == a) count <= 0; else count <= count + 3;
  assign both = {a, b} - {wide[7:0], up};
  assign same = (a + b) == (b + a);
endmodule
