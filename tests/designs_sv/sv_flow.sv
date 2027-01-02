// Loops and functions that end early.
module sv_flow #(
    parameter int N = 8
) (
    input logic [N-1:0] request,
    input logic [N-1:0] mask,
    input logic [3:0] limit,
    output logic [3:0] first,
    output logic [3:0] last,
    output logic [3:0] count,
    output logic [3:0] skipped,
    output logic [3:0] found,
    output logic none
);
  function automatic logic [3:0] lowest(input logic [N-1:0] bits, int start = 0);
    for (int i = start; i < N; i++) begin
      if (bits[i]) return 4'(i);
    end
    return 4'd15;
  endfunction

  function automatic void count_ones(input logic [N-1:0] bits, output logic [3:0] total);
    total = '0;
    foreach (bits[i]) begin
      if (!bits[i]) continue;
      total += 1;
      if (total == limit) return;
    end
  endfunction

  assign first = lowest(.bits(request));
  assign none = lowest(request & mask, 1) == 15;

  always_comb begin
    last = '1;
    for (int i = N - 1; i >= 0; --i) begin
      if (request[i]) begin
        last = 4'(i);
        break;
      end
    end
  end

  always_comb count_ones(request, count);

  always_comb begin
    automatic int i = 0;
    skipped = 0;
    while (i < N) begin
      i++;
      if (mask[i-1]) continue;
      if (request[i-1] && skipped > 2) break;
      skipped += 4'd1;
    end
    found = 4'(i);
  end
endmodule
