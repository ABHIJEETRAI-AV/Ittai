//! Desktop application provider built on GAppInfo and XDG desktop entries.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gio::prelude::*;
use ittai_core::provider::{LauncherAction, LauncherResult, ResultGroup, ResultProvider};

use crate::providers::desktop::{DesktopEntry, application_dirs, load_desktop_entries, split_exec};
use crate::ranking::fuzzy_match;

/// One app action offered in the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppAction {
    /// Desktop action id.
    pub id: String,
    /// Action label.
    pub label: String,
    /// Command parsed from the action Exec line.
    pub command: Option<(String, Vec<String>)>,
}

/// One app known to the provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    /// Desktop file id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Short description.
    pub comment: String,
    /// Keywords joined for matching.
    pub keywords: String,
    /// Actions from the desktop entry.
    pub actions: Vec<AppAction>,
}

impl AppEntry {
    fn from_desktop(entry: DesktopEntry) -> Self {
        Self {
            id: entry.id,
            name: entry.name,
            comment: entry.comment,
            keywords: entry.keywords.join(" "),
            actions: entry
                .actions
                .into_iter()
                .map(|action| AppAction {
                    id: action.id,
                    label: action.name,
                    command: split_exec(&action.exec),
                })
                .collect(),
        }
    }
}

fn live_apps() -> Vec<AppEntry> {
    let desktop_entries = load_desktop_entries(
        &application_dirs(),
        &crate::providers::desktop::current_desktops(),
    );
    let mut by_id: std::collections::HashMap<String, DesktopEntry> = desktop_entries
        .into_iter()
        .map(|entry| (entry.id.clone(), entry))
        .collect();
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for app in gio::AppInfo::all() {
        if !app.should_show() {
            continue;
        }
        let Some(id) = app.id().map(|value| value.to_string()) else {
            continue;
        };
        let normalized = id.trim_end_matches(".desktop").to_string();
        if !seen.insert(normalized.clone()) {
            continue;
        }
        let name = app.name().to_string();
        let comment = app
            .description()
            .map(|value| value.to_string())
            .unwrap_or_default();
        let (keywords, actions) = match by_id.remove(&normalized) {
            Some(entry) => (
                entry.keywords.join(" "),
                entry
                    .actions
                    .into_iter()
                    .map(|action| AppAction {
                        id: action.id,
                        label: action.name,
                        command: split_exec(&action.exec),
                    })
                    .collect(),
            ),
            None => (String::new(), Vec::new()),
        };
        entries.push(AppEntry {
            id: normalized,
            name,
            comment,
            keywords,
            actions,
        });
    }
    // Include visible desktop entries that GAppInfo did not list (for
    // example custom XDG directories).
    for (id, entry) in by_id {
        if entry.no_display || !seen.insert(id.clone()) {
            continue;
        }
        entries.push(AppEntry::from_desktop(entry));
    }
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    entries
}

/// Launcher provider for desktop apps. Live entries refresh through
/// `gio::AppInfoMonitor::changed`, not polling.
#[derive(Clone)]
pub struct AppProvider {
    entries: Rc<RefCell<Vec<AppEntry>>>,
}

impl AppProvider {
    /// Build from live GAppInfo and subscribe to AppInfoMonitor changes.
    pub fn live() -> Self {
        let entries = Rc::new(RefCell::new(live_apps()));
        let update = entries.clone();
        let monitor = gio::AppInfoMonitor::get();
        monitor.connect_changed(move |_| {
            *update.borrow_mut() = live_apps();
        });
        Self { entries }
    }

    /// Build from explicit entries (tests and fixture directories).
    pub fn from_entries(entries: Vec<AppEntry>) -> Self {
        Self {
            entries: Rc::new(RefCell::new(entries)),
        }
    }

    /// Build from fixture or custom desktop directories.
    pub fn from_dirs(dirs: &[PathBuf]) -> Self {
        let entries = load_desktop_entries(dirs, &crate::providers::desktop::current_desktops())
            .into_iter()
            .filter(|entry| !entry.no_display)
            .map(AppEntry::from_desktop)
            .collect();
        Self::from_entries(entries)
    }

    /// Build from the current desktop application directories.
    pub fn from_system_dirs() -> Self {
        let mut dirs = application_dirs();
        // Only local entries for fixture-like use without gio.
        dirs.truncate(1);
        Self::from_dirs(&dirs)
    }

    /// Number of known apps.
    pub fn len(&self) -> usize {
        self.entries.borrow().len()
    }

    /// True when no apps are known.
    pub fn is_empty(&self) -> bool {
        self.entries.borrow().is_empty()
    }

    /// Replace entries (used by tests and refresh helpers).
    pub fn set_entries(&self, entries: Vec<AppEntry>) {
        *self.entries.borrow_mut() = entries;
    }
}

impl ResultProvider for AppProvider {
    fn query(&self, text: &str, limit: usize) -> Vec<LauncherResult> {
        let query = text.trim();
        if limit == 0 {
            return Vec::new();
        }
        let entries = self.entries.borrow();
        let mut results = Vec::new();
        for entry in entries.iter() {
            let extra = format!("{} {}", entry.comment, entry.keywords);
            if let Some(score) = fuzzy_match(&entry.name, &extra, query) {
                results.push(LauncherResult {
                    group: ResultGroup::Apps,
                    id: entry.id.clone(),
                    title: entry.name.clone(),
                    subtitle: if entry.comment.is_empty() {
                        entry.id.clone()
                    } else {
                        entry.comment.clone()
                    },
                    icon: "star".into(),
                    origin_badge: "App".into(),
                    primary_action: LauncherAction {
                        id: "launch".into(),
                        label: "Open".into(),
                        arguments: vec![entry.id.clone()],
                    },
                    quick_actions: entry
                        .actions
                        .iter()
                        .map(|action| LauncherAction {
                            id: format!("action:{}", action.id),
                            label: action.label.clone(),
                            arguments: vec![entry.id.clone(), action.id.clone()],
                        })
                        .collect(),
                    score,
                });
            }
            for action in &entry.actions {
                let title = format!("{}: {}", entry.name, action.label);
                if let Some(score) = fuzzy_match(&title, &entry.comment, query) {
                    results.push(LauncherResult {
                        group: ResultGroup::Apps,
                        id: format!("{}::{}", entry.id, action.id),
                        title,
                        subtitle: format!("App action · {}", entry.name),
                        icon: "star".into(),
                        origin_badge: "App action".into(),
                        primary_action: LauncherAction {
                            id: "launch-action".into(),
                            label: "Open".into(),
                            arguments: vec![entry.id.clone(), action.id.clone()],
                        },
                        quick_actions: Vec::new(),
                        score: score.saturating_sub(30),
                    });
                }
            }
        }
        results.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        results.truncate(limit);
        results
    }
}

/// Launch an app through GAppInfo with an activation token so the desktop
/// gives focus to the app. Desktop actions use the action Exec line from the
/// desktop entry, which GAppInfo does not expose in this gio binding version.
pub fn launch_app(
    app_id: &str,
    action: Option<&str>,
    activation_token: &str,
) -> Result<(), String> {
    let key = app_id.trim_end_matches(".desktop");
    if let Some(action_id) = action {
        let entries = load_desktop_entries(
            &application_dirs(),
            &crate::providers::desktop::current_desktops(),
        );
        let entry = entries
            .into_iter()
            .find(|entry| entry.id == key)
            .ok_or_else(|| format!("cannot find desktop entry `{app_id}`"))?;
        let fallback = entry.command();
        let action = entry
            .actions
            .into_iter()
            .find(|item| item.id == action_id)
            .ok_or_else(|| format!("app `{app_id}` has no action `{action_id}`"))?;
        let (program, args) = split_exec(&action.exec)
            .or(fallback)
            .ok_or_else(|| format!("app `{app_id}` action `{action_id}` has no command"))?;
        let mut command = std::process::Command::new(program);
        command.args(args);
        command.env("XDG_ACTIVATION_TOKEN", activation_token);
        command.env("DESKTOP_STARTUP_ID", activation_token);
        command.stdin(std::process::Stdio::null());
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        return Ok(());
    }
    let app = gio::AppInfo::all()
        .into_iter()
        .find(|app| {
            app.id()
                .map(|value| value.trim_end_matches(".desktop") == key)
                .unwrap_or(false)
                || app.name().as_str() == app_id
        })
        .ok_or_else(|| format!("cannot find desktop application `{app_id}`"))?;
    let context = gio::AppLaunchContext::new();
    if !activation_token.is_empty() {
        context.setenv("XDG_ACTIVATION_TOKEN", activation_token);
        context.setenv("DESKTOP_STARTUP_ID", activation_token);
    }
    app.launch(&[], Some(&context))
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ittai-index-apps-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn desktop_entries_rank_actions_and_skip_hidden() {
        let dir = fixture_dir("fixture");
        fs::write(
            dir.join("firefox.desktop"),
            "[Desktop Entry]\nType=Application\nName=Firefox\nComment=Web browser\nExec=firefox %u\nKeywords=internet;browser;\nActions=new-private-window;\n\n[Desktop Action new-private-window]\nName=New Private Window\nExec=firefox --private-window\n",
        )
        .unwrap();
        fs::write(
            dir.join("hidden.desktop"),
            "[Desktop Entry]\nType=Application\nName=Hidden App\nExec=hidden\nNoDisplay=true\n",
        )
        .unwrap();
        fs::write(
            dir.join("calc.desktop"),
            "[Desktop Entry]\nType=Application\nName=Calculator\nComment=Do math\nExec=gnome-calculator\nKeywords=math;sum;\n",
        )
        .unwrap();
        let provider = AppProvider::from_dirs(std::slice::from_ref(&dir));
        assert!(provider.len() >= 2);
        let exact = provider.query("calculator", 10);
        assert_eq!(exact[0].group, ResultGroup::Apps);
        assert_eq!(exact[0].title, "Calculator");
        assert_eq!(exact[0].primary_action.id, "launch");
        let typo = provider.query("firfox", 10);
        assert!(
            typo.iter().any(|result| result.title == "Firefox"),
            "{typo:?}"
        );
        let private = provider.query("private window", 10);
        assert!(
            private
                .iter()
                .any(|result| result.title.contains("New Private Window")),
            "{private:?}"
        );
        assert!(provider.query("hidden", 10).is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
