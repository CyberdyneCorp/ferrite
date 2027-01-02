## MODIFIED Requirements

### Requirement: Unsupported SystemVerilog is an error
The frontend SHALL report an error with file, line and column for interfaces, classes and every other construct it does not support, except those that the user guide lists as ignored.

#### Scenario: Interface
- **WHEN** a file has an `interface`
- **THEN** the frontend SHALL report an error at that place

