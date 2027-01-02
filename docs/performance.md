# Performance

Measured on 2027-01-01 with `tools/bench.py`: Intel Core i9-12900H, Yosys 0.52 with its ABC. The tools
ran in turns on one core, and the fastest run counts. Other programs kept the machine busy meanwhile,
so absolute times are too high for both tools. Yosys measured the results of both tools.

| Design and target | | Ferrite | Yosys and ABC | |
| --- | --- | --- | --- | --- |
| PicoRV32, LUT4 | Time | 0.045 s | 1.36 s | 30 times as fast |
| | Memory | 17 MB | 55 MB | |
| | LUTs | 3561 | 3904 | 8.8 % better |
| | Depth | 10 | 10 | equal |
| PicoRV32, sky130 | Time | 0.104 s | 2.12 s | 20 times as fast |
| | Memory | 20 MB | 62 MB | |
| | Area | 75 599 µm² | 77 185 µm² | 2.1 % better |
| | Cells | 6620 | 5687 | **16 % more** |
| | Depth | 22 | 22 | equal |
| PicoRV32, LUT5 | LUTs | 2898 | 3038 | 4.6 % better |
| | Depth | 9 | 8 | **worse** |
| PicoRV32, LUT6 | LUTs | 2145 | 2192 | 2.1 % better |
| | Depth | 8 | 7 | **worse** |
| 16 multipliers of 32 bits, LUT4 | Time | 0.606 s | 5.18 s | 9 times as fast |
| | Memory | 82 MB | 387 MB | |
| | LUTs | 43 904 | 46 352 | 5 % better |
| | Depth | 16 | 17 | better |
| 16 multipliers of 32 bits, sky130 | Time | 1.20 s | 24.2 s | 20 times as fast |
| | Memory | 111 MB | 779 MB | |
| | Area | 531 830 µm² | 567 135 µm² | 6.2 % better |

The ratio of the times depends on the load of the machine, and varies by about a factor of two.

## Registers and rewriting

Removing registers with one value took PicoRV32 from 86 651 to 82 439 µm², and rewriting to 81 830 µm².
Another 955 µm² were registers that only load `x`. Reads from its register file that share decoded
lines saved 5276 µm², and 250 LUTs with 4 inputs. LUTs with 6 inputs gain nothing from that.
Removal and rewriting take about 10 ms there, and about 0.2 s for the 16 multipliers, which gain only 0.1 %.

## Merging equal logic

Ferrite simulates all nodes with 16 384 patterns, and a SAT solver proves which of the candidates are
equal. On one core, the fastest of 15 runs each:

| Design and target | Without | With | Size without | Size with |
| --- | --- | --- | --- | --- |
| PicoRV32, LUT4 | 44 ms | 66 ms | 5150 cells | 5139 cells |
| PicoRV32, LUT6 | 59 ms | 83 ms | 3727 cells | 3723 cells |
| PicoRV32, sky130 | 132 ms | 153 ms | 75 753 µm² | 75 599 µm² |
| 16 multipliers, LUT4 | 667 ms | 865 ms | 44 928 cells | 44 928 cells |

The gain is only about 0.2 % on PicoRV32, as rewriting finds much of the same, and nothing on multipliers, whose proofs are too hard and end at
their limit. `--no-sweep` saves the time. ABC gains as little from the same step alone.

Results vary with the design. The divider among the test designs shrinks from 248 to 134 LUTs, and from
depth 20 to 16.

The worst case known is thousands of address decoders, whose outputs random patterns almost never set:
4000 of them (`tools/decoders.py shared 4000`) take 2 s instead of 0.7 s. The time grows in proportion to
the design, as the number of extra simulations is bounded.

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

## What this does not show

- **Smaller is not better in every way.** In PicoRV32, Ferrite uses more and smaller cells than Yosys, as
  it builds reads from gates and not from multiplexer cells. That takes more wires, whose area counts
  only after placement and routing.
- ABC restructures logic more thoroughly. Designs without large register files gain less from Ferrite.
- Six cases from two designs are few, and neither design is large.
- **More cells are not counted against area.** Building enables from plain flip-flops and logic would take
  PicoRV32 down by another 3 %, as sky130's flip-flop with enable is large. It would also need 42 % more
  cells, and thus more wires and power, so Ferrite does not do it.
- Delay in nanoseconds is not compared. Cells are chosen for area only, always in the smallest
  strength, and without regard to load.
- Yosys runs its general `synth` script, which also looks for state machines and shared arithmetic.
- The memory of ABC, which Yosys starts as another program, is not included.

## WebAssembly

The same flow in the WebAssembly engine of Node 22 took 1.2 to 1.7 times as long as the native build on
PicoRV32, for LUT4 and sky130. Browsers were not measured. Native builds lose nothing by this support.
