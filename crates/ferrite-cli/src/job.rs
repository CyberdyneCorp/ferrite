//! One synthesis run, for every command that needs one.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ferrite_synth::{
    Compiled, DEFAULT_BATCHES, Library, MAX_BATCHES, Options, Settings, SweepSettings, Synthesized,
    compile, synthesize, write_json, write_verilog,
};

use crate::simulator::{ChosenSimulator, GpuChoice};

/// A design, and how to synthesize it.
#[derive(clap::Args, Clone)]
pub(crate) struct Job {
    /// Verilog files, SystemVerilog files that end in .sv, or VHDL files that end in .vhd or .vhdl.
    #[arg(required = true)]
    pub(crate) files: Vec<PathBuf>,
    /// Top module. Needed when several modules are not used by others.
    #[arg(long)]
    pub(crate) top: Option<String>,
    /// Map to the cells of this Liberty file.
    #[arg(long, value_name = "FILE")]
    pub(crate) liberty: Option<PathBuf>,
    /// Do not use these cells. `*` stands for any text.
    #[arg(long, value_name = "PATTERN", requires = "liberty")]
    dont_use: Vec<String>,
    /// Load of each output in picofarads, for the longest path. Default: four small inverters.
    #[arg(long, value_name = "PF", requires = "liberty", value_parser = parse_amount)]
    output_load: Option<f32>,
    /// Clock period in nanoseconds that is enough. Default: as short as possible.
    #[arg(long, value_name = "NS", requires = "liberty", value_parser = parse_amount)]
    period: Option<f32>,
    /// Make a netlist for placement and routing: no output shares a wire, and cells give the constants.
    #[arg(long, requires = "liberty")]
    for_layout: bool,
    /// Cells that one signal may drive, except a clock. Default: 10 with --for-layout, else any number.
    #[arg(long, value_name = "N", requires = "liberty", value_parser = clap::value_parser!(u32).range(2..))]
    max_fanout: Option<u32>,
    /// Stop the clock of flip-flops that share an enable, if there are at least N. Default: 4.
    #[arg(long, value_name = "N", requires = "liberty", num_args = 0..=1, require_equals = true,
        default_missing_value = "4", value_parser = clap::value_parser!(u32).range(1..))]
    clock_gates: Option<u32>,
    /// Define a macro.
    #[arg(short = 'D', value_name = "NAME[=VALUE]")]
    defines: Vec<String>,
    /// Directory with included files.
    #[arg(short = 'I', value_name = "DIRECTORY")]
    includes: Vec<PathBuf>,
    /// Do not look for equal logic. Faster, but the result is usually larger.
    #[arg(long)]
    pub(crate) no_sweep: bool,
    /// Batches of 2048 patterns that find candidates for equal logic.
    #[arg(long, value_name = "N", default_value_t = DEFAULT_BATCHES, hide = true,
        value_parser = clap::value_parser!(u32).range(1..=i64::from(MAX_BATCHES)))]
    batches: u32,
    /// Threads for simulation. The result does not depend on them. Default: all.
    #[arg(long, value_name = "N")]
    threads: Option<usize>,
    /// Whether a GPU simulates. The result does not depend on it. `auto` opens one only if that is
    /// probably faster.
    #[arg(long, value_enum, default_value_t = GpuChoice::Off, value_name = "WHEN")]
    gpu: GpuChoice,
}

/// FPGAs with cells that Ferrite knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Fpga {
    /// Lattice iCE40.
    Ice40,
    /// Lattice iCE40 UltraPlus, with multipliers.
    Ice40up,
    /// Lattice ECP5.
    Ecp5,
}

/// What to map to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// LUTs of up to this many inputs.
    Luts(usize),
    /// The cells of an FPGA.
    Fpga(Fpga),
    /// The cells of the library of the job.
    Cells,
}

impl Target {
    /// Whether the format that the name of a file stands for can hold the netlist.
    pub(crate) fn check_output(self, path: &Path) -> Result<(), String> {
        match path.extension() {
            Some(extension) if extension == "json" => Ok(()),
            Some(extension) if extension == "v" && self == Self::Cells => Ok(()),
            Some(extension) if extension == "v" => Err(ferrite_synth::VerilogError.to_string()),
            _ => Err(format!("{}: the output must end in .json or .v", path.display())),
        }
    }
}

/// What happens during a run.
pub(crate) enum Event {
    /// A step is done, after this many milliseconds.
    #[cfg_attr(not(feature = "tui"), expect(dead_code, reason = "only `tui` shows steps"))]
    Step(&'static str, f64),
    /// Errors and warnings as lines of text.
    Message(String),
}

/// A finished run.
pub(crate) struct Outcome {
    pub(crate) result: Synthesized,
    /// Time of each step, in milliseconds.
    pub(crate) times: Vec<(&'static str, f64)>,
    /// What simulated.
    pub(crate) simulator: String,
}

/// Measures steps and reports them.
struct Clock<'a> {
    last: Instant,
    times: Vec<(&'static str, f64)>,
    report: &'a mut dyn FnMut(Event),
}

impl Clock<'_> {
    fn lap(&mut self, name: &'static str) {
        let now = Instant::now();
        let time = (now - self.last).as_secs_f64() * 1e3;
        self.times.push((name, time));
        (self.report)(Event::Step(name, time));
        self.last = now;
    }
}

impl Job {
    pub(crate) fn run(
        &self,
        target: Target,
        report: &mut dyn FnMut(Event),
    ) -> Result<Outcome, String> {
        if self.no_sweep && self.gpu == GpuChoice::On {
            return Err(
                "--gpu on needs the search for equal logic, which --no-sweep turns off".into()
            );
        }
        let mut clock = Clock { last: Instant::now(), times: Vec::new(), report };
        let library;
        let target = match (target, &self.liberty) {
            (Target::Luts(size), _) => ferrite_synth::Target::Luts(size),
            (Target::Fpga(Fpga::Ice40), _) => ferrite_synth::Target::Ice40,
            (Target::Fpga(Fpga::Ice40up), _) => ferrite_synth::Target::Ice40Up,
            (Target::Fpga(Fpga::Ecp5), _) => ferrite_synth::Target::Ecp5,
            (Target::Cells, None) => return Err("there is no Liberty file".into()),
            (Target::Cells, Some(path)) => {
                library = self.read_library(path)?;
                clock.lap("liberty");
                ferrite_synth::Target::Cells(&library)
            }
        };
        let module = self.read_design(clock.report)?;
        clock.lap("read");
        let threads = self
            .threads
            .or_else(|| std::thread::available_parallelism().map(std::num::NonZeroUsize::get).ok());
        let mut simulator = ChosenSimulator::new(self.gpu, threads.unwrap_or(1));
        let sweep = SweepSettings { simulator: &mut simulator, batches: self.batches };
        let settings = Settings {
            target,
            sweep: (!self.no_sweep).then_some(sweep),
            output_load: self.output_load,
            period: self.period,
            max_fanout: self.max_fanout.map(|fanout| fanout as usize),
            clock_gates: self.clock_gates.map(|smallest| smallest as usize),
            for_layout: self.for_layout,
        };
        let result = synthesize(module, settings, &mut |stage| clock.lap(stage.name()));
        if let Some(warning) = simulator.warning() {
            (clock.report)(Event::Message(warning.to_owned()));
        }
        let result = result.map_err(|error| error.to_string())?;
        if result.lost_initial_values > 0 {
            (clock.report)(Event::Message(format!(
                "warning: {} register bits have an initial value, which the cells cannot keep\n",
                result.lost_initial_values
            )));
        }
        if let (Some(timing), Some(wanted)) = (&result.timing, self.period)
            && timing.period > wanted
        {
            (clock.report)(Event::Message(format!(
                "warning: the longest path takes {:.3} ns, more than the period of {wanted} ns\n",
                timing.period
            )));
        }
        Ok(Outcome { result, times: clock.times, simulator: simulator.used().to_owned() })
    }

    fn read_library(&self, path: &Path) -> Result<Library, String> {
        let exclude = |name: &str| self.dont_use.iter().any(|pattern| fits(pattern, name));
        Library::parse(&read(path)?, &exclude)
            .map_err(|error| format!("{}: {error}", path.display()))
    }

    fn read_design(&self, report: &mut dyn FnMut(Event)) -> Result<ferrite_synth::Module, String> {
        let mut files = Vec::new();
        let mut directories = self.includes.clone();
        for path in &self.files {
            files.push((path.display().to_string(), read(path)?));
            directories.extend(path.parent().map(Path::to_path_buf));
        }
        let include =
            |name: &str| directories.iter().find_map(|directory| read(&directory.join(name)).ok());
        let defines = self.defines.iter().map(|define| {
            let (name, value) = define.split_once('=').unwrap_or((define, "1"));
            (name.to_owned(), value.to_owned())
        });
        let defines: Vec<_> = defines.collect();
        let options = Options { top: self.top.as_deref(), defines: &defines, include: &include };
        let Compiled { module, problems, sources } = compile(files, &options);
        for problem in problems.list() {
            report(Event::Message(problem.render(&sources)));
        }
        module.ok_or_else(|| match problems.error_count() {
            1 => "the design has an error".to_owned(),
            count => format!("the design has {count} errors"),
        })
    }
}

/// Writes the netlist of a run in the format that the name of the file stands for.
pub(crate) fn write_netlist(outcome: &mut Outcome, path: &Path) -> Result<(), String> {
    let start = Instant::now();
    let netlist = &outcome.result.netlist;
    let text = if path.extension().is_some_and(|extension| extension == "v") {
        write_verilog(netlist).map_err(|error| error.to_string())?
    } else {
        write_json(netlist)
    };
    write(path, &text)?;
    outcome.times.push(("write", start.elapsed().as_secs_f64() * 1e3));
    Ok(())
}

fn read(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    // Comments in old files often have other encodings.
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
}

/// Writes a file completely or not at all.
pub(crate) fn write(path: &Path, text: &str) -> Result<(), String> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let result = fs::write(&temporary, text).and_then(|()| fs::rename(&temporary, path));
    result.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("{}: {error}", path.display())
    })
}

fn parse_amount(text: &str) -> Result<f32, String> {
    let amount = text.parse::<f32>().ok().filter(|amount| amount.is_finite() && *amount >= 0.0);
    amount.ok_or_else(|| "must be a number, not below 0".to_owned())
}

/// Whether a name fits a pattern in which `*` stands for any text.
fn fits(pattern: &str, name: &str) -> bool {
    let Some((start, rest)) = pattern.split_once('*') else { return pattern == name };
    let Some(mut name) = name.strip_prefix(start) else { return false };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let end = parts.pop().unwrap_or("");
    for part in parts {
        let Some(at) = name.find(part) else { return false };
        name = &name[at + part.len()..];
    }
    name.ends_with(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(fits("*__lpflow_*", "sky130_fd_sc_hd__lpflow_inputiso0n_1"));
        assert!(fits("a*c", "abc") && fits("abc", "abc") && fits("*", "x"));
        assert!(!fits("a*c", "abd") && !fits("abc", "abcd") && !fits("*_1", "inv_16"));
    }
}
