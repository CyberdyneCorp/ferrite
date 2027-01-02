## ADDED Requirements

### Requirement: Digits from macros
The digits of a number with a base SHALL be accepted when a macro supplies them. A base without digits SHALL be an error.

#### Scenario: Macro as value
- **WHEN** a source defines `VALUE` as `3` and uses ``32'd`VALUE``
- **THEN** the number SHALL be 3 with 32 bits
