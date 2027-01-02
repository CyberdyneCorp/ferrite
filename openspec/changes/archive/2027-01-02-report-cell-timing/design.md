**Same model as OpenSTA.** Delay and slope come from the tables of the library, over the slope of the input and the
load, and go on along the last line outside of them. The falling and the rising edge of each signal are kept apart, with
their own pin capacitances. All 31 test designs and cores that the script compares agree within 1 ps, from 0.12 ns to
190 ns.

**Loads without resistance.** The default calculator of OpenSTA 2.0 also fits slopes to the resistance of the wires, which
gives 7.95 ns instead of 7.71 ns for PicoRV32. Before placement, that resistance is a guess, so the script selects
`lumped_cap`.

**Wires.** The default wire load of the library gives a capacitance for the number of inputs. An output of the design
counts as an input. OpenSTA drops this estimate for a wire that reaches an output with a load of its own, so the script
compares without such loads.

**One clock edge.** All flip-flops change at once. A path from a rising to a falling edge thus counts as if it had the
whole period, and designs whose clocks come from logic are not compared with OpenSTA.
