// top: lut_memory
// Small arrays for the LUT memory of an FPGA, read at any time and with any address.
module lut_memory (
    input clk, we, other_clk, input [1:0] bytes, input [5:0] wa, ra, rb, input [15:0] d, input [3:0] n,
    output [15:0] a, b, sum, output [6:0] odd, output [4:0] starts, output [7:0] changed, output few, output [3:0] falling,
    output reg [6:0] stored
);
    // Three cells deep, and the last one is not full.
    reg [15:0] words [0:41];
    // An address can depend on what the same array gives.
    assign a = words[ra], b = words[rb ^ words[ra][5:0]], sum = words[wa] + 1;
    always @(posedge clk) if (we) begin
        if (bytes[0]) words[wa][7:0] <= d[7:0];
        if (bytes[1]) words[wa][15:8] <= d[15:8];
    end
    // Elements that do not start at 0, and a read that a register stores.
    reg [6:0] shifted [3:12];
    assign odd = shifted[ra[3:0]];
    always @(posedge other_clk) shifted[wa[3:0]] <= d[6:0];
    always @(posedge clk) if (bytes[1]) stored <= shifted[rb[3:0]];
    // Values at power-on.
    reg [4:0] known [0:15];
    integer i;
    initial for (i = 0; i < 16; i = i + 1) known[i] = i * 7 + 3;
    assign starts = known[n];
    always @(posedge clk) if (bytes[0]) known[wa[3:0]] <= d[4:0];
    // A write that depends on the element it changes.
    reg [7:0] counts [0:15];
    assign changed = counts[n];
    always @(posedge clk) if (we) counts[n] <= counts[n] + d[7:0];
    // Too small for a cell.
    reg pair [0:1];
    assign few = pair[n[0]];
    always @(posedge clk) pair[n[1]] <= d[0];
    // The cells of Ferrite store with the rising edge, so this one becomes registers.
    reg [3:0] late [0:7];
    assign falling = late[n[2:0]];
    always @(negedge clk) late[wa[2:0]] <= d[3:0];
endmodule
