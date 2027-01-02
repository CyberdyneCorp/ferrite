# verilog-frontend Specification

## Purpose

Reads Verilog-2005, reports mistakes, and elaborates a design to one flat module.

## Requirements

### Requirement: Synthesizable Verilog-2005 subset
The frontend SHALL accept modules, parameters, `generate`, continuous assignments, combinational and edge-triggered `always` blocks, functions, tasks without timing, `case`/`casez`/`casex`, constant-bound loops, memories, signed arithmetic, hierarchy and the standard preprocessor directives.

#### Scenario: PicoRV32
- **WHEN** the unmodified `picorv32.v` is read with top module `picorv32` and default parameters
- **THEN** elaboration SHALL succeed without errors

#### Scenario: Width and sign rules
- **WHEN** an expression mixes operands of different widths and signedness
- **THEN** its result SHALL follow the expression sizing rules of IEEE 1364-2005 clause 5

### Requirement: No silent omissions
The frontend SHALL report an error with file, line and column for every construct it does not support, unless the construct has no effect on synthesis, in which case it SHALL follow a documented list.

#### Scenario: Unsupported construct
- **WHEN** a module contains a `fork` block
- **THEN** the frontend SHALL report an error at that block
- **AND** no netlist SHALL be written

### Requirement: Unintended latches are errors
The frontend SHALL report an error when a combinational `always` block does not assign a signal on every path, unless the signal is the latch of a clock gate.

#### Scenario: Missing else
- **WHEN** a combinational block assigns `q` only inside an `if` without `else`
- **THEN** the frontend SHALL report an error that names `q`

### Requirement: Robust against any input
The frontend SHALL NOT panic or recurse without bound on any input text.

#### Scenario: Deep nesting
- **WHEN** an expression nests deeper than the documented limit
- **THEN** the frontend SHALL report an error

### Requirement: Digits from macros
The digits of a number with a base SHALL be accepted when a macro supplies them. A base without digits SHALL be an error.

#### Scenario: Macro as value
- **WHEN** a source defines `VALUE` as `3` and uses ``32'd`VALUE``
- **THEN** the number SHALL be 3 with 32 bits

### Requirement: Attribute for reads that meet a write
The frontend SHALL take the attribute `no_rw_check` on an array as the promise that any value will do for a read of an element that is written at the same moment.

#### Scenario: Attribute on an array
- **WHEN** an array with `(* no_rw_check *)` is read and written with one clock
- **THEN** the netlist SHALL have no flip-flops that hold back the write

### Requirement: Clock gates in the source
If the clock of a register is the AND of a clock and a latch that follows its data while that clock is 0, the register SHALL get that clock, and SHALL keep its value at edges before which the data of the latch was 0. If anything else depends on the latch, it SHALL be an error.

#### Scenario: Gate after a gate
- **WHEN** the clock of a register passes through two gates
- **THEN** the register SHALL store only if both enables are 1

#### Scenario: Falling edge
- **WHEN** a register stores at the falling edge of a gated clock
- **THEN** the frontend SHALL report an error that names the latch

### Requirement: Initial values are constant
An initial value that is not constant SHALL be an error if anything reads the variable.

#### Scenario: Unused variable
- **WHEN** nothing reads a variable whose initial value depends on an input
- **THEN** the design SHALL be accepted
