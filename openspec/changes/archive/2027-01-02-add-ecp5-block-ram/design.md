**Shared with the iCE40.** Neither FPGA promises what a read gives that meets a write of the other port. So writes
that wait and values that are forwarded are the same for both. Each FPGA only says how an array is cut, which pins a cell
has and where its content goes.

**When.** Yosys changes from LUT memory to block RAM at 2048 bits for each cell, and at 4096 bits if nothing
writes the array. Ferrite uses the same limits.

**Words.** The cell has words of 1, 2, 4, 9, 18 or 36 bits. The widest with enough words is used. An enable belongs to
9 bits, so bits that are written apart take different groups of 9.

**Time.** The result comes 5.8 ns after the clock, which counts as 5 levels. Each block now has its own delay.

**The model** in `tools/ecp5_block_ram.v` holds words of the width in use, so that it has the same structure as the
source. The place of a bit in the cell then only matters for the content at power-on. The check refuses a netlist with
settings that the model does not cover. It sets the number of words from the address pins that are not constant 0.

**Faster proofs.** `&cec` of ABC proves 2048 words of 5 bits in 7 seconds, which `cec` could not in 70. The
graph of the checker also did not simplify constants that met a gate.

An array of 8200 words with one bit took too long for a check that always runs. It was proven once, and a test covers
its cells.
