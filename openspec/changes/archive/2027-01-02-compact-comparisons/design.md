`a < b` needs to know for each group of bits whether `a` is less there, and whether lower bits decide.
Lower bits decide where the group is equal, but it does no harm if they also decide where `a` is less.
That takes one AND for each bit instead of an XOR.

When the design also has `a == b` or `a ^ b`, the XORs exist already and serving both is smaller: 716
instead of 898 µm² for 32 bits with both comparisons. So lowering first collects the operands of these
operations. Signed comparisons invert the highest bits of their operands, and count as the same words.

Results for 32 bits, for the number of neighbours that one step joins:

| | 2 | 3 | 4 | 5 |
| --- | --- | --- | --- | --- |
| LUT4, levels | **49, 5** | 48, 6 | 49, 6 | 46, 7 |
| LUT5, levels | **37, 4** | 43, 5 | 35, 5 | 37, 6 |
| LUT6, levels | 38, 4 | **27, 4** | 33, 4 | 26, 4 |
| sky130 in µm², levels | **532, 8** | 546, 9 | 556, 9 | 542, 12 |

Groups of 5 are deeper at 8 and 64 bits.
