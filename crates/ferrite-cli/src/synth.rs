//! `ferrite synth`.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use ferrite_synth::{
    Compiled, DEFAULT_BATCHES, Library, MAX_BATCHES, Options, Settings, SweepSettings, Synthesized,
    Target, compile, count_cells, synthesize, write_json, write_verilog,
};
use serde_json::json;

use crate::simulator::{ChosenSimulator, GpuChoice};

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("target").required(true).args(["lut", "liberty"])))]
pub(crate) struct Arguments {
    /// Verilog files.
    #[arg(required = true)]
    files: Vec<PathBuf>,
    /// Top module. Needed when several modules are not used by others.
    #[arg(long)]
    top: Option<String>,
    /// Map to LUTs of up to this many inputs, from 3 to 6.
    #[arg(long, value_name = "K")]
    lut: Option<usize>,
    /// Map to the cells of this Liberty file.
    #[arg(long, value_name = "FILE")]
    liberty: Option<PathBuf>,
    /// Do not use these cells. `*` stands for any text.
    #[arg(long, value_name = "PATTERN", requires = "liberty")]
    dont_use: Vec<String>,
    /// Where to write the netlist: a `.json` file, or `.v` for library cells.
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Write statistics as JSON.
    #[arg(long, value_name = "FILE")]
    stats: Option<PathBuf>,
    /// Define a macro.
    #[arg(short = 'D', value_name = "NAME[=VALUE]")]
    defines: Vec<String>,
    /// Directory with included files.
    #[arg(short = 'I', value_name = "DIRECTORY")]
    includes: Vec<PathBuf>,
    /// Do not look for equal logic. Faster, but the result is usually larger.
    #[arg(long)]
    no_sweep: bool,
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
    /// Print only problems.
    #[arg(short, long)]
    quiet: bool,
}

/// Time of each step, in milliseconds.
struct Clock {
    last: Instant,
    times: Vec<(&'static str, f64)>,
}

impl Clock {
    fn lap(&mut self, name: &'static str) {
        let now = Instant::now();
        self.times.push((name, (now - self.last).as_secs_f64() * 1e3));
        self.last = now;
    }
}

fn read(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    // Comments in old files often have other encodings.
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
}

/// Writes a file completely or not at all.
fn write(path: &Path, text: &str) -> Result<(), String> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let result = fs::write(&temporary, text).and_then(|()| fs::rename(&temporary, path));
    result.map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("{}: {error}", path.display())
    })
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

pub(crate) fn run(arguments: &Arguments) -> Result<(), String> {
    let verilog = match arguments.output.as_deref().map(|path| (path, path.extension())) {
        None => false,
        Some((_, Some(extension))) if extension == "json" => false,
        Some((_, Some(extension))) if extension == "v" => true,
        Some((path, _)) => {
            return Err(format!("{}: the output must end in .json or .v", path.display()));
        }
    };
    if verilog && arguments.lut.is_some() {
        return Err(ferrite_synth::VerilogError.to_string());
    }
    if arguments.no_sweep && arguments.gpu == GpuChoice::On {
        return Err("--gpu on needs the search for equal logic, which --no-sweep turns off".into());
    }
    let mut clock = Clock { last: Instant::now(), times: Vec::new() };
    let library = arguments.liberty.as_deref().map(|path| read_library(path, arguments));
    let library = library.transpose()?;
    if library.is_some() {
        clock.lap("liberty");
    }
    let target = match (&library, arguments.lut) {
        (Some(library), _) => Target::Cells(library),
        (None, size) => Target::Luts(size.unwrap_or(4)),
    };
    let module = read_design(arguments)?;
    clock.lap("read");
    let threads = arguments
        .threads
        .or_else(|| std::thread::available_parallelism().map(std::num::NonZeroUsize::get).ok());
    let mut simulator = ChosenSimulator::new(arguments.gpu, threads.unwrap_or(1));
    let sweep = SweepSettings { simulator: &mut simulator, batches: arguments.batches };
    let settings = Settings { target, sweep: (!arguments.no_sweep).then_some(sweep) };
    let result = synthesize(module, settings, &mut |stage| clock.lap(stage.name()));
    let result = result.map_err(|error| error.to_string())?;
    if result.lost_initial_values > 0 {
        eprintln!(
            "warning: {} register bits have an initial value, which library cells cannot keep",
            result.lost_initial_values
        );
    }
    if let Some(path) = &arguments.output {
        let text = if verilog {
            write_verilog(&result.netlist).map_err(|error| error.to_string())?
        } else {
            write_json(&result.netlist)
        };
        write(path, &text)?;
        clock.lap("write");
    }
    if let Some(path) = &arguments.stats {
        write(path, &statistics(&result, &clock, simulator.used()))?;
    }
    if !arguments.quiet {
        report(&result, &clock, simulator.used()).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn read_library(path: &Path, arguments: &Arguments) -> Result<Library, String> {
    let exclude = |name: &str| arguments.dont_use.iter().any(|pattern| fits(pattern, name));
    Library::parse(&read(path)?, &exclude).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_design(arguments: &Arguments) -> Result<ferrite_synth::Module, String> {
    let mut files = Vec::new();
    let mut directories = arguments.includes.clone();
    for path in &arguments.files {
        files.push((path.display().to_string(), read(path)?));
        directories.extend(path.parent().map(Path::to_path_buf));
    }
    let include =
        |name: &str| directories.iter().find_map(|directory| read(&directory.join(name)).ok());
    let defines = arguments.defines.iter().map(|define| {
        let (name, value) = define.split_once('=').unwrap_or((define, "1"));
        (name.to_owned(), value.to_owned())
    });
    let defines: Vec<_> = defines.collect();
    let options = Options { top: arguments.top.as_deref(), defines: &defines, include: &include };
    let Compiled { module, problems, sources } = compile(files, &options);
    for problem in problems.list() {
        eprint!("{}", problem.render(&sources));
    }
    module.ok_or_else(|| match problems.error_count() {
        1 => "the design has an error".to_owned(),
        count => format!("the design has {count} errors"),
    })
}

fn statistics(result: &Synthesized, clock: &Clock, simulator: &str) -> String {
    let times: serde_json::Map<String, serde_json::Value> =
        clock.times.iter().map(|(name, time)| ((*name).to_owned(), json!(time))).collect();
    let netlist = &result.netlist;
    let value = json!({
        "module": netlist.name,
        "cells": count_cells(netlist),
        "cell_count": netlist.cells.len(),
        "area": netlist.area,
        "depth": netlist.depth,
        "and_gates": result.ands,
        "and_depth": result.and_depth,
        "sweep": result.sweep.map(|sweep| json!({
            "merged": sweep.merged,
            "different": sweep.different,
            "undecided": sweep.undecided,
            "simulator": simulator,
        })),
        "milliseconds": times,
    });
    format!("{value:#}\n")
}

fn report(result: &Synthesized, clock: &Clock, simulator: &str) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    let netlist = &result.netlist;
    writeln!(
        out,
        "Module {}: {} cells, depth {}",
        netlist.name,
        netlist.cells.len(),
        netlist.depth
    )?;
    for (kind, count) in count_cells(netlist) {
        writeln!(out, "  {count:>8}  {kind}")?;
    }
    if netlist.area > 0.0 {
        writeln!(out, "  {:>8.1}  area", netlist.area)?;
    }
    if let Some(sweep) = result.sweep {
        writeln!(
            out,
            "Equal logic: {} nodes merged, {} candidates differ, {} undecided; simulated on {simulator}",
            sweep.merged, sweep.different, sweep.undecided
        )?;
    }
    writeln!(out, "Logic: {} AND gates, depth {}", result.ands, result.and_depth)?;
    let steps: Vec<_> =
        clock.times.iter().map(|(name, time)| format!("{name} {time:.1} ms")).collect();
    let total: f64 = clock.times.iter().map(|(_, time)| time).sum();
    writeln!(out, "Time: {total:.1} ms ({})", steps.join(", "))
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
