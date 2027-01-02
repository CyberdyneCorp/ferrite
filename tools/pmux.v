// The choice of a case statement whose arms exclude each other, as simlib.v of Yosys defines it:
// unknown when two arms match. The mapping of Yosys would give the OR of both arms instead, which is
// one of several right answers, so that other right answers would look like errors.
module \$pmux (A, B, S, Y);
    parameter WIDTH = 1;
    parameter S_WIDTH = 1;
    input [WIDTH-1:0] A;
    input [WIDTH*S_WIDTH-1:0] B;
    input [S_WIDTH-1:0] S;
    output [WIDTH-1:0] Y;
    wire [S_WIDTH:0] any, two;
    wire [WIDTH*(S_WIDTH+1)-1:0] chain;
    assign any[0] = 1'b0;
    assign two[0] = 1'b0;
    assign chain[WIDTH-1:0] = A;
    genvar i;
    generate for (i = 0; i < S_WIDTH; i = i + 1) begin : arm
        assign any[i+1] = any[i] | S[i];
        assign two[i+1] = two[i] | (any[i] & S[i]);
        assign chain[WIDTH*(i+1) +: WIDTH] = S[i] ? B[WIDTH*i +: WIDTH] : chain[WIDTH*i +: WIDTH];
    end endgenerate
    // equiv.py finds this wire by its name, to assume that the arms do exclude each other.
    (* keep *) wire broken_promise = two[S_WIDTH];
    assign Y = two[S_WIDTH] ? {WIDTH{1'bx}} : chain[WIDTH*S_WIDTH +: WIDTH];
endmodule
