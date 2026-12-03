use std::process::ExitCode;

use clap::Parser;
use openlark_cli::cli::Cli;
use openlark_cli::execute;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match execute(cli) {
        Ok(Some(output)) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("openlark: {err}");
            ExitCode::FAILURE
        }
    }
}
