// Verilog above VHDL: a gated clock for an entity, and its generics.
// with: mixed_counter.vhd
// generics of mixed_counter: width=7 start=1010 wrap=true
module mixed_top_verilog(
    input clk, rst_n, run,
    input [2:0] step,
    input [3:0] select,
    output [8:0] total,
    output reg [6:0] last,
    output full
);
    reg latch;
    always @* if (!clk) latch = run;
    wire gated = clk & latch;
    wire [6:0] count;

    mixed_counter #(.width(3 + 4), .start(4'b1010), .wrap(1)) counter(
        .clk(gated), .rst_n(rst_n), .step(step ^ {3{select[0]}}), .count(count), .full(full));

    always @(posedge clk) if (select[1]) last <= count;
    assign total = count + select;
endmodule
