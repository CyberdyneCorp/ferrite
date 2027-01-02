## Why

Ferrite says how many gates follow each other, but not how long they take. Without that, neither sizing nor buffering
can be judged, and users cannot tell whether a design meets its clock.

## What Changes

- The Liberty reader keeps delays, slopes, setup times, pin capacitances, load limits and the estimate for wires.
- A new crate finds the longest path in a netlist of library cells.
- `ferrite synth` reports the shortest clock period and the path, and takes the load of the outputs.
- A script compares the result with OpenSTA.

## Non-goals

- Changes to the netlist. Buffers and stronger cells come next.
- Constraints: several clocks, half periods between rising and falling edges, hold times, recovery of resets, false
  paths and wires after placement.

## Capabilities

### New Capabilities

- `timing-analysis`: the longest path through library cells.

### Modified Capabilities

- `command-line`: the longest path in the output, and `--output-load`.
