// Registers in blocks of `else if`, which Yosys names differently, and in blocks without a name.
module generated(input clk, d, e, output [2:0] q);
  parameter A = 0, B = 1;
  generate
    if (A) begin : FIRST
      assign q[0] = d;
    end else if (B) begin : SECOND
      reg x;
      always @(posedge clk) x <= d ^ e;
      assign q[0] = x;
    end else begin : THIRD
      assign q[0] = e;
    end
    if (B) begin
      reg x;
      always @(posedge clk) x <= d & e;
      assign q[1] = x;
    end
    if (B) begin
      reg x;
      always @(posedge clk) x <= d | e;
      assign q[2] = x;
    end
  endgenerate
endmodule
