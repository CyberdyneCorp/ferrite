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
