use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args = match fern_cli::parse_args(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(err.exit_code());
        }
    };
    let mut stdout = io::stdout().lock();
    if let Err(err) = fern_cli::run(args, &mut stdout) {
        eprintln!("error: {err}");
        return ExitCode::from(err.exit_code());
    }
    ExitCode::SUCCESS
}
