# logic-sweeping Specification

## Purpose

Finds and merges logic that is equal but built differently.

## Requirements

### Requirement: Only proved nodes are merged
Sweeping SHALL merge two nodes only after a proof that they are equal or inverse, and SHALL keep both when the proof fails or reaches its limit.

#### Scenario: Equal signatures, different functions
- **WHEN** two nodes have equal signatures but differ for one input pattern
- **THEN** they SHALL NOT be merged

### Requirement: Bounded work
The number of simulations during sweeping SHALL NOT grow with the number of candidates. Once they are used up, candidates whose signature was wrong before SHALL NOT be compared again.

#### Scenario: Many rare signals
- **WHEN** thousands of nodes are candidates for the constant 0, and each differs from it for few patterns
- **THEN** sweeping SHALL stop simulating counterexamples at a fixed number of times
- **AND** it SHALL NOT ask the solver about each of them

### Requirement: Sweeping is deterministic
Limits SHALL count steps of the solver and not time, so that the same input gives the same netlist on every machine.

#### Scenario: Devices
- **WHEN** a design is synthesized with one thread, with many threads and with a GPU
- **THEN** the netlist files SHALL be identical
