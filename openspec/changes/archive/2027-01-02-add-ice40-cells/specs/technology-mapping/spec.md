## ADDED Requirements

### Requirement: Cells of iCE40 FPGAs
The mapper SHALL map logic and flip-flops to the cells `SB_LUT4` and `SB_DFF` with its variants.

#### Scenario: Place and route
- **WHEN** nextpnr reads the netlist of PicoRV32
- **THEN** it SHALL place and route it

#### Scenario: Value at power-on
- **WHEN** a register has the value 1 at power-on
- **THEN** its flip-flop SHALL store the inverse
- **AND** the name of the stored bit SHALL end in `$inverse`

#### Scenario: Synchronous reset with an enable
- **WHEN** a synchronous reset acts while the enable of the register is low
- **THEN** the register SHALL take its reset value
