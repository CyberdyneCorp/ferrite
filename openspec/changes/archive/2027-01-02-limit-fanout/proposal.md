## Why

Finished layouts showed up to four of Ferrite's buffers in a row where the estimate saw time to spare. LibreLane then added
its own on top, as it allows ten readers for each signal.

## What Changes

- Trees of buffers are built level by level, which keeps them shallow.
- `--max-fanout` limits how many cells one signal drives. With `--for-layout` the limit is 10.

## Non-goals

- Positions of cells. Trees still know only time and load.

## Capabilities

### Modified Capabilities

- `timing-analysis`: shallow trees with a limit of readers.
- `command-line`: `--max-fanout`.
