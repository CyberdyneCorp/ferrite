// Arrays, which become registers.
module memories(input clk, we, input [2:0] wa, ra, rb, input [5:0] wd, input [1:0] be,
    output [5:0] qa, output reg [5:0] qb, output bit_out);
    reg [5:0] mem [0:7];
    reg [5:0] bytes [1:6];
    assign qa = mem[ra];
    always @(posedge clk) begin
        if (we) mem[wa] <= wd;
        qb <= bytes[rb];
        if (be[0]) bytes[wa][2:0] <= wd[2:0];
        if (be[1]) bytes[wa][5:3] <= wd[5:3];
    end
    assign bit_out = mem[ra][rb];
endmodule
