## ADDED Requirements

### Requirement: Attribute for reads that meet a write
The frontend SHALL take the attribute `no_rw_check` on an array as the promise that any value will do for a read of an element that is written at the same moment.

#### Scenario: Attribute on an array
- **WHEN** an array with `(* no_rw_check *)` is read and written with one clock
- **THEN** the netlist SHALL have no flip-flops that hold back the write
