## Why

A memory of 2048 words with 16 bits became 32 784 flip-flops, more than any iCE40 has. The same FPGAs have block
RAM for it.

## What Changes

- Arrays that are read into registers use the block RAM of iCE40 FPGAs.
- The attribute `no_rw_check` on an array is understood as in Yosys.
- The equivalence check proves netlists with block RAM, and refuses those that rely on what a block RAM gives for
  an address that is written at the same moment.

## Non-goals

- Reads at any time, also those whose address comes from a register. PicoRV32's register file needs these.
- Results with a reset or a value at power-on, memories with more than 2048 words, and `$readmemh`.
- Arrays that several processes write.

## Capabilities

### Modified Capabilities

- `technology-mapping`: block RAM of iCE40 FPGAs.
- `verilog-frontend`: the attribute `no_rw_check`.
