## Why

New designs are mostly written in SystemVerilog, and milestone M5 asks for Ibex from its original source. Tools that translate to Verilog first lose names and places of errors.

## What Changes

- Files with the ending `.sv` or `.svh` are read as SystemVerilog, with the types, packages, patterns and statements that designs for synthesis use.
- Verilog files are read as before, and give the same netlists.
- The equivalence checker reads SystemVerilog with `read_slang`, an independent frontend.
- `just ibex` proves the core of Ibex and compares it with Yosys.
- Registers that a library cell stores inverted, and whose own value has no wire, get a name with `$inverse`.

## Capabilities

### New Capabilities

- `systemverilog-frontend`: reading SystemVerilog

### Modified Capabilities

- `netlist-output`: names of inverted registers in library netlists

## Impact

`ferrite-verilog`, `tools/equiv.py`, `tools/bench.py`, `tools/fetch.py`, documentation. No new dependencies.
