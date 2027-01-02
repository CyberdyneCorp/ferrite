## One path for both commands

`job.rs` reads the design, synthesizes it and reports steps and problems as events. `synth` prints them
and `tui` shows them, so both give the same netlists.

## State, screen and thread

The state changes through key actions and through events of a run. The screen is a function of the
state only, so tests need no terminal: they use a headless session of Termite.

A run has a thread of its own with a large stack, like `synth`. It sends events through a channel and
wakes the interface. If it panics, the run fails with a message and the interface stays.

Only the last netlist is kept, as netlists of large designs take much memory. Of earlier runs, the
numbers stay.

## Termite

The user of this project chose it. It has the same minimum Rust version and the same licenses as Ferrite.
It is young (1.0 in December 2026), which is another reason to keep it behind a feature and within one module.

Nothing is written unless `-o` names a file, so that a key cannot replace a file by surprise.
