// Operators, casts and functions of the language.
module sv_operators (
    input logic [7:0] a,
    b,
    input logic signed [3:0] s,
    input logic sel,
    output logic [15:0] wide,
    output logic [7:0] filled,
    output logic [7:0] shifted,
    output logic [3:0] flags,
    output logic [5:0] ones,
    output logic [8:0] sum,
    output logic signed [7:0] extended,
    output logic [3:0] kind,
    output logic [3:0] size
);
  typedef logic [3:0] nibble_t;
  localparam nibble_t Table[3:0] = '{4'hc, 4'h7, 4'h9, 4'h2};

  assign wide = 16'(a) * b;
  assign filled = sel ? '1 : 8'(signed'(a[3:0]));
  assign sum = 9'(a) + 9'(b);
  assign extended = 8'(s);
  assign flags = {a ==? 8'b1?0?_??11, a[0] -> b[0], a[1] <-> b[1], $onehot(a)};
  assign ones = 6'($countones({a, b})) + 6'($onehot0(b)) + 6'($clog2(9));
  assign size = nibble_t'($bits(nibble_t) + $size(Table) - $low(a));

  always_comb begin
    shifted = a;
    shifted <<= 2;
    shifted |= 8'h1;
    shifted ^= b;
    shifted[3:0] -= 4'd3;
  end

  always_comb begin
    case (a) inside
      [8'd0 : 8'd9]: kind = Table[0];
      8'b0001_????, 8'hff: kind = Table[b[1:0]];
      default: kind = nibble_t'(b);
    endcase
    priority if (sel) kind[0] = 1'b1;
    else if (a[7]) kind[1] = 1'b0;
    else kind[3:2] = '0;
  end
endmodule
