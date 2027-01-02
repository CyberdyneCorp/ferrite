## ADDED Requirements

### Requirement: FPGA families
The option `--fpga` SHALL take `ice40` for iCE40 HX and LP, and `ice40up` for iCE40 UltraPlus.

#### Scenario: Multipliers only where they exist
- **WHEN** a design with a product is mapped with `--fpga ice40`
- **THEN** the netlist SHALL have no `SB_MAC16`
