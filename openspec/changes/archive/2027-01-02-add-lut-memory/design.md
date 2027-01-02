**A cell** has 16 words with 4 bits, one port that writes with a clock, and one that reads without. This is just what
an array in Verilog does, so reads and writes can meet in any way. Nothing has to wait, as it does with block RAM.

**Arrays** are found as for block RAM, but each read counts as it is, with any address. An address that is read
takes a copy of the array, and 16 elements take a bank. The output of a bank is chosen with the high bits of the address.

**Size.** A cell takes the place of 6 LUTs. An array uses cells if these and the choice between banks are fewer
than one place for each bit and half a LUT for each bit and read. Arrays that nothing writes stay logic.

**Paths through the cell.** Only the address of a read reaches the output without a clock. Blocks therefore name such
inputs. If all counted, a write that depends on a read of the same array would be a loop.

**The proof** has the bits of all copies as places for the bits of the source, as for block RAM. It shows that
each write reaches all copies, and that they start alike. Twelve netlists with a wrong address, enable, clock, value at
power-on or order of bits were refused.

| PicoRV32 on an ECP5 25F | LUTs |
| --- | --- |
| Before | 3270 |
| With LUT memory | 2050 |
| Yosys 0.72 | 1969 |
