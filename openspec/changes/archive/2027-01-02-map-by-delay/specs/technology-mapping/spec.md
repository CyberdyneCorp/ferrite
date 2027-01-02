## RENAMED Requirements

- FROM: `### Requirement: Cell netlists have a bounded depth`
- TO: `### Requirement: Cell netlists have bounded paths`

## MODIFIED Requirements

### Requirement: Cell netlists have bounded paths
The cell mapper SHALL reduce area only as far as the longest path stays within 10 % of the one that it reaches when it maps for speed. It SHALL add up the delays that the library gives for a small load, or count cells if the library lacks them.

#### Scenario: Multiplier
- **WHEN** a multiplier is mapped to cells
- **THEN** its longest path SHALL be at most 1.1 times that of the mapping for speed, by the mapper's own measure

#### Scenario: Slow gate
- **WHEN** one gate takes longer than several others that do the same together
- **THEN** it SHALL not be used on the longest path
