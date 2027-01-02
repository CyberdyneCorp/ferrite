## Why

biRISC-V is the larger benchmark that milestone M2 needs. Its first run found a number that Ferrite did not
read, a sweep that took 90 % of the time, and a naming difference that stopped the equivalence check.

## What Changes

- The digits of a number may come from a macro, as in ``32'd`VALUE``.
- Once sweeping has used up its simulations, it does not repeat questions that were answered with a
  difference before.
- `just biriscv` compares and proves the core. Nothing else runs it.

## Non-goals

- The caches of biRISC-V. They need block RAM, and memories that two processes write.

## Capabilities

### Modified Capabilities

- `logic-sweeping`: the number of proofs for nodes that differ is bounded too.
- `verilog-frontend`: numbers whose digits are separate tokens.
