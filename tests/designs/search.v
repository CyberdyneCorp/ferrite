// Searches and chains of conditions, whose result is the last or first match.
module search(input [15:0] hit, input [63:0] words, input [3:0] key, a, b, c, d, input s, late,
              output reg [3:0] last, first, entry, output reg found, output reg [3:0] chain, mixed,
              output reg [3:0] partly);
  integer i;
  always @* begin
    last = a;
    found = 0;
    for (i = 0; i < 16; i = i + 1)
      if (hit[i]) begin
        last = words[4*i +: 4];
        found = 1;
      end
    first = 0;
    entry = 4'bx;
    for (i = 15; i >= 0; i = i - 1)
      if (words[4*i +: 4] == key) begin
        first = i;
        entry = hit[i] ? a : b;
      end
  end
  always @* begin
    if (a == b) chain = c;
    else if (a < b) chain = d;
    else if (s) chain = a + 1;
    else if (key == 3 && late) chain = a ^ b;
    else if (hit[0]) chain = b;
    else chain = 7;
  end
  always @* begin
    mixed = a;
    if (!s) mixed = b;
    if (late) mixed = mixed; else mixed = c;
    partly = mixed;
    if (hit[3]) mixed = d;
    if (!hit[4]) mixed = mixed + 1;
    if (hit[5]) mixed = a;
  end
endmodule
