mod args;
mod known_servers;
mod login;
mod png;
mod probe;
mod recording;
mod replay;
mod stream;

use std::process::ExitCode;

fn main() -> ExitCode {
    let outcome = match args::parse(std::env::args_os().skip(1)) {
        Ok(args::Command::Help) => {
            print!("{}", args::USAGE);
            return ExitCode::SUCCESS;
        }
        Ok(args::Command::Probe(options)) => probe::run(&options),
        Ok(args::Command::Stream(options)) => stream::run(&options),
        Ok(args::Command::Replay(options)) => replay::run(&options),
        Err(message) => {
            eprintln!("screenctl: {message}\n\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("screenctl: {failure}");
            ExitCode::FAILURE
        }
    }
}
