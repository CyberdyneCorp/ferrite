// Arrays as ports, as values of parameters and as patterns.
module element #(
    parameter int Count = 2,
    parameter logic [7:0] Offsets[Count] = '{default: 8'd3}
) (
    input logic [7:0] in[Count],
    output logic [7:0] out[Count-1:0]
);
  for (genvar i = 0; i < Count; i++) begin : g_add
    assign out[i] = in[i] + Offsets[i];
  end : g_add
endmodule : element

module sv_arrays (
    input logic clk,
    input logic [3:0] we,
    input logic [1:0] addr,
    input logic [3:0][7:0] data,
    output logic [3:0][7:0] sum,
    output logic [31:0] stored,
    output logic [7:0] picked,
    output int total
);
  typedef logic [7:0] row_t[4];
  typedef struct {
    row_t rows;
    logic [1:0] kind;
  } table_t;

  logic [7:0] split[4], added[0:3], back[3:0];
  logic [3:0][7:0] memory[4];
  table_t info;

  assign split = '{data[0], data[1], data[2], data[3]};
  element #(.Count(4), .Offsets('{8'd1, 8'd2, 8'd4, 8'd8})) u_add (.in(split), .out(back));
  assign added = addr[0] ? back : split;
  assign sum = {added[3], added[2], added[1], added[0]};

  always_ff @(posedge clk) begin
    for (int i = 0; i < 4; i++) if (we[i]) memory[addr][i] <= data[i];
  end
  assign stored = memory[addr];

  always_comb begin
    info = '{rows: '{default: '0}, kind: 2'd1};
    info.rows[addr] = data[1];
    info.rows[info.kind] = data[0];
    picked = info.rows[addr ^ 2'd1];
  end

  always_comb begin
    total = 0;
    foreach (added[i]) total += int'(signed'(added[i])) >>> i;
  end
endmodule
