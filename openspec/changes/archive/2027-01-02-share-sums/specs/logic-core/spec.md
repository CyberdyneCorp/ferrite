## ADDED Requirements

### Requirement: Sums share an adder
Sums, differences and products that only feed another sum of the same width SHALL be added together with a single carry-propagating adder. A choice between two sums that differ in one term SHALL use one such adder. The results SHALL equal those of separate operations.

#### Scenario: Sum of three words
- **WHEN** a design computes `a + b - c` and uses `a + b` nowhere else
- **THEN** the logic SHALL contain one carry-propagating adder

#### Scenario: Sum with several uses
- **WHEN** a design also uses `a + b` elsewhere
- **THEN** `a + b` SHALL be computed once and serve both
