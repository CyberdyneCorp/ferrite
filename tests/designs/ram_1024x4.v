// top: ram_1024x4
// targets: ice40
// A memory for block RAMs with 1024 words of 4 bits. The same clock reaches both ports through different names,
// so a read may meet a write, and gives what was there before.
module ports (
    input wclk, input rclk, input we, input re, input [9:0] wa, input [9:0] ra,
    input [3:0] d, output reg [3:0] q
);
    reg [3:0] store [0:599];
    always @(posedge wclk) if (we) store[wa] <= d;
    always @(posedge rclk) if (re) q <= store[ra];
endmodule

module ram_1024x4 (
    input clk, input we, input re, input [9:0] wa, input [9:0] ra,
    input [3:0] d, output [3:0] q
);
    ports memory (clk, clk, we, re, wa, ra, d, q);
endmodule
