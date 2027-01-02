## ADDED Requirements

### Requirement: Reads that follow an address register
If the address of a read comes from registers with the clock edge of the writes, the value SHALL equal the element with that address at any time, also directly after a write to it. Such an array SHALL stay in registers if both the address and the array have known values at power-on.

#### Scenario: Write to the element that is shown
- **WHEN** the address stays the same and its element is written
- **THEN** the value SHALL change with the edge that writes

#### Scenario: Register file
- **WHEN** PicoRV32 is mapped to an iCE40
- **THEN** its registers SHALL use 4 block RAMs
- **AND** the netlist SHALL equal the source

## MODIFIED Requirements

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
