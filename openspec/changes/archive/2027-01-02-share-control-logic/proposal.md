## Why

The core of Ibex needed 10 % more LUTs with 4 inputs than with Yosys, and its decoders up to 30 % more. Given the same gates, ABC made them much smaller, mostly by refactoring.

## What Changes

- Arms of a `case` that agree in a bit share the logic for it, even if their words differ.
- Before the rewriting, pieces of logic with 5 to 8 inputs are written as sums of products, and common factors are taken out.

## Impact

`ferrite-aig` and `ferrite-opt`. Netlists of most designs change. Runs take 3 to 20 % longer.
