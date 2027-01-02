# Ferrite

Ferrite is an open-source logic synthesis tool written in Rust: RTL in, a mapped netlist for an FPGA
or a chip out. It aims to be an alternative to Yosys and ABC, first by being faster at equal quality.
It is part of the CyberdyneCorp EDA tools, beside [Ohmic](https://github.com/CyberdyneCorp/ohmic)
(circuit simulation) and [Hefesto](https://github.com/CyberdyneCorp/Hefesto) (VLSI layout).

**Status: early, but it works.** Ferrite reads Verilog-2005 and maps it to LUTs or to the cells of a
Liberty file. PicoRV32 is proved equivalent to its source for LUT4, LUT6 and sky130. Ferrite is much
faster than Yosys and ABC there. It needs fewer LUTs, but still 5 % more area for PicoRV32 in sky130 cells: see the
[measurements](docs/performance.md).

```sh
cargo build --release
target/release/ferrite synth cpu.v --top cpu --lut 4 -o cpu.json
target/release/ferrite tui cpu.v --top cpu      # run, compare and run again in the terminal
```

- [User guide](docs/user-guide.md): options, supported Verilog, differences from Yosys
- [Roadmap](docs/roadmap.md): WebGPU, better quality, FPGA families, SystemVerilog, VHDL
- [Specifications](openspec/specs), and the [changes](openspec/changes/archive) that led to them with their designs

To work on Ferrite, run `just ci`. It needs Yosys, ABC, Icarus Verilog and OpenSpec.

Licensed under MIT or Apache-2.0, at your option.
