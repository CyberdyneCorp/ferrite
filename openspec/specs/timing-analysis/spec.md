# timing-analysis Specification

## Purpose

How long signals take through the cells of a library, before placement.

## Requirements

### Requirement: Longest path
For library cells with timing data, the system SHALL find the shortest period of the clock from the delay, slope and setup tables of the library, the capacitances of the pins and the wire load of the library. It SHALL name the cells on the longest path.

#### Scenario: Rising and falling edges
- **WHEN** two inverters follow each other whose outputs rise slower than they fall
- **THEN** only one of the two SHALL count as rising

#### Scenario: Registers
- **WHEN** a path ends in a flip-flop
- **THEN** its setup time SHALL be part of the period

#### Scenario: Agreement with OpenSTA
- **WHEN** all flip-flops use clocks that are inputs of the design, and the outputs have no load
- **THEN** the period SHALL be within 1 ps of that of OpenSTA with lumped loads

#### Scenario: Library without timing
- **WHEN** the library does not say how long a cell of the netlist takes
- **THEN** synthesis SHALL succeed without a period

### Requirement: Load limits
The system SHALL report how many cells drive a larger load than the library allows.

#### Scenario: Too many receivers
- **WHEN** the load of an output exceeds its `max_capacitance`
- **THEN** the cell SHALL be counted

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

### Requirement: Shallow trees of buffers
New buffers SHALL get buffers themselves only after all other readers of the signal are grouped. With a limit of readers, no signal SHALL drive more cells than that, except clocks.

#### Scenario: Many readers
- **WHEN** one signal drives 500 cells and the limit is 5
- **THEN** no signal SHALL drive more than 5 cells, and no output SHALL have more than 4 buffers before it
