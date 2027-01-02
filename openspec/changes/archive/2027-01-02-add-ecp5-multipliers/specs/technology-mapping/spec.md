## ADDED Requirements

### Requirement: Multipliers of ECP5 FPGAs
For ECP5 FPGAs, products SHALL use `MULT18X18D` cells without a limit for their number. Operands of more than 18 bits SHALL be split over several cells. Small products SHALL use LUTs.

#### Scenario: One cell
- **WHEN** two words of 18 bits are multiplied, signed or unsigned
- **THEN** the netlist SHALL have one `MULT18X18D`

#### Scenario: Wide product
- **WHEN** two words of 36 bits are multiplied, and all 72 bits of the result are in use
- **THEN** the netlist SHALL have 4 `MULT18X18D` cells

#### Scenario: One signed operand
- **WHEN** a signed word is multiplied with an unsigned one
- **THEN** only the pin for the sign of the first SHALL be 1
