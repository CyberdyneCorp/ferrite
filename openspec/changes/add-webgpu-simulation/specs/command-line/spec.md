## ADDED Requirements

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
