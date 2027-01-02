# technology-mapping Specification

## Purpose

Covers logic with LUTs or with the cells of a library.

## Requirements

### Requirement: LUT mapping
The mapper SHALL cover the logic with LUTs of at most K inputs, for K from 3 to 6.

#### Scenario: Input limit
- **WHEN** a design is mapped with K = 4
- **THEN** every LUT in the result SHALL have at most 4 inputs

### Requirement: Standard-cell mapping
The mapper SHALL map logic and flip-flops to cells of a given Liberty file, using only cells it describes and none marked `dont_use`.

#### Scenario: sky130
- **WHEN** PicoRV32 is mapped with the sky130 high-density Liberty file
- **THEN** every instance in the result SHALL be a cell of that file

#### Scenario: Insufficient library
- **WHEN** the library has no flip-flop that can implement a register, even with added logic
- **THEN** the mapper SHALL report an error that names the register and the missing kind of cell

### Requirement: Shared cuts
Both mappers SHALL use the same cut enumeration.

#### Scenario: Same cuts
- **WHEN** both mappers run on one AIG with the same cut limits
- **THEN** they SHALL choose from identical cut sets

### Requirement: Cell netlists have a bounded depth
The cell mapper SHALL reduce area only as far as the result stays within 10 % of the depth, in cells, that it reaches when it maps for depth.

#### Scenario: Multiplier
- **WHEN** a multiplier is mapped to cells
- **THEN** its depth SHALL be at most 1.1 times that of the mapping for depth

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

### Requirement: Carry chains of iCE40 FPGAs
For iCE40 FPGAs, sums of 3 bits or more SHALL use `SB_CARRY` cells, each with the same signals as the `SB_LUT4` that adds the same bit, so that both fit in one logic cell.

#### Scenario: Adder
- **WHEN** a sum of 16 bits is mapped
- **THEN** the netlist SHALL have 16 LUTs and 15 carry cells
