use std::io;
use std::process::ExitCode;

use clap::Parser;

use pulse::cli::Cli;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut stdout = io::stdout().lock();

    if let Err(err) = pulse::app::execute(cli, &mut stdout) {
        eprintln!("error: {err:#}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
