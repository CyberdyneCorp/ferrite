## Why

M2 of the roadmap asks for area and depth within 5 % of Yosys and ABC. After M1, PicoRV32 needed 12 %
more area in sky130 cells. Comparing the cells of both netlists showed where that comes from:

| | Ferrite | Yosys and ABC |
| --- | --- | --- |
| Flip-flops | 1727, 49 027 µm² | 1597, 44 783 µm² |
| Logic | 37 624 µm² | 32 487 µm² |

Almost half of the gap is registers that always have the same value, such as those of features that
PicoRV32 has turned off. The rest is logic. Mapping is not the problem: Ferrite's mapper on logic
that ABC optimized gives as little area as ABC's own.

## What Changes

- Registers that can only ever have one value become constants, also if they depend on each other.
- Registers that no output depends on are removed, also if they feed themselves.
- Rewriting: each small piece of logic is replaced by the smallest structure found for its function,
  counting the gates that it shares with the rest.
- `tools/equiv.py` proves that removed registers were constant or did not matter.

## Non-goals

- Resubstitution, larger pieces of logic, choices, and merging of equal registers. They follow in later
  changes, as M2 is not reached with this one.
- New options. Both steps cost about 10 ms for PicoRV32 and always run.

## Capabilities

### New Capabilities

- `logic-optimization`: removal of registers, and rewriting.

## Impact

- New crates `ferrite-cut`, with the cuts and truth tables that were in `ferrite-map`, and
  `ferrite-opt`.
- Netlists may lack registers that the source has.
