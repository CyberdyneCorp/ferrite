// Comparisons alone, of constants, and of words that other logic compares too.
module compare(input [11:0] a, b, input signed [8:0] p, q, input [6:0] k,
               output alone, signed_alone, constant, all, output [2:0] order, output [8:0] differ,
               output less);
  assign alone = a < b;
  assign signed_alone = $signed(a[6:0]) >= $signed(k);
  assign constant = k > 7'd41;
  assign order = {p < q, p == q, $unsigned(p) < $unsigned(q)};
  assign differ = p ^ q;
  assign less = b[7:0] <= a[11:4];
  assign all = &(a[3:0] ^ b[3:0]);
endmodule
