// Widths and signs of all operators.
module operators(
    input [7:0] a, b, input signed [7:0] sa, sb, input signed [3:0] sc, input [2:0] n, input c,
    output [8:0] add, output [7:0] sub,
    output [11:0] mixed, output [7:0] shl, shr, output signed [7:0] sar, output [9:0] wide_sar,
    output [5:0] cmp, output [5:0] scmp, output [7:0] bits, output [6:0] red,
    output [15:0] neg, output [9:0] tern, output [7:0] logic_ops, output [3:0] trunc,
    output signed [9:0] sext, output [7:0] pow
);
    assign add = a + b;
    assign sub = a - b;
    assign mixed = sa + b + sc;
    assign shl = a << n;
    assign shr = a >> n;
    assign sar = sa >>> n;
    assign wide_sar = sc >>> n;
    assign cmp = {a < b, a <= b, a > b, a >= b, a == b, a != b};
    assign scmp = {sa < sb, sa <= sc, sa > sb, sa >= sc, sa == sc, sa < b};
    assign bits = (a & b) ^ (~a | {4{b[1:0]}}) ~^ 8'h5a;
    assign red = {&a, ~&a, |a, ~|a, ^a, ~^a, !a};
    assign neg = -a;
    assign tern = c ? sa : sc;
    assign logic_ops = {a && b, a || c, !c && (a > 3), {2{c}}, 1'b1, c ? 2'b10 : 2'b01};
    assign trunc = (a + b) >> 4;
    assign sext = c ? sa : 8'shf0;
    assign pow = 2 ** n;
endmodule
