## Why

A loop that looks for an entry, or a long `else if`, became a chain with one multiplexer for each step. In the
biRISC-V core, two searches of 32 entries gave the longest path: 99 cells, and 62 with Yosys.

## What Changes

- Chains of three or more choices become trees.

## Non-goals

- Chains of 1-bit choices that are ANDs and ORs already.

## Capabilities

### Modified Capabilities

- `logic-core`: the depth of chains of choices grows with the logarithm of their length.
