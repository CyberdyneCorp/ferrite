- **Sweeping.** Nodes with equal signatures are candidates. A counterexample makes signatures more precise,
  but only 64 simulations are allowed. After that, every further node with a wrong signature cost a proof:
  21 384 of them in biRISC-V, and 2.3 of 2.6 s. Now one difference rules out the whole signature from
  then on. That takes 0.37 s and loses 38 of 501 merges, or 35 of 21 800 LUTs. Allowing 16 differences for
  each signature would take 0.82 s and keep 5 more merges.
- **Names.** Yosys puts the blocks of `else if` in a generate construct into another block, `genblk1`. The
  standard and Icarus Verilog do not, and neither does Ferrite. The check accepts both names, if the shorter
  one is not ambiguous.
- **The multiplier** of 33 bits cannot be proven equal, as both tools build it differently. The check
  compares its result for 65 536 random values instead and says so. All other points are proven.
