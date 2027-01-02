// Registers that always have one value, and registers that nothing depends on.
module constant_registers(input clk, input rst, input arst, input [3:0] a, input en, input [31:0] w,
                          output [7:0] y, output reg [1:0] z);
  reg zero, one, held, chain1, chain2, ring1, ring2, never, unused, toggles, both, rare;
  reg [3:0] counter;
  always @(posedge clk) begin
    // Resets to 0 and only loads 0.
    if (rst) zero <= 1'b0; else if (en) zero <= 1'b0;
    // No reset, and loads only 1.
    if (en) one <= 1'b1;
    // Nothing loads it.
    held <= held;
    chain1 <= zero;
    chain2 <= chain1;
    // Each is constant only if the other one is.
    if (rst) ring1 <= 1'b0; else ring1 <= ring2 & a[0];
    if (rst) ring2 <= 1'b0; else ring2 <= ring1 | zero;
    if (en & a[1] & ~a[1]) never <= a[2];
    counter <= counter + 4'd1;
    unused <= unused ^ a[3];
    // Seems constant in simulation and is not, but does not matter.
    if (rst) rare <= 1'b0; else if (w == 32'h89abcdef) rare <= 1'b1;
    // These look constant at first, but are not.
    if (rst) toggles <= 1'b0; else toggles <= ~toggles;
    if (rst) both <= 1'b0; else if (en) both <= 1'b1;
  end
  always @(posedge clk or posedge arst)
    if (arst) z <= 2'b10; else z <= {1'b1, a[0]};
  assign y = {held ^ held, never & 1'b0, chain2 | (rare & a[0]) & ~a[0], ring1, ring2, zero, toggles, both & one};
endmodule
