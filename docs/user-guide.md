# User guide

## Use

```sh
cargo build --release

# LUTs with 3 to 6 inputs, as JSON for Yosys and nextpnr
ferrite synth cpu.v --top cpu --lut 4 -o cpu.json

# Cells of an iCE40 FPGA, as JSON for nextpnr
ferrite synth cpu.v --top cpu --fpga ice40 -o cpu.json
nextpnr-ice40 --hx8k --package ct256 --pcf pins.pcf --json cpu.json --asc cpu.asc

# Cells of a Liberty file, as Verilog or JSON
ferrite synth cpu.v --top cpu --liberty sky130.lib --dont-use '*lpflow*' -o cpu_mapped.v
```

| Option | Meaning |
| --- | --- |
| `--top NAME` | Top module. Needed when several modules are not used by others |
| `--lut K`, `--fpga NAME` or `--liberty FILE` | What to map to. One of them is required. FPGAs are `ice40`, `ice40up` and `ecp5` |
| `--dont-use PATTERN` | Leaves out cells by name. `*` stands for any text. May be repeated |
| `-o FILE` | Netlist. The ending `.json` or `.v` decides the format; LUTs and FPGAs need `.json` |
| `--stats FILE` | Cell counts, area, depth, longest path and the time of each step, as JSON |
| `--output-load PF` | Load of each output in picofarads, for the longest path. Default: four small inverters |
| `--period NS` | Clock period that is enough, in nanoseconds. Default: as short as possible |
| `--max-fanout N` | Cells that one signal may drive, except a clock. Default: 10 with `--for-layout`, else any number |
| `--clock-gates[=N]` | [Stop the clock](#clock-gates) of registers that share an enable, if there are at least N. Default: 4 |
| `--for-layout` | For placement and routing: no `assign` and no constants, but buffers and cells for them |
| `-D NAME[=VALUE]`, `-I DIRECTORY` | Macros and directories for `` `include ``. Only for Verilog |
| `--no-sweep` | Does not look for equal logic. Faster, but the result is usually larger |
| `--threads N` | Threads for simulation. Default: all, or fewer if they would need more than 1 GiB |
| `--gpu off`, `auto` or `on` | Whether a GPU simulates. Default: `off` |
| `-q` | Prints only problems |

On an error the program ends with a nonzero status and leaves existing output files as they were.

The netlist never depends on the number of threads or on the GPU.

`--gpu on` takes the GPU that is probably fastest, and fails without one. `--gpu auto` opens a GPU only
if that should be faster, and continues on the processor if it fails. If a driver loses the GPU, the
graphics library prints a panic message first, which can be ignored. For most designs the processor is
faster, as [opening a GPU takes longer](performance.md#when-a-gpu-helps) than the whole synthesis. GPUs
are used through Vulkan, Metal or Direct3D 12. `cargo build --release -p ferrite-cli
--no-default-features` leaves this out, with all its dependencies.

## Clock of a library netlist

If the Liberty file has delays, Ferrite adds buffers, makes critical cells stronger, and prints the shortest clock
period that the result allows:

```
Speed: 440 buffers added, 95 cells with another strength
Longest path: 3.002 ns, or 333 MHz, from reg_op2[1] to alu_out_q[22]
```

If a longer period is enough, `--period 5` saves area. Ferrite warns if it cannot reach the period.

`--stats` lists every cell on the longest path. This is an estimate before placement, with the wire load of the library.
All flip-flops count as if they used the same clock edge. Clocks get no buffers, as their trees come after placement.

## Clock gates

With `--clock-gates`, registers such as `if (write) data <= d;` get no multiplexer for `write`. Instead a cell of the library
stops their clock while `write` is 0. This saves area and power: 18 % of the area of PicoRV32 in sky130. All registers with the same
clock and enable share a cell. The library must mark it as `clock_gating_integrated_cell : "latch_posedge"`.

Without the option, clocks reach all registers directly. Keep it so if an FPGA prototype or a tool for production tests reads the
netlist, as Ferrite does not use cells with an input for tests.

### Clock gates in the source

A source in Verilog or SystemVerilog may have clock gates of its own:

```verilog
always @* if (!clk) latch = enable;
assign gated = clk & latch;
```

Registers with the rising edge of `gated` then get `clk` and keep their values while `enable` is 0, which is the same.
There is no latch and no gated clock in the netlist, so it also suits FPGAs. `--clock-gates` puts gates of the library back.
If anything else reads `gated` or `latch`, such as a register with the falling edge or an output, the latch is an error.

## Layout with LibreLane

[LibreLane](https://github.com/librelane/librelane) turns a netlist into a chip layout. It takes Ferrite's netlist in place
of its own synthesis:

```sh
ferrite synth cpu.v --top cpu --liberty sky130.lib --dont-use '*lpflow*' --for-layout -o cpu_mapped.v
librelane config.json -e nl=cpu_mapped.v -S Yosys.Synthesis -S Checker.YosysUnmappedCells -S Checker.YosysSynthChecks
```

`python3 tools/librelane.py target/external/picorv32.v --top picorv32` does this in a container, and compares the layout with
that from LibreLane's own synthesis. It downloads about 10 GB the first time.

## iCE40 FPGAs

`--fpga ice40` uses LUTs, carry chains, flip-flops and block RAM. `--fpga ice40up` is for the iCE40 UltraPlus, and
also uses its [multipliers](#multipliers).

An array uses block RAM if it has at least 256 bits and at most 2048 words, if all writes at one moment go to the
same element, and if each read goes into a register or has an address that comes from one:

```verilog
reg [15:0] store [0:255];
always @(posedge clk) begin
    if (write) store[write_address] <= data;
    if (read) result <= store[read_address];
    address <= next_address;
end
assign other_result = store[address];
```

In the first form, the register of the result may have an enable, but no reset and no `initial` value. In the second,
all bits of the address must come from registers with the same clock edge as the writes, without logic in between
and without asynchronous reset. They must not have an `initial` value if the array has one. An array that nothing
writes needs 1024 bits.

If an element is written while a register stores it, Verilog gives the old value. Block RAMs do not promise
that, so Ferrite adds registers that hold the write back for a cycle. They are left out if reads and writes exclude
each other, as in `if (write) ... else ...`, or if the array has the attribute `(* no_rw_check *)`, which allows any
value there. With two different clocks, a read that meets a write may also give any value. Reads of the second form show
every write at once, as in Verilog, also with this attribute. They need one register for each bit of an element and
one for each read, but hold back no write.

All flip-flops of these FPGAs are 0 at power-on. A register that starts with 1 stores its inverse, and
`$inverse` is added to its name in the netlist.

### Multipliers

With `--fpga ice40up`, products use up to 8 `SB_MAC16` cells, as many as the UP5K has. Each multiplies 16 by 16
bits, signed or not, and wider products are split. Small products stay in LUTs, and so do those that are left
when the cells run out; the ones that save the most logic go first.

The registers and the adder inside these cells are not used yet, so a multiply-accumulate unit has its sum in LUTs.
A product also counts as one piece: if an operand depends on bits of the same product, Ferrite reports a loop.

## ECP5 FPGAs

`--fpga ecp5` uses LUTs with 4 and 5 inputs, carry chains, flip-flops, LUT memory, block RAM and
multipliers.

```sh
ferrite synth cpu.v --top cpu --fpga ecp5 -o cpu.json
nextpnr-ecp5 --25k --package CABGA256 --lpf pins.lpf --json cpu.json --textcfg cpu.config
```

An array uses `DP16KD` block RAM if its reads and writes have one of the forms described for the
[iCE40](#ice40-fpgas), and if it fills the cells with at least 2048 bits each, or 4096 if nothing writes it. It may have
up to 16384 words. Reads that meet a write are handled in the same way.

Others use LUT memory if that is smaller than registers, which holds for all but the smallest. Writes must come from one `always` block with a rising edge, and those of one moment must go to the same element. Reads may have any
address, at any time. Each address that is read takes one more copy of the array.

Products use `MULT18X18D` cells as described for the [UltraPlus](#multipliers), here with 18 by 18 bits. Ferrite does not
know the size of the FPGA, so it does not limit their number. An LFE5U-25F has 28.

These flip-flops have one value for both power-on and reset. If a synchronous reset gives another value than
`initial`, it becomes logic. With an asynchronous reset that is not possible: the register starts with the value of the
reset, and a warning says so.

## Terminal interface

```sh
ferrite tui cpu.v --top cpu --liberty sky130.lib --dont-use '*lpflow*' -o cpu.json
```

`ferrite tui` synthesizes the design and stays open. It lists all runs with size, depth and time, and
compares each with the last run for the same target. Edit the source, press `r`, and the new run shows
what the edit changed. It takes the options of `ferrite synth` except `--lut`, `--fpga`, `--stats` and `-q`.

| Key | Meaning |
| --- | --- |
| `r` | Reads the sources again and synthesizes |
| `t` | Next target: the library if there is one, then LUTs with 4, 6, 5 and 3 inputs, iCE40, iCE40 UltraPlus and ECP5 |
| `e` | Turns the search for equal logic on or off |
| `w` | Writes the netlist of the last run to the file given with `-o` |
| `↑` `↓` | Selects the run whose cells are shown |
| `PgUp` `PgDn` | Scrolls the cells |
| `q`, `Esc` | Quits, even during a run |

It is built with [Termite](https://github.com/vanedaltro/termite), and is left out by `--no-default-features`.
Add `--features tui` to have it without GPU support.

## Verilog

Ferrite reads the synthesizable part of Verilog-2005: modules and parameters, `generate`, continuous
assignments, gates, combinational and clocked `always` blocks, functions, tasks, `case`, `casez`,
`casex`, loops with constant bounds, arrays, signed arithmetic and the preprocessor. The whole design
becomes one flat module.

These have no effect on hardware and are ignored: delays, `specify` blocks, and system tasks such as
`$display`. An `initial` block that gives registers constant values sets their value at power-on. LUT
netlists keep it. Cells of a library cannot, and Ferrite warns about that.

Everything else is an error with its place in the source. Most likely to matter:

- `inout` ports and values of `z`
- arrays of instances or gates, and user-defined primitives
- signals that need a latch, as they are usually mistakes, except in [clock gates](#clock-gates-in-the-source)
- logic loops without a register

Arrays become registers, except for those in the memory cells of [iCE40](#ice40-fpgas) and
[ECP5 FPGAs](#ecp5-fpgas). Large memories are therefore expensive elsewhere. Only one `always` block may write an array, and `$readmemh` is not supported.

## SystemVerilog

Files with the ending `.sv` or `.svh` are read as SystemVerilog (IEEE 1800-2017), all others as Verilog-2005, where words such
as `logic` are ordinary names. Both can be mixed in one design, and the order of the files does not matter.

Supported, in addition to Verilog:

- `logic`, `bit`, `int`, `byte` and the other integer types, `enum`, packed and unpacked `struct`, packed `union`, `typedef`
- packages with `import` and `export package::name`, and items outside of modules
- arrays with several dimensions, packed or not, as ports, parameters and values; patterns such as `'{a: 1, default: '0}`
- `parameter type`, and connections with `.name` and `.*`
- `always_comb`, `always_ff`, `unique`, `unique0`, `priority`, `case ... inside`, `foreach`, `do`, `break`, `continue`, `return`
- casts, `inside`, `==?`, `->`, `<->`, `++`, `+=`, streams such as `{<<8{a}}`, `$bits`, `$size`, `$countones`, `$onehot`

These are ignored: `assert`, `assume`, `cover`, `restrict`, `property`, `sequence`, `final`, `$info`, and `timeunit`.
`$error` and `$fatal` outside of procedures stop the synthesis if they are reached, and `$warning` warns.

`always_latch` is accepted for [clock gates](#clock-gates-in-the-source).

These are errors so far: `interface`, `class`, `program`, `bind`, `real`, functions in other languages, methods of
enumerations, and default values of structure members.

- `unique`, `unique0` and `priority` are promises, like `full_case` and `parallel_case`. If they do not hold, the
  result is any value.
- Registers of types such as `int` and `bit` start with 0 in a simulation, but have no defined value at power-on here.
- Assigning a number to an enumeration without a cast is accepted.
- An array at a port of the top module becomes one word, with its first element in the highest bits.

## VHDL

Files that end in `.vhd` or `.vhdl` are read as VHDL-2008, also in one run with [files in Verilog](#vhdl-and-verilog-in-one-design).
The order of files and units does not matter. All files belong to the library `work`.

```sh
ferrite synth alu.vhd cpu.vhd --top cpu --lut 4 -o cpu.json
```

Supported are entities with generics, architectures, packages, components and entity instances, `block`, all forms of
`generate`, processes, concurrent, conditional and selected assignments, `if`, `case`, `case?`, loops, functions and
procedures (also recursive ones with a constant end), aliases, attributes of arrays and types, aggregates, enumerations,
integers with ranges, records, and arrays of all these. `std_logic_1164` and `numeric_std` are built in, except for functions
that print.

- **Types and widths must match**, as the language says. A width that does not fit is an error, and nothing is cut or extended
  silently. `numeric_std` itself cuts numbers that are too large for the other operand, which gives a warning.
- **Clocks.** The `if` with `rising_edge(clk)`, `falling_edge(clk)` or `clk'event and clk = '1'` must be around everything
  in a process. Only asynchronous resets with constant values may come before it, as in `if rst ... elsif rising_edge(clk)`, and
  `and` may add enables. A process may also begin with `wait until rising_edge(clk);`.
- **Latches are errors**, also for variables that would keep a value in a process without a clock. If the choices of a `case`
  already cover all values of `'0'` and `'1'`, its `others` does not count, although GHDL reports a latch there.
- **Enumerations** are numbers in binary, in the order of their declaration. Integers take as many bits as their range
  needs, and two's complement if it has negative values. Nothing checks at run time that a value stays in its range.
- **Names.** Registers have the names that GHDL gives them: in lower case, with the labels on the way to them. Bits count from
  the right end of a vector, whatever its range is. Only the top entity and its ports keep the case of the source.
- **Unknown values.** `'U'`, `'X'`, `'W'` and `'-'` may become anything. `'Z'`, `'L'` and `'H'` are errors, as there are no
  tri-state outputs.
- **Initial values** of signals and variables are used as in Verilog. Without one, a register starts with any value, and
  not with the leftmost value of its type.
- **Ignored:** `after`, `assert`, `report`, processes that only do this and then `wait;`, and attributes that the design declares.
- **Not supported yet:** `inout` ports, records and arrays of words as ports of the top entity, generics without default in the top
  entity, operators for other types, arrays with several dimensions, resolution functions, shared variables, contexts,
  configurations, packages with generics, and the packages `math_real`, `textio` and
  `numeric_std_unsigned`, and those of Synopsys. Each is an error with its place.
- If an entity has several architectures and the instance names none, the last one is used, with a warning.

## VHDL and Verilog in one design

```sh
ferrite synth cpu.v uart.vhd --top cpu --lut 4 -o cpu.json
```

Modules in Verilog or SystemVerilog can have instances of entities, and architectures can have instances of modules. The names
of modules, ports and parameters may differ in case between the languages.

- **An entity in Verilog** is used like a module: `uart #(.DIVIDER(16)) u(.clk(clk), ...)`. Generics can be integers, enumerations, `boolean`,
  `std_logic` and vectors. Ports cannot be records or arrays of words. Signed ports count as unsigned in Verilog.
- **A module in VHDL** needs a `component` with its name. `entity work.name` only finds entities. The component must have every
  input of the module, with the same number of bits. Outputs may be left out. Integers become signed parameters with 32 bits.
- **Inputs must be connected**, as the default value of the other language does not count. `.*` is an error there.
- Latches are checked for each language alone. So a module in Verilog that only has a clock gate cannot be used in VHDL.

## Differences from Yosys

- **Registers can disappear.** Like Yosys, Ferrite removes registers that always have one value, and
  those that no output depends on. A register that nothing ever sets becomes 0.
- **`x` is a free choice.** Ferrite uses it to make logic smaller. The result is then 0 or 1, but not
  a particular one.
- **`full_case` and `parallel_case` are believed.** If no arm matches, or several do, the result is
  any value. Yosys behaves alike, but may choose another value.
- **Latches are errors**, except in clock gates, which become enables. Yosys builds both as they are.
- **Clock gating and flip-flops with scan** are not used.

## As a library

The crate `ferrite-synth` works on texts in memory and needs no files, clocks or threads, so it also
builds for browsers with `--target wasm32-unknown-unknown`. Deeply nested sources need a large stack:
the program uses 256 MB, and a browser build should set one with
`-C link-arg=-zstack-size=67108864`. There is no JavaScript interface yet.

## Checking results

`just equivalence` proves with Yosys and ABC that the netlists of all test designs match their
source, and then that the proof fails for netlists with one wrong cell. The SystemVerilog designs need a Yosys with `read_slang`, which the
[OSS CAD Suite](https://github.com/YosysHQ/oss-cad-suite-build) has. To prove your own design:

```sh
python3 tools/equiv.py cpu.v --lut 4 --fpga --liberty
```

`python3 tools/sta.py` compares the longest path with [OpenSTA](https://github.com/The-OpenROAD-Project/OpenSTA). It needs
the sky130 library from `just external`, and the program `sta` in the path or in the variable `STA`.

Registers keep their names, so the proof compares the logic between them. For registers that Ferrite
removed, it proves that they always had one value or did not matter. It needs one source file
whose top module has the name of the file, or a comment `// top: name`.

For VHDL, GHDL reads the source as a plugin of Yosys. The OSS CAD Suite has it. Without the plugin, these designs are
skipped, and the last line says so. In these designs, processes with variables need a label, as GHDL gives the registers no
stable names otherwise. Comments are written as `-- top: name`. Memories must have 0 as their lowest index, or `downto`.
