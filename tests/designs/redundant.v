// Logic that is constant or a plain wire, which structure alone does not show.
module redundant(input a, b, c, d, input [2:0] s, output zero, one, same, inverse, output [3:0] mix);
    wire x = a ^ b, y = (a & ~b) | (~a & b);
    assign zero = (x & ~y) & (c | d);
    assign one = (x | ~y) | (c & d);
    assign same = (a & b) | (a & ~b);
    assign inverse = ~((c & (a | b)) | (c & ~a & ~b));
    assign mix = {zero | d, one & c, same ^ b, inverse & d} ^ {4{s == 3 && s[2]}};
endmodule
