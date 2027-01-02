**One load for all.** Each gate drives 2.5 small inverters, with the slope of a chain of such inverters. The strengths are only
chosen after mapping, for the real load. A larger load makes weak gates seem slower than they will be: with 4 to 6 inverters, paths
were 7 to 10 % longer. A load in proportion to each gate's own inputs gave the same paths for more area. So did a delay that grows
with the number of readers.

**All or nothing.** If one gate has no timing, every step counts 1, as numbers of both kinds cannot be added.

**Less work.** A gate that alone has more area than the best choice so far is skipped before its whole area is counted. This
saves 5 to 7 % of the mapper's time and changes no netlist.
