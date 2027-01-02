## Why

Cells were always the smallest of their kind, whatever they drove. In biRISC-V one inverter had 5376 readers and took
112 ns, and 384 cells had a larger load than the library allows.

## What Changes

- Signals with a large load get trees of buffers.
- Cells on critical paths become stronger, and others stay small.
- `--period` says which clock period is enough.

## Non-goals

- Clock trees and wires, which are known only after placement.
- Gates chosen for speed while the logic is mapped, and clock gates. Both come later in M4.

## Capabilities

### Modified Capabilities

- `timing-analysis`: buffers and strengths.
- `command-line`: `--period`.
