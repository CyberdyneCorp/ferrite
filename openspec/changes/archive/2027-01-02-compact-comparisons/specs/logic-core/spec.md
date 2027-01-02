## ADDED Requirements

### Requirement: Comparisons share their operands' differences
A comparison of two words SHALL reuse the bitwise differences of its operands when the design also tests the same words for equality or computes their exclusive or, and SHALL NOT build them for its own use. The result SHALL be the same in both cases.

#### Scenario: Comparison alone
- **WHEN** a design computes only `a < b`
- **THEN** the logic SHALL contain no exclusive or of the operands

#### Scenario: Comparison and equality
- **WHEN** a design computes `a < b` and `a == b`
- **THEN** both SHALL share the differences of the operands
