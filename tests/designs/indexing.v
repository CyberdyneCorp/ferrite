// Variable positions, for both directions of ranges. Yosys 0.52 loses writes to an ascending range
// that begin before it, so a Rust test covers those.
module indexing(input [15:0] a, input [0:15] u, input [11:4] o, input [3:0] n, input [1:0] m,
    input [3:0] d, output [3:0] pa, pb, pu, pv, output ba, bu, bo, output reg [15:0] wa,
    output reg [0:15] wu, output [7:0] text);
    assign pa = a[n +: 4];
    assign pb = a[n -: 4];
    assign pu = u[n +: 4];
    assign pv = u[m * 4 + 3 -: 4];
    assign ba = a[n];
    assign bu = u[n];
    assign bo = o[n];
    always @* begin wa = a; wa[m * 4 +: 4] = d; end
    always @* begin wu = u; wu[(n | 3) -: 4] = d; wu[15] = d[0]; end
    assign text = m[0] ? "A" : "\n";
endmodule
