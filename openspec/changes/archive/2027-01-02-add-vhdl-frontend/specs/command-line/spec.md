## MODIFIED Requirements

### Requirement: Synthesis command
`ferrite synth` SHALL read Verilog or VHDL files and write a netlist, with either `--lut <K>` or `--liberty <file>` selecting the target.

#### Scenario: LUT target
- **WHEN** the user runs `ferrite synth --top cpu --lut 4 cpu.v -o cpu.json`
- **THEN** `cpu.json` SHALL hold the mapped netlist and the exit status SHALL be 0

#### Scenario: Failure
- **WHEN** the input has an error
- **THEN** the program SHALL print it with its location, exit with a nonzero status, and leave an existing output file unchanged

## ADDED Requirements

### Requirement: Language of a file
Files that end in `.vhd` or `.vhdl`, in any case, SHALL be read as VHDL, and all others as Verilog.

#### Scenario: Both languages
- **WHEN** one run gets VHDL and Verilog files
- **THEN** the program SHALL report an error that says so, and SHALL write no netlist

#### Scenario: Macros for VHDL
- **WHEN** the user gives `-D` with VHDL files
- **THEN** the program SHALL report an error
