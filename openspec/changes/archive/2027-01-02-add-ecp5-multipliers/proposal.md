## Why

A product of 18 by 18 bits takes about 800 LUTs on an ECP5, which has multipliers for it.

## What Changes

- Products use `MULT18X18D` cells on ECP5 FPGAs, chosen and split as for the iCE40 UltraPlus.
- The equivalence check has a model of this cell, as Yosys has none.

## Non-goals

- The registers inside the cell, and the `ALU54B` that adds products.
- A limit for the number of cells. Ferrite does not know the size of the FPGA.

## Capabilities

### Modified Capabilities

- `technology-mapping`: multipliers of ECP5 FPGAs.
