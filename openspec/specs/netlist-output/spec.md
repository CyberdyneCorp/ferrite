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

### Requirement: Outputs in Verilog
In Verilog, an output SHALL be connected to its cell directly, unless the wire has another name from the source, is an input, or already is another output.

#### Scenario: Register that is an output
- **WHEN** a register is declared as an output
- **THEN** the flip-flop SHALL drive the port without an `assign`

### Requirement: Netlists for layout
With `--for-layout`, each output SHALL be driven by a cell of its own, and cells of the library SHALL give all constants. The netlist SHALL hold no `assign` and no constant.

#### Scenario: Shared signal
- **WHEN** two outputs have the same value
- **THEN** a buffer SHALL drive one of them

#### Scenario: Constant output
- **WHEN** an output is always 0
- **THEN** a cell of the library SHALL drive it

#### Scenario: Library without such cells
- **WHEN** the library has no buffer or no cell for a constant that is needed
- **THEN** synthesis SHALL fail with a message that says so

### Requirement: Names of inverted registers
If a library cell stores the inverse of a register and no wire has the value itself, the netlist SHALL give the output of the cell the name of the register followed by `$inverse`.

#### Scenario: Reset to one without a set input
- **WHEN** a register becomes 1 by an asynchronous reset, and the library only has flip-flops that become 0
- **THEN** the netlist SHALL have a name for the register, with or without `$inverse`
