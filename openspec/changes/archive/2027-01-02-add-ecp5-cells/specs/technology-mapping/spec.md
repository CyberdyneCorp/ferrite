## ADDED Requirements

### Requirement: Cells of ECP5 FPGAs
For ECP5 FPGAs, the mapper SHALL use `LUT4`, `PFUMX`, `TRELLIS_FF` and `CCU2C` cells. A LUT with 5 inputs SHALL consist of two `LUT4` and a `PFUMX`.

#### Scenario: Place and route
- **WHEN** nextpnr reads the netlist of PicoRV32
- **THEN** it SHALL place and route it

#### Scenario: Adder
- **WHEN** two words of 16 bits are added
- **THEN** the netlist SHALL have 8 `CCU2C` cells and no LUTs

#### Scenario: Controls that act while low
- **WHEN** the clock, the enable or the reset of a register acts on the falling edge or while it is low
- **THEN** the flip-flop SHALL invert it, without a LUT

### Requirement: Power-on and reset on ECP5 FPGAs
The netlist SHALL have the values of the source at power-on and after a reset, except where an asynchronous reset gives another value than power-on.

#### Scenario: Synchronous reset to another value
- **WHEN** a register has the value 1 at power-on and 0 after a synchronous reset
- **THEN** the reset SHALL be part of the logic

#### Scenario: Asynchronous reset to another value
- **WHEN** a register has the value 1 at power-on and 0 after an asynchronous reset
- **THEN** it SHALL have the value of the reset in both cases
- **AND** a warning SHALL say how many bits lose their value
