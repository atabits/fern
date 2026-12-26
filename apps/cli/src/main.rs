use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = match fern_cli::parse_args(args.clone()) {
        Ok(args) => args,
        Err(err) => {
            let json = fern_cli::wants_json(&args);
            let _ = fern_cli::write_error(&err, json, &mut io::stderr().lock());
            return ExitCode::from(err.exit_code());
        }
    };
    let json = args.json;
    let mut stdout = io::stdout().lock();
    if let Err(err) = fern_cli::run(args, &mut stdout) {
        let _ = fern_cli::write_error(&err, json, &mut io::stderr().lock());
        return ExitCode::from(err.exit_code());
    }
    ExitCode::SUCCESS
}
