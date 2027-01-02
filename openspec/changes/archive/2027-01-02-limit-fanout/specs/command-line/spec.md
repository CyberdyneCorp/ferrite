## ADDED Requirements

### Requirement: Limit of readers
`ferrite synth` SHALL accept `--max-fanout` with a number of at least 2 for library cells. With `--for-layout` it SHALL be 10 unless the user gives another one.

#### Scenario: Netlist for layout
- **WHEN** a design is mapped with `--for-layout`
- **THEN** no signal other than a clock SHALL drive more than 10 cells
