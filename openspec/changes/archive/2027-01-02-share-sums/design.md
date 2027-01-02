`Sums` in `ferrite-aig` finds the steps: a sum or product with one use, whose user is a sum. The user takes
over its terms with their signs. `Columns`, which multipliers used already, adds their bits up in a tree
of full adders, and one adder joins the last two rows.

- **Negative terms** add the inverse of each bit and subtract its weight. All these weights are constants,
  so they merge into one. Signed products worked that way already.
- **The carry input** of the last adder takes a third bit of the lowest column. Without it, `a + b + carry`
  or `a - b` would need a row of its own.
- **Values with more uses** stay words of their own, as their adder exists anyway.
- **Unknown bits** make the sum unknown from their place on. Verilog makes all of it unknown.

LUTs and levels for 32 bits:

| | LUT4 before | LUT4 | Yosys | LUT6 before | LUT6 | Yosys |
| --- | --- | --- | --- | --- | --- | --- |
| `a + b + carry` | 168, 9 | 111, 7 | 109, 7 | 121, 7 | 82, 5 | 82, 5 |
| `a + b + c` | 222, 11 | 144, 7 | 189, 8 | 141, 8 | 103, 5 | 142, 6 |
| `s ? a - b : a + b` | 211, 7 | 135, 8 | 160, 10 | 143, 6 | 84, 5 | 127, 7 |

Choosing a term first can cost a level, as the choice for LUT4 shows, when nothing else limits the depth.
It saves a third of the area, so it is always done.
