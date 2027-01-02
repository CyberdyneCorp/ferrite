## ADDED Requirements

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
