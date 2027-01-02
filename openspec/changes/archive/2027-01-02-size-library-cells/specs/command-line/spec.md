## ADDED Requirements

### Requirement: Wanted clock period
`ferrite synth` SHALL accept `--period` with a time in nanoseconds for library cells, and SHALL warn if the longest path takes longer. The statistics SHALL hold the number of buffers and of cells with another strength.

#### Scenario: Period that is too short
- **WHEN** the longest path takes longer than `--period`
- **THEN** the program SHALL write the fastest netlist that it found, warn, and exit with status 0
