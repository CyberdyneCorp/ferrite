# mixed-languages Specification

## Purpose

How modules in Verilog, SystemVerilog and VHDL work together in one design.

## Requirements

### Requirement: Designs in several languages
Files in Verilog, SystemVerilog and VHDL SHALL be accepted in one run, and a module in one language SHALL be able to have instances of modules in another.

#### Scenario: Entity in a module
- **WHEN** a module in Verilog has an instance of an entity with a generic `width` of 7
- **THEN** the netlist SHALL be proven equal to the one that Yosys and GHDL read

#### Scenario: Module in an entity
- **WHEN** an architecture has an instance of a component whose name is that of a module in Verilog, except for its case
- **THEN** the instance SHALL be that module

### Requirement: Instances in another language fit
An instance of a module in another language SHALL be an error if a port or parameter does not exist, if the widths or directions of a component differ from its module, if an input is not connected, or if a value does not fit its generic.

#### Scenario: Component with another width
- **WHEN** a component has a port with 1 bit, and the port of the module in Verilog has 2
- **THEN** the run SHALL report an error that names the port and both widths

#### Scenario: Design that contains itself
- **WHEN** a module in Verilog and an entity contain each other
- **THEN** the run SHALL report an error
