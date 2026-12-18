//! Command-line entry point for lugsnap.

#![forbid(unsafe_code)]

mod cli;
mod commands;
mod error;
mod logging;
mod output;

use std::process::ExitCode;

use clap::Parser;

use crate::cli::Cli;
use crate::error::CliError;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    logging::init(cli.verbose, cli.quiet);

    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error.report(json);
            ExitCode::from(error.exit_code())
        }
    }
}

fn run(cli: Cli) -> Result<(), CliError> {
    match cli.command {
        cli::Command::Capture(args) => commands::capture::run(args, cli.json),
        cli::Command::Ocr(args) => commands::ocr::run(args, cli.json),
        cli::Command::Info => commands::info::run(cli.json),
        cli::Command::Config => commands::config::run(cli.json),
        cli::Command::Completion(args) => commands::completion::run(args),
    }
}
