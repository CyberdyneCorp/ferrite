## MODIFIED Requirements

### Requirement: Unintended latches are errors
The frontend SHALL report an error when a combinational `always` block does not assign a signal on every path, unless the signal is the latch of a clock gate.

#### Scenario: Missing else
- **WHEN** a combinational block assigns `q` only inside an `if` without `else`
- **THEN** the frontend SHALL report an error that names `q`

## ADDED Requirements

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
