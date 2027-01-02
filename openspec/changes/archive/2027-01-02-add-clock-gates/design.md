**An option.** A clock that stops needs care in later steps, as for tests and in prototypes. Yosys has its pass as an option
too.

**Before everything else.** The gates are added before the enables move into the logic, so that the optimization works on
the smaller logic. In the network, a gate is a block whose output is an input of the logic. The mapper takes a cell for it.

**Edges.** Only gates that keep the clock low are used. Registers with a falling edge get the inverted clock before the gate, and
then store with the rising edge.

**Synchronous resets** act without the enable, so the gate passes the clock for both.

**Smallest group.** A gate takes the area of less than two multiplexers of sky130. Groups of 1 to 16 bits change the area of
PicoRV32 and biRISC-V by less than 1 %, but single bits give biRISC-V 640 gates instead of 124. So 4 is the default.

**Proof.** The check takes a register behind a gate as one with the clock before the gate that stores its own value without the
enable. Any other reader of the clock makes the proof fail. To test this rule itself, PicoRV32 ran for 20 000 cycles with the
Verilog models of the sky130 cells beside its source, without a difference. With one gate always open, it differed.
