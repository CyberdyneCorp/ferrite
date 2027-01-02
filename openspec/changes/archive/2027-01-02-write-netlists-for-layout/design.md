**Buffers only where needed.** An output can be the wire itself unless the wire is an input, already is another output, or
belongs to a register with another name. The proofs find registers by that name. PicoRV32 needs 64 buffers and 106 cells
for constants, 0.9 % of its area, so this is an option.

**Order.** The buffers come before the strengths are chosen, so that the timing knows them. The cells for constants come
last, as they have no timing.

**LibreLane** starts with `-e nl=...` and without its synthesis and the two checks of its report. At 20 ns it finishes
PicoRV32 without errors in all nine corners.
