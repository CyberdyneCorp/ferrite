// Packages, connections by name, parameters with types, and statements without hardware.
// top: sv_modules
`define REG(name, next, init = '0) \
  always_ff @(posedge clk) \
    if (!rst_n) name``_q <= init; \
    else name``_q <= next;
`define WIRES(prefix) logic [7:0] prefix``_d, prefix``_q

typedef logic [7:0] byte_t;
localparam byte_t Seed = 8'h5a;

package math;
  parameter int unsigned Step = 3;
  typedef logic [7:0] byte_t;
  typedef struct packed {
    byte_t value;
    logic carry;
  } sum_t;
  function automatic sum_t add(byte_t a, byte_t b, logic carry = 1'b0);
    sum_t result;
    {result.carry, result.value} = 9'(a) + 9'(b) + 9'(carry);
    return result;
  endfunction
endpackage : math

package more;
  import math::*;
  export math::add;
  typedef enum {Small, Large = 7} size_e;
  function automatic int twice(int value);
    return value * 2;
  endfunction
endpackage

module stage #(
    parameter type data_t = logic,
    parameter int Delay = 1,
    parameter bit Invert = 1'b0
) (
    input logic clk,
    input logic rst_n,
    input logic enable = 1'b1,
    input data_t in,
    output data_t out
);
  data_t line[Delay];
  always_ff @(posedge clk) begin
    if (!rst_n) line <= '{default: '0};
    else if (enable) begin
      line[0] <= in;
      for (int unsigned i = 1; i < Delay; i++) line[i] <= line[i-1];
    end
  end
  if (Invert) begin : g_invert
    assign out = ~line[Delay-1];
  end else begin : g_plain
    assign out = line[Delay-1];
  end
  initial assert (Delay > 0);
  assert property (@(posedge clk) disable iff (!rst_n) enable |-> !$isunknown(in));
endmodule

module sv_modules (
    input logic clk,
    input logic rst_n,
    input logic enable,
    input byte_t in,
    output byte_t out,
    output math::sum_t total,
    output byte_t mixed,
    output logic [3:0] kind
);
  import more::*;
  `WIRES(count);
  math::sum_t held;
  byte_t middle;

  assign count_d = count_q + byte_t'(math::Step);
  `REG(count, count_d, Seed)

  stage #(.data_t(byte_t), .Delay(2)) u_first (.out(middle), .*);
  stage #(.data_t(byte_t), .Invert(1'b1)) u_second (.clk, .rst_n, .in(middle), .out);
  stage #(.data_t(math::sum_t)) u_third (.in(add(middle, in, .carry(enable))), .out(held), .*);

  assign total = held;
  always_comb begin : mix
    static_check : assert (1);
    mixed = count_q;
    unique0 case (in[1:0])
      2'd1: mixed[7:4] += 4'd1;
      2'd2: mixed = {2{in[5:2]}};
      default: ;
    endcase
    kind = size_e'(in[0] ? Large : Small) + 4'(twice(int'(in[3:2])));
  end : mix
endmodule
