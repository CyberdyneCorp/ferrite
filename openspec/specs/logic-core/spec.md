# logic-core Specification

## Purpose

The and-inverter graph that all optimization and mapping works on, and how words become bits.

## Requirements

### Requirement: Function is preserved
Lowering and every optimization SHALL preserve the function of each output and of each register's next state, with `x` in the source allowed to take any value.

#### Scenario: Independent check
- **WHEN** a design of the test set is synthesized
- **THEN** Yosys or ABC SHALL prove the result equivalent to the RTL

### Requirement: Structural hashing
The AIG SHALL NOT contain two AND nodes with the same pair of inputs, nor a node that a constant or equal input makes redundant.

#### Scenario: Repeated logic
- **WHEN** a design computes `a & b` in two places
- **THEN** the AIG SHALL contain one node for both

### Requirement: Registers keep their identity
Each register bit of the RTL that reaches an output SHALL have one flip-flop in the result, with a name derived from the RTL name.

#### Scenario: Register name
- **WHEN** a design has `reg [3:0] count` that drives an output
- **THEN** the result SHALL have four flip-flops whose names identify `count` and their bit

### Requirement: Deterministic results
The same input and options SHALL give byte-identical netlists on every run.

#### Scenario: Repeated runs
- **WHEN** a design is synthesized twice with the same options
- **THEN** the netlist files SHALL be identical

### Requirement: Reads fit the target
Reads of several bits at a variable place SHALL be built in the form that suits the cells or LUTs of the target, and every form SHALL give the same values for all places that exist.

#### Scenario: Standard cells
- **WHEN** a design reads words of 32 bits from a memory of registers and is mapped to cells
- **THEN** all bits of the word SHALL share the decoded lines of the index

#### Scenario: LUTs with 6 inputs
- **WHEN** the same design is mapped to LUT6
- **THEN** the read SHALL be a tree of choices

### Requirement: Sums share an adder
Sums, differences and products that only feed another sum of the same width SHALL be added together with a single carry-propagating adder. A choice between two sums that differ in one term SHALL use one such adder. The results SHALL equal those of separate operations.

#### Scenario: Sum of three words
- **WHEN** a design computes `a + b - c` and uses `a + b` nowhere else
- **THEN** the logic SHALL contain one carry-propagating adder

#### Scenario: Sum with several uses
- **WHEN** a design also uses `a + b` elsewhere
- **THEN** `a + b` SHALL be computed once and serve both

### Requirement: Comparisons share their operands' differences
A comparison of two words SHALL reuse the bitwise differences of its operands when the design also tests the same words for equality or computes their exclusive or, and SHALL NOT build them for its own use. The result SHALL be the same in both cases.

#### Scenario: Comparison alone
- **WHEN** a design computes only `a < b`
- **THEN** the logic SHALL contain no exclusive or of the operands

#### Scenario: Comparison and equality
- **WHEN** a design computes `a < b` and `a == b`
- **THEN** both SHALL share the differences of the operands

### Requirement: Chains of choices are shallow
Three or more multiplexers that only feed one another SHALL be built as a tree that keeps the priority of the conditions. Conditions and words that are ready late SHALL be joined late.

#### Scenario: Search in a loop
- **WHEN** a loop over 32 entries assigns a word for each entry that matches
- **THEN** the last entry that matches SHALL win
- **AND** the depth SHALL grow with the logarithm of the number of entries

### Requirement: Adders as cells
Where the target has carry chains, sums SHALL be built from cells that add three bits. The logic SHALL stay free of loops through these cells, and cells that no output depends on SHALL be removed.

#### Scenario: Sum that feeds itself
- **WHEN** each bit of a sum depends on lower bits of the same sum
- **THEN** the design SHALL be accepted
- **AND** the netlist SHALL equal the source

#### Scenario: Unused bits
- **WHEN** only the low bits of a sum are in use
- **THEN** the netlist SHALL have no cells for the others
