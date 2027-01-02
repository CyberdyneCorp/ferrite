## Why

Many designs, above all in Europe, in space and in defence, are written in VHDL. Yosys needs a plugin with GHDL for them, which
most installations lack. Ferrite read only Verilog.

## What Changes

- A new crate, `ferrite-vhdl`, reads VHDL-2008 and gives the same kind of module as the Verilog front end, so that all later
  steps and all targets work without a change.
- Files that end in `.vhd` or `.vhdl` are read as VHDL.
- The proofs of equivalence read VHDL with GHDL, and test designs in VHDL are part of them.

## Non-goals

- Designs that mix VHDL with Verilog. They are an error for now.
- `inout` ports, tri-state values, resolution functions, shared variables, operators for other types, packages with generics,
  contexts, configurations, and packages other than `std_logic_1164` and `numeric_std`.
- Checks of ranges at run time, and anything that only a simulation needs.

## Capabilities

### New Capabilities

- `vhdl-frontend`: reading VHDL-2008, its checks, and the names of registers.

### Modified Capabilities

- `command-line`: the ending of a file selects its language.
