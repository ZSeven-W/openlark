use std::process::ExitCode;

use clap::Parser;
use jiange_cli::cli::Cli;
use jiange_cli::execute;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match execute(cli) {
        Ok(Some(output)) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("jiange: {err}");
            ExitCode::FAILURE
        }
    }
}
