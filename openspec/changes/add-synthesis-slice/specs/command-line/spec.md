## ADDED Requirements

### Requirement: Synthesis command
`ferrite synth` SHALL read Verilog files and write a netlist, with either `--lut <K>` or `--liberty <file>` selecting the target.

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
