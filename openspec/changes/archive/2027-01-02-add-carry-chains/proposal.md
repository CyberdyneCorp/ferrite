## Why

FPGAs have fast wires for carries. Without them, an adder of 32 bits takes 72 % more cells than with them on an
iCE40, and is slower.

## What Changes

- Sums of 3 bits or more become carry chains on iCE40 FPGAs.
- The LUT mapper counts the time of a carry as an eighth of that of a LUT.

## Non-goals

- Comparisons as carry chains. As LUTs they take about as many cells.
- Logic in the free input of the LUT that adds.

## Capabilities

### Modified Capabilities

- `logic-core`: adders as cells within the logic.
- `technology-mapping`: carry chains of iCE40 FPGAs.
