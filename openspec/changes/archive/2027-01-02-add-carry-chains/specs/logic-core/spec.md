## ADDED Requirements

### Requirement: Adders as cells
Where the target has carry chains, sums SHALL be built from cells that add three bits. The logic SHALL stay free of loops through these cells, and cells that no output depends on SHALL be removed.

#### Scenario: Sum that feeds itself
- **WHEN** each bit of a sum depends on lower bits of the same sum
- **THEN** the design SHALL be accepted
- **AND** the netlist SHALL equal the source

#### Scenario: Unused bits
- **WHEN** only the low bits of a sum are in use
- **THEN** the netlist SHALL have no cells for the others
