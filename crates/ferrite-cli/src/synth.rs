//! `ferrite synth`.

use std::io::Write as _;
use std::path::PathBuf;

use ferrite_synth::{CellKind, Net, Netlist, TimingReport, count_cells};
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
        "buffers": result.improvement.map(|improvement| improvement.buffers),
        "resized": result.improvement.map(|improvement| improvement.resized),
        "timing": result.timing.as_ref().map(|timing| timing_of(netlist, timing)),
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

/// The names of the signals at both ends of the longest path.
fn ends(netlist: &Netlist, timing: &TimingReport) -> (String, String) {
    let first = timing.path.first().map(|step| name_of(netlist, step.wire));
    let end = timing.end.map(|cell| match &netlist.cells[cell].kind {
        // The name of a register is that of its output.
        CellKind::Library { output: (_, Net::Wire(wire)), .. } => name_of(netlist, *wire),
        _ => netlist.cells[cell].name.clone(),
    });
    let last = timing.path.last().map(|step| name_of(netlist, step.wire));
    (first.unwrap_or_default(), end.or(last).unwrap_or_default())
}

/// The name of a wire in the source, or its number.
fn name_of(netlist: &Netlist, wire: u32) -> String {
    let wire = Net::Wire(wire);
    if let Some((name, _)) = netlist.names.iter().find(|(_, net)| *net == wire) {
        return name.clone();
    }
    for port in &netlist.ports {
        if let Some(bit) = port.bits.iter().position(|bit| *bit == wire) {
            return match port.bits.len() {
                1 => port.name.clone(),
                _ => format!("{}, bit {bit}", port.name),
            };
        }
    }
    format!("{wire:?}")
}

fn timing_of(netlist: &Netlist, timing: &TimingReport) -> serde_json::Value {
    let (start, end) = ends(netlist, timing);
    let path = timing.path.iter().map(|step| {
        let cell = step.cell.map(|cell| match &netlist.cells[cell].kind {
            CellKind::Library { cell, .. } => cell.to_string(),
            _ => String::new(),
        });
        json!({
            "cell": cell,
            "rising": step.rising,
            "time": step.time,
            "slope": step.slope,
            "load": step.load,
        })
    });
    let path: Vec<_> = path.collect();
    json!({
        "period": timing.period,
        "setup": timing.setup,
        "from": start,
        "to": end,
        "overloaded": timing.overloaded,
        "output_load": timing.conditions.output_load,
        "path": path,
    })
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
    if let Some(improvement) = result.improvement {
        writeln!(
            out,
            "Speed: {} buffers added, {} cells with another strength",
            improvement.buffers, improvement.resized
        )?;
    }
    if let Some(timing) = &result.timing {
        let (start, end) = ends(netlist, timing);
        writeln!(
            out,
            "Longest path: {:.3} ns, or {:.0} MHz, from {start} to {end}",
            timing.period,
            1e3 / timing.period
        )?;
        if timing.overloaded > 0 {
            writeln!(out, "{} cells have a larger load than they may", timing.overloaded)?;
        }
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
