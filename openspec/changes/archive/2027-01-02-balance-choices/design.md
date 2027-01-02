A multiplexer whose only user is another one belongs to the chain of its user. If both inputs of a
multiplexer are chains, the longer one continues it, and the other is a word of its own.

Every part of a chain has a word and a bit that tells whether any of its steps applies. Two neighbours join to
`applies = a | b` and `word = a ? word_a : word_b`, so the first that applies still wins. This costs one OR
for each join beside the multiplexers of the chain.

**Order of joins.** The neighbours that are ready first join first. That gives the least depth when all inputs
arrive together, and a late condition still passes only one multiplexer.

Results of the biRISC-V core, by the shortest chain that becomes a tree:

| | never | 3 | 4 | 8 |
| --- | --- | --- | --- | --- |
| LUT4, levels | 21 838, 57 | **21 067, 33** | 21 166, 33 | 21 391, 33 |
| LUT6, levels | 15 040, 39 | **15 085, 23** | 15 105, 24 | 15 022, 23 |
| sky130 in µm², cells | 423 257, 99 | **423 173, 45** | 422 445, 47 | 422 178, 45 |

PicoRV32 has no long chains and changes by at most 2 LUTs.
