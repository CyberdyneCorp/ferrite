## ADDED Requirements

### Requirement: Chains of choices are shallow
Three or more multiplexers that only feed one another SHALL be built as a tree that keeps the priority of the conditions. Conditions and words that are ready late SHALL be joined late.

#### Scenario: Search in a loop
- **WHEN** a loop over 32 entries assigns a word for each entry that matches
- **THEN** the last entry that matches SHALL win
- **AND** the depth SHALL grow with the logarithm of the number of entries
