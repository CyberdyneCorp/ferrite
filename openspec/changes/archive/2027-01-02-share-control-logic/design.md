## Decisions

- **One engine.** Sums are candidates of the existing rewriting, which already counts the gates that a replacement saves and keeps the depth.
- **Algorithms.** Minato and Morreale's algorithm finds the sum, for the function or its inverse. Division by simple divisors factors it. Both are what ABC's `refactor` is based on.
- **Eight inputs, one round.** Ten inputs and more rounds save up to one percent more, but take about twice as long, and make some multipliers a level deeper.
- **At most two levels deeper.** Without this limit, sums replace parts of multipliers, which become deeper in library cells.
