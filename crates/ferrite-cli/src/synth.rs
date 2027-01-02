//! `ferrite synth`.

use std::io::Write as _;
use std::path::PathBuf;

use ferrite_synth::count_cells;
use serde_json::json;

use crate::job::{Event, Fpga, Job, Outcome, Target, write, write_netlist};

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("target").required(true).args(["lut", "liberty", "fpga"])))]
pub(crate) struct Arguments {
    #[command(flatten)]
    job: Job,
    /// Map to LUTs of up to this many inputs, from 3 to 6.
    #[arg(long, value_name = "K")]
    lut: Option<usize>,
    /// Map to the cells of this FPGA, for nextpnr.
    #[arg(long, value_enum)]
    fpga: Option<Fpga>,
    /// Where to write the netlist: a `.json` file, or `.v` for library cells.
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Write statistics as JSON.
    #[arg(long, value_name = "FILE")]
    stats: Option<PathBuf>,
    /// Print only problems.
    #[arg(short, long)]
    quiet: bool,
}

pub(crate) fn run(arguments: &Arguments) -> Result<(), String> {
    let target = match (arguments.lut, arguments.fpga) {
        (Some(size), _) => Target::Luts(size),
        (None, Some(fpga)) => Target::Fpga(fpga),
        (None, None) => Target::Cells,
    };
    if let Some(path) = &arguments.output {
        target.check_output(path)?;
    }
    let mut outcome = arguments.job.run(target, &mut |event| {
        if let Event::Message(text) = event {
            eprint!("{text}");
        }
    })?;
    if let Some(path) = &arguments.output {
        write_netlist(&mut outcome, path)?;
    }
    if let Some(path) = &arguments.stats {
        write(path, &statistics(&outcome))?;
    }
    if !arguments.quiet {
        report(&outcome).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn statistics(outcome: &Outcome) -> String {
    let Outcome { result, times, simulator } = outcome;
    let times: serde_json::Map<String, serde_json::Value> =
        times.iter().map(|(name, time)| ((*name).to_owned(), json!(time))).collect();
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

fn report(outcome: &Outcome) -> std::io::Result<()> {
    let Outcome { result, times, simulator } = outcome;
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
    let steps: Vec<_> = times.iter().map(|(name, time)| format!("{name} {time:.1} ms")).collect();
    let total: f64 = times.iter().map(|(_, time)| time).sum();
    writeln!(out, "Time: {total:.1} ms ({})", steps.join(", "))
}
