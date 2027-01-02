## Why

The mapper counted cells on a path, so a NAND of two inputs cost as much as an OR of four, which is several times as slow.

## What Changes

- The cell mapper adds up delays from the library. Libraries without them count cells as before.

## Non-goals

- Delays over the real load while mapping.

## Capabilities

### Modified Capabilities

- `technology-mapping`: paths are bounded by delay.
