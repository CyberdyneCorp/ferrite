## Context

The Verilog frontend parses a file, declares all names, and then runs procedures symbolically. Its variables had a width, a sign and ranges.

## Goals / Non-Goals

**Goals:** Ibex from its original source; unchanged results for Verilog; errors with a place for everything that is not supported.

**Non-Goals:** interfaces, latches, classes and simulation; strict checks of types, which tools such as `slang` do better.

## Decisions

- **One frontend for both languages.** SystemVerilog extends Verilog, so a second parser would repeat most of the first. The ending of the file name decides which words are keywords, as Yosys and others do.
- **Types as shared trees.** Each variable, parameter and expression place has a type of bits, arrays and structures with a total width. All values stay flat words, so the rest of Ferrite does not change. Unpacked arrays have the element with the lowest index in the lowest bits, as Verilog memories had. Only ports turn them around, to match the bit-stream order that Yosys uses.
- **Early exits as conditions.** `return`, `break` and `continue` set hidden bits, and the statements that follow run under a condition on them. The bits are made on first use, so that Verilog netlists stay the same.
- **Packages on demand.** A package is declared when something first names it, so the order of files does not matter.
- **Judge.** `read_slang` shares no code with Ferrite. It makes one word of each array, so the checker takes the shapes from the syntax tree of `slang` to name the elements.

## Risks / Trade-offs

- Code that the standard refuses may be accepted, such as a number for an enumeration. The result is the one that other tools give.
- Two-state registers have no value at power-on, unlike in a simulation. The user guide says so.
