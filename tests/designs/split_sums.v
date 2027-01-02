// top: split_sums
// Carries that start, end and branch in the middle of other logic.
module split_sums (
    input clk, input [7:0] a, b, input [8:0] c, input enter, input [3:0] k,
    output [7:0] sum, output middle, leave, output [4:0] next, other, output [8:0] odd, output less, overflow,
    output reg [5:0] counter, output reg wrapped
);
    wire [3:0] low, high;
    wire [4:0] first = a[3:0] + b[3:0] + enter;
    assign low = first[3:0], middle = first[4];
    assign {leave, high} = a[7:4] + b[7:4] + first[4];
    assign sum = {high, low};
    // The same carry goes on into another sum.
    assign next = k + a[7:4] + first[4];
    assign other = {1'b0, k} - {1'b0, b[3:0]};
    assign odd = c + {a, enter};
    assign less = $signed(a) < $signed(b);
    assign overflow = (a[7] == b[7]) && (sum[7] != a[7]);
    always @(posedge clk) {wrapped, counter} <= counter + k[0];
endmodule
