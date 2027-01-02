# Roadmap

Each milestone is one or more OpenSpec changes. M0, M1, M2 and T1 are specified so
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
| **M7** Better circuits | Refactoring, resubstitution and choices, design space exploration, delay-aware restructuring, GPU-evaluated candidates | Beats Yosys/ABC on area or delay at equal runtime |
| **M8** Huge designs | Partitioned, hierarchical and incremental synthesis | Multi-million-gate designs within stated memory bounds |

M2 is done: PicoRV32, a bank of multipliers and the biRISC-V core need less area than with Yosys and ABC, at
equal or lower depth, for all targets in [performance.md](performance.md). Refactoring, resubstitution and choices
were not needed for that, and move to M7.

M3 has started: nextpnr places and routes PicoRV32 on an iCE40 from Ferrite's netlist, with
carry chains and its registers in block RAM, and products use the multipliers of the iCE40 UltraPlus. On
an ECP5, all of that works too, and small arrays use LUT memory. What is left is the run on a board, which needs
someone who has one.

M4 is done: Ferrite finds the longest path through library cells and agrees with OpenSTA. It chooses gates for their delay,
adds buffers and clock gates, and chooses strengths. Clock periods are 39 to 54 % shorter than with Yosys on three designs, in less
area. LibreLane finishes the layout of PicoRV32 without errors at 20 ns. At 5 ns, its layout is 29 % faster than with
Yosys, in the same area.

M5 is reached: [Ibex](https://github.com/lowRISC/ibex) synthesizes from its original source, with its register file and
clock gate, and is proven equal for LUTs, iCE40, ECP5 and sky130 with its slow multiplier. Interfaces and the constructs that the
[user guide](user-guide.md#systemverilog) lists as missing may follow. The core alone is 5 to 8 % larger than with
Yosys for LUT4 and sky130, the first design that is.

M6 is reached: designs in VHDL-2008, and designs that mix it with Verilog in both directions, synthesize and are proven equal to what
GHDL and Yosys read. The constructs that the [user guide](user-guide.md#vhdl) lists as missing may follow.

T1 is done. Starting runs when a file changes, and browsing the netlist, may follow. The libraries stay
free of it, so that they still build for browsers.

## Benchmarks

Everyday checks use PicoRV32, a small RISC-V core that synthesizes in well under a second. The core of
[biRISC-V](https://github.com/ultraembedded/biriscv) is five times as large and issues two instructions at once.
Its proofs take more than ten minutes, so `just biriscv` runs before a milestone is closed, and is not part
of `just ci` or of CI. Its caches are left out so far. `just ibex` does the same for Ibex in a few minutes.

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
