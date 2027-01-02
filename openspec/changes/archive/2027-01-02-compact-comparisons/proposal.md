## Why

A comparison of 32 bits took 38 LUTs with 6 inputs, and 28 with Yosys. In cells it took a third more area
than necessary when nothing else compares the same words.

## What Changes

- Comparisons join three neighbours at once for LUTs with 6 inputs, and two for all other targets.
- They find the differences of their operands only if other logic needs those too.

## Capabilities

### Modified Capabilities

- `logic-core`: the form of comparisons depends on the target and on other uses of the operands.
