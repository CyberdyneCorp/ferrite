## ADDED Requirements

### Requirement: Block RAM of iCE40 FPGAs
For iCE40 FPGAs, arrays of 256 bits or more and up to 2048 words SHALL use `SB_RAM40_4K` cells if all writes at one moment go to one element, and if everything that reads the array is a register without reset and value at power-on. Arrays that nothing writes SHALL need 1024 bits. Other arrays SHALL become registers.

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
