# Performance

Measured on 2027-01-01 with `tools/bench.py`: Intel Core i9-12900H, Yosys 0.52 with its ABC. The tools
ran in turns on one core, and the fastest run counts. Other programs kept the machine busy meanwhile,
so absolute times are too high for both tools. Yosys measured the results of both tools.

| Design and target | | Ferrite | Yosys and ABC | |
| --- | --- | --- | --- | --- |
| PicoRV32, LUT4 | Time | 0.049 s | 1.35 s | 28 times as fast |
| | Memory | 17 MB | 55 MB | |
| | LUTs | 3400 | 3904 | 12.9 % better |
| | Depth | 9 | 10 | better |
| PicoRV32, LUT5 | Time | 0.062 s | 1.36 s | 22 times as fast |
| | LUTs | 2832 | 3038 | 6.8 % better |
| | Depth | 8 | 8 | equal |
| PicoRV32, LUT6 | Time | 0.068 s | 1.35 s | 20 times as fast |
| | LUTs | 2070 | 2192 | 5.6 % better |
| | Depth | 7 | 7 | equal |
| PicoRV32, sky130 | Time | 0.150 s | 2.25 s | 15 times as fast |
| | Memory | 23 MB | 63 MB | |
| | Area | 76 207 µm² | 78 792 µm² | 3.3 % better |
| | Cells | 6831 | 6066 | **13 % more** |
| | Longest path | 2.83 ns | 5.74 ns | 51 % better |
| 16 multipliers of 32 bits, LUT4 | Time | 0.667 s | 5.09 s | 8 times as fast |
| | Memory | 89 MB | 387 MB | |
| | LUTs | 43 856 | 46 352 | 5.4 % better |
| | Depth | 16 | 17 | better |
| 16 multipliers of 32 bits, sky130 | Time | 1.76 s | 26.1 s | 15 times as fast |
| | Memory | 134 MB | 779 MB | |
| | Area | 576 513 µm² | 581 526 µm² | 0.9 % better |
| | Longest path | 4.58 ns | 10.10 ns | 55 % better |
| biRISC-V core, LUT4 | Time | 0.733 s | 19.2 s | 26 times as fast |
| | Memory | 54 MB | 284 MB | |
| | LUTs | 21 126 | 24 873 | 15.1 % better |
| | Depth | 31 | 59 | better |
| biRISC-V core, LUT6 | Time | 0.913 s | 19.3 s | 21 times as fast |
| | LUTs | 15 206 | 17 696 | 14.1 % better |
| | Depth | 23 | 38 | better |
| biRISC-V core, sky130 | Time | 1.52 s | 52.0 s | 34 times as fast |
| | Memory | 93 MB | 338 MB | |
| | Area | 439 260 µm² | 457 972 µm² | 4.1 % better |
| | Longest path | 9.70 ns | 15.52 ns | 38 % better |
| Ibex core, LUT4 | Time | 0.232 s | 8.23 s | 35 times as fast |
| | Memory | 32 MB | 111 MB | |
| | LUTs | 5971 | 5556 | **7.5 % worse** |
| | Depth | 27 | 27 | equal |
| Ibex core, LUT6 | Time | 0.286 s | 9.69 s | 34 times as fast |
| | LUTs | 4060 | 4047 | **0.3 % worse** |
| | Depth | 19 | 18 | **worse** |
| Ibex core, sky130 | Time | 0.451 s | 6.89 s | 15 times as fast |
| | Memory | 35 MB | 91 MB | |
| | Area | 87 239 µm² | 83 352 µm² | **4.7 % worse** |
| | Longest path | 7.58 ns | 13.25 ns | 43 % better |
| Complete Ibex, LUT4 | Time | 0.215 s | 8.43 s | 39 times as fast |
| | LUTs | 7434 | 7318 | **1.6 % worse** |
| Complete Ibex, LUT6 | Time | 0.274 s | 9.33 s | 34 times as fast |
| | LUTs | 4846 | 5179 | 6 % better |
| Complete Ibex, sky130 | Time | 0.505 s | 10.6 s | 21 times as fast |
| | Area | 135 359 µm² | 133 388 µm² | **1.5 % worse** |

The biRISC-V core is the processor that issues two instructions at once, with its MMU but without caches. It
runs on demand only, with `just biriscv`, and each tool ran once.

Ibex is written in SystemVerilog and is read from its original source, by Yosys 0.72 with `read_slang`. It is the only design here that
becomes larger than with Yosys. `just ibex` repeats this. The complete Ibex also has the register file and the clock gate. Yosys keeps the
gate as a latch and an AND of the clock, and Ferrite turns it into enables of the registers. For `read_slang`, one
initial value of an unused signal becomes an assignment, which does not change Ferrite's netlist.

For sky130, both tools add buffers and choose strengths for speed; Yosys does so with `abc -constr`. OpenSTA measures the
longest paths of both netlists. Yosys hands ABC only the logic between the registers, so ABC does not know what the
flip-flops drive.

The ratio of the times depends on the load of the machine, and varies by about a factor of two.

## After placement and routing

`just place` places and routes PicoRV32 on an iCE40 HX8K with nextpnr, and takes the median of five starts. Here
Yosys is version 0.72 with `synth_ice40`.

| | Logic cells | Block RAMs | Clock | Slowest and fastest |
| --- | --- | --- | --- | --- |
| Ferrite | 2260 | 4 | 82.3 MHz | 76.3 to 86.2 |
| Yosys | 2100 | 4 | 61.8 MHz | 59.0 to 63.2 |
| Yosys, without carry chains | 2317 | 4 | 42.1 MHz | 41.6 to 43.9 |
| Ferrite, without block RAM | 4609 | 0 | 76.7 MHz | 74.7 to 77.6 |
| Yosys, without block RAM | 4885 | 0 | 61.4 MHz | 60.0 to 65.1 |

With block RAM, Ferrite's result is a third faster and needs 8 % more cells. The rows without it are from before
Ferrite could use it here.

Smaller memories. A write that may meet a read waits for a cycle in both:

| | Ferrite | Yosys |
| --- | --- | --- |
| `tools/fpga/ram.v`, 2048 words of 16 bits | 75 logic cells, 8 block RAMs, 282 MHz | 75, 8, 229 MHz |
| `tests/designs/ram_ports.v` | 159 logic cells, 7 block RAMs, 301 MHz | 142, 7, 233 MHz |

Small designs like these depend much on the placement: with other names for the signals of `ram.v`, Yosys reaches
283 MHz, and Ferrite the same 282 MHz. So these clocks do not show that either is faster.

`just place` also places PicoRV32 on an iCE40 UP5K, once with its hardware multiplication (`ENABLE_FAST_MUL`).
Yosys runs as `synth_ice40 -device u -dsp`:

| | Logic cells | Block RAMs | Multipliers | Clock | Slowest and fastest |
| --- | --- | --- | --- | --- | --- |
| Ferrite, with multiplication | 2840 | 4 | 4 | 28.2 MHz | 26.9 to 28.6 |
| Yosys, with multiplication | 2494 | 4 | 4 | 27.6 MHz | 26.1 to 28.2 |
| Ferrite | 2260 | 4 | 0 | 30.1 MHz | 29.2 to 32.4 |
| Yosys | 2102 | 4 | 0 | 25.8 MHz | 24.9 to 26.4 |

With multiplication, the clocks are equal within the spread, and Ferrite needs 14 % more cells.

And on an ECP5 25F of the slowest speed grade, with `synth_ecp5`:

| | LUTs | Clock | Slowest and fastest |
| --- | --- | --- | --- |
| Ferrite | 2050 | 101.7 MHz | 94.4 to 104.9 |
| Yosys | 1969 | 98.3 MHz | 96.8 to 103.8 |
| Ferrite, with hardware multiplication | 2254 | 88.9 MHz | 88.2 to 90.3 |
| Yosys, with hardware multiplication | 2196 | 84.2 MHz | 81.3 to 85.1 |
| Ferrite, without LUT memory | 3270 | 97.2 MHz | 91.8 to 101.2 |
| Yosys, without LUT memory | 3635 | 95.0 MHz | 92.8 to 100.6 |

Both keep the registers of the core in LUT memory. Ferrite needs 4 % more LUTs than Yosys there, and 10 % fewer without
it, in the first version for this FPGA. Those clocks are equal within the spread. With hardware multiplication, both use
4 multipliers, and Ferrite's result is 6 % faster with 3 % more LUTs. LUTs count those in carry cells and
memory. LUTs with 5 inputs, which consist of two, make logic without adders about
9 % faster than with 4 alone.

Block RAM on the ECP5, median of 15 starts:

| | Ferrite | Yosys |
| --- | --- | --- |
| `tools/fpga/ram.v`, 2048 words of 16 bits | 28 LUTs, 2 block RAMs, 265 MHz | 28, 2, 261 MHz |

## Registers and rewriting

Removing registers with one value took PicoRV32 from 86 651 to 82 439 µm², and rewriting to 81 830 µm².
Another 955 µm² were registers that only load `x`. Reads from its register file that share decoded
lines saved 5276 µm², and 250 LUTs with 4 inputs. LUTs with 6 inputs gain nothing from that.
Removal and rewriting take about 10 ms there, and about 0.2 s for the 16 multipliers, which gain only 0.1 %.

Arms of a `case` that agree in some bits share the logic for these. Before the rewriting, pieces with up to 8 inputs are
written as sums of products without common factors. Both together made the core of Ibex 2 % smaller, and its decoder for compressed
instructions up to 15 %. The longest path of PicoRV32 in sky130 became 6 % longer, and the whole run takes 3 to 20 % longer.
ABC repeats such steps several times, which is most of the reason why Ibex is still smaller with Yosys.

## Depth of the results

The mapper keeps 16 ways to cover each node. It used to keep 12, of which only one was chosen for speed.
Now 12 of the 16 are, which took PicoRV32 from 9 to 8 levels of LUT5, from 8 to 7 of LUT6 and from 22 to
20 cells, and the multipliers from 12 to 11 levels of LUT6. Mapping takes up to 40 % longer. Keeping 200 for
each node would gain no more depth for PicoRV32 in LUTs, and about 1 % of area in cells.

For cells, the mapper allows paths 10 % longer than the shortest to save area. It used to count cells on a path. Now it adds up their
delays, all with the same small load, as strengths and buffers that suit the real one are chosen later. That made the
longest path 13 % shorter on average over five designs, for 1 % more area and 7 % more time. Without the 10 %, it would be another
4 % shorter, for 2 % more area.

Loops that look for an entry, and long `else if`, used to become one multiplexer after the other. They are
trees now, which took the biRISC-V core from 57 to 33 levels of LUT4, and from 99 to 45 cells. PicoRV32
has no long chains.

## Sums and comparisons

Sums of several terms, and choices between sums, share one adder. That took another 3 to 4 % of the LUTs
of PicoRV32 and 877 µm², and two levels of cells. LUTs and levels for 32 bits, with Yosys for comparison:

| | LUT4 | Yosys | LUT6 | Yosys |
| --- | --- | --- | --- | --- |
| `a + b + carry` | 111, 7 | 109, 7 | 82, 5 | 82, 5 |
| `a + b + c` | 144, 7 | 189, 8 | 103, 5 | 142, 6 |
| `s ? a - b : a + b` | 135, 8 | 160, 10 | 84, 5 | 127, 7 |
| `a < b` | 49, 5 | 50, 5 | 27, 4 | 28, 4 |
| `a + b` | **109**, 7 | 105, 7 | 78, 5 | 82, 5 |

In sky130 cells, a comparison of 32 bits went from 687 to 532 µm². PicoRV32 gains nothing from that, as it
also tests the same words for equality.

## Merging equal logic

Ferrite simulates all nodes with 16 384 patterns, and a SAT solver proves which of the candidates are
equal. On one core, the fastest of 15 runs each:

| Design and target | Without | With | Size without | Size with |
| --- | --- | --- | --- | --- |
| biRISC-V core, LUT4 | 310 ms | 683 ms | 28 245 cells | 28 206 cells |
| PicoRV32, LUT4 | 42 ms | 61 ms | 5043 cells | 5034 cells |
| PicoRV32, LUT6 | 64 ms | 85 ms | 3659 cells | 3655 cells |
| PicoRV32, sky130 | 138 ms | 156 ms | 74 504 µm² | 74 410 µm² |
| 16 multipliers, LUT4 | 721 ms | 924 ms | 44 880 cells | 44 880 cells |

The gain is only about 0.2 % on PicoRV32, as rewriting finds much of the same, and nothing on multipliers, whose proofs are too hard and end at
their limit. `--no-sweep` saves the time. ABC gains as little from the same step alone.

Results vary with the design. The divider among the test designs shrinks from 248 to 134 LUTs, and from
depth 20 to 16.

The worst case known is thousands of address decoders, whose outputs random patterns almost never set:
4000 of them (`tools/decoders.py shared 4000`) take 0.54 s instead of 0.33 s. The number of extra
simulations and of fruitless proofs is bounded.

## When a GPU helps

Time to simulate random graphs of 50 levels, in milliseconds, from `just crossover` (NVIDIA RTX A5500
Laptop, Intel Iris Xe, 20 hardware threads):

| Nodes | Patterns | 1 thread | More threads (number) | NVIDIA | Intel |
| --- | --- | --- | --- | --- | --- |
| 9 579 | 16 384 | 2.5 | 0.7 (20) | 1.4 | 7.8 |
| 95 371 | 16 384 | 26 | 12 (20) | 4.4 | 17 |
| 95 371 | 65 536 | 106 | 37 (20) | 16 | 64 |
| 952 996 | 16 384 | 396 | 161 (15) | 69 | 200 |
| 952 996 | 65 536 | 1390 | 433 (15) | 241 | 605 |
| 2 860 664 | 16 384 | 1140 | 513 (5) | 204 | 1199 |

Threads share at most 1 GiB, so large graphs get fewer of them.

- An open NVIDIA device beats all threads from somewhere between 10 000 and 95 000 nodes on, by about
  2 to 2.5 times for large graphs. The integrated GPU is slower than the threads.
- **Finding and opening a device takes 0.2 to 0.3 s, and once took more than 2 s.** Counting that, no
  design here gains from a GPU: with `--gpu on`, PicoRV32 takes 0.28 s and not 0.04 s, and a design
  with a million gates 3.8 s and not 3.7 s.
- `--gpu auto` counts the start, and opened no device in any of these designs. It does so from about a
  million nodes with 65 536 patterns on.

A GPU will pay off when later milestones simulate many times with one open device.

## Finished layouts

`tools/librelane.py` takes PicoRV32 through LibreLane 3.1.1 to a sky130 layout, once from Ferrite's netlist and once
with LibreLane's own synthesis by Yosys. None of the layouts has routing or design rule errors, and all match their
netlists. With a clock of 5 ns:

| | Ferrite | Yosys | |
| --- | --- | --- | --- |
| Cells | 103 487 µm² | 103 149 µm² | equal |
| Wires | 371 mm | 400 mm | 7.2 % better |
| Shortest period between registers | 4.17 ns | 5.96 ns | 30 % better |
| Shortest period with inputs and outputs | 4.46 ns | 6.30 ns | 29 % better |
| Power | 49.4 mW | 47.6 mW | **3.8 % worse** |

The periods are those of the typical corner, for which LibreLane optimizes. At 5 ns, neither netlist meets the slowest corner. At
20 ns, Ferrite's does, with 7.28 ns to spare in the slowest of nine corners and no errors, where that of Yosys misses by 1.37 ns. It then has
94 549 µm² of cells, and that of Yosys 103 081 µm².

biRISC-V was only taken to the clock trees, for 12 ns. There the longest path between registers takes 8.2 ns with Ferrite and
14.3 ns with Yosys, and the cells 531 721 and 564 848 µm².

When the mapper counted cells instead of delays, PicoRV32 took 97 208 µm² and 5.21 ns. Before LibreLane repairs the timing, both
netlists have the same area. It then makes more cells stronger in the faster one, as that still helps.

### With clock gates

Before placement, `--clock-gates` makes the netlists smaller and slightly faster. Yosys has the pass `clockgate`, here also
with groups of at least 4:

| Cells | Ferrite | with gates | Yosys | with gates |
| --- | --- | --- | --- | --- |
| PicoRV32 | 78 704 µm² | **64 367 µm²** | 78 995 µm² | 66 538 µm² |
| biRISC-V | 445 733 µm² | **403 339 µm²** | 456 703 µm² | 405 200 µm² |

Ferrite's netlists are those for layout here. LibreLane's own synthesis has no clock gates, so its layouts can only be compared with
those of Ferrite without them. PicoRV32 at 5 ns, before the mapper used delays:

| | Without | With gates |
| --- | --- | --- |
| Cells | 97 208 µm² | 86 776 µm² |
| Shortest period between registers | 4.47 ns | 4.47 ns |
| Shortest period with inputs and outputs | 5.21 ns | 4.93 ns |
| Power, estimated | 48.3 mW | 9.6 mW |

The estimate of the power rests on OpenSTA's assumptions about how often signals change, not on a program. In a simulation of a loop
of sums, shifts and stores, 20 % of the clock edges reach the registers. At 20 ns, the layout with gates has no violation in
any of the nine corners. At 5 ns, the slowest corner still fails, and inputs change too early there.

## What this does not show

- **Smaller is not better in every way.** In PicoRV32, Ferrite uses more and smaller cells than Yosys, as
  it builds reads from gates and not from multiplexer cells. That takes more wires, whose area counts
  only after placement and routing.
- ABC restructures logic more thoroughly. Designs without large register files gain less from Ferrite.
- Nine cases from three designs are few, and none of them is very large.
- **More cells are not counted against area.** Building enables from plain flip-flops and logic would take
  PicoRV32 down by another 3 %, as sky130's flip-flop with enable is large. It would also need 42 % more
  cells, and thus more wires and power, so Ferrite does not do it.
- The longest paths are estimates before placement. [Real wires change them](#finished-layouts).
- Yosys runs its general `synth` script, which also looks for state machines and shared arithmetic.
- The memory of ABC, which Yosys starts as another program, is not included.

## WebAssembly

The same flow in the WebAssembly engine of Node 22 took 1.2 to 1.7 times as long as the native build on
PicoRV32, for LUT4 and sky130. Browsers were not measured. Native builds lose nothing by this support.
