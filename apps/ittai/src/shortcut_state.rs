//! Self-healing shortcut checks shared by the daemon and the dashboard.
//!
//! On every start the stored binding is checked: the entry must still exist
//! (gsettings entry, xfconf property, config line, portal session or X11 grab)
//! and `verified` must be true. Missing bindings clear `verified` and show the
//! setup window again.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ittai_ipc::{APP_ID_HOST, ShortcutRuntimeState, name_has_owner, shortcut_runtime_state};
use ittai_shortcuts::{Combo, Method, ShortcutContext, Target, binding_exists};
use ittai_storage::{Settings, ShortcutBinding};

/// Whether the launcher shortcut is missing or never verified.
pub fn launcher_missing(
    settings: &Settings,
    runtime: Option<&ShortcutRuntimeState>,
    ctx: &ShortcutContext,
) -> bool {
    let stored = &settings.shortcut.launcher;
    if !stored.verified || stored.method.is_empty() || stored.binding.is_empty() {
        return true;
    }
    let Some(method) = Method::from_str(&stored.method) else {
        return true;
    };
    let Some(combo) = Combo::parse(&stored.binding).ok() else {
        return true;
    };
    binding_missing(method, Target::Launcher, &combo, stored, runtime, ctx)
}

/// Whether the optional dashboard shortcut disappeared after it was verified.
pub fn dashboard_missing(
    settings: &Settings,
    runtime: Option<&ShortcutRuntimeState>,
    ctx: &ShortcutContext,
) -> bool {
    let stored = &settings.shortcut.dashboard;
    if !stored.verified || stored.method.is_empty() || stored.binding.is_empty() {
        return false;
    }
    let Some(method) = Method::from_str(&stored.method) else {
        return true;
    };
    let Some(combo) = Combo::parse(&stored.binding).ok() else {
        return true;
    };
    binding_missing(method, Target::Dashboard, &combo, stored, runtime, ctx)
}

fn binding_missing(
    method: Method,
    target: Target,
    combo: &Combo,
    stored: &ShortcutBinding,
    runtime: Option<&ShortcutRuntimeState>,
    ctx: &ShortcutContext,
) -> bool {
    match method {
        Method::Portal => {
            let Some(runtime) = runtime else {
                return true;
            };
            !runtime
                .portal_bound
                .iter()
                .any(|candidate| candidate == target.as_str())
        }
        Method::X11 => {
            let Some(runtime) = runtime else {
                return true;
            };
            !runtime
                .x11_bound
                .iter()
                .any(|candidate| candidate == target.as_str())
        }
        other => !binding_exists(other, target, combo, &stored.entry_id, ctx).unwrap_or(false),
    }
}

/// Ensure the daemon is running (for portal and X11 state) and read its
/// runtime state. Returns None when the daemon cannot be reached quickly.
pub fn live_runtime_state() -> Option<ShortcutRuntimeState> {
    if !name_has_owner(APP_ID_HOST).unwrap_or(false) {
        let _ = crate::commands::ensure_daemon_running();
    }
    for _ in 0..10 {
        if let Ok(state) = shortcut_runtime_state(APP_ID_HOST) {
            return Some(state);
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    None
}

/// Live check used when the dashboard starts.
pub fn launcher_missing_live(settings: &Settings) -> bool {
    let ctx = ShortcutContext::from_env();
    let needs_runtime = matches!(
        Method::from_str(&settings.shortcut.launcher.method),
        Some(Method::Portal | Method::X11)
    );
    let runtime = if needs_runtime {
        live_runtime_state()
    } else {
        None
    };
    launcher_missing(settings, runtime.as_ref(), &ctx)
}

/// Clear stale verified flags when a binding disappeared.
pub fn clear_stale_flags(
    settings: &mut Settings,
    runtime: Option<&ShortcutRuntimeState>,
    ctx: &ShortcutContext,
) {
    if settings.shortcut.launcher.verified && launcher_missing(settings, runtime, ctx) {
        settings.shortcut.launcher.verified = false;
    }
    if settings.shortcut.dashboard.verified && dashboard_missing(settings, runtime, ctx) {
        settings.shortcut.dashboard.verified = false;
    }
}

/// Current Unix time in milliseconds.
pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ittai_shortcuts::{ConfigKind, Target, apply::add_config_line};
    use ittai_storage::ShortcutSettings;
    use std::collections::HashMap;
    use std::fs;
    use std::path::PathBuf;

    fn temp_context(name: &str) -> (PathBuf, ShortcutContext) {
        let root = std::env::temp_dir().join(format!(
            "ittai-shortcut-state-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let mut env = HashMap::new();
        env.insert("HOME".into(), root.display().to_string());
        env.insert(
            "XDG_CONFIG_HOME".into(),
            root.join("config").display().to_string(),
        );
        env.insert("SWAYSOCK".into(), "test".into());
        (root.clone(), ShortcutContext::with_env(env, "ittai"))
    }

    fn sway_settings(entry_id: &str) -> Settings {
        Settings {
            shortcut: ShortcutSettings {
                launcher: ShortcutBinding {
                    method: "sway".into(),
                    binding: "Ctrl+Alt+Space".into(),
                    entry_id: entry_id.into(),
                    verified: true,
                },
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn detects_missing_binding_and_clears_verified() {
        let (root, ctx) = temp_context("self-heal");
        let config = ctx.config_home().unwrap().join("sway/config");
        fs::create_dir_all(config.parent().unwrap()).unwrap();
        fs::write(&config, "# sway\n").unwrap();
        let combo = Combo::parse("Ctrl+Alt+Space").unwrap();
        let applied = add_config_line(ConfigKind::Sway, Target::Launcher, &combo, &ctx).unwrap();
        let mut settings = sway_settings(&applied.entry_id);
        assert!(!launcher_missing(&settings, None, &ctx));

        // Remove the line behind ittai's back.
        let text = fs::read_to_string(&config).unwrap();
        let kept: Vec<&str> = text
            .lines()
            .filter(|line| !line.contains("ittai"))
            .collect();
        fs::write(&config, format!("{}\n", kept.join("\n"))).unwrap();

        assert!(launcher_missing(&settings, None, &ctx));
        clear_stale_flags(&mut settings, None, &ctx);
        assert!(!settings.shortcut.launcher.verified);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn portal_and_x11_need_daemon_runtime_bound_state() {
        let (root, ctx) = temp_context("runtime");
        let settings = Settings {
            shortcut: ShortcutSettings {
                launcher: ShortcutBinding {
                    method: "portal".into(),
                    binding: "Ctrl+Alt+Space".into(),
                    entry_id: "toggle-launcher".into(),
                    verified: true,
                },
                ..Default::default()
            },
            ..Default::default()
        };
        let mut runtime = ShortcutRuntimeState::default();
        assert!(launcher_missing(&settings, None, &ctx));
        assert!(launcher_missing(&settings, Some(&runtime), &ctx));
        runtime.portal_bound.push("launcher".into());
        assert!(!launcher_missing(&settings, Some(&runtime), &ctx));
        runtime.portal_bound.clear();
        runtime.x11_bound.push("launcher".into());
        let mut x11 = settings.clone();
        x11.shortcut.launcher.method = "x11".into();
        assert!(!launcher_missing(&x11, Some(&runtime), &ctx));
        let _ = fs::remove_dir_all(root);
    }
}
