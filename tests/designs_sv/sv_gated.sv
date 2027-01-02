// Registers behind clock gates, one after the other.
module gate (
    input logic clk_i,
    input logic en_i,
    input logic test_en_i,
    output logic clk_o
);
  logic en_latch;
  always_latch begin
    if (!clk_i) en_latch = en_i | test_en_i;
  end
  assign clk_o = en_latch & clk_i;
endmodule

module sv_gated (
    input logic clk,
    input logic rst_n,
    input logic run,
    input logic test,
    input logic write,
    input logic [1:0] addr,
    input logic [7:0] data,
    output logic [7:0] count,
    output logic [7:0] stored,
    output logic [7:0] read,
    output logic busy
);
  logic gated, twice;
  logic [7:0] words[4];

  gate u_outer (.clk_i(clk), .en_i(run | busy), .test_en_i(test), .clk_o(gated));
  gate u_inner (.clk_i(gated), .en_i(write), .test_en_i(1'b0), .clk_o(twice));

  always_ff @(posedge clk or negedge rst_n) begin
    if (!rst_n) busy <= 1'b0;
    else busy <= write & ~busy;
  end
  always_ff @(posedge gated or negedge rst_n) begin
    if (!rst_n) count <= '0;
    else count <= count + 1;
  end
  always_ff @(posedge twice) stored <= data ^ count;
  always_ff @(posedge gated) if (write) words[addr] <= data;
  assign read = words[addr];
endmodule
