// top: hierarchy
`define MAX(a, b) ((a) > (b) ? (a) : (b))
`ifndef WIDTH
`define WIDTH 4
`endif
module full_adder(input a, b, c, output s, co);
    wire ab;
    xor (ab, a, b);
    xor u_s (s, ab, c);
    assign co = (a & b) | (ab & c);
endmodule
module ripple #(parameter N = 2, parameter [0:0] INV = 0) (a, b, s);
    input [N-1:0] a, b;
    output [N:0] s;
    wire [N:0] c;
    genvar i;
    assign c[0] = INV;
    generate
        for (i = 0; i < N; i = i + 1) begin : stage
            full_adder fa (.a(a[i]), .b(b[i] ^ INV), .c(c[i]), .s(s[i]), .co(c[i+1]));
        end
        if (INV) assign s[N] = ~c[N]; else assign s[N] = c[N];
    endgenerate
endmodule
module hierarchy(input [`WIDTH-1:0] a, b, input [5:0] x, output [`WIDTH:0] sum, diff,
    output [7:0] biggest, output [3:0] picked, output [2:0] ordered);
    ripple #(.N(`WIDTH)) add (a, b, sum);
    ripple #(`WIDTH, 1) sub (.a(a), .b(b), .s(diff));
    assign biggest = `MAX(x, a + b);
    wire [2:0] unused_low;
    assign {picked, unused_low[1:0]} = x + 6'd9;
    assign unused_low[2] = 0;
    function [2:0] count;
        input [5:0] v;
        integer k;
        begin
            count = 0;
            for (k = 0; k < 6; k = k + 1) if (v[k]) count = count + 1;
        end
    endfunction
    assign ordered = count(x ^ {2{a[2:0]}});
endmodule
