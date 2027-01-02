## Why

Cells were chosen for area only. The biRISC-V core became 119 cells deep in sky130, and 62 with Yosys.

## What Changes

- The cell mapper first finds the least depth that its choices allow. Then it saves area with a result that is at
  most 10 % deeper.

## Non-goals

- Delays from the library, load and cell strengths. They belong to milestone M4.

## Capabilities

### Modified Capabilities

- `technology-mapping`: the depth of cell netlists is bounded.
