**One way to split products.** Both FPGAs share the code that finds products, cuts operands and adds the parts. Each
gives the width of an operand, the number of cells and the pins.

**Time.** nextpnr counts 3.9 ns through the cell without registers, which the mapper takes as four LUTs with their
wires.

**The model** in `tools/ecp5_multiplier.v` covers the cell without its registers. It has no parameters, so that
Yosys refuses a netlist that sets some. The order of the operands in it decides whether ABC proves a product of a wide
and a narrow operand within seconds or not at all. All 60 random products were proven with one of the two orders.
Signed operands of more than 18 bits are in `wide_product`, which is only compared for random values.

| ECP5 25F, median of 5 | Ferrite | Yosys 0.72 |
| --- | --- | --- |
| PicoRV32 with multiplication | 2254 LUTs, 4 multipliers, 88.9 MHz | 2196, 4, 84.2 MHz |
| Multiply-accumulate unit, 18 bits | 100 LUTs, 1 multiplier, 140.8 MHz | 100, 1, 141.6 MHz |
| The same in LUTs | 893 LUTs, 94.5 MHz | 1882, 81.8 MHz |
