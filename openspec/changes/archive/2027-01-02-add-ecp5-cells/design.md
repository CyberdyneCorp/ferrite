**LUTs.** Two `LUT4` and a `PFUMX` form a LUT with 5 inputs. The mapper counts it as two LUTs and gives it a little
more time. The last input, which the mapper finds deepest in the logic, drives the switch.

| ECP5 25F, median of 5 | Up to 4 inputs | 5 | 6 |
| --- | --- | --- | --- |
| PicoRV32 | 3258 LUTs, 100.1 MHz | 3270, 100.1 | 3330, 98.0 |
| Shifter, multiplexer, comparison | 7761 LUTs, 64.9 MHz | 7778, 70.4 | 10 061, 64.5 |

**Carry chains.** A `CCU2C` has two bits, and its carry reaches only the next one. So the adders of the logic are
joined to chains after mapping. A chain whose first carry comes from other logic starts with a bit that adds this
signal to itself. No chain needs anything at its end, as lowering already adds 0 and 0 to bring a carry out. The graph
documents that as a rule for adders, and the writer checks it.

**Flip-flops.** `TRELLIS_FF` can invert its clock, enable and reset, and has one value for power-on and reset. Where
the source has two, a synchronous reset moves into the logic. For an asynchronous one there is no equivalent
circuit. Yosys stops with an error there. Ferrite keeps the value of the reset and warns, as it does for cells of a library.

**nextpnr** needs every output of a carry cell in the netlist, also those without a use.
