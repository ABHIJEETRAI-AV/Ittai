//! Spawned launcher process. Starts on demand, shows the compact launcher and
//! exits on launch or dismiss. Launch requests go to the host so the host can
//! track and reap tool processes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk::prelude::*;
use gtk4 as gtk;
use ittai_core::index::ToolIndex;
use ittai_core::provider::{ToolIndexProvider, query_within_budget};
use ittai_core::search::ToolUsage;
use ittai_ipc::{
    ACTION_HIDE_LAUNCHER, ACTION_LAUNCH_QUICK_ACTION, ACTION_LAUNCH_TOOL, ACTION_SHOW_LAUNCHER,
    APP_ID_HOST, APP_ID_LAUNCHER, INDEX_PATH_ENV, activation_token_from_env,
    launch_quick_action_param, launch_tool_param, send_action,
};
use ittai_launcher::{LaunchRequest, Launcher, LauncherContext, category_map};
use ittai_storage::{Database, Logger, Paths, Settings, SettingsStore};
use ittai_ui::ThemeManager;

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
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
                eprintln!("ittai-launcher: {error}");
                ToolIndex::embedded().unwrap_or_else(|_| ToolIndex {
                    version: ittai_core::index::INDEX_VERSION,
                    tools: Vec::new(),
                })
            }
        };
    }
    ToolIndex::embedded().unwrap_or_else(|error| {
        eprintln!("ittai-launcher: cannot load index: {error}");
        ToolIndex {
            version: ittai_core::index::INDEX_VERSION,
            tools: Vec::new(),
        }
    })
}

fn load_usage() -> HashMap<String, ToolUsage> {
    let Ok(paths) = Paths::from_env() else {
        return HashMap::new();
    };
    let path = paths.database_file();
    if let Some(parent) = path.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        eprintln!("ittai-launcher: cannot create data directory: {error}");
        return HashMap::new();
    }
    let Ok(mut db) = Database::open(&path) else {
        return HashMap::new();
    };
    if db.migrate().is_err() {
        return HashMap::new();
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
        accent: settings.accent,
        glass: settings.glass,
        reduce_motion: settings.reduce_motion,
    });
    (theme, settings)
}

struct SpawnedState {
    launcher: Option<Rc<Launcher>>,
    logger: Option<Logger>,
    mode: String,
    activation_token: String,
}

fn main() -> ExitCode {
    let _ = ittai_core::i18n::init(None);
    let app = gtk::Application::builder()
        .application_id(APP_ID_LAUNCHER)
        .build();
    let state = Rc::new(RefCell::new(SpawnedState {
        launcher: None,
        logger: None,
        mode: "spawned".into(),
        activation_token: String::new(),
    }));

    app.connect_startup({
        let state = state.clone();
        move |app| {
            gtk::Window::set_default_icon_name(ittai_ipc::APP_ID_DASHBOARD);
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
                    launcher.show(Some(timestamp), &token, &state.mode, state.logger.clone());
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
                    &state.mode,
                    state.logger.clone(),
                );
                return;
            }
            let (theme, settings) = load_theme();
            let index = load_index();
            let usage = load_usage();
            let provider = ToolIndexProvider::new(index.clone(), usage, now_unix());
            let categories = category_map(&index);
            let logger = load_logger();
            let mode = std::env::var("ITTAI_LAUNCHER_MODE").unwrap_or_else(|_| "spawned".into());
            let started_us = std::env::var("ITTAI_TOGGLE_TIMESTAMP_US")
                .ok()
                .and_then(|value| value.parse::<i64>().ok());
            let activation_token = std::env::var("ITTAI_ACTIVATION_TOKEN")
                .ok()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(activation_token_from_env);

            let context = LauncherContext {
                query: Rc::new(move |text: &str, limit: usize| {
                    query_within_budget(&provider, text, limit)
                }),
                category_for: categories,
                on_launch: Rc::new({
                    let app = app.clone();
                    move |request: LaunchRequest| {
                        let result = match request {
                            LaunchRequest::Tool { id } => send_action(
                                APP_ID_HOST,
                                ACTION_LAUNCH_TOOL,
                                Some(&launch_tool_param(&id, &[])),
                                5_000,
                            ),
                            LaunchRequest::QuickAction { tool_id, action_id } => send_action(
                                APP_ID_HOST,
                                ACTION_LAUNCH_QUICK_ACTION,
                                Some(&launch_quick_action_param(&tool_id, &action_id, &[])),
                                5_000,
                            ),
                        };
                        if let Err(error) = result {
                            eprintln!("ittai-launcher: cannot reach host: {error}");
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
                state.mode = mode.clone();
                state.activation_token = activation_token.clone();
            }
            let _ = settings;
            launcher.show(started_us, &activation_token, &mode, logger);
        }
    });
    ExitCode::from(app.run().get())
}
