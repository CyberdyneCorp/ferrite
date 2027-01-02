module divide(input [5:0] a, b, input signed [5:0] sa, sb,
              output [5:0] q, r, output signed [5:0] sq, sr, output [5:0] q8, r8, q5);
    wire [5:0] d = b | 6'd1;
    wire signed [5:0] sd = sb | 6'sd1;
    assign q = a / d;
    assign r = a % d;
    assign sq = sa / sd;
    assign sr = sa % sd;
    assign q8 = a / 8;
    assign r8 = a % 8;
    assign q5 = a / 5;
endmodule
