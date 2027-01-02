## MODIFIED Requirements

### Requirement: Bounded work
The number of simulations during sweeping SHALL NOT grow with the number of candidates. Once they are used up, candidates whose signature was wrong before SHALL NOT be compared again.

#### Scenario: Many rare signals
- **WHEN** thousands of nodes are candidates for the constant 0, and each differs from it for few patterns
- **THEN** sweeping SHALL stop simulating counterexamples at a fixed number of times
- **AND** it SHALL NOT ask the solver about each of them
