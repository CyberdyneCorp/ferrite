# Lists the recipes.
default:
    @just --list

# What CI checks, except the minimum Rust version and PicoRV32. Without a Vulkan device, the GPU tests
# pass without testing anything.
ci: format lint test wasm specs equivalence

format:
    cargo fmt --all --check

lint:
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo test --workspace
    cargo test -p ferrite-cli --no-default-features

# Finds the size from which a GPU simulates faster than the processor.
crossover:
    cargo run --release -p ferrite-gpu --example crossover

# The library must build for browsers, which have no files, clocks or threads.
wasm:
    cargo build -p ferrite-synth --target wasm32-unknown-unknown

specs:
    openspec validate --all --strict

# Proves with Yosys and ABC that the netlists of all test designs are right, and that the proof fails
# for netlists that are wrong. Designs in VHDL are skipped if Yosys has no GHDL plugin, which the last line tells.
equivalence:
    cargo build --release
    python3 tools/test_equiv.py
    python3 tools/equiv.py
    python3 tools/equiv.py --sabotage --lut 4
    python3 tools/equiv.py --lut --fpga --clock-gates 1

# Downloads PicoRV32 and the sky130 library to target/external, and checks their checksums.
external:
    python3 tools/fetch.py

# Proves PicoRV32 for LUTs and for sky130.
picorv32: external
    cargo build --release
    python3 tools/equiv.py target/external/picorv32.v --lut 4 6 --liberty target/external/sky130_fd_sc_hd__tt_025C_1v80.lib --dont-use '*lpflow*'

# Compares the longest paths with those that OpenSTA finds. Needs the program `sta`.
timing: external
    cargo build --release
    python3 tools/sta.py
    python3 tools/sta.py target/external/picorv32.v --top picorv32

# Makes a chip layout of PicoRV32 with LibreLane, from Ferrite's netlist and from Yosys's. Needs Docker, 10 GB
# and 20 minutes, so nothing else runs it.
layout: external
    cargo build --release
    python3 tools/librelane.py target/external/picorv32.v --top picorv32

# Places and routes PicoRV32 and a memory on an iCE40 and an ECP5 with nextpnr, and compares the clock with that of Yosys.
place: external
    cargo build --release
    python3 tools/place.py target/external/picorv32.v tools/fpga/picorv32_serial.v --top picorv32_serial
    python3 tools/place.py tools/fpga/ram.v --top ram
    python3 tools/place.py tools/fpga/ram.v --top ram --device ecp5
    python3 tools/place.py target/external/picorv32.v tools/fpga/picorv32_serial.v --top picorv32_serial --device up5k
    python3 tools/place.py target/external/picorv32.v tools/fpga/picorv32_serial.v --top picorv32_serial --device up5k --define FAST_MUL
    python3 tools/place.py target/external/picorv32.v tools/fpga/picorv32_serial.v --top picorv32_serial --device ecp5
    python3 tools/place.py target/external/picorv32.v tools/fpga/picorv32_serial.v --top picorv32_serial --device ecp5 --define FAST_MUL

# Compares time and results with Yosys.
bench: external
    cargo build --release
    python3 tools/bench.py target/external/picorv32.v --top picorv32
    python3 tools/bench.py target/external/picorv32.v --top picorv32 --liberty target/external/sky130_fd_sc_hd__tt_025C_1v80.lib --dont-use '*lpflow*'
    python3 tools/bench.py tools/mulbank.v --top mulbank

# Compares a larger core with Yosys, and proves the results. Takes more than ten minutes, so nothing else
# runs it. Run it before a milestone is closed. The multiplier is too hard to prove and only simulated.
biriscv: external
    cargo build --release
    python3 tools/fetch.py biriscv
    python3 tools/bench.py target/external/riscv_core.v --top riscv_core --runs 1
    python3 tools/bench.py target/external/riscv_core.v --top riscv_core --lut 6 --runs 1
    python3 tools/bench.py target/external/riscv_core.v --top riscv_core --liberty target/external/sky130_fd_sc_hd__tt_025C_1v80.lib --dont-use '*lpflow*' --runs 1
    python3 tools/equiv.py target/external/riscv_core.v --lut 4 6 --liberty target/external/sky130_fd_sc_hd__tt_025C_1v80.lib --dont-use '*lpflow*' --skip 'u_mul.result_e2_q.* data' --timeout 900 --jobs 3

# Compares the SystemVerilog core Ibex with Yosys, and proves the results. With its fast multiplier, only a part can be proven.
# Needs a Yosys with `read_slang`.
ibex: external
    cargo build --release
    python3 tools/fetch.py ibex
    python3 tools/bench.py target/external/ibex/ibex.sv --top ibex_core --runs 2
    python3 tools/bench.py target/external/ibex/ibex_complete.sv --top ibex_top --runs 2
    python3 tools/bench.py target/external/ibex/ibex.sv --top ibex_core --lut 6 --runs 2
    python3 tools/bench.py target/external/ibex/ibex.sv --top ibex_core --liberty target/external/sky130_fd_sc_hd__tt_025C_1v80.lib --dont-use '*lpflow*' --runs 2
    python3 tools/equiv.py target/external/ibex/ibex_slow_multiplier.sv --lut 4 6 --liberty target/external/sky130_fd_sc_hd__tt_025C_1v80.lib --dont-use '*lpflow*' --timeout 200 --jobs 5
    python3 tools/equiv.py target/external/ibex/ibex_complete_slow_multiplier.sv --lut 4 6 --fpga ice40 ecp5 --liberty target/external/sky130_fd_sc_hd__tt_025C_1v80.lib --dont-use '*lpflow*' --timeout 400 --jobs 5
    python3 tools/equiv.py target/external/ibex/ibex.sv --lut 4 --fpga --liberty target/external/sky130_fd_sc_hd__tt_025C_1v80.lib --dont-use '*lpflow*' --skip 'mult|imd_val|mac_res|alu|rdata|wdata|adder' --timeout 200
