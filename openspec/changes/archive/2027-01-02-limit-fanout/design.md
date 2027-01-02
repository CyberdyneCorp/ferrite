**Why chains arose.** A new buffer went back among the readers at once. If it had the most time to spare, the next buffer
took it again, and so on. Now all older readers are grouped first, and new buffers wait for the next level.

**Limit of readers.** LibreLane allows ten. With that limit, PicoRV32 takes 0.9 % more area before placement, and less
after it. Other netlists keep no limit, as nothing gets faster before placement.

**Quick layouts.** LibreLane needs a minute for PicoRV32 up to global routing, and the time to spare there ranks the netlists as
the finished layout does. At 3.5, 5 and 7 ns, in the typical corner:

| | 3.5 ns | 5 ns | 7 ns | Cells at 5 ns |
| --- | --- | --- | --- | --- |
| Yosys | -2.21 | -0.71 | 1.26 | 103 104 µm² |
| Before | -0.81 | 0.39 | 1.93 | 98 816 µm² |
| Level by level | | 0.76 | 2.29 | 98 695 µm² |
| With ten readers | -0.55 | 0.81 | 2.33 | 97 181 µm² |

In biRISC-V for 12 ns, the longest path after the clock trees missed by 248 ns before and by 9.5 ns now, where Yosys's netlist
misses by 9.8 ns. All of these end or start at ports.
