## Why

nextpnr does not take generic LUTs and flip-flops. Milestone M3 starts with the FPGA that has the simplest
cells, and with a way to compare results after placement and routing.

## What Changes

- `--fpga ice40` writes a netlist of `SB_LUT4` and `SB_DFF…` cells that nextpnr takes.
- Flip-flops are adapted to the FPGA: 0 at power-on, one reset, and a synchronous reset only with the enable.
- The equivalence check knows these cells, and compares values at power-on.
- `tools/place.py` places and routes the results of Ferrite and Yosys, and compares clock frequencies.

## Non-goals

- Carry chains, block RAM and DSPs. Each is a change of its own.
- Running on a board.

## Capabilities

### Modified Capabilities

- `technology-mapping`: cells of iCE40 FPGAs.
- `netlist-output`: cells with parameters.
