## ADDED Requirements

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
