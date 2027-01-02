## Why

M1 of the roadmap is a WebGPU backend for bit-parallel simulation. Nothing in `ferrite synth` uses
simulation yet, so a backend alone would make nothing faster or smaller. Simulation pays off when it
finds nodes that seem equal and a SAT solver then proves and merges them (SAT sweeping). More patterns
leave fewer false candidates, and each false one costs a call of the solver.

An experiment with `wgpu` 31 gave these times to simulate all nodes and return one 64-bit signature
each. All devices gave identical signatures. Other programs were running, so the times are rough.

| Nodes | Patterns | CPU, 1 thread | CPU, 16 threads | Intel Iris Xe | NVIDIA A5500 |
| --- | --- | --- | --- | --- | --- |
| 23 000 (PicoRV32) | 65 536 | 51 ms | 11 ms | 16 ms | 6 ms |
| 131 000 (16 multipliers) | 65 536 | 314 ms | 76 ms | 82 ms | 27 ms |
| 1 045 000 (128 multipliers) | 16 384 | 556 ms | 214 ms | 159 ms | 63 ms |

Opening the NVIDIA device took another 110 to 190 ms, and finding the adapters up to 2.4 s the first
time. Ferrite needs about 30 ms for all of PicoRV32, so **the GPU cannot help small designs**. It is
for large ones, and for later work that simulates again and again.

Candidates in Ferrite's own logic for PicoRV32 (12 430 ANDs): 878 after 2 048 patterns, 577 after
65 536. That bounds the gain at 4.6 % of the ANDs. In ABC, `fraig` alone saved 1.2 % of the ANDs and
1.6 % of the LUTs of PicoRV32.

## What Changes

- Signatures of all nodes from many patterns, on the CPU with one or more threads.
- The same on WebGPU, as an optional feature, with identical results.
- SAT sweeping, moved here from M2 as the first user of both.
- `ferrite synth --gpu off|auto|on`, where `auto` opens a device only if the work is worth it.
- A benchmark that finds the size from which the GPU is faster, device start included.

## Non-goals

- Other uses of the GPU: truth tables of cuts, scoring of rewriting candidates, SAT.
- Rewriting, refactoring and resubstitution, which stay in M2. The area gap to ABC will remain.
- WebGPU inside a browser. The design must allow it, but this change tests native builds only.
- Making small designs faster with the GPU.

## Capabilities

### New Capabilities

- `simulation`: signatures of all nodes, on CPU and GPU.
- `logic-sweeping`: merging of nodes that are proved equal.

### Modified Capabilities

- `command-line`: choice of the device.

## Impact

- New crates `ferrite-sim`, `ferrite-gpu` and `ferrite-sat`. `wgpu` is a large dependency, so it is
  behind a feature, and the library without it still builds for `wasm32-unknown-unknown`.
- Synthesis will take longer, as sweeping is new work. The change reports by how much.
- Builds on `add-synthesis-slice`, which must be merged first.
