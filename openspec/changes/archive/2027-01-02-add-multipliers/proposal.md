## Why

A product of 16 by 16 bits takes about 700 logic cells. The iCE40 UltraPlus has 8 multipliers for it.

## What Changes

- `--fpga ice40up` maps to iCE40 UltraPlus FPGAs. The terminal interface has the same target.
- Products use `SB_MAC16` cells there, and wide ones several.
- Cells without a clock can take part in the logic, in every pass.

## Non-goals

- The registers and the accumulator inside `SB_MAC16`, and its mode with two products of 8 by 8 bits.
- The other cells of the UltraPlus, like its single-port RAM.

## Capabilities

### Modified Capabilities

- `technology-mapping`: multipliers of iCE40 UltraPlus FPGAs.
- `command-line`: the FPGA `ice40up`.
