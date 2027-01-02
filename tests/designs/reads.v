// Reads from memories of different shapes, some with places that do not exist.
module reads(input clk, input we, input [4:0] wa, ra, rb, input [7:0] d,
             input [2:0] s, input [4:0] t, input [47:0] w,
             output [7:0] qa, qb, output [5:0] qc, output [3:0] qd, output qe);
  reg [7:0] full [0:31];
  reg [5:0] part [0:20];
  always @(posedge clk) begin
    if (we) full[wa] <= d;
    if (we && wa < 21) part[wa] <= d[5:0];
  end
  assign qa = full[ra];
  assign qb = full[rb];
  assign qc = part[ra];
  // Places that overlap.
  assign qd = w[t +: 4];
  assign qe = w[s];
endmodule
