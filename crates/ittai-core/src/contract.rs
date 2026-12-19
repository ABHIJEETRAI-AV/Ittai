//! Command line contract shared by every tool binary.

use std::fmt;
use std::path::PathBuf;

/// Parsed command for a tool binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolInvocation {
    /// `--print-spec`: print the JSON array of specs in this binary.
    PrintSpec,
    /// `--help` / `-h`: print the usage text.
    Help,
    /// `run <id> ...`: start a tool in GUI or JSON mode.
    Run(RunRequest),
}

/// Arguments for `run <id>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRequest {
    /// Tool id to run.
    pub id: String,
    /// Headless JSON mode (`--json`).
    pub json: bool,
    /// Print the visible widget tree and close (`--dump-widgets`).
    pub dump_widgets: bool,
    /// Extra flags for the tool.
    pub extra: Vec<String>,
    /// File arguments for pre-filling.
    pub files: Vec<PathBuf>,
}

/// Contract parse error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractError(pub String);

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ContractError {}

/// Standard usage text for a tool binary.
pub fn usage(binary: &str) -> String {
    format!(
        "Usage:
  {binary} run <id> [--json] [options] [files...]
  {binary} --print-spec
  {binary} --help

  run <id>            Open the tool window with optional files pre-filled.
  run <id> --json     Run headless. Reads stdin when the tool needs input and
                      prints one JSON object to stdout.
  --print-spec        Print a JSON array of ToolSpec objects in this binary.
"
    )
}

/// Parse `argv[1..]` for a tool binary.
pub fn parse_invocation(args: &[String]) -> Result<ToolInvocation, ContractError> {
    let Some(first) = args.first() else {
        return Err(ContractError("missing command".into()));
    };

    match first.as_str() {
        "--help" | "-h" => Ok(ToolInvocation::Help),
        "--print-spec" => {
            if args.len() > 1 {
                return Err(ContractError(
                    "--print-spec does not take more arguments".into(),
                ));
            }
            Ok(ToolInvocation::PrintSpec)
        }
        "run" => parse_run(&args[1..]),
        other => Err(ContractError(format!("unknown command `{other}`"))),
    }
}

fn parse_run(args: &[String]) -> Result<ToolInvocation, ContractError> {
    let Some(id) = args.first() else {
        return Err(ContractError("`run` needs a tool id".into()));
    };
    if id.starts_with('-') {
        return Err(ContractError("`run` needs a tool id before options".into()));
    }

    let mut json = false;
    let mut dump_widgets = false;
    let mut extra = Vec::new();
    let mut files = Vec::new();
    let mut options_done = false;

    for arg in &args[1..] {
        if arg == "--" && !options_done {
            options_done = true;
        } else if arg == "--json" && !options_done {
            json = true;
        } else if arg == "--dump-widgets" && !options_done {
            dump_widgets = true;
        } else if arg.starts_with('-') && arg != "-" && !options_done {
            extra.push(arg.clone());
        } else {
            files.push(PathBuf::from(arg));
        }
    }

    Ok(ToolInvocation::Run(RunRequest {
        id: id.clone(),
        json,
        dump_widgets,
        extra,
        files,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parses_print_spec_and_help() {
        assert_eq!(
            parse_invocation(&args(&["--print-spec"])).unwrap(),
            ToolInvocation::PrintSpec
        );
        assert_eq!(
            parse_invocation(&args(&["--help"])).unwrap(),
            ToolInvocation::Help
        );
        assert!(parse_invocation(&args(&["--print-spec", "extra"])).is_err());
    }

    #[test]
    fn parses_gui_run_with_files() {
        let parsed = parse_invocation(&args(&["run", "about", "a.pdf", "b.png"])).unwrap();
        assert_eq!(
            parsed,
            ToolInvocation::Run(RunRequest {
                id: "about".into(),
                json: false,
                dump_widgets: false,
                extra: vec![],
                files: vec![PathBuf::from("a.pdf"), PathBuf::from("b.png")],
            })
        );
    }

    #[test]
    fn parses_json_run_with_extra_flags() {
        let parsed = parse_invocation(&args(&["run", "about", "--json", "--verbose"])).unwrap();
        assert_eq!(
            parsed,
            ToolInvocation::Run(RunRequest {
                id: "about".into(),
                json: true,
                dump_widgets: false,
                extra: vec!["--verbose".into()],
                files: vec![],
            })
        );
    }

    #[test]
    fn double_dash_stops_option_parsing() {
        let parsed = parse_invocation(&args(&["run", "about", "--", "--weird-file"])).unwrap();
        assert_eq!(
            parsed,
            ToolInvocation::Run(RunRequest {
                id: "about".into(),
                json: false,
                dump_widgets: false,
                extra: vec![],
                files: vec![PathBuf::from("--weird-file")],
            })
        );
    }

    #[test]
    fn rejects_unknown_commands() {
        assert!(parse_invocation(&args(&[])).is_err());
        assert!(parse_invocation(&args(&["launch", "about"])).is_err());
        assert!(parse_invocation(&args(&["run"])).is_err());
        assert!(parse_invocation(&args(&["run", "--json"])).is_err());
    }
}
