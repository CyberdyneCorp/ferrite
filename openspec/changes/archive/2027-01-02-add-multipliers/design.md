**Products are found in the word-level netlist**, where their operands still have a width and a sign. Copies of the
highest bit and zeros above do not count as bits of an operand. Each operand is cut into parts of 16 bits, of which
only the highest can be signed. The sum of the partial products gives the result.

**What goes into a multiplier.** A partial product counts the bits that LUTs would have to add up, and needs 36 of
them. Products with the most such bits for each multiplier go first, until the 8 of the UP5K are in use. A product never
gets only some of the multipliers that it needs.

**Order in the logic.** Block RAM separates its inputs from its outputs by a clock, but logic can run through a
multiplier. So the graph has it as a *passage*: outputs that come after all inputs, as with adders. Every pass that
copies the graph keeps that order, so no pass can build a loop. In timing, a multiplier takes as long as
three LUTs, after the 8 ns that the delays of the UP5K give for it without registers.

All outputs of a passage depend on all its inputs. In a product built from LUTs, a low bit does not depend on the
high bits of the operands, so a few unusual designs are only free of loops there. They get an error.

**The proof** uses Yosys's model of the cell. ABC cannot prove wide products that are built differently, so
`multipliers` and `signed_multipliers` have small operands that take every way through the code. `wide_product` has
real widths, and is only compared for random values. Netlists with wrong signs, swapped operands and swapped result
bits were refused.

| UP5K, median of 5 | Ferrite | Yosys 0.72 |
| --- | --- | --- |
| PicoRV32 with multiplication | 2840 cells, 4 multipliers, 28.2 MHz | 2494, 4, 27.6 MHz |
| PicoRV32 | 2260 cells, 30.1 MHz | 2102, 25.8 MHz |
