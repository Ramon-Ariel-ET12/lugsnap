use clap::CommandFactory;

use crate::cli::{Cli, CompletionArgs};
use crate::error::CliError;

/// Executes `lugsnap completion <SHELL>`.
pub fn run(args: CompletionArgs) -> Result<(), CliError> {
    let mut command = Cli::command();
    let mut stdout = std::io::stdout();
    clap_complete::generate(args.shell, &mut command, "lugsnap", &mut stdout);
    Ok(())
}
