# terminal-interface Specification

## Purpose

The `ferrite tui` command, for repeated runs of a design with a comparison of their results.

## Requirements

### Requirement: Runs in the terminal interface
`ferrite tui` SHALL synthesize the design when it opens and again on request, reading the sources each time, and SHALL give the same netlists as `ferrite synth`.

#### Scenario: A source changes
- **WHEN** the user edits a source and asks for another run
- **THEN** the new result SHALL be added to the list of runs, with its change in size against the last run for the same target

#### Scenario: The design has an error
- **WHEN** the source has an error
- **THEN** the interface SHALL show it with its place and stay open

### Requirement: Progress
The interface SHALL show which step is running and how long finished steps took, and SHALL accept keys during a run.

#### Scenario: A long run
- **WHEN** a run is in progress
- **THEN** the user SHALL be able to quit

### Requirement: Files are written only on request
The interface SHALL write a netlist only when the user asks for it, and only to the file given with `-o`.

#### Scenario: No file was given
- **WHEN** the user asks to write the netlist and no file was given
- **THEN** nothing SHALL be written and the interface SHALL say how to give one

### Requirement: The interface can be left out
A build without the feature `tui` SHALL NOT depend on Termite.

#### Scenario: Minimal build
- **WHEN** the program is built without default features
- **THEN** its dependencies SHALL NOT include `termite-tui`
