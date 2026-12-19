//! Multicall binary for the quick tools pack.

use std::process::ExitCode;

use ittai_plugin_sdk::{ToolInvocation, parse_invocation, usage};
use ittai_tools_quick as pack;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_invocation(&args) {
        Ok(ToolInvocation::Help) => {
            print!("{}", usage("ittai-tools-quick"));
            ExitCode::SUCCESS
        }
        Ok(ToolInvocation::PrintSpec) => match serde_json::to_string(&pack::specs()) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ittai-tools-quick: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(ToolInvocation::Run(request)) => pack::run_tool(&request),
        Err(error) => {
            eprintln!("ittai-tools-quick: {error}");
            ExitCode::from(2)
        }
    }
}
