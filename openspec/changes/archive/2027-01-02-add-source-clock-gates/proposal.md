## Why

Ibex and many other designs stop the clock of their registers with a latch and an AND. Latches were errors, so they could not be read.

## What Changes

- Registers behind such a gate get the clock before it and an enable.
- `always_latch` is read. Latches for anything else stay errors.
- An initial value that is not constant is only an error if something reads the variable.

## Impact

`ferrite-ir`, `ferrite-verilog` and the checker, which takes the latches of the source in the same way. Netlists of other designs stay the same.
