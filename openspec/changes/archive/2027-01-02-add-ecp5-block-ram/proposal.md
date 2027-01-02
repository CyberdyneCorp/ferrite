## Why

An ECP5 has 56 to 208 block RAMs of 18 kbit. Without them, an array of 2048 words of 16 bits takes 512 cells of LUT memory.

## What Changes

- Large arrays with clocked reads use `DP16KD` cells on ECP5 FPGAs.
- A read into a register of one bit keeps its enable, so that such arrays fit block RAM, also on the iCE40.
- The equivalence check has a model of this cell, as Yosys has none, and uses a faster command of ABC.

## Non-goals

- More than 16384 words, several writes at one moment, and results with reset or a value at power-on.
- Ports of different widths, and the output registers of the cell.

## Capabilities

### Modified Capabilities

- `technology-mapping`: block RAM of ECP5 FPGAs.
