## Why

Without memory cells, half of PicoRV32 on an ECP5 is its register file. The LUTs of this FPGA can store it.

## What Changes

- Arrays use `TRELLIS_DPR16X4` cells on ECP5 FPGAs where that is smaller than registers.
- Blocks say which of their inputs reach the outputs without a clock.
- The equivalence check proves netlists with LUT memory.

## Non-goals

- Block RAM of the ECP5, for large arrays.
- Arrays that several processes write, or that store with the falling edge.

## Capabilities

### Modified Capabilities

- `technology-mapping`: LUT memory of ECP5 FPGAs.
