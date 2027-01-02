## Why

`a + b + c` took two complete adders, and `s ? a - b : a + b` two adders and a multiplexer. Yosys merges
both. Sums of several terms needed 20 to 60 % more LUTs than with Yosys, and up to 3 more levels.

## What Changes

- Sums, differences and products that only feed another sum are added up together, with one carry chain.
- A choice between two sums that differ in one term chooses the term first, and adds once.

## Non-goals

- Choices among more than two sums, as in a `case` statement.
- Comparators that share a subtraction.

## Capabilities

### Modified Capabilities

- `logic-core`: sums of several terms share one adder.
