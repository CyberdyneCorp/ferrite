## Why

`ferrite synth` prints one result and ends. To compare targets or edits, users have to start it again
and keep the numbers themselves. Runs take well under a second for many designs, so an interface that
stays open can show the effect of each change at once.

## What Changes

- `ferrite tui` opens a terminal interface for a design. It shows the progress of each step, the cells,
  area and depth, problems in the source, and a list of all runs with the change in size.
- A key starts a run again with the sources as they are now. Others choose the target, turn the search
  for equal logic on or off, and write the netlist.
- It is built with Termite, as a feature of the program that can be left out.

## Non-goals

- Editing sources, browsing the netlist, or drawing circuits.
- Stopping a run before its end. Quitting ends it.
- Running by itself when a file changes. This may follow.

## Capabilities

### New Capabilities

- `terminal-interface`: `ferrite tui`.

## Impact

- `ferrite-cli` gets a module for one run, which both commands share.
- New optional dependency `termite-tui` with about 50 packages. The libraries do not use it.
