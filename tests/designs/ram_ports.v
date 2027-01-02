// top: ram_ports
// targets: ice40 ecp5
// Memories with the kinds of ports that decide how a write meets a read.

module ram_ports (
    input clk, input other, input we, input re, input [1:0] lanes,
    input [7:0] wa, input [7:0] ra, input [5:0] rb,
    input [15:0] d,
    output reg [7:0] apart, output reg [15:0] masked, output reg [15:0] second,
    output reg [7:0] single, output reg [7:0] constant, output reg [3:0] part,
    output reg [7:0] partial
);
    // Two clocks, which meet at any time.
    reg [7:0] crossing [0:63];
    always @(posedge clk) if (we) crossing[wa[5:0]] <= d[7:0];
    always @(posedge other) if (re) apart <= crossing[ra[5:0]];

    // Bytes with enables of their own, and two read ports.
    reg [15:0] bytes [0:63];
    always @(posedge clk) begin
        if (lanes[0]) bytes[wa[5:0]][7:0] <= d[7:0];
        if (lanes[1]) bytes[wa[5:0]][15:8] <= d[15:8];
        masked <= bytes[ra[5:0]];
        if (re) second <= bytes[rb];
    end

    // One port that either writes or reads, so no write has to wait.
    reg [7:0] shared [0:127];
    always @(posedge clk)
        if (we) shared[wa[6:0]] <= d[7:0];
        else single <= shared[wa[6:0]];

    // Nothing writes this one.
    reg [7:0] rom [0:255];
    integer i;
    initial for (i = 0; i < 256; i = i + 1) rom[i] = i * i + (i >> 3);
    always @(posedge clk) if (re) constant <= rom[ra];

    // Starts with known values, and reads only some of the bits.
    reg [7:0] known [0:39];
    integer j;
    initial for (j = 0; j < 40; j = j + 1) known[j] = 7 * j;
    always @(posedge clk) begin
        case (lanes)
            0: known[wa[5:0]] <= d[7:0];
            1: known[wa[5:0]] <= ~d[7:0];
            2: if (we) known[wa[5:0]][3:0] <= d[11:8];
        endcase
        part <= known[ra[5:0]][5:2];
    end

    // Only some bits are ever written, and the others keep what they start with.
    reg [7:0] halves [31:0];
    integer k;
    initial for (k = 0; k < 32; k = k + 1) halves[k] = 5 * k;
    always @(posedge clk) begin
        if (we) halves[wa[4:0]][4:2] <= d[2:0];
        partial <= halves[ra[4:0]];
    end
endmodule
