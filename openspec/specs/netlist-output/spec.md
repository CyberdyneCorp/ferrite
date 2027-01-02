# netlist-output Specification

## Purpose

Writes mapped designs as JSON and Verilog for other tools.

## Requirements

### Requirement: JSON netlist
Ferrite SHALL write LUT netlists in the JSON format of Yosys, with its internal cell names.

#### Scenario: Read by Yosys
- **WHEN** Yosys reads the file with `read_json`
- **THEN** it SHALL accept the file and `check -assert` SHALL pass

### Requirement: Verilog netlist
Ferrite SHALL write mapped netlists as structural Verilog-2005, with escaped identifiers where needed.

#### Scenario: Read by other tools
- **WHEN** Icarus Verilog compiles a standard-cell netlist with the library's models
- **THEN** it SHALL report no errors

### Requirement: Ports are preserved
The top module of a netlist SHALL have the name, port names, directions, widths and bit order of the RTL.

#### Scenario: Ascending range
- **WHEN** the RTL declares `input [0:7] d`
- **THEN** the netlist SHALL declare `d` with the same range

### Requirement: Cells of FPGAs
The JSON writer SHALL write cells of FPGAs with their parameters as strings of binary digits, as Yosys does.

#### Scenario: LUT
- **WHEN** a netlist for iCE40 FPGAs has a LUT
- **THEN** its cell SHALL have the parameter `LUT_INIT` with 16 binary digits
