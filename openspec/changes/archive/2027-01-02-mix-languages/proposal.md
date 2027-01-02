## Why

Many designs use cores in the other language. A mix of Verilog and VHDL was an error.

## What Changes

- Modules in Verilog can have instances of entities in VHDL, and the other way round, at any depth.
- The checker proves designs in several files and languages.

## Impact

`ferrite-ir` can put a module into another one. Both front ends ask for modules that they do not know, and `ferrite-synth` connects them. Netlists of designs in one language stay the same.
