## ADDED Requirements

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
