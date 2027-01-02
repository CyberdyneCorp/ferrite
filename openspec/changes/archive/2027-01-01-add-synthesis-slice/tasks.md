## 1. Workspace

- [x] 1.1 Cargo workspace, lints, `justfile`, rustfmt and clippy configuration
- [x] 1.2 CI: format, lint, tests, minimum Rust version, `openspec validate --all --strict`
- [x] 1.3 `ferrite-base`: source files, spans, diagnostics

## 2. Core, tested with hand-built netlists

- [x] 2.1 `ferrite-ir`: word-level cells, simplifying builder, resets and enables
- [x] 2.2 `ferrite-aig`: hashed nodes, registers, 64-bit parallel simulation
- [x] 2.3 Lowering of every IR cell, with property tests against a word-level evaluator
- [x] 2.4 Depth balancing

## 3. First complete path: LUT

- [x] 3.1 Cut engine with truth tables
- [x] 3.2 LUT mapper: depth, then area recovery
- [x] 3.3 JSON writer
- [x] 3.4 Equivalence script with Yosys, run in CI, with a deliberately broken netlist that must fail

## 4. Verilog frontend

- [x] 4.1 Preprocessor and lexer
- [x] 4.2 Parser with error recovery and nesting limit
- [x] 4.3 Elaboration: parameters, hierarchy, `generate`, constant functions
- [x] 4.4 Expressions with width and sign rules, checked against Yosys
- [x] 4.5 `always` blocks: registers, resets, enables, latch detection, loops, tasks and functions
- [x] 4.6 Memories as registers
- [x] 4.7 Tests with changed and random sources, which must not crash
- [x] 4.8 `ferrite synth --lut`, statistics; PicoRV32 proved equivalent

## 5. Standard cells

- [x] 5.1 `ferrite-liberty`: cells, functions, areas, flip-flops, `dont_use`
- [x] 5.2 Matching by truth table and area-based cell mapper, including inverters
- [x] 5.3 Flip-flop mapping with reset, set and enable fallbacks
- [x] 5.4 Verilog writer
- [x] 5.5 PicoRV32 on sky130 proved equivalent

## 6. Measurement

- [x] 6.1 Benchmark script against Yosys/ABC: time, memory, area, depth, versions and machine
- [x] 6.2 Run it single-threaded; the target is 5 times faster than `synth -lut 4` on PicoRV32
- [x] 6.3 `docs/performance.md` with the results, including where Ferrite is worse
- [x] 6.4 User guide: supported Verilog, options, differences from Yosys

## 7. WebAssembly

- [x] 7.1 `ferrite-synth`: the flow as a library without files, clocks and threads
- [x] 7.2 Build for `wasm32-unknown-unknown` in CI
- [x] 7.3 Measure the speed of WebAssembly against the native build
