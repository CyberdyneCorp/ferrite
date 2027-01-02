// not for: ecp5
// Registers with a value at power-on, with every kind of reset and enable.
module power_on(input clk, arst, rst, en, input [3:0] d, output [3:0] plain, async, sync, gated, both, falling,
                output reg [3:0] count);
  reg [3:0] a = 4'b1010, b = 4'b0110, c = 4'b0011, e = 4'b1100, f = 4'b1001, g = 4'b0101;
  always @(posedge clk) a <= d;
  always @(posedge clk or posedge arst) if (arst) b <= 4'b1100; else if (en) b <= d;
  always @(posedge clk) if (rst) c <= 4'b0101; else if (en) c <= d ^ c;
  always @(posedge clk) if (en) begin if (rst) e <= 4'b1010; else e <= d; end
  always @(posedge clk or negedge arst)
    if (!arst) f <= 4'b0011; else if (rst) f <= 4'b0110; else if (!en) f <= d + f;
  always @(negedge clk) if (!rst) g <= 4'b1001; else if (!en) g <= ~g;
  initial count = 4'hf;
  always @(posedge clk) count <= count - 1;
  assign plain = a, async = b, sync = c, gated = e, both = f, falling = ~g;
endmodule
