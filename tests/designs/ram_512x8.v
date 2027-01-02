// top: ram_512x8
// targets: ice40
// A memory for block RAMs with 512 words of 8 bits. The same clock reaches both ports through different names,
// so a read may meet a write, and gives what was there before.
module ports (
    input wclk, input rclk, input we, input re, input [8:0] wa, input [8:0] ra,
    input [7:0] d, output reg [7:0] q
);
    reg [7:0] store [0:299];
    always @(posedge wclk) if (we) store[wa] <= d;
    always @(posedge rclk) if (re) q <= store[ra];
endmodule

module ram_512x8 (
    input clk, input we, input re, input [8:0] wa, input [8:0] ra,
    input [7:0] d, output [7:0] q
);
    ports memory (clk, clk, we, re, wa, ra, d, q);
endmodule
