**Arrays are found in the word-level netlist**, where an index is still one value. An array fits if all writes go to
one index, and everything that reads it is a register. Its registers stay in the module, and disappear as nothing
reads them any more. A block RAM is then a block whose outputs are inputs of the logic, like those of flip-flops.

**A read that meets a write.** Verilog gives the old value. What the block RAM gives is not documented, and Yosys
does not rely on it either. So there are three cases:

- The enables exclude each other, or the source says `no_rw_check`: the ports are connected directly.
- Both ports have one clock: the write waits for a cycle in registers. A read of the same address takes the
  waiting data, also through registers, instead of what the block RAM gives.
- The clocks differ: the ports are connected directly, as the source has no defined order either. Clocks are compared
  behind the names that they have in different modules. If only some of the read ports have the clock of the write,
  the array stays in registers.

**The proof** gives each bit of the source's state as a function of the netlist's state: a bit of the array is the
waiting data if a write to it waits, and else the bit in the block RAM. It shows that the functions hold at
power-on, and that they still hold after a clock if they held before. Yosys's model of the block RAM always gives the
old value, so the check makes the result of a collision unknown itself. Without that, a netlist with no
delay would pass.

**Sizes.** An array needs 256 bits, or 1024 if nothing writes it, as constants make small logic.

| HX8K, median of 5 | Ferrite | Yosys 0.72 |
| --- | --- | --- |
| 2048 words of 16 bits | 75 cells, 8 block RAMs, 282 MHz | 75 to 77, 8, 229 to 283 MHz |
| `ram_ports` | 159 cells, 7 block RAMs, 301 MHz | 142, 7, 233 MHz |
