## MODIFIED Requirements

### Requirement: Language of a file
Files that end in `.vhd` or `.vhdl`, in any case, SHALL be read as VHDL, and all others as Verilog.

#### Scenario: Both languages
- **WHEN** one run gets VHDL and Verilog files
- **THEN** they SHALL be one design, whose top module may be in either language

#### Scenario: Macros for VHDL
- **WHEN** the user gives `-D` and all files are VHDL
- **THEN** the program SHALL report an error
