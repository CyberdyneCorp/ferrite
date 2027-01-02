**An adder is a cell with two outputs**, sum and carry, which are inputs of the and-inverter graph. So all passes
work on the logic between adders and leave these as they are. This loses what could be found across an adder, as
with Yosys, and no pass has to know what an adder computes.

**No loops can arise.** Every node comes after those that it depends on, through adders too. All passes copy the
inputs at their old place in this order, and merge a node only into earlier ones. The unit is one bit and not a
whole chain, as a bit of a sum may feed a higher bit of the same sum.

**Levels.** A sum counts two levels like an XOR, and a carry costs nothing within the chain. Balancing needs no more.
The mapper counts in eighths of a LUT: 8 for a LUT with its wire, and 1 for a carry.

**Shortest chain.** Eight adders between registers, with their test logic, on an HX8K, median of five starts:

| Bits | Chain | LUTs only |
| --- | --- | --- |
| 2 | 55 cells, 380 MHz | 55 cells, 380 MHz |
| 3 | 82, 278 | 90, 278 |
| 4 | 109, 273 | 125, 273 |
| 8 | 215, 251 | 303, 219 |
| 16 | 429, 187 | 701, 157 |
| 32 | 855, 158 | 1471, 108 |

| PicoRV32 on HX8K | Logic cells | Clock, median of 5 |
| --- | --- | --- |
| Before | 4918 | 73.9 MHz |
| With carry chains | 4609 | 75.7 MHz |
| Yosys 0.72 | 4885 | 61.4 MHz |
