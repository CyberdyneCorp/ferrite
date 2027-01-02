# systemverilog-frontend Specification

## Purpose

Reads SystemVerilog with the same elaboration as Verilog, and says what it cannot read.

## Requirements

### Requirement: Language by file ending
The frontend SHALL read files with the ending `.sv` or `.svh` as SystemVerilog and all others as Verilog-2005.

#### Scenario: A keyword as a name
- **WHEN** a file `a.v` has a wire with the name `logic`
- **THEN** it SHALL be accepted
- **AND** the same text in `a.sv` SHALL be an error

### Requirement: Synthesizable SystemVerilog
The frontend SHALL accept the types, packages, patterns, casts, operators and statements that the user guide lists.

#### Scenario: Ibex
- **WHEN** the unmodified sources of the core of Ibex are read
- **THEN** elaboration SHALL succeed
- **AND** the netlist SHALL be proven equal to the source as `read_slang` reads it

#### Scenario: Early return
- **WHEN** a function returns inside a loop
- **THEN** no later statement of that call SHALL have an effect

#### Scenario: Name in two packages
- **WHEN** a name comes from the wildcard imports of two packages
- **THEN** its use SHALL be an error

### Requirement: Unsupported SystemVerilog is an error
The frontend SHALL report an error with file, line and column for interfaces, `always_latch`, classes and every other construct it does not support, except those that the user guide lists as ignored.

#### Scenario: Interface
- **WHEN** a file has an `interface`
- **THEN** the frontend SHALL report an error at that place

### Requirement: Order of array elements at ports
An unpacked array at a port of the top module SHALL become one word with its first element in the highest bits.

#### Scenario: Output with two elements
- **WHEN** the top module has `output logic [3:0] q [2]`
- **THEN** bits 7 to 4 of the port `q` SHALL be `q[0]`
