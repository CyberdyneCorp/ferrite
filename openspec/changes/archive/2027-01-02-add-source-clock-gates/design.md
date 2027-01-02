## Decisions

- **Enables in place of latches.** The latch is open while the clock is 0, so at the rising edge it holds what its data was just before. This is what an enable is. It works for every target, and needs no gated clocks on FPGAs.
- **The output of the gate may only clock registers with the rising edge.** For every other use, the latch itself would be visible, and it stays an error.
- **After elaboration, on the module.** The latch and its AND are often in a module of their own, so they can only be found in the flat design.
