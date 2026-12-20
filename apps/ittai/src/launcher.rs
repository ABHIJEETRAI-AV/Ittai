//! Spawned launcher window (`ittai launcher-window`). The daemon starts it on
//! Ctrl+K or `ittai toggle`. Tools, apps, settings and answers are queried on
//! each keystroke; indexed files stream in from a worker thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use gtk::prelude::*;
use gtk4 as gtk;
use ittai_core::index::ToolIndex;
use ittai_core::provider::{
    LauncherResult, ResultGroup, ResultProvider, ToolIndexProvider, query_within_budget,
};
use ittai_core::search::ToolUsage;
use ittai_index::providers::answers::AnswersProvider;
use ittai_index::providers::apps::{AppProvider, launch_app};
use ittai_index::providers::files::{FilesProvider, open_containing_folder, open_path};
use ittai_index::providers::settings::{SettingsProvider, launch_settings};
use ittai_index::ranking::{apply_ranking, parse_query};
use ittai_ipc::{
    ACTION_HIDE_LAUNCHER, ACTION_SHOW_LAUNCHER, APP_ID_LAUNCHER, INDEX_PATH_ENV,
    activation_token_from_env,
};
use ittai_storage::{Database, Logger, Paths, SearchSettings, Settings, SettingsStore};
use ittai_ui::ThemeManager;

use crate::launcher_ui::{LaunchRequest, Launcher, LauncherContext};

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn load_index() -> ToolIndex {
    if let Ok(path) = std::env::var(INDEX_PATH_ENV)
        && !path.is_empty()
    {
        return match ToolIndex::load(&path) {
            Ok(index) => index,
            Err(error) => {
                eprintln!("ittai launcher: {error}");
                ToolIndex::embedded().unwrap_or_else(|_| ToolIndex {
                    version: ittai_core::index::INDEX_VERSION,
                    tools: Vec::new(),
                })
            }
        };
    }
    ToolIndex::embedded().unwrap_or_else(|error| {
        eprintln!("ittai launcher: cannot load index: {error}");
        ToolIndex {
            version: ittai_core::index::INDEX_VERSION,
            tools: Vec::new(),
        }
    })
}

fn load_usage() -> HashMap<String, ToolUsage> {
    let Ok(paths) = Paths::from_env() else {
        return Default::default();
    };
    let path = paths.database_file();
    if !path.is_file() {
        return Default::default();
    }
    let Ok(mut db) = Database::open(&path) else {
        return Default::default();
    };
    if db.migrate().is_err() {
        return Default::default();
    }
    db.tool_usage().unwrap_or_default()
}

fn load_logger() -> Option<Logger> {
    let paths = Paths::from_env().ok()?;
    Some(Logger::from_env(paths.log_file()))
}

fn load_theme() -> (ThemeManager, Settings) {
    let paths = Paths::from_env().ok();
    let store = paths
        .as_ref()
        .map(|paths| SettingsStore::new(paths.settings_file()));
    let settings = store
        .as_ref()
        .and_then(|store| store.load().ok())
        .unwrap_or_default();
    let theme = ThemeManager::new();
    theme.apply(ittai_core::theme::ThemeState {
        theme: settings.theme,
        reduce_motion: settings.reduce_motion,
    });
    (theme, settings)
}

fn spawn_detached(program: &str, args: &[&str], env: &[(&str, &str)]) {
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    for (key, value) in env {
        command.env(key, value);
    }
    if let Ok(mut child) = command.spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

fn record_search_use(request: &LaunchRequest) {
    let (group, id) = match request {
        LaunchRequest::Tool { id } => (ResultGroup::Tools, id.clone()),
        LaunchRequest::QuickAction { tool_id, action_id } => {
            (ResultGroup::Tools, format!("{tool_id}:{action_id}"))
        }
        LaunchRequest::LaunchApp { app_id, action_id } => (
            ResultGroup::Apps,
            match action_id {
                Some(action) => format!("{app_id}::{action}"),
                None => app_id.clone(),
            },
        ),
        LaunchRequest::LaunchSettings { command } => (ResultGroup::Settings, command.join(" ")),
        LaunchRequest::OpenPath { path } => (ResultGroup::Files, path.clone()),
        LaunchRequest::FileAction { path, .. } => (ResultGroup::Files, path.clone()),
        LaunchRequest::Clipboard { text } => (ResultGroup::Answers, text.clone()),
        LaunchRequest::SystemAction { command } => (ResultGroup::Answers, command.clone()),
    };
    crate::search_usage::record(group, &id);
}

struct SpawnedState {
    launcher: Option<Rc<Launcher>>,
    logger: Option<Logger>,
    activation_token: String,
}

pub fn run() -> ExitCode {
    let app = gtk::Application::builder()
        .application_id(APP_ID_LAUNCHER)
        .build();
    let state = Rc::new(RefCell::new(SpawnedState {
        launcher: None,
        logger: None,
        activation_token: String::new(),
    }));

    app.connect_startup({
        let state = state.clone();
        move |app| {
            let hide = gtk::gio::SimpleAction::new(ACTION_HIDE_LAUNCHER, None);
            let app_for_hide = app.clone();
            let state_for_hide = state.clone();
            hide.connect_activate(move |_, _| {
                if let Some(launcher) = state_for_hide.borrow().launcher.clone() {
                    launcher.hide();
                }
                app_for_hide.quit();
            });
            app.add_action(&hide);

            let show = gtk::gio::SimpleAction::new(
                ACTION_SHOW_LAUNCHER,
                Some(gtk::glib::VariantTy::new("(xs)").expect("valid signature")),
            );
            let state_for_show = state.clone();
            show.connect_activate(move |_, parameter| {
                let Some((timestamp, token)) =
                    parameter.and_then(|value| value.get::<(i64, String)>())
                else {
                    return;
                };
                let state = state_for_show.borrow();
                if let Some(launcher) = &state.launcher {
                    launcher.show(Some(timestamp), &token, "daemon", state.logger.clone());
                }
            });
            app.add_action(&show);
        }
    });

    app.connect_activate({
        let state = state.clone();
        move |app| {
            if let Some(launcher) = state.borrow().launcher.clone() {
                let state = state.borrow();
                launcher.show(
                    None,
                    &state.activation_token,
                    "daemon",
                    state.logger.clone(),
                );
                return;
            }
            let (theme, settings) = load_theme();
            let paths = Paths::from_env().ok();
            let index_dir = paths
                .as_ref()
                .map(|paths| paths.index_dir())
                .unwrap_or_else(|| PathBuf::from("/nonexistent/ittai-index"));
            let search_settings: SearchSettings = settings.search.clone();
            let index = load_index();
            let usage_cell = Arc::new(RwLock::new(crate::search_usage::load()));
            let logger = load_logger();
            let started_us = std::env::var("ITTAI_TOGGLE_TIMESTAMP_US")
                .ok()
                .and_then(|value| value.parse::<i64>().ok());
            let activation_token = std::env::var("ITTAI_ACTIVATION_TOKEN")
                .ok()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(activation_token_from_env);
            let tool_usage = Arc::new(RwLock::new(load_usage()));
            let apps = AppProvider::live();
            let settings_panels = SettingsProvider::live();
            let answers = AnswersProvider::new();

            // Freshness: kick a short-lived delta scan when the index is older
            // than five minutes. The scan never blocks the launcher window.
            if index_dir.join("index.db").is_file() && !ittai_index::is_fresh(&index_dir, 300) {
                let exe = std::env::current_exe().ok();
                let index_dir_check = index_dir.clone();
                std::thread::spawn(move || {
                    if let Some(exe) = exe {
                        let mut command = std::process::Command::new(exe);
                        command
                            .args(["indexer", "--mode", "delta"])
                            .stdin(std::process::Stdio::null())
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null());
                        let _ = command.status();
                    }
                    let _ = index_dir_check;
                });
            }

            let context = LauncherContext {
                query: Rc::new({
                    let index = index.clone();
                    let tool_usage = tool_usage.clone();
                    let usage_cell = usage_cell.clone();
                    let apps = apps.clone();
                    let settings_panels = settings_panels.clone();
                    let answers = answers.clone();
                    let search_settings = search_settings.clone();
                    move |text: &str, limit: usize| {
                        let parsed = parse_query(text);
                        if parsed.text.is_empty() {
                            return Vec::new();
                        }
                        let mut results: Vec<LauncherResult> = Vec::new();
                        let group = parsed.group;
                        let wants = |want: ResultGroup| group.is_none() || group == Some(want);
                        if wants(ResultGroup::Tools) && search_settings.tools {
                            let provider = ToolIndexProvider::new(
                                index.clone(),
                                tool_usage.read().map(|map| map.clone()).unwrap_or_default(),
                                now_unix(),
                            );
                            results.extend(query_within_budget(&provider, parsed.text, limit));
                        }
                        if wants(ResultGroup::Apps) && search_settings.apps {
                            results.extend(apps.query(parsed.text, limit.min(6)));
                        }
                        if wants(ResultGroup::Settings) && search_settings.settings {
                            results.extend(settings_panels.query(parsed.text, limit.min(5)));
                        }
                        if wants(ResultGroup::Answers) && search_settings.answers {
                            results.extend(answers.query(parsed.text, limit.min(4)));
                        }
                        let usage = usage_cell.read().map(|map| map.clone()).unwrap_or_default();
                        apply_ranking(&mut results, &usage, now_unix());
                        results.truncate(limit);
                        results
                    }
                }),
                query_files: {
                    let index_dir = index_dir.clone();
                    let search_settings = search_settings.clone();
                    let usage_cell = usage_cell.clone();
                    Arc::new(move |text: &str, limit: usize| {
                        let parsed = parse_query(text);
                        if !search_settings.files
                            || parsed.text.is_empty()
                            || !(parsed.group.is_none() || parsed.group == Some(ResultGroup::Files))
                        {
                            return Vec::new();
                        }
                        let provider = FilesProvider::new(index_dir.clone()).with_content_search(
                            !search_settings.content_folders.is_empty(),
                        );
                        let mut results = provider.query(parsed.text, limit);
                        let usage = usage_cell.read().map(|map| map.clone()).unwrap_or_default();
                        apply_ranking(&mut results, &usage, now_unix());
                        results
                    })
                },
                files_status: {
                    let index_dir = index_dir.clone();
                    let search_settings = search_settings.clone();
                    Rc::new(move |text: &str| {
                        if !search_settings.files {
                            return None;
                        }
                        let parsed = parse_query(text);
                        if parsed.group.is_some() && parsed.group != Some(ResultGroup::Files) {
                            return None;
                        }
                        if let Some(status) = ittai_index::read_status(&index_dir) {
                            if status.phase == "building" {
                                return Some(format!(
                                    "{} {} {}…",
                                    ittai_core::i18n::tr("Building file index:"),
                                    status.files,
                                    ittai_core::i18n::tr("files so far")
                                ));
                            }
                            if status.phase == "paused" {
                                return Some(ittai_core::i18n::tr(
                                    "File indexing is paused. Resume it in Settings > Search.",
                                ));
                            }
                        }
                        if !index_dir.join("index.db").is_file() {
                            return Some(ittai_core::i18n::tr(
                                "File index is not built yet. Open Settings > Search or run `ittai index rebuild`.",
                            ));
                        }
                        None
                    })
                },
                on_launch: Rc::new({
                    let app = app.clone();
                    let index = index.clone();
                    let index_dir = index_dir.clone();
                    let activation_token = activation_token.clone();
                    move |request: LaunchRequest| {
                        record_search_use(&request);
                        match request {
                            LaunchRequest::Tool { id } => {
                                if let Err(error) = crate::tools::spawn_tool(&id, &[], &[]) {
                                    eprintln!("ittai launcher: {error}");
                                } else {
                                    crate::tools::record_usage(&id);
                                }
                            }
                            LaunchRequest::QuickAction { tool_id, action_id } => {
                                let extra = index
                                    .get(&tool_id)
                                    .and_then(|spec| {
                                        spec.quick_actions
                                            .iter()
                                            .find(|action| action.id == action_id)
                                    })
                                    .map(|action| action.arguments.clone())
                                    .unwrap_or_default();
                                if let Err(error) = crate::tools::spawn_tool(&tool_id, &extra, &[]) {
                                    eprintln!("ittai launcher: {error}");
                                } else {
                                    crate::tools::record_usage(&tool_id);
                                }
                            }
                            LaunchRequest::LaunchApp { app_id, action_id } => {
                                if let Err(error) =
                                    launch_app(&app_id, action_id.as_deref(), &activation_token)
                                {
                                    eprintln!("ittai launcher: {error}");
                                }
                            }
                            LaunchRequest::LaunchSettings { command } => {
                                if let Err(error) = launch_settings(&command) {
                                    eprintln!("ittai launcher: {error}");
                                }
                            }
                            LaunchRequest::OpenPath { path } => {
                                if let Err(error) = open_path(std::path::Path::new(&path)) {
                                    eprintln!("ittai launcher: {error}");
                                }
                            }
                            LaunchRequest::FileAction { action_id, path } => {
                                let path_ref = std::path::Path::new(&path);
                                match action_id.as_str() {
                                    "open-folder" => {
                                        if let Err(error) = open_containing_folder(path_ref) {
                                            eprintln!("ittai launcher: {error}");
                                        }
                                    }
                                    "quick-look" => {
                                        if let Ok(exe) = std::env::current_exe() {
                                            spawn_detached(
                                                &exe.display().to_string(),
                                                &["quick-look", &path],
                                                &[],
                                            );
                                        }
                                    }
                                    "rename" => {
                                        let parent = path_ref
                                            .parent()
                                            .unwrap_or(path_ref)
                                            .display()
                                            .to_string();
                                        if let Err(error) = crate::tools::spawn_tool(
                                            "bulk-renamer",
                                            &[format!("--folder={parent}")],
                                            &[],
                                        ) {
                                            eprintln!("ittai launcher: {error}");
                                        } else {
                                            crate::tools::record_usage("bulk-renamer");
                                        }
                                    }
                                    "trash" => match ittai_fileops::trash::trash_path(path_ref) {
                                        Ok(_) => {
                                            let _ = ittai_index::apply_file_changes(
                                                &index_dir,
                                                &[path_ref.to_path_buf()],
                                            );
                                        }
                                        Err(error) => eprintln!("ittai launcher: {error}"),
                                    },
                                    other => eprintln!("ittai launcher: unknown file action `{other}`"),
                                }
                            }
                            LaunchRequest::Clipboard { text } => {
                                if let Some(display) = gtk::gdk::Display::default() {
                                    display.clipboard().set_text(&text);
                                }
                            }
                            LaunchRequest::SystemAction { command } => match command.as_str() {
                                "lock" => spawn_detached("loginctl", &["lock-session"], &[]),
                                "suspend" => spawn_detached("systemctl", &["suspend"], &[]),
                                other => eprintln!("ittai launcher: unknown system action `{other}`"),
                            },
                        }
                        app.quit();
                    }
                }),
                on_dismiss: Rc::new({
                    let app = app.clone();
                    move || app.quit()
                }),
                theme,
            };

            let launcher = Rc::new(Launcher::new(Some(app), context));
            {
                let mut state = state.borrow_mut();
                state.launcher = Some(launcher.clone());
                state.logger = logger.clone();
                state.activation_token = activation_token.clone();
            }
            launcher.show(started_us, &activation_token, "daemon", logger);

            // Load tool usage counters after the window is up, then refresh once.
            let launcher_refresh = launcher.clone();
            let tool_usage = tool_usage.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(load_usage());
            });
            gtk::glib::timeout_add_local(Duration::from_millis(25), move || match rx.try_recv() {
                Ok(usage) => {
                    if let Ok(mut slot) = tool_usage.write() {
                        *slot = usage;
                    }
                    if launcher_refresh.is_visible() {
                        launcher_refresh.refresh();
                    }
                    gtk::glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
            });
        }
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}
