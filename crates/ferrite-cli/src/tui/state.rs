//! What the terminal interface knows. It changes through keys and through events of a run.

use std::path::PathBuf;

use ferrite_synth::count_cells;

use crate::job::{Event, Fpga, Job, Outcome, Target, write_netlist};

/// What a key asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Run,
    NextTarget,
    ToggleSweep,
    Write,
    Previous,
    Next,
    ScrollUp,
    ScrollDown,
    Quit,
}

/// What a worker sends.
pub(super) enum Update {
    During(Event),
    Done(Result<Box<Outcome>, String>),
}

/// A finished run.
pub(super) struct Run {
    pub(super) target: Target,
    pub(super) sweep: bool,
    pub(super) module: String,
    /// Number of cells of each type, the most frequent first.
    pub(super) cells: Vec<(String, usize)>,
    /// Area for library cells, and the number of LUTs otherwise.
    pub(super) size: f64,
    pub(super) depth: u32,
    pub(super) milliseconds: f64,
    /// Change in size against the last run for the same target, in percent.
    pub(super) change: Option<f64>,
}

impl Run {
    pub(super) fn cell_count(&self) -> usize {
        self.cells.iter().map(|(_, count)| count).sum()
    }
}

pub(super) struct State {
    pub(super) job: Job,
    output: Option<PathBuf>,
    targets: Vec<Target>,
    target: usize,
    pub(super) running: bool,
    /// Steps of the last run. A step without a time has not ended.
    pub(super) steps: Vec<(&'static str, Option<f64>)>,
    pub(super) messages: Vec<String>,
    pub(super) runs: Vec<Run>,
    /// The run whose cells are shown.
    pub(super) selected: usize,
    /// Types of cells above the first one on the screen.
    pub(super) scroll: usize,
    pub(super) notice: String,
    last: Option<(Target, Box<Outcome>)>,
}

const PAGE: usize = 10;

impl State {
    pub(super) fn new(job: Job, output: Option<PathBuf>) -> Self {
        let cells = job.liberty.is_some().then_some(Target::Cells);
        let targets = cells.into_iter().chain([4, 6, 5, 3].map(Target::Luts));
        let targets =
            targets.chain([Fpga::Ice40, Fpga::Ice40up, Fpga::Ecp5].map(Target::Fpga)).collect();
        Self {
            job,
            output,
            targets,
            target: 0,
            running: false,
            steps: Vec::new(),
            messages: Vec::new(),
            runs: Vec::new(),
            selected: 0,
            scroll: 0,
            notice: String::new(),
            last: None,
        }
    }

    pub(super) fn target(&self) -> Target {
        self.targets[self.target]
    }

    /// Carries out an action. Starting a run and quitting are up to the caller.
    pub(super) fn act(&mut self, action: Action) {
        self.notice.clear();
        match action {
            Action::NextTarget => self.target = (self.target + 1) % self.targets.len(),
            Action::ToggleSweep => self.job.no_sweep = !self.job.no_sweep,
            Action::Write => self.notice = self.write().unwrap_or_else(|error| error),
            Action::Previous => self.select(self.selected.saturating_sub(1)),
            Action::Next => self.select(self.selected + 1),
            Action::ScrollUp => self.scroll = self.scroll.saturating_sub(PAGE),
            Action::ScrollDown => {
                let kinds = self.runs.get(self.selected).map_or(0, |run| run.cells.len());
                self.scroll = (self.scroll + PAGE).min(kinds.saturating_sub(1));
            }
            Action::Run | Action::Quit => {}
        }
    }

    fn select(&mut self, run: usize) {
        self.selected = run.min(self.runs.len().saturating_sub(1));
        self.scroll = 0;
    }

    fn write(&mut self) -> Result<String, String> {
        let Some(path) = &self.output else {
            return Err("Nothing written: start with -o FILE to name the netlist".into());
        };
        let Some((target, outcome)) = &mut self.last else {
            return Err("Nothing written: there is no finished run".into());
        };
        target.check_output(path)?;
        write_netlist(outcome, path)?;
        Ok(format!("Wrote the netlist of run {} to {}", self.runs.len(), path.display()))
    }

    /// Prepares the start of a run. Returns whether none is going on already.
    pub(super) fn begin(&mut self) -> bool {
        if self.running {
            self.notice = "A run is going on".into();
            return false;
        }
        self.running = true;
        self.messages.clear();
        let liberty = (self.target() == Target::Cells).then_some("liberty");
        let sweep = (!self.job.no_sweep).then_some(["simulate", "sweep"]);
        let steps = liberty.into_iter().chain(["read", "lower"]);
        let steps = steps.chain(sweep.into_iter().flatten()).chain(["optimize", "map"]);
        self.steps = steps.map(|name| (name, None)).collect();
        true
    }

    /// Takes in what a worker sent. It was started for this target and choice of sweeping.
    pub(super) fn update(&mut self, update: Update, target: Target, sweep: bool) {
        match update {
            Update::During(Event::Step(name, time)) => {
                match self.steps.iter_mut().find(|(known, _)| *known == name) {
                    Some(step) => step.1 = Some(time),
                    None => self.steps.push((name, Some(time))),
                }
            }
            Update::During(Event::Message(text)) => {
                self.messages.extend(text.lines().map(ToOwned::to_owned));
            }
            Update::Done(Ok(outcome)) => {
                self.running = false;
                self.add_run(&outcome, target, sweep);
                self.last = Some((target, outcome));
            }
            Update::Done(Err(message)) => {
                self.running = false;
                self.messages.push(format!("error: {message}"));
            }
        }
    }

    fn add_run(&mut self, outcome: &Outcome, target: Target, sweep: bool) {
        let netlist = &outcome.result.netlist;
        let mut cells: Vec<_> = count_cells(netlist).into_iter().collect();
        cells.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let luts = cells
            .iter()
            .find(|(kind, _)| kind == "LUT" || kind == "SB_LUT4")
            .map_or(0, |(_, count)| *count);
        let size = if target == Target::Cells { netlist.area } else { luts as f64 };
        let before = self.runs.iter().rev().find(|run| run.target == target && run.size > 0.0);
        self.runs.push(Run {
            target,
            sweep,
            module: netlist.name.clone(),
            cells,
            size,
            depth: netlist.depth,
            milliseconds: outcome.times.iter().map(|(_, time)| time).sum(),
            change: before.map(|before| (size / before.size - 1.0) * 100.0),
        });
        self.select(self.runs.len() - 1);
    }
}
