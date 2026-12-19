//! Multicall binary for the essentials tool pack.

use std::process::ExitCode;

use ittai_plugin_sdk::{ToolInvocation, parse_invocation, usage};
use ittai_tools_essentials as pack;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_invocation(&args) {
        Ok(ToolInvocation::Help) => {
            print!("{}", usage("ittai-tools-essentials"));
            ExitCode::SUCCESS
        }
        Ok(ToolInvocation::PrintSpec) => match serde_json::to_string(&pack::specs()) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ittai-tools-essentials: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(ToolInvocation::Run(request)) => pack::run_tool(&request),
        Err(error) => {
            eprintln!("ittai-tools-essentials: {error}");
            ExitCode::from(2)
        }
    }
}
