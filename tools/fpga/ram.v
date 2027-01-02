// 2048 words of 16 bits with a write enable for each byte, to compare block RAM after placement.
module ram (
    input clk, input we, input re, input [1:0] bytes,
    input [10:0] write_address, input [10:0] read_address,
    input [15:0] data, output reg [15:0] result
);
    reg [15:0] store [0:2047];
    always @(posedge clk) begin
        if (we) begin
            if (bytes[0]) store[write_address][7:0] <= data[7:0];
            if (bytes[1]) store[write_address][15:8] <= data[15:8];
        end
        if (re) result <= store[read_address];
    end
endmodule
