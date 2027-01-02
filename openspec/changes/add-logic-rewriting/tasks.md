## 1. Registers

- [x] 1.1 Compare cells and registers with Yosys to find where the area goes
- [x] 1.2 Remove constant registers and registers without effect; tests for cycles between registers
- [x] 1.3 Prove removed registers in `tools/equiv.py`, and check that wrong removals are found

## 2. Rewriting

- [x] 2.1 `ferrite-cut` from `ferrite-map`; structures for truth tables with up to 6 inputs
- [x] 2.2 Rewriting with exact use counts and limited levels; property tests against simulation
- [x] 2.3 Choose the limits by area after mapping, not by the number of gates

## 3. Measurement and documentation

- [x] 3.1 `docs/performance.md`, user guide, README and roadmap
