**Flip-flops change before optimization**, as for libraries, so that the logic this adds is optimized too. LUTs
and flip-flops are then mapped as for LUTs with four inputs, and only get other names and pins at the end.

**Power-on.** Every flip-flop starts at 0. A register that starts at 1 stores its inverse, and its name gets the
suffix `$inverse`. Its logic usually absorbs the inversion, so no wire with the original value is left that could
have the name. The suffix tells the user and the equivalence check what the wire holds.

**Enable and reset** have only one polarity, so the netlist writer asks for the wire that is high when they act. The
LUT that drives it computes the inverse without more cost.

**A cell type for all FPGAs.** `Primitive` has parameters, several outputs and pins of several bits, which carry
chains and block RAM will need.

**Comparison.** nextpnr starts at random, so the median of five starts counts. PicoRV32 has more ports than the
package has pins, so a wrapper feeds it from a shift register. Yosys runs without block RAM, as Ferrite has none
yet.

| PicoRV32 on HX8K | Logic cells | Clock, median of 5 |
| --- | --- | --- |
| Ferrite | 4918 | 73.9 MHz |
| Yosys 0.72 | 4885 | 61.4 MHz |
| Yosys 0.72 without carry chains | 5052 | 39.9 MHz |
