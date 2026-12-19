//! Spawned launcher window (`ittai launcher-window`). The daemon starts it on
//! Ctrl+K or `ittai toggle`. Picking a result starts `ittai tool <id>` as its
//! own process and exits. The launcher never starts the dashboard.

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk4 as gtk;
use ittai_core::index::ToolIndex;
use ittai_core::provider::{ToolIndexProvider, query_within_budget};
use ittai_core::search::ToolUsage;
use ittai_ipc::{
    ACTION_HIDE_LAUNCHER, ACTION_SHOW_LAUNCHER, APP_ID_LAUNCHER, INDEX_PATH_ENV,
    activation_token_from_env,
};
use ittai_storage::{Database, Logger, Paths, Settings, SettingsStore};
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

fn load_usage() -> std::collections::HashMap<String, ToolUsage> {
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
            let _ = settings;
            let index = load_index();
            let usage_cell = Rc::new(RefCell::new(
                std::collections::HashMap::<String, ToolUsage>::new(),
            ));
            let usage_for_query = usage_cell.clone();
            let index_for_query = index.clone();
            let index_for_launch = index.clone();
            let logger = load_logger();
            let started_us = std::env::var("ITTAI_TOGGLE_TIMESTAMP_US")
                .ok()
                .and_then(|value| value.parse::<i64>().ok());
            let activation_token = std::env::var("ITTAI_ACTIVATION_TOKEN")
                .ok()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(activation_token_from_env);

            let context = LauncherContext {
                query: Rc::new(move |text: &str, limit: usize| {
                    let provider = ToolIndexProvider::new(
                        index_for_query.clone(),
                        usage_for_query.borrow().clone(),
                        now_unix(),
                    );
                    query_within_budget(&provider, text, limit)
                }),
                on_launch: Rc::new({
                    let app = app.clone();
                    move |request: LaunchRequest| {
                        match request {
                            LaunchRequest::Tool { id } => {
                                if let Err(error) = crate::tools::spawn_tool(&id, &[], &[]) {
                                    eprintln!("ittai launcher: {error}");
                                } else {
                                    crate::tools::record_usage(&id);
                                }
                            }
                            LaunchRequest::QuickAction { tool_id, action_id } => {
                                let extra = index_for_launch
                                    .get(&tool_id)
                                    .and_then(|spec| {
                                        spec.quick_actions
                                            .iter()
                                            .find(|action| action.id == action_id)
                                    })
                                    .map(|action| action.arguments.clone())
                                    .unwrap_or_default();
                                if let Err(error) = crate::tools::spawn_tool(&tool_id, &extra, &[])
                                {
                                    eprintln!("ittai launcher: {error}");
                                } else {
                                    crate::tools::record_usage(&tool_id);
                                }
                            }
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

            // Load usage counters after the window is up, then refresh once.
            let launcher_refresh = launcher.clone();
            let usage_cell = usage_cell.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(load_usage());
            });
            gtk::glib::timeout_add_local(Duration::from_millis(25), move || match rx.try_recv() {
                Ok(usage) => {
                    *usage_cell.borrow_mut() = usage;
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
