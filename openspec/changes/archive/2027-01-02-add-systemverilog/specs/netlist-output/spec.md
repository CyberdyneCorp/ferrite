## ADDED Requirements

### Requirement: Names of inverted registers
If a library cell stores the inverse of a register and no wire has the value itself, the netlist SHALL give the output of the cell the name of the register followed by `$inverse`.

#### Scenario: Reset to one without a set input
- **WHEN** a register becomes 1 by an asynchronous reset, and the library only has flip-flops that become 0
- **THEN** the netlist SHALL have a name for the register, with or without `$inverse`
