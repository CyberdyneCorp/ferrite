## ADDED Requirements

### Requirement: Clock gates
On request, Ferrite SHALL put one clock gate of the library before all registers that share a clock and an enable, if there are at least as many as asked for. Without the request, no clock SHALL pass through a clock gate.

#### Scenario: Two groups
- **WHEN** eight registers share one enable, two share another, and the smallest group is 4
- **THEN** the netlist SHALL have one clock gate

#### Scenario: Synchronous reset
- **WHEN** the registers also have a synchronous reset, which acts without the enable
- **THEN** the gate SHALL pass the clock during the reset

#### Scenario: Library without clock gates
- **WHEN** the library has none that can be used
- **THEN** synthesis SHALL fail with an error that says so
