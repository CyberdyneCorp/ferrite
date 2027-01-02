# simulation Specification

## Purpose

Simulates many patterns at once on processors and GPUs, to compare the nodes of a design.

## Requirements

### Requirement: Signatures of all nodes
Ferrite SHALL compute a signature for every node of an AIG from a chosen number of input patterns, such that nodes with the same or the inverse function have equal signatures.

#### Scenario: Equal functions
- **WHEN** two nodes compute `a ^ b` with different structure
- **THEN** their signatures SHALL be equal

### Requirement: Results do not depend on the device
Signatures SHALL be bit-identical for every number of threads and every compute device.

#### Scenario: GPU against CPU
- **WHEN** the same graph and number of patterns are simulated on the CPU and on a WebGPU device
- **THEN** all signatures SHALL be equal

### Requirement: The GPU is optional
Ferrite SHALL build and work without GPU support, and the library without it SHALL build for `wasm32-unknown-unknown`.

#### Scenario: Build without the feature
- **WHEN** Ferrite is built without the GPU feature
- **THEN** the build SHALL NOT contain `wgpu`, and synthesis SHALL give the same netlists
