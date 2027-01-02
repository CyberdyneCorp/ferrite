**The block RAM reads ahead.** At each edge it reads the element whose number the address register gets with the same
edge. Its output then shows that element, as the source does. The address of the block RAM is the logic before the
register, with its enable and its reset. The register itself stays only if something needs it.

**Writes show at once.** The block RAM reads at every edge, so it can only miss a write at the very edge of the read.
One flag for each port and lane tells that this happened, and then the data of that write is taken from registers. All
ports share these. A read into a register needs the value from before the write instead, so an array cannot have both
unless they exclude each other. It stays in registers then.

**Power-on.** Before the first edge the block RAM shows nothing useful. That is allowed if the source does not know the
address or the element then, and the array stays in registers otherwise.

**The proof** cannot give the output register of the block RAM as a function of the source's state. It starts from an
invariant instead: what a port shows equals the element with the address of the source, and two ports that both take
the last write have the same address. It gives the registers only values for which this holds, and proves that it holds
after a clock. 13 netlists broken by hand are all refused, among them some with no forwarding, a late address, swapped
lanes and a known address at power-on.

| PicoRV32 on HX8K, median of 5 | Logic cells | Block RAMs | Clock |
| --- | --- | --- | --- |
| Before | 4609 | 0 | 76.7 MHz |
| Now | 2260 | 4 | 82.3 MHz |
| Yosys 0.72 | 2100 | 4 | 61.8 MHz |
