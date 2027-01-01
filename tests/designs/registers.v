// Kinds of registers: edges, resets, enables and partial writes.
module registers(input clk, rst, rst2, input [3:0] en, input [7:0] d, input [2:0] at,
    output reg [7:0] plain, sync_rst, both, fall, parts, bit_write, output reg [7:0] hold,
    output reg [0:7] up, output reg [11:4] offset, output reg [3:0] mixed);
    reg [7:0] t;
    always @(posedge clk) plain <= d;
    always @(posedge clk) if (rst) sync_rst <= 8'h3c; else if (en[0]) sync_rst <= d;
    always @(posedge clk) if (en[1]) both <= rst ? 0 : d;
    always @(negedge clk) if (en == 3) fall <= fall + d; else if (en == 5) fall <= ~d;
    always @(posedge clk) begin
        if (en[2]) parts[3:0] <= d[3:0];
        if (en[3]) parts[7:4] <= d[7:4];
    end
    always @(posedge clk) if (en[0]) bit_write[at] <= d[0];
    always @(posedge clk or posedge rst2)
        if (rst2) hold[3:0] <= 4'h9;
        else hold[3:0] <= d[3:0];
    always @(posedge clk or negedge rst) if (~rst) hold[7:4] <= 0; else if (en[1]) hold[7:4] <= d[7:4];
    always @(posedge clk) begin up[at] <= en[0]; up[0:1] <= d[1:0]; end
    always @(posedge clk) if (en[3]) offset[at + 4 -: 2] <= d[1:0];
    always @(posedge clk) begin
        t = d + 1;
        if (en[0]) t = t ^ 8'hf0;
        mixed <= t[7:4] + t[3:0];
    end
endmodule
