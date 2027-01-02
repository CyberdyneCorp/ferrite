## Why

Most registers of a processor keep their values in most cycles. With library cells, each bit then needs a multiplexer that
feeds its value back, and its clock still switches.

## What Changes

- `--clock-gates[=N]` stops the clock of registers that share a clock and an enable, if there are at least N, or 4.
- The equivalence check, the check against OpenSTA and the script for LibreLane know clock gates.

## Non-goals

- Cells with an input for tests. They need a signal that the design does not have.
- Enables that the source does not state as such.

## Capabilities

### Modified Capabilities

- `technology-mapping`: clock gates.
- `command-line`: `--clock-gates`.
