module counter #(parameter WIDTH = 8) (input clk, rst_n, en, load, up, input [WIDTH-1:0] d,
    output reg [WIDTH-1:0] q, output reg wrap, output [WIDTH-1:0] gray);
    wire [WIDTH-1:0] next = up ? q + 1'b1 : q - 1'b1;
    always @(posedge clk or negedge rst_n)
        if (!rst_n) begin
            q <= 8'ha5;
            wrap <= 0;
        end else if (load)
            q <= d;
        else if (en) begin
            q <= next;
            wrap <= &q;
        end
    assign gray = q ^ (q >> 1);
endmodule
