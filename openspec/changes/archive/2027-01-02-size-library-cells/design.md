**Buffers.** The tables of the library tell which buffer, with which load, drives the most in the least time: `buf_4` with
33 fF for sky130. Every signal with more load gets a tree. Its readers are sorted by the time they have to spare, and those
with the most go behind buffers first. The time comes from an analysis in which no load is larger than that, as otherwise
the few huge ones would hide everything else.

**Strengths.** Each round finds the time to spare everywhere, for a goal 2 % below the best period so far. Then it goes from
the ends of the paths to their starts, so that each cell knows its load. A cell takes the smallest strength that is in
time, or else the one that gains most, counting what its larger inputs cost the cells before it. A stronger cell must
gain at least 15 % of what a buffer takes for the same area. Without this price, the multipliers grew by another 2 %.
Rounds end after two without a better result.

**Which round wins.** Fewest cells with too much load, then the shortest period, or any within `--period`, then the least
area.

**What stays.** Clocks get their trees after placement. A register that drives an output of the design keeps it, as they
may share a name. Other outputs move to buffers only if many share one signal.

| sky130, measured by OpenSTA | Before | After | Yosys with `abc -constr` |
| --- | --- | --- | --- |
| PicoRV32 | 7.71 ns, 74 470 µm² | 3.00 ns, 76 762 µm² | 5.74 ns, 78 792 µm² |
| 16 multipliers | 5.50 ns, 536 795 µm² | 4.82 ns, 570 888 µm² | 10.10 ns, 581 526 µm² |
| biRISC-V | 190 ns, 423 953 µm² | 10.45 ns, 440 111 µm² | 15.52 ns, 457 972 µm² |

This takes 20 ms for PicoRV32 and 200 ms for each of the others, about 15 % of the whole run.
