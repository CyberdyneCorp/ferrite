## ADDED Requirements

### Requirement: Carry chains of iCE40 FPGAs
For iCE40 FPGAs, sums of 3 bits or more SHALL use `SB_CARRY` cells, each with the same signals as the `SB_LUT4` that adds the same bit, so that both fit in one logic cell.

#### Scenario: Adder
- **WHEN** a sum of 16 bits is mapped
- **THEN** the netlist SHALL have 16 LUTs and 15 carry cells
