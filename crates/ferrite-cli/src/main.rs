//! The `ferrite` program.

mod job;
mod simulator;
mod synth;
#[cfg(feature = "tui")]
mod tui;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// Logic synthesis: from Verilog, SystemVerilog or VHDL to netlists for FPGAs and chips.
#[derive(Parser)]
#[command(version)]
struct Arguments {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Synthesize a design.
    Synth(synth::Arguments),
    /// Synthesize and compare in a terminal interface.
    #[cfg(feature = "tui")]
    Tui(tui::Arguments),
}

/// Deeply nested sources need more stack than the main thread has.
const STACK_SIZE: usize = 256 << 20;

fn main() -> ExitCode {
    let command = Arguments::parse().command;
    let worker = std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(move || match command {
            Command::Synth(arguments) => synth::run(&arguments),
            #[cfg(feature = "tui")]
            Command::Tui(arguments) => tui::run(arguments),
        })
        .map(std::thread::JoinHandle::join);
    match worker {
        Ok(Ok(Ok(()))) => ExitCode::SUCCESS,
        Ok(Ok(Err(message))) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
        Ok(Err(_)) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: cannot start: {error}");
            ExitCode::FAILURE
        }
    }
}
