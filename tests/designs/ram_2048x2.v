// top: ram_2048x2
// targets: ice40
// A memory for block RAMs with 2048 words of 2 bits. The same clock reaches both ports through different names,
// so a read may meet a write, and gives what was there before.
module ports (
    input wclk, input rclk, input we, input re, input [10:0] wa, input [10:0] ra,
    input [1:0] d, output reg [1:0] q
);
    reg [1:0] store [0:1099];
    always @(posedge wclk) if (we) store[wa] <= d;
    always @(posedge rclk) if (re) q <= store[ra];
endmodule

module ram_2048x2 (
    input clk, input we, input re, input [10:0] wa, input [10:0] ra,
    input [1:0] d, output [1:0] q
);
    ports memory (clk, clk, we, re, wa, ra, d, q);
endmodule
