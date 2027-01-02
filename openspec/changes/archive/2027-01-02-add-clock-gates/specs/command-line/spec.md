## ADDED Requirements

### Requirement: Option for clock gates
`ferrite synth` SHALL accept `--clock-gates` for library cells, and `--clock-gates=N` with the smallest number of registers for a gate. Without a number it SHALL be 4.

#### Scenario: No number
- **WHEN** the user gives `--clock-gates`
- **THEN** groups of 4 or more registers SHALL get a clock gate
