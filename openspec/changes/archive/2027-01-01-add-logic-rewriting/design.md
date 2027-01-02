## Registers

The search for constants starts with no value for any register and adds the values that can occur: that
at power-on, those of resets that can act, and those of the data input while the enable can be active.
Inputs have both values. An AND passes on the values that its inputs allow. What is left with one value
at the end is constant. Starting from nothing and not from everything also finds registers that are
constant only because others are.

Each node gains at most two values and its readers are visited after each, so the time is linear.

Correlation between signals is ignored: `a & !a` in different gates counts as either value. Sweeping,
which runs before, has removed most of those.

A register that never gets a value is `x` forever, and becomes 0.

## Rewriting

The old gates are visited from inputs to outputs, and a new graph is built. For each gate, the cuts
with up to 4 inputs give functions. A structure is synthesized for each function, once per function. It
is accepted if fewer gates are in use afterwards, or equally many with a lower level. No node gets a
higher level than the depth of the design allows.

Use counts are exact at any time. To try a cut, its leaves are held in use, so the work stays within the
cut and does not depend on the size of the logic below it.

Measured on PicoRV32, in sky130 cells after removal of registers:

| Steps | Time | Gates | Area |
| --- | --- | --- | --- |
| none | 1 ms | 12 177 | 82 439 µm² |
| 4 inputs | 12 ms | 11 780 | 81 830 µm² |
| 6 inputs, three rounds | 79 ms | 11 649 | 83 538 µm² |

**Fewer gates are not always less area.** Accepting structures of equal size gave the fewest gates, but
hid multiplexers from the mapper, which has a cheap cell for them. So they are not accepted.

## Proof

The checker compares logic between registers with the same names. For a register that the netlist lacks,
it finds the value that it might always have by simulation. It then proves that no such register ever
leaves its value while all of them have theirs, which is an induction over time. If one does leave it, it
counts as a free input instead. The proof then fails if the register matters. A build that wrongly
removes registers was caught in every design that has them.
