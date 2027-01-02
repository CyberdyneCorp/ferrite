The LUT mapper works this way already: a first round for speed, and then rounds for area in which each node
has a latest time. For cells, both phases of a node have a time of their own, and an inverter reads the other
phase. So phases are visited in the order in which they depend on each other, and the times of both are
computed again before one of them changes. Otherwise an inverter may be chosen with an outdated time.

sky130, in µm² and cells of depth:

| Tolerance | none (area only) | 0 % | 10 % | 20 % | Yosys |
| --- | --- | --- | --- | --- | --- |
| PicoRV32 | 74 420, 18 | 74 580, 14 | **74 471, 15** | 74 434, 16 | 77 185, 22 |
| 16 multipliers | 527 846, 31 | 560 978, 21 | **536 795, 23** | 530 028, 25 | 567 135, 44 |
| biRISC-V core | 423 222, 109 | 423 706, 90 | **423 257, 99** | 423 208, 108 | 438 006, 62 |

10 % gives most of the depth, without the 5 % of area that the last two levels of the multipliers cost.

The core of biRISC-V stays deeper than with Yosys. Its longest path is a loop that lowers to a chain of 32
multiplexers, which no mapper can shorten.
