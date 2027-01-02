**A crate of its own.** VHDL shares little with Verilog before the module: names, types, overloading, widths and the rules
for processes all differ. What is the same is small: sets of bits, branches that meet in multiplexers, and how registers are
stored. It is written again here, as the Verilog front end is being extended at the same time. Both may share it later.

**Elaboration in the order of the source.** VHDL declares everything before its use. So entities are expanded right where
they are used, without the queue that Verilog needs. Packages are read when something uses them.

**Expressions have types.** Each value carries its type with its bounds. Overloading is resolved from the arguments, and then from
the type that the place expects. Literals, aggregates and strings take the type from their surroundings, and it is an
error if these do not tell it.

**Integers** take as many bits as their range needs. Operations get enough bits for every possible result, up to 32, so
nothing overflows on the way. GHDL calculates with 32 bits and cuts at the end, which gives the same for all values in range.

**Early exits** from loops and functions set flags, and what follows runs in a branch for when no flag is set. Constant flags
disappear, so loops with constant conditions cost nothing.

**Layout of arrays.** In a vector, the rightmost element is the lowest bit. In an array of words, the lowest index is in the
lowest bits, whatever the direction is, so that an address is the number of a word and memories fit block RAM.

**Names for proofs.** The proof pairs registers by name, so they have the names of GHDL. GHDL keeps some arrays as one long
register instead, with the leftmost word first, and splits others into lanes. `equiv.py` gives their bits the names
of Ferrite. A wrong name can only make a proof fail, as all bits are still compared.

**Stricter than GHDL.** Widths that differ in a comparison are always false in VHDL, and are an error here. A variable that would
keep a value without a clock is an error, as are all latches.

**Limits.** Nesting of the source, calls, entities, copies and steps of loops all have limits, so any input comes to an end.
