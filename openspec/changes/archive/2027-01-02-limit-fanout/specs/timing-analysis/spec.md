## ADDED Requirements

### Requirement: Shallow trees of buffers
New buffers SHALL get buffers themselves only after all other readers of the signal are grouped. With a limit of readers, no signal SHALL drive more cells than that, except clocks.

#### Scenario: Many readers
- **WHEN** one signal drives 500 cells and the limit is 5
- **THEN** no signal SHALL drive more than 5 cells, and no output SHALL have more than 4 buffers before it
