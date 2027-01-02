# vhdl-frontend Specification

## Purpose

Reads VHDL-2008, reports mistakes, and elaborates a design to one flat module.

## Requirements

### Requirement: Synthesizable VHDL-2008 subset
The frontend SHALL accept entities with generics and ports, architectures, packages, components, entity instances, blocks, `generate`, concurrent, conditional and selected assignments, combinational and clocked processes, variables, `if`, `case`, `case?`, loops whose number of steps is constant, functions, procedures, aliases, aggregates, enumerations, integers with ranges, arrays and records, and SHALL have `std_logic_1164` and `numeric_std` built in.

#### Scenario: Proof against GHDL
- **WHEN** a test design is mapped to LUTs, iCE40, ECP5 or library cells
- **THEN** the netlist SHALL be proven equal to what GHDL reads from the same source

#### Scenario: Order of units
- **WHEN** an entity or package is used before its place in the files
- **THEN** elaboration SHALL succeed with the same result

#### Scenario: Case of names
- **WHEN** a name is declared as `State` and used as `STATE`
- **THEN** both SHALL mean the same signal

### Requirement: Types and widths
The frontend SHALL follow the types of the language. Operands, assignments and maps whose types or widths do not fit SHALL be errors.

#### Scenario: Width of an assignment
- **WHEN** three bits are assigned to a signal of four bits
- **THEN** the frontend SHALL report an error that has both widths

#### Scenario: Numbers in plain vectors
- **WHEN** a source adds 1 to a `std_logic_vector`
- **THEN** the frontend SHALL report an error

### Requirement: No silent omissions
The frontend SHALL report an error with file, line and column for every construct it does not support, unless the construct has no effect on synthesis, in which case it SHALL follow a documented list.

#### Scenario: Unsupported construct
- **WHEN** an entity has an `inout` port
- **THEN** the frontend SHALL report an error at that port
- **AND** no netlist SHALL be written

### Requirement: Unintended latches are errors
The frontend SHALL report an error when a process without a clock, or a concurrent assignment, does not assign a signal on every path, or needs the value of a variable from its last run.

#### Scenario: Missing else
- **WHEN** a process with `all` assigns `q` only inside an `if` without `else`
- **THEN** the frontend SHALL report an error that names `q`

#### Scenario: Variable that is read first
- **WHEN** a process without a clock reads a variable that it has not assigned on some path, and a signal depends on it
- **THEN** the frontend SHALL report an error that names the variable

### Requirement: Encoding of enumerations
The values of an enumeration SHALL be binary numbers in the order of their declaration, with the first one being 0.

#### Scenario: States
- **WHEN** a type has the values `Idle`, `Run` and `Stop`
- **THEN** a register of this type SHALL have two bits, and `Stop` SHALL be 2

### Requirement: Names of registers
Registers SHALL have the names that GHDL gives them: in lower case, with the path of labels, and with bits counted from the right end of a vector.

#### Scenario: Register in a generate loop
- **WHEN** the signal `Store` of an instance `One` in the loop `G` with the index 3 is a register
- **THEN** its lowest bit SHALL have the name `g[3].one.store[0]`

### Requirement: Robust against any input
The frontend SHALL NOT panic, recurse or loop without bound on any input text.

#### Scenario: Deep nesting
- **WHEN** an expression nests deeper than the limit
- **THEN** the frontend SHALL report an error

#### Scenario: Recursion without end
- **WHEN** a function calls itself in every case
- **THEN** the frontend SHALL report an error
