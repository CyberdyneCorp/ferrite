## ADDED Requirements

### Requirement: Cells of FPGAs
The JSON writer SHALL write cells of FPGAs with their parameters as strings of binary digits, as Yosys does.

#### Scenario: LUT
- **WHEN** a netlist for iCE40 FPGAs has a LUT
- **THEN** its cell SHALL have the parameter `LUT_INIT` with 16 binary digits
