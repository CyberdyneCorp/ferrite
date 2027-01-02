# Roadmap

Each milestone is one or more OpenSpec changes. M0, M1, T1 and the first part of M2 are specified so
far; later ones are direction, not commitment.

| Milestone | Outcome | Done when |
| --- | --- | --- |
| **M0** Slice | Verilog-2005 subset to generic LUT4 and to sky130 cells, on one shared core | PicoRV32 maps to both, and both are proved equivalent to the RTL |
| **M1** WebGPU | `wgpu` backend for bit-parallel AIG simulation, and SAT sweeping as its first user | Identical netlists with and without GPU, with the crossover size measured |
| **M2** Quality | Rewriting, refactoring, resubstitution, choices | Area and depth within 5 % of Yosys/ABC over the benchmark set, still faster |
| **T1** Terminal interface | `ferrite tui`, built with [Termite](https://github.com/vanedaltro/termite): sources and targets, live progress of each step, cells, area and depth, and comparison of runs | A design can be synthesized, inspected and compared without leaving the terminal |
| **M3** FPGA | iCE40 then ECP5 cells: carry chains, BRAM, DSP | nextpnr places and routes the result, and a design runs on a board |
| **M4** ASIC | Timing-driven mapping, buffering, sizing, clock gates | LibreLane accepts the netlist in place of Yosys's |
| **M5** SystemVerilog | The synthesizable part of IEEE 1800-2017 | Ibex synthesizes from its original source |
| **M6** VHDL | The synthesizable part of VHDL-2008, in the same IR | A mixed-language design synthesizes |
| **M7** Better circuits | Design space exploration, delay-aware restructuring, GPU-evaluated candidates | Beats Yosys/ABC on area or delay at equal runtime |
| **M8** Huge designs | Partitioned, hierarchical and incremental synthesis | Multi-million-gate designs within stated memory bounds |

M2 meets its goal with PicoRV32 and a bank of multipliers, for LUTs with 4 to 6 inputs and sky130 cells.
Sums of more than two terms still take more LUTs and levels than with Yosys. Once that is solved, the
larger benchmark below has to confirm the results.

M5 may move before M3 and M4 if users need SystemVerilog sooner.

T1 is done. Starting runs when a file changes, and browsing the netlist, may follow. The libraries stay
free of it, so that they still build for browsers.

## Benchmarks

Everyday checks use PicoRV32, a small RISC-V core that synthesizes in well under a second. A larger core
follows when M2 is closer to its goal: [biRISC-V](https://github.com/ultraembedded/biriscv) issues two
instructions at once, has caches and an MMU, and about 13 000 lines. Because of its size it will be a
recipe of its own, to run before a milestone is closed, and not part of `just ci` or of CI.

## Where WebGPU helps

| Work | Fit | Reason |
| --- | --- | --- |
| Random simulation for equivalence classes | Good | Wide, regular, integer-only, no branches |
| Truth tables of many cuts | Good | Independent small jobs |
| Scoring many rewriting candidates | Possible | Parallel scoring, but the commits are sequential |
| Parsing, elaboration, SAT search, netlist edits | Poor | Pointer chasing and branches |

Opening a device takes longer than the synthesis of most designs, so [M1's measurements](performance.md#when-a-gpu-helps)
keep the CPU as the default. An open device is 2 to 2.5 times as fast as all threads on large graphs,
which will matter once M2 and M7 simulate many times. Unlike Ohmic's floating-point work, all of this is integer
arithmetic, so results can be exactly equal on every device.
