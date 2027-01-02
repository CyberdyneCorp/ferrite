## 1. Simulation on the CPU

- [x] 1.1 `ferrite-sim`: level order, patterns from a counter, signatures as sums; tests against `Aig::simulate`
- [x] 1.2 Threads as a feature; property test that any split gives the same signatures

## 2. WebGPU

- [x] 2.1 `ferrite-gpu`: choice of the adapter, batches with reused buffers, errors as values
- [ ] 2.2 Property test: signatures equal those of the CPU, on `llvmpipe` in CI and on real devices locally (passes locally on all devices; open until CI ran)
- [x] 2.3 Graphs with one node, with levels of more than 65 535 nodes, and too large for the device

## 3. Sweeping

- [x] 3.1 Try SAT solvers in pure Rust against the criteria of the design, and record the choice
- [x] 3.2 Candidates from signatures, proofs in topological order, patterns from failed proofs
- [x] 3.3 Sweeping in the flow, with a switch to turn it off; all equivalence proofs still pass
- [x] 3.4 Regression test that netlists are identical for one thread, many threads and the GPU

## 4. Program and measurement

- [x] 4.1 `--gpu off|auto|on`, and the device in the statistics
- [x] 4.2 Benchmark over graph sizes, with and without the start of the device; sets the threshold of `auto`
- [x] 4.3 `docs/performance.md`: crossover, gain in area, added time, and cases where the GPU loses
- [x] 4.4 User guide, README and roadmap
