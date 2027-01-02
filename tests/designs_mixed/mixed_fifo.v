// A module that is used from VHDL, with parameters and a memory.
module mixed_fifo #(parameter WIDTH = 8, parameter LOG = 2, parameter [WIDTH-1:0] MASK = 0)(
    input clk, rst, push, pop,
    input [WIDTH-1:0] data,
    output [WIDTH-1:0] front,
    output [LOG:0] level,
    output unused
);
    reg [WIDTH-1:0] words [0:(1 << LOG)-1];
    reg [LOG:0] head, tail;
    assign level = tail - head;
    assign front = words[head[LOG-1:0]] ^ MASK;
    assign unused = ^front;
    always @(posedge clk)
        if (rst) begin
            head <= 0;
            tail <= 0;
        end else begin
            if (push && level != 1 << LOG) begin
                words[tail[LOG-1:0]] <= data;
                tail <= tail + 1;
            end
            if (pop && level != 0) head <= head + 1;
        end
endmodule
