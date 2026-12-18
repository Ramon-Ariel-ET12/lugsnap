//! Command-line entry point for lugsnap.

#![forbid(unsafe_code)]

mod cli;
mod commands;
mod editor_settings;
mod error;
mod logging;
mod output;

use std::process::ExitCode;

use clap::{CommandFactory, Parser};

use crate::cli::Cli;
use crate::error::CliError;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    logging::init(cli.verbose, cli.quiet);

    let Some(command) = cli.command else {
        let mut command = Cli::command();
        if let Err(error) = command.print_help() {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
        println!();
        return ExitCode::SUCCESS;
    };

    match run(command, json) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error.report(json);
            ExitCode::from(error.exit_code())
        }
    }
}

fn run(command: cli::Command, json: bool) -> Result<(), CliError> {
    match command {
        cli::Command::Capture(args) => commands::capture::run(args, json),
        cli::Command::Open(args) => commands::open::run(args, json),
        cli::Command::Ocr(args) => commands::ocr::run(args, json),
        cli::Command::Info => commands::info::run(json),
        cli::Command::Config(args) => commands::config::run(args, json),
        cli::Command::Completion(args) => commands::completion::run(args),
    }
}
