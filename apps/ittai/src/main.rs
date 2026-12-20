//! ittai entry point. Arguments are parsed first; GTK is initialized only by
//! the dashboard, the launcher window and tool windows.

use std::process::ExitCode;

fn main() -> ExitCode {
    ittai_core::timing::mark_start();
    let _ = ittai_core::i18n::init(None);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--version" || arg == "-V")
        && args.first().is_some_and(|first| first.starts_with('-'))
    {
        println!("ittai {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let Some(command) = args.first().map(String::as_str) else {
        // Running the app file with no arguments opens the dashboard.
        #[cfg(feature = "dashboard")]
        {
            return ittai::dashboard::run_command(&[]);
        }
        #[cfg(not(feature = "dashboard"))]
        {
            print!("{}", ittai::commands::usage());
            return ExitCode::SUCCESS;
        }
    };
    let rest = &args[1..];
    match command {
        "tool" => ittai::tools::run_from_args(rest),
        "daemon" => {
            #[cfg(feature = "daemon")]
            {
                ittai::daemon::run()
            }
            #[cfg(not(feature = "daemon"))]
            {
                let _ = rest;
                eprintln!("ittai: this build has no daemon feature");
                ExitCode::from(2)
            }
        }
        "toggle" => ittai::commands::run_toggle(rest, false),
        "toggle-dashboard" => ittai::commands::run_toggle_dashboard(rest),
        "launcher" => ittai::commands::run_toggle(rest, true),
        "shortcut" => ittai::commands::run_shortcut(rest),
        "shortcut-window" => {
            #[cfg(feature = "dashboard")]
            {
                ittai::shortcut_ui::run(rest)
            }
            #[cfg(not(feature = "dashboard"))]
            {
                let _ = rest;
                eprintln!("ittai: this build has no shortcut window feature");
                ExitCode::from(2)
            }
        }
        #[cfg(feature = "launcher")]
        "launcher-window" => ittai::launcher::run(),
        #[cfg(feature = "launcher")]
        "quick-look" => ittai::quick_look::run(rest),
        #[cfg(not(feature = "launcher"))]
        "quick-look" => {
            eprintln!("ittai: this build has no quick look feature");
            ExitCode::from(2)
        }
        #[cfg(not(feature = "launcher"))]
        "launcher-window" => {
            eprintln!("ittai: this build has no launcher feature");
            ExitCode::from(2)
        }
        "dashboard" => {
            #[cfg(feature = "dashboard")]
            {
                ittai::dashboard::run_command(rest)
            }
            #[cfg(not(feature = "dashboard"))]
            {
                let _ = rest;
                eprintln!("ittai: this build has no dashboard feature");
                ExitCode::from(2)
            }
        }
        "search" => ittai::commands::run_search(rest),
        "index" => ittai::index_cmd::run_index(rest),
        "indexer" => ittai::index_cmd::run_indexer(rest),
        "doctor" => ittai::commands::run_doctor(rest),
        "ps" => ittai::commands::run_ps(rest),
        "list" => ittai::commands::run_list(rest),
        "quit" => ittai::commands::run_quit(rest),
        "--print-spec" => ittai::commands::run_print_specs(rest),
        "--help" | "-h" | "help" => {
            print!("{}", ittai::commands::usage());
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("ittai: unknown command `{other}`\n");
            eprint!("{}", ittai::commands::usage());
            ExitCode::from(2)
        }
    }
}
