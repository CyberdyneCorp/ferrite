## Context

`Aig::simulate` computes 64 patterns on one thread and is used in tests only. The experiment behind
the proposal compared one naive and two better ways on each side, which led to the decisions below.

## Goals / Non-Goals

**Goals:** identical netlists with and without a GPU; a fair comparison with a good CPU version; less
area from sweeping.

**Non-Goals:** see the proposal.

## Decisions

### A signature that is a sum

Each node gets a 64-bit signature: the sum over all pattern words of the word times an odd number that
depends on its position, in two halves of 32 bits. Inverted nodes are brought to one phase by their
first pattern. Sums can be split in any way, so CPU threads work on blocks that stay in the cache, and
the GPU on batches that reuse one small buffer.

Keeping all values was much slower. On the CPU it made 16 threads slower than one. On the GPU, new
buffers of up to 2 GB, which `wgpu` presumably clears each time, took most of the time.

### Equal results by construction

Everything is 32-bit integer arithmetic that wraps, and patterns come from a counter and not from a
random source of the device. Candidates are sorted by node. So the device can only change the time.
The GPU is never trusted alone: merging needs a proof, and a wrong signature could only cost quality.

### One dispatch for each level

Nodes are renumbered by level, and each level is one dispatch. Designs with many small levels suit the
GPU badly. `auto` therefore looks at the work (nodes times patterns) and at the number of levels.

### `auto` counts the start of the device

It opens a device only if the expected time on the CPU exceeds that of the GPU plus its start. The
threshold comes from the benchmark. `on` fails if there is no device; `auto` falls back to the CPU,
also when the device fails later. `off` is the default until measurements justify `auto`.

### Sweeping goes from inputs to outputs

Candidates are proved with a conflict limit in topological order, and merged at once. Patterns from
failed proofs are simulated to split other false candidates. Limits count conflicts and never time, so
results do not depend on the speed of the machine.

### SAT solver behind a small interface

`ferrite-sat` has its own solver of about 400 lines without `unsafe`: two watched terms, clauses learned
from conflicts, activities, restarts, assumptions and a limit on conflicts. It only searches among the
nodes that a question depends on. The alternatives all build for wasm32, but:

- `splr` 0.19 is under MPL-2.0, needs Rust 1.98 and reads clocks.
- `varisat` 0.2.2 brings about 36 other crates, and has no limit on conflicts.
- `batsat` 0.6.0 came closest, but has no public way to set a limit on conflicts.

Tests compare it with trying all values. All netlists are also proved by Yosys and ABC.

### Hopeless proofs end early

Multipliers have many candidates that no proof settles in time. Once failures outnumber successes by
16, the limit falls from 100 conflicts to 5. This made sweeping about twice as fast there, and lost no
merge in the designs measured. Questions that are too large to ask do not count as failures.

### The extra simulations are bounded

Each set of counterexamples is simulated on the whole graph. Signals that are almost never 1, such as
decoder outputs, each gave counterexamples, which took quadratic time: 5.4 s for 4000 decoders. At most
64 such simulations run now, and the solver starts anew after 4000 nodes. Later candidates are still
asked about, so only time is lost to false ones.

Nodes are compared with the shallowest node of their class only. Two equal nodes that both differ from
it may therefore stay apart. This loses merges in constructed cases, and none that was found in a design.


### One thread at a time opens and closes devices

The Vulkan loader reads its lists of devices without a lock in some calls. Tests crashed when one thread
closed a device while another opened one. A lock in `ferrite-gpu` covers finding, opening and closing,
and the connection to the drivers never closes. One later crash was never traced. It did not return in
12 runs with the lock, but was too rare for that to prove much.

### Failed devices are abandoned

`wgpu` panics if a device is lost during a wait, so the wait catches panics. At most five batches are
queued, and each wait ends after 20 s. Closing a device waits for its work without a limit, so a device
that failed is never closed or used again.

### Threads stay out of the library by default

Threads are a feature that the program turns on, as browsers lack them.

## Risks / Trade-offs

- [The GPU is rarely worth it with one round of sweeping] -> Measured and reported as it is. M2 and M7 simulate far more, and reuse an open device.
- [Sweeping costs more time than all the rest] -> Conflict limit, its own line in the statistics, and a switch to turn it off.
- [CI has no GPU] -> Mesa's software device `llvmpipe` ran the experiment with identical results.
- [Drivers fail or hang] -> Errors fall back to the CPU, and waiting has a time limit.
