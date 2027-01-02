## Why

LibreLane refused Ferrite's netlists: it accepts no `assign`, and Ferrite wrote one for every output.

## What Changes

- In Verilog, an output is the wire itself where possible, without `assign`.
- `--for-layout` gives every other output a buffer, and takes constants from cells of the library.
- A script takes a netlist through LibreLane and compares the layout with that from Yosys.

## Non-goals

- Scan chains, clock gates and constraints for LibreLane.

## Capabilities

### Modified Capabilities

- `netlist-output`: outputs without `assign`, and netlists for layout.
