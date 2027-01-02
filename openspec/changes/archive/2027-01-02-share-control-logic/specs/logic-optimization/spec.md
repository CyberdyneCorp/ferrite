## ADDED Requirements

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
