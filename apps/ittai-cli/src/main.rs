//! ittai command line interface.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("doctor") => run_doctor(&args[1..]),
        Some("--help" | "-h") | None => {
            print!("{}", usage());
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("ittai: unknown command `{other}`\n");
            eprint!("{}", usage());
            ExitCode::from(2)
        }
    }
}

fn usage() -> String {
    "Usage:
  ittai doctor [--json]    Report desktop capabilities and missing dependencies
  ittai --help             Show this help
"
    .to_string()
}

fn run_doctor(args: &[String]) -> ExitCode {
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            "--help" | "-h" => {
                print!("{}", usage());
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("ittai doctor: unknown argument `{other}`");
                return ExitCode::from(2);
            }
        }
    }

    let caps = ittai_platform::detect();
    if json {
        match serde_json::to_string_pretty(&caps) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                eprintln!("ittai doctor: cannot serialize report: {error}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        let family = ittai_platform::distro_family();
        print!("{}", ittai_platform::render_doctor_report(&caps, family));
    }
    ExitCode::SUCCESS
}
