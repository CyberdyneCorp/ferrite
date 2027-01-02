## Why

Reads from a register file were 576 of the multiplexer cells of PicoRV32 in sky130, more than a third of
its logic. ABC steps applied to Ferrite's own netlist gained 4 % by replacing them with gates that share
decoded select lines. A tree of multiplexers decodes the index again for every bit.

## What Changes

- Reads at a variable place decode some bits of the index once, and all bits of the result share the
  lines. How many bits depends on the target.

## Non-goals

- Block RAM, and writes, which were decoded already.

## Capabilities

### Modified Capabilities

- `logic-core`: the form of reads depends on the target.
