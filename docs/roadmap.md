# Roadmap

Each milestone is one or more OpenSpec changes. Only M0 is specified so far; later ones are direction,
not commitment.

| Milestone | Outcome | Done when |
| --- | --- | --- |
| **M0** Slice | Verilog-2005 subset to generic LUT4 and to sky130 cells, on one shared core | PicoRV32 maps to both, and both are proved equivalent to the RTL |
| **M1** WebGPU | `wgpu` backend for bit-parallel AIG simulation | Bit-identical to CPU, with the crossover size measured |
| **M2** Quality | Rewriting, refactoring, resubstitution, SAT sweeping, choices | Area and depth within 5 % of Yosys/ABC over the benchmark set, still faster |
| **M3** FPGA | iCE40 then ECP5 cells: carry chains, BRAM, DSP | nextpnr places and routes the result, and a design runs on a board |
| **M4** ASIC | Timing-driven mapping, buffering, sizing, clock gates | LibreLane accepts the netlist in place of Yosys's |
| **M5** SystemVerilog | The synthesizable part of IEEE 1800-2017 | Ibex synthesizes from its original source |
| **M6** VHDL | The synthesizable part of VHDL-2008, in the same IR | A mixed-language design synthesizes |
| **M7** Better circuits | Design space exploration, delay-aware restructuring, GPU-evaluated candidates | Beats Yosys/ABC on area or delay at equal runtime |
| **M8** Huge designs | Partitioned, hierarchical and incremental synthesis | Multi-million-gate designs within stated memory bounds |

M5 may move before M3 and M4 if users need SystemVerilog sooner.

## Where WebGPU helps

| Work | Fit | Reason |
| --- | --- | --- |
| Random simulation for equivalence classes | Good | Wide, regular, integer-only, no branches |
| Truth tables of many cuts | Good | Independent small jobs |
| Scoring many rewriting candidates | Possible | Parallel scoring, but the commits are sequential |
| Parsing, elaboration, SAT search, netlist edits | Poor | Pointer chasing and branches |

Transfers cost time, so small designs will stay on the CPU. M1 measures where the crossover is before
any more work moves to the GPU. Unlike Ohmic's floating-point work, all of this is integer
arithmetic, so results can be exactly equal on every device.
