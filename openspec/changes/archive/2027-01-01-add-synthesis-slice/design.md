## Context

Greenfield. Both mapping targets were chosen to advance together, with a new synthesis-first frontend
and runtime at equal quality as the first goal. Conventions follow Ohmic: edition 2024, MIT OR
Apache-2.0, `unsafe_code = "deny"`, `just ci`.

## Goals / Non-Goals

**Goals:** a complete, checkable flow; data structures that later threading and GPU work can use as
they are; deterministic output.

**Non-Goals:** see the proposal.

## Decisions

### Crates follow the flow

| Crate | Job |
| --- | --- |
| `ferrite-base` | Source files, spans, diagnostics |
| `ferrite-verilog` | Preprocessor, lexer, parser, elaborator |
| `ferrite-ir` | Word-level netlist, its simplification |
| `ferrite-aig` | AIG, lowering from the IR, simulation, balancing |
| `ferrite-liberty` | Liberty reader |
| `ferrite-map` | Cut engine, LUT and cell mappers |
| `ferrite-export` | JSON and Verilog writers |
| `ferrite-synth` | The whole flow as a library, without files, clocks or threads |
| `ferrite-cli` | The `ferrite` program |

The frontend depends on `ferrite-ir` only, so SystemVerilog and VHDL can join at the same point.

### Flat, indexed storage

Nodes live in arrays and refer to each other with `u32` indices. An AIG node is two 32-bit literals
whose lowest bit means "inverted". This is compact, safe in Rust without reference counting, and can
be copied to a GPU buffer unchanged. Alternative: a pointer graph as in Yosys, rejected for cache
behavior. The limit is about two billion nodes per module.

### Simplify while building

Constant folding and structural hashing happen when a cell or node is created, and dead logic is
dropped in one sweep afterwards. Yosys reaches the same state with repeated passes over the whole
design, which is where the profile shows its time going.

### One cut engine

Priority cuts (at most 6 inputs, a bounded number per node) with truth tables in a `u64`. The LUT
mapper costs cuts by depth and area flow. The cell mapper looks them up
in a table of all gates with every order and inversion of their inputs, which needs no canonical form
and takes a few milliseconds to build. Mappers supply only a cost and a match function.

### Registers keep their identity

Every RTL register bit has one mapped flip-flop with a name derived from it. Equivalence then reduces
to combinational checks between registers, which is fast and reliable.

### `x` is a don't-care

An `x` in the source stays unknown until the logic is complete, and every step may choose its value.
This was planned for M2, but it is cheap when constants and literals can be unknown from the start,
and a later change would touch every simplification. What remains becomes 0. `full_case` and
`parallel_case` give unknown values in the same way.

### Controls of flip-flops are found in words

Synchronous resets and enables are split off before the lowering to bits, for both targets. Where a
library has no fitting flip-flop, the control goes back into the logic as one choice before the
register. On PicoRV32 with sky130 this alone saved 8 % of the area compared to leaving the nested
choices of the source in place. Enable flip-flops and gates with six inputs saved 4 % each.

### An independent judge

Ferrite is checked by Yosys and ABC, not by itself: a tool that misreads the RTL would agree with its
own mistake. Ohmic can later serve as a second judge through simulation.

Yosys and ABC are given the logic between registers as two plain graphs, with a third one that says
where the source leaves the value open. Where the source makes promises (`parallel_case`), each design
is proved twice: without the promises, and for the states that keep them.

### Native speed comes before the browser

Ferrite must also run as WebAssembly. Files, clocks and threads therefore stay in the program, or
later in optional features, and the library builds without them. If a choice helps native builds and
hurts browser builds, native builds win.

### Room for WebGPU

AIG simulation takes a level-ordered node array and a matrix of `u32` words. The next change can add
a `wgpu` implementation behind that function. No trait is added until there are two implementations.

### Using Yosys and ABC as references

Yosys is under the ISC license and ABC under a permissive Berkeley license. Algorithms come from
papers by preference; code that is ported keeps its notice.

## Risks / Trade-offs

- [Verilog has many corners, and a misreading is silent] -> Unsupported constructs are errors, never ignored, and each supported one has an equivalence test.
- [The first area results will be worse than ABC's] -> Reported openly with every benchmark; M2 owns the gap.
- [Two mappers slow the first release] -> Shared cut engine, generic LUTs only, and area-based cell mapping only.
- [Registers for memories are large] -> Accepted here; block RAM comes with M3.

## Open Questions

- Should JSON follow Yosys's cell names (`$lut`) exactly? Assumed yes, for compatibility with existing tools.
