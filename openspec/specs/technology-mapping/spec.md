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

### Requirement: Cell netlists have bounded paths
The cell mapper SHALL reduce area only as far as the longest path stays within 10 % of the one that it reaches when it maps for speed. It SHALL add up the delays that the library gives for a small load, or count cells if the library lacks them.

#### Scenario: Multiplier
- **WHEN** a multiplier is mapped to cells
- **THEN** its longest path SHALL be at most 1.1 times that of the mapping for speed, by the mapper's own measure

#### Scenario: Slow gate
- **WHEN** one gate takes longer than several others that do the same together
- **THEN** it SHALL not be used on the longest path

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

### Requirement: Block RAM of iCE40 FPGAs
For iCE40 FPGAs, arrays of 256 bits or more and up to 2048 words SHALL use `SB_RAM40_4K` cells if all writes at one moment go to one element, and if each read is stored in a register without reset and value at power-on, or has an address that comes straight from registers. Arrays that nothing writes SHALL need 1024 bits. Other arrays SHALL become registers.

#### Scenario: Widths
- **WHEN** an array has 300, 600 or 1100 words
- **THEN** each block RAM SHALL give 8, 4 or 2 bits

#### Scenario: Values at power-on
- **WHEN** an `initial` block gives the array its content
- **THEN** the block RAM SHALL have the same content

#### Scenario: Bytes with enables of their own
- **WHEN** a write changes only some bits of an element
- **THEN** the other bits SHALL keep their value

### Requirement: Reads that meet a write
A netlist SHALL NOT depend on what a block RAM gives for an element that is written at the same clock edge, unless the source allows any value there or the ports have different clocks. The register SHALL get the value from before the write.

#### Scenario: Both ports in use
- **WHEN** an element is read and written at the same clock edge
- **THEN** the netlist SHALL equal the source, with the output of the block RAM taken as unknown

#### Scenario: Either port in use
- **WHEN** the array is read only if it is not written
- **THEN** the netlist SHALL have no flip-flops for the array

#### Scenario: One clock with two names
- **WHEN** a module has a clock for each port, and both are connected to one signal
- **THEN** the ports SHALL count as having one clock

### Requirement: Reads that follow an address register
If the address of a read comes from registers with the clock edge of the writes, the value SHALL equal the element with that address at any time, also directly after a write to it. Such an array SHALL stay in registers if both the address and the array have known values at power-on.

#### Scenario: Write to the element that is shown
- **WHEN** the address stays the same and its element is written
- **THEN** the value SHALL change with the edge that writes

#### Scenario: Register file
- **WHEN** PicoRV32 is mapped to an iCE40
- **THEN** its registers SHALL use 4 block RAMs
- **AND** the netlist SHALL equal the source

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

### Requirement: LUT memory of ECP5 FPGAs
For ECP5 FPGAs, an array SHALL use `TRELLIS_DPR16X4` cells where they take less area than registers, if all writes come from one process with a rising edge, and if all writes at one moment go to one element. Reads SHALL show an element at any time, with any address.

#### Scenario: One copy for each address
- **WHEN** an array of 16 words with 16 bits is read with two addresses
- **THEN** the netlist SHALL have 8 cells

#### Scenario: More than 16 elements
- **WHEN** an array has 40 words
- **THEN** the netlist SHALL have 3 cells for every 4 bits and each address

#### Scenario: Write that depends on a read
- **WHEN** an element is replaced by a function of its own value
- **THEN** the array SHALL use LUT memory, without an error about a loop

#### Scenario: Values at power-on
- **WHEN** an `initial` block gives the array its content
- **THEN** every copy SHALL have the same content

#### Scenario: Register file of a processor
- **WHEN** PicoRV32 is mapped to an ECP5
- **THEN** its registers SHALL use 32 cells
- **AND** the netlist SHALL equal the source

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

### Requirement: Block RAM of ECP5 FPGAs
For ECP5 FPGAs, arrays of up to 16384 words SHALL use `DP16KD` cells under the same conditions for reads and writes as on iCE40 FPGAs, if they have at least 2048 bits for each cell, or 4096 if nothing writes them. Other arrays SHALL use LUT memory or registers. The requirements for reads that meet a write and for reads that follow an address register SHALL also hold here.

#### Scenario: Widths
- **WHEN** an array has 512, 1024, 2048, 4096, 8192 or 16384 words
- **THEN** the words of its cells SHALL have 36, 18, 9, 4, 2 or 1 bits

#### Scenario: Bytes with enables of their own
- **WHEN** an array has 512 words with 4 bytes that are written apart
- **THEN** it SHALL use one cell

#### Scenario: Small array
- **WHEN** an array has less than 2048 bits
- **THEN** it SHALL NOT use block RAM

#### Scenario: One bit with an enable
- **WHEN** an array has 4096 words of one bit, and the register of the result has an enable
- **THEN** it SHALL use one cell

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
