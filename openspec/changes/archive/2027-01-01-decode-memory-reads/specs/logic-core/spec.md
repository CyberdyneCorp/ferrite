## ADDED Requirements

### Requirement: Reads fit the target
Reads of several bits at a variable place SHALL be built in the form that suits the cells or LUTs of the target, and every form SHALL give the same values for all places that exist.

#### Scenario: Standard cells
- **WHEN** a design reads words of 32 bits from a memory of registers and is mapped to cells
- **THEN** all bits of the word SHALL share the decoded lines of the index

#### Scenario: LUTs with 6 inputs
- **WHEN** the same design is mapped to LUT6
- **THEN** the read SHALL be a tree of choices
