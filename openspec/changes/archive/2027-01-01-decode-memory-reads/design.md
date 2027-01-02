Size of a read of 32 bits from 32 words, and of PicoRV32, for the number of index bits that one step decodes
(0 is the tree of multiplexers):

| | 0 | 2 | 3 | 4 | 5 | 8 |
| --- | --- | --- | --- | --- | --- | --- |
| sky130, 32 words, µm² | 7567 | 5771 | 5286 | 5187 | **5086** | 5147 |
| sky130, 256 words, µm² | 61 259 | 46 930 | 43 141 | 41 405 | **40 179** | 41 245 |
| sky130, PicoRV32, µm² | 80 875 | 76 943 | 75 998 | 76 168 | **75 599** | 75 599 |
| LUT4, 32 words | 864 | 834 | 1064 | **720** | 708 | 688 |
| LUT4, 64 words | 1728 | 1698 | 1456 | **1456** | 1412 | 2736 |
| LUT4, 128 words | 3488 | 3396 | 2928 | **2872** | 4156 | 2864 |
| LUT5, 64 words | 1440 | 1409 | **1322** | 2216 | 1216 | 1224 |
| LUT6, 32 words | **352** | 352 | 672 | 672 | 666 | 666 |

- **LUT4 uses 4 bits**, although PicoRV32 and some sizes are smaller with more: it is never worse than the
  tree, while 5 and 8 bits lose up to 58 % elsewhere. The mapper keeps the least depth, which a wide OR
  makes expensive.
- **LUT6 and LUT3 keep the tree.** A choice of four bits is exactly one LUT6.
- Reads of less than 4 bits keep the tree, as nothing shares the lines.
- A form of the choice of four bits that fits into two LUT4s was tried. The simplifications of the graph
  undo it, so the mapper never sees it.

A read alone becomes deeper in cells, from 3 to 6 for 32 words. The depth of PicoRV32 stays at 22. Cells are
not chosen by delay yet, so milestone M4 should look at this again.
