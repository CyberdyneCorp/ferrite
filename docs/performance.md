# Performance

Measured on 2027-01-01 with `tools/bench.py`: Intel Core i9-12900H, Yosys 0.52 with its ABC. The tools
ran in turns on one core, and the fastest run counts. Another build kept the machine busy meanwhile,
so absolute times are too high for both tools. The same runs took Ferrite about 0.027 s and Yosys 1.4 s
on PicoRV32 with LUT4 when the machine was less busy. Yosys measured the results of both tools.

| Design and target | | Ferrite | Yosys and ABC | |
| --- | --- | --- | --- | --- |
| PicoRV32, LUT4 | Time | 0.048 s | 4.17 s | 87 times as fast |
| | Memory | 16 MB | 54 MB | |
| | LUTs | 4013 | 3904 | **3 % worse** |
| | Depth | 10 | 10 | equal |
| PicoRV32, sky130 | Time | 0.153 s | 4.05 s | 27 times as fast |
| | Memory | 18 MB | 58 MB | |
| | Area | 87 170 µm² | 77 185 µm² | **13 % worse** |
| 16 multipliers of 32 bits, LUT4 | Time | 0.476 s | 11.05 s | 23 times as fast |
| | Memory | 75 MB | 386 MB | |
| | LUTs | 43 952 | 46 352 | 5 % better |
| | Depth | 16 | 17 | better |

The ratio of the times depends on the load of the machine: runs on PicoRV32 with LUT4 gave 53 to 94.

## What this does not show

- **Quality is not equal yet.** Ferrite does no rewriting of logic, which ABC spends much of its time
  on. Closing the gap is milestone M2, and will cost some of the speed.
- Three cases from two designs are few, and neither design is large.
- Delay in nanoseconds is not compared. Cells are chosen for area only, always in the smallest
  strength, and without regard to load.
- Yosys runs its general `synth` script, which also looks for state machines and shared arithmetic.
- The memory of ABC, which Yosys starts as another program, is not included.

## WebAssembly

The same flow in the WebAssembly engine of Node 22 took 1.2 to 1.7 times as long as the native build on
PicoRV32, for LUT4 and sky130. Browsers were not measured. Native builds lose nothing by this support.
