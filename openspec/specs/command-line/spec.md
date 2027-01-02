# command-line Specification

## Purpose

The `ferrite` program: its options, output, statistics and errors.

## Requirements

### Requirement: Synthesis command
`ferrite synth` SHALL read Verilog or VHDL files and write a netlist, with either `--lut <K>` or `--liberty <file>` selecting the target.

#### Scenario: LUT target
- **WHEN** the user runs `ferrite synth --top cpu --lut 4 cpu.v -o cpu.json`
- **THEN** `cpu.json` SHALL hold the mapped netlist and the exit status SHALL be 0

#### Scenario: Failure
- **WHEN** the input has an error
- **THEN** the program SHALL print it with its location, exit with a nonzero status, and leave an existing output file unchanged

### Requirement: Statistics
The command SHALL report cell counts, logic depth and the time of each stage, and SHALL offer them as JSON.

#### Scenario: Machine-readable report
- **WHEN** the user adds `--stats stats.json`
- **THEN** that file SHALL hold the cell counts, depth and stage times

### Requirement: Use as a library
The complete flow SHALL be available as a library that takes sources as text and returns netlists as text, without access to files, clocks or threads.

#### Scenario: WebAssembly
- **WHEN** the library is built for `wasm32-unknown-unknown`
- **THEN** the build SHALL succeed

### Requirement: Choice of the GPU
`ferrite synth` SHALL accept `--gpu off`, `--gpu auto` and `--gpu on`, and SHALL report the device it used in its statistics.

#### Scenario: No device
- **WHEN** the user asks for `--gpu on` and no device is available
- **THEN** the program SHALL report an error and exit with a nonzero status

#### Scenario: Nothing to simulate
- **WHEN** the user asks for `--gpu on` together with `--no-sweep`
- **THEN** the program SHALL report an error and exit with a nonzero status

#### Scenario: Device fails
- **WHEN** the user asks for `--gpu auto` and the device fails while it works
- **THEN** the program SHALL warn, finish on the CPU and give the same netlist

#### Scenario: Small design
- **WHEN** the user asks for `--gpu auto` and the CPU is expected to finish sooner than the GPU with its start
- **THEN** the program SHALL use the CPU and SHALL NOT open a device

### Requirement: FPGA families
The option `--fpga` SHALL take `ice40` for iCE40 HX and LP, `ice40up` for iCE40 UltraPlus, and `ecp5` for ECP5.

#### Scenario: Multipliers only where they exist
- **WHEN** a design with a product is mapped with `--fpga ice40`
- **THEN** the netlist SHALL have no `SB_MAC16`

### Requirement: Clock period in the output
`ferrite synth` SHALL print the shortest clock period and both ends of the longest path for library cells with timing data, and SHALL add the path to the statistics. `--output-load` SHALL set the load of each output in picofarads, and SHALL otherwise be that of four of the smallest inverters.

#### Scenario: Statistics
- **WHEN** a design is mapped to a library with timing data and `--stats stats.json`
- **THEN** that file SHALL hold the period and each cell on the path with its load, slope and time

#### Scenario: LUTs
- **WHEN** a design is mapped to LUTs
- **THEN** no period SHALL be reported

### Requirement: Wanted clock period
`ferrite synth` SHALL accept `--period` with a time in nanoseconds for library cells, and SHALL warn if the longest path takes longer. The statistics SHALL hold the number of buffers and of cells with another strength.

#### Scenario: Period that is too short
- **WHEN** the longest path takes longer than `--period`
- **THEN** the program SHALL write the fastest netlist that it found, warn, and exit with status 0

### Requirement: Limit of readers
`ferrite synth` SHALL accept `--max-fanout` with a number of at least 2 for library cells. With `--for-layout` it SHALL be 10 unless the user gives another one.

#### Scenario: Netlist for layout
- **WHEN** a design is mapped with `--for-layout`
- **THEN** no signal other than a clock SHALL drive more than 10 cells

### Requirement: Option for clock gates
`ferrite synth` SHALL accept `--clock-gates` for library cells, and `--clock-gates=N` with the smallest number of registers for a gate. Without a number it SHALL be 4.

#### Scenario: No number
- **WHEN** the user gives `--clock-gates`
- **THEN** groups of 4 or more registers SHALL get a clock gate

### Requirement: Language of a file
Files that end in `.vhd` or `.vhdl`, in any case, SHALL be read as VHDL, and all others as Verilog.

#### Scenario: Both languages
- **WHEN** one run gets VHDL and Verilog files
- **THEN** they SHALL be one design, whose top module may be in either language

#### Scenario: Macros for VHDL
- **WHEN** the user gives `-D` and all files are VHDL
- **THEN** the program SHALL report an error
