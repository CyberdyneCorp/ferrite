## Why

Yosys and ABC are the standard open synthesis flow, but they run mostly on one thread and exchange
designs through files. In Yosys 0.52, running ABC took about
10 % of the time on PicoRV32 (`synth_ice40`) and 25 % on a bank of 16 multipliers (`synth -lut 4`).
Word-level passes such as `opt_expr`, `opt_clean` and `techmap` together took more in both. A faster
tool must therefore improve the whole flow, not only the logic optimizer.

This change builds the thinnest complete flow, so that every later improvement can be measured and
checked for equivalence from the beginning.

## What Changes

- A Verilog-2005 frontend for the synthesizable subset that PicoRV32 needs.
- A word-level IR, and its lowering to an and-inverter graph (AIG) with registers.
- Structural hashing, constant propagation and depth balancing.
- One cut engine with two mappers: LUTs of K inputs, and Liberty standard cells.
- Output as Yosys-compatible JSON and as structural Verilog.
- A `ferrite synth` command, and the same flow as a library that also builds for WebAssembly.
- An equivalence check in CI by Yosys/ABC, and a benchmark against them.

## Non-goals

- WebGPU. It is the next change, and needs the AIG of this one. The design here leaves room for it.
- A JavaScript interface and a web page. Only the library build for browsers is part of this change.
- SystemVerilog and VHDL.
- Vendor cells, carry chains, block RAM and DSP inference. Memories become registers.
- Timing-driven mapping, sizing and buffering.
- Area parity with ABC. The gap is measured and reported here, and closed in M2.
- Retiming, and merging or removing registers by sequential analysis.

## Capabilities

### New Capabilities

- `verilog-frontend`: reading and elaborating Verilog-2005 for synthesis.
- `logic-core`: the word-level IR, the AIG, and function-preserving optimization.
- `technology-mapping`: cuts, LUT mapping and standard-cell mapping.
- `netlist-output`: JSON and Verilog netlists.
- `command-line`: the `ferrite` program.

### Modified Capabilities

None.

## Impact

- New Cargo workspace; nothing existing is affected.
- CI needs Yosys and a pinned sky130 Liberty file, which is downloaded and not stored in the repository.
