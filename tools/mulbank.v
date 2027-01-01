module mulbank #(parameter N=16, W=32)(input clk, input [N*W-1:0] a, b, output reg [N*2*W-1:0] p);
genvar i; generate for(i=0;i<N;i=i+1) begin:g always @(posedge clk) p[i*2*W +: 2*W] <= a[i*W +: W]*b[i*W +: W]; end endgenerate
endmodule
