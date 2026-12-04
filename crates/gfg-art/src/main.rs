// The `gfg-art` binary: hands the command line to `gfg_art::cli::run` and turns its result into
// an exit code. Usage is `gfg-art --help` (the text lives in help.rs).

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match gfg_art::cli::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gfg-art: {error}");
            ExitCode::FAILURE
        }
    }
}
