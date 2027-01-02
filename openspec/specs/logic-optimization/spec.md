# logic-optimization Specification

## Purpose

Makes the logic of a design smaller before mapping, without changing what it does.

## Requirements

### Requirement: Registers with one value are removed
Synthesis SHALL replace a register by a constant if its value at power-on, its resets and its data can only give one value.

#### Scenario: Registers that depend on each other
- **WHEN** two registers start at 0 and each only loads the value of the other
- **THEN** both SHALL become the constant 0

#### Scenario: A register that changes once
- **WHEN** a register is 0 at power-on and loads 1
- **THEN** it SHALL stay a register

### Requirement: Registers without effect are removed
Synthesis SHALL remove registers that no output depends on.

#### Scenario: A counter that nothing reads
- **WHEN** only the counter itself reads its value
- **THEN** the netlist SHALL NOT contain the counter

### Requirement: Rewriting never makes logic worse
Rewriting SHALL keep the function of all outputs, and SHALL NOT increase the number of gates or the depth of the logic before mapping.

#### Scenario: Random logic
- **WHEN** random logic is rewritten
- **THEN** simulation SHALL give the same outputs, with at most as many gates and at most the same depth

### Requirement: The time of rewriting is bounded for each gate
The work for a gate SHALL NOT depend on the amount of logic below it.

#### Scenario: Long chains
- **WHEN** a chain of 60 000 gates is rewritten
- **THEN** it SHALL finish within seconds

### Requirement: Shared logic of case arms
For each bit, arms of a `case` statement that give the same value SHALL share the logic that selects it.

#### Scenario: Words that differ in other bits
- **WHEN** four arms give `a` and four give `b` for a bit, and all differ in other bits
- **THEN** this bit SHALL need one LUT with 4 inputs

### Requirement: Larger pieces as sums of products
Synthesis SHALL replace a piece of logic with up to 8 inputs by a factored sum of products where that saves gates and does not make the design deeper.

#### Scenario: Common factors
- **WHEN** logic computes `a*c + a*d + b*c + b*d`
- **THEN** it SHALL become `(a + b) * (c + d)`
