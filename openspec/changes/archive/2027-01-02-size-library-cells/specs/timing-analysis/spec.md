## ADDED Requirements

### Requirement: Buffers and strengths
For libraries with timing data, the system SHALL add buffers to signals with a large load and SHALL choose the strength of each cell, so that the clock period gets short. It SHALL NOT add buffers to clocks.

#### Scenario: Many readers
- **WHEN** one cell drives 500 others
- **THEN** buffers SHALL share the load, and no cell SHALL drive more than the library allows

#### Scenario: Cells that are not critical
- **WHEN** a path has time to spare
- **THEN** its cells SHALL have the smallest strength that can drive their load

#### Scenario: Same function
- **WHEN** a netlist got buffers and other strengths
- **THEN** it SHALL still equal the source

### Requirement: Period that is enough
When the user gives a period, the system SHALL choose the smallest area among the results that it found within that period.

#### Scenario: Slow clock
- **WHEN** the period is much longer than the longest path
- **THEN** no cell SHALL become stronger than its load needs
