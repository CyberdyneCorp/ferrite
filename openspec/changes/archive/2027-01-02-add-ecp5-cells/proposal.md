## Why

M3 covers two FPGA families. The ECP5 is the larger one with open tools for placement and routing.

## What Changes

- `--fpga ecp5` maps to the LUTs, flip-flops and carry chains of ECP5 FPGAs. The terminal interface has the same target.
- The LUT mapper knows that a LUT with 5 inputs takes the place of two.
- `tools/place.py` places on an ECP5, and the equivalence check covers it.

## Non-goals

- LUT memory, block RAM and multipliers of the ECP5, which follow one by one.
- Logic in the free inputs of carry cells.

## Capabilities

### Modified Capabilities

- `technology-mapping`: cells of ECP5 FPGAs.
- `command-line`: the FPGA `ecp5`.
