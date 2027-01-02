## ADDED Requirements

### Requirement: Cell netlists have a bounded depth
The cell mapper SHALL reduce area only as far as the result stays within 10 % of the depth, in cells, that it reaches when it maps for depth.

#### Scenario: Multiplier
- **WHEN** a multiplier is mapped to cells
- **THEN** its depth SHALL be at most 1.1 times that of the mapping for depth
