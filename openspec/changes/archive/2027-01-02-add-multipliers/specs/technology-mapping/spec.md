## ADDED Requirements

### Requirement: Multipliers of iCE40 UltraPlus FPGAs
For iCE40 UltraPlus FPGAs, products SHALL use up to 8 `SB_MAC16` cells. Operands of more than 16 bits SHALL be split over several cells. Products that are small, or for which too few cells are left, SHALL use LUTs.

#### Scenario: One cell
- **WHEN** two words of 16 bits are multiplied, signed or unsigned
- **THEN** the netlist SHALL have one `SB_MAC16` and no LUTs

#### Scenario: Wide product
- **WHEN** two words of 32 bits are multiplied, and all 64 bits of the result are in use
- **THEN** the netlist SHALL have 4 `SB_MAC16` cells

#### Scenario: Too many products
- **WHEN** a design has 10 products of 16 by 16 bits
- **THEN** 8 of them SHALL use `SB_MAC16` cells

#### Scenario: Loop
- **WHEN** an operand of a product depends on the same product without a register
- **THEN** an error SHALL report the loop
