## Why

Many memories are read with `assign`, with an address from a register. The register file of PicoRV32 is one, and took
half of the cells of the design on an iCE40.

## What Changes

- Such arrays use block RAM too.
- The equivalence check proves them.

## Non-goals

- Addresses with logic behind their register, such as those of arrays that do not start at 0.
- Arrays with both kinds of reads where a write would have to wait.

## Capabilities

### Modified Capabilities

- `technology-mapping`: more arrays use block RAM.
