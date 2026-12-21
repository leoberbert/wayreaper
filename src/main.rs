use std::process::ExitCode;

use clap::Parser;
use wayreaper::cli::Cli;
use wayreaper::error::Exit;
use wayreaper::output::terminal::Style;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match wayreaper::run(&cli) {
        Ok(code) => code.into(),
        Err(e) => {
            let style = Style::for_stream(&std::io::stderr());
            eprintln!("{} {e}", style.red("wayreaper: error:"));
            let code: Exit = e.exit();
            code.into()
        }
    }
}
