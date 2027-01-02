## ADDED Requirements

### Requirement: Clock period in the output
`ferrite synth` SHALL print the shortest clock period and both ends of the longest path for library cells with timing data, and SHALL add the path to the statistics. `--output-load` SHALL set the load of each output in picofarads, and SHALL otherwise be that of four of the smallest inverters.

#### Scenario: Statistics
- **WHEN** a design is mapped to a library with timing data and `--stats stats.json`
- **THEN** that file SHALL hold the period and each cell on the path with its load, slope and time

#### Scenario: LUTs
- **WHEN** a design is mapped to LUTs
- **THEN** no period SHALL be reported
