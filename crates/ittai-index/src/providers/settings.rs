//! Desktop settings panel provider built from real desktop entries.

use std::path::PathBuf;

use ittai_core::provider::{LauncherAction, LauncherResult, ResultGroup, ResultProvider};

use crate::providers::desktop::{
    DesktopEntry, application_dirs, current_desktops, load_desktop_entries,
};
use crate::ranking::fuzzy_match;

/// One settings panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsEntry {
    /// Stable id, prefixed with the desktop family when built in.
    pub id: String,
    /// Panel name.
    pub name: String,
    /// Description.
    pub comment: String,
    /// Search keywords.
    pub keywords: String,
    /// Feature tag shown in the subtitle (`GNOME`, `KDE`, `XFCE`, `Cinnamon`,
    /// `MATE`, `ittai`).
    pub family: String,
    /// Command and arguments that open the panel.
    pub command: Vec<String>,
}

fn family_for(entry: &DesktopEntry) -> &'static str {
    let categories = entry.categories.join(";").to_ascii_lowercase();
    let id = entry.id.to_ascii_lowercase();
    if categories.contains("x-gnome") || id.starts_with("gnome-") || id == "org.gnome.settings" {
        "GNOME"
    } else if categories.contains("x-kde") || id.starts_with("kcm_") {
        "KDE"
    } else if id.starts_with("xfce") || categories.contains("x-xfce") {
        "XFCE"
    } else if id.starts_with("cinnamon-settings") {
        "Cinnamon"
    } else if id.starts_with("mate-") || categories.contains("x-mate") {
        "MATE"
    } else {
        "Settings"
    }
}

/// Whether a desktop entry describes a settings panel for the given desktop.
pub fn is_settings_entry(entry: &DesktopEntry, desktops: &[String]) -> bool {
    if !entry.shown_on(desktops) {
        return false;
    }
    let categories = entry.categories.join(";").to_ascii_lowercase();
    let id = entry.id.to_ascii_lowercase();
    if categories.contains("x-gnome-settings-panel")
        || categories.contains("x-gnome-systemsettings")
        || categories.contains("x-kde-settings")
    {
        return true;
    }
    if id.starts_with("gnome-") && id.ends_with("-panel") {
        return true;
    }
    if id.starts_with("kcm_") || id.starts_with("systemsettings") {
        return true;
    }
    if id.starts_with("xfce4-settings") || (id.starts_with("xfce-") && id.contains("settings")) {
        return true;
    }
    if id.starts_with("cinnamon-settings") {
        return true;
    }
    if id.starts_with("mate-") && (id.ends_with("-properties") || id.contains("control-center")) {
        return true;
    }
    false
}

fn to_entry(entry: DesktopEntry) -> Option<SettingsEntry> {
    let (program, args) = entry.command()?;
    let family = family_for(&entry);
    let mut command = vec![program];
    command.extend(args);
    Some(SettingsEntry {
        id: entry.id,
        name: entry.name,
        comment: entry.comment,
        keywords: entry.keywords.join(" "),
        family: family.to_string(),
        command,
    })
}

/// Build settings entries from desktop directories using the given desktop
/// names (for example `["GNOME"]`).
pub fn entries_from_dirs(dirs: &[PathBuf], desktops: &[String]) -> Vec<SettingsEntry> {
    load_desktop_entries(dirs, desktops)
        .into_iter()
        .filter(|entry| is_settings_entry(entry, desktops))
        .filter_map(to_entry)
        .collect()
}

/// Built-in ittai settings pages and shortcut window.
pub fn ittai_entries() -> Vec<SettingsEntry> {
    let exe = std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "ittai".into());
    vec![
        SettingsEntry {
            id: "ittai-settings".into(),
            name: "ittai Settings".into(),
            comment: "Theme, motion, search and shortcuts in the ittai dashboard".into(),
            keywords: "ittai preferences theme search shortcuts".into(),
            family: "ittai".into(),
            command: vec![exe.clone(), "dashboard".into(), "settings".into()],
        },
        SettingsEntry {
            id: "ittai-search".into(),
            name: "ittai Search settings".into(),
            comment: "Search sources, indexed folders, content search and index limits".into(),
            keywords: "ittai index files search folders content".into(),
            family: "ittai".into(),
            command: vec![exe.clone(), "dashboard".into(), "settings".into()],
        },
        SettingsEntry {
            id: "ittai-shortcuts".into(),
            name: "ittai Shortcuts".into(),
            comment: "Set, test and remove the launcher and dashboard shortcuts".into(),
            keywords: "ittai shortcut key binding hotkey".into(),
            family: "ittai".into(),
            command: vec![exe, "shortcut-window".into()],
        },
    ]
}

/// Launcher settings provider. Panel list comes from the desktop's own
/// `.desktop` entries, plus ittai's settings pages.
#[derive(Clone)]
pub struct SettingsProvider {
    entries: Vec<SettingsEntry>,
}

impl SettingsProvider {
    /// Live provider: current XDG dirs, GNOME/KDE/XFCE/Cinnamon/MATE panels
    /// that exist, plus ittai entries.
    pub fn live() -> Self {
        let desktops = current_desktops();
        let mut entries = entries_from_dirs(&application_dirs(), &desktops);
        entries.extend(ittai_entries());
        Self { entries }
    }

    /// Provider from fixture directories and explicit desktop names.
    pub fn from_dirs(dirs: &[PathBuf], desktops: &[String]) -> Self {
        let mut entries = entries_from_dirs(dirs, desktops);
        entries.extend(ittai_entries());
        Self { entries }
    }

    /// Known settings panels.
    pub fn entries(&self) -> &[SettingsEntry] {
        &self.entries
    }
}

impl ResultProvider for SettingsProvider {
    fn query(&self, text: &str, limit: usize) -> Vec<LauncherResult> {
        let query = text.trim();
        if limit == 0 {
            return Vec::new();
        }
        let mut results = Vec::new();
        for entry in &self.entries {
            let extra = format!("{} {} {}", entry.comment, entry.keywords, entry.family);
            let Some(score) = fuzzy_match(&entry.name, &extra, query) else {
                continue;
            };
            results.push(LauncherResult {
                group: ResultGroup::Settings,
                id: entry.id.clone(),
                title: entry.name.clone(),
                subtitle: if entry.comment.is_empty() {
                    format!("{} settings panel", entry.family)
                } else {
                    format!("{} · {}", entry.family, entry.comment)
                },
                icon: "settings".into(),
                origin_badge: "Settings".into(),
                primary_action: LauncherAction {
                    id: "settings".into(),
                    label: "Open".into(),
                    arguments: entry.command.clone(),
                },
                quick_actions: Vec::new(),
                score,
            });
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

/// Spawn a settings panel command.
pub fn launch_settings(command: &[String]) -> Result<(), String> {
    launch_command(command)
}

fn launch_command(command: &[String]) -> Result<(), String> {
    let Some((program, args)) = command.split_first() else {
        return Err("settings command is empty".into());
    };
    let mut child = std::process::Command::new(program);
    child.args(args);
    child.stdin(std::process::Stdio::null());
    child
        .spawn()
        .map(|mut child| {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        })
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ittai-index-settings-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn settings_panels_come_from_desktop_entries_for_active_desktops() {
        let dir = fixture_dir("fixture");
        fs::write(
            dir.join("gnome-display-panel.desktop"),
            "[Desktop Entry]\nType=Application\nName=Displays\nComment=Choose display settings\nExec=gnome-control-center display\nCategories=X-GNOME-Settings-Panel;HardwareSettings;\nOnlyShowIn=GNOME;\n",
        )
        .unwrap();
        fs::write(
            dir.join("kcm_mouse.desktop"),
            "[Desktop Entry]\nType=Application\nName=Mouse KCM\nExec=systemsettings kcm_mouse\nCategories=X-KDE-settings;\nOnlyShowIn=KDE;\n",
        )
        .unwrap();
        fs::write(
            dir.join("xfce4-settings-manager.desktop"),
            "[Desktop Entry]\nType=Application\nName=XFCE Settings\nExec=xfce4-settings-manager\nOnlyShowIn=XFCE;\n",
        )
        .unwrap();
        fs::write(
            dir.join("other.desktop"),
            "[Desktop Entry]\nType=Application\nName=Text Editor\nExec=gedit\nCategories=Utility;TextEditor;\n",
        )
        .unwrap();
        let gnome = SettingsProvider::from_dirs(std::slice::from_ref(&dir), &["GNOME".into()]);
        let names: Vec<&str> = gnome
            .entries()
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert!(names.contains(&"Displays"), "{names:?}");
        assert!(!names.contains(&"Mouse KCM"), "{names:?}");
        assert!(!names.contains(&"XFCE Settings"), "{names:?}");
        assert!(!names.contains(&"Text Editor"), "{names:?}");
        assert!(names.contains(&"ittai Search settings"), "{names:?}");
        let hits = gnome.query("display", 10);
        assert_eq!(hits[0].group, ResultGroup::Settings);
        assert_eq!(hits[0].title, "Displays");
        assert_eq!(
            hits[0].primary_action.arguments,
            vec!["gnome-control-center", "display"]
        );
        let search = gnome.query("ittai search", 10);
        assert!(
            search
                .iter()
                .any(|hit| hit.title == "ittai Search settings")
        );
        let kde = SettingsProvider::from_dirs(std::slice::from_ref(&dir), &["KDE".into()]);
        assert!(kde.entries().iter().any(|entry| entry.name == "Mouse KCM"));
        let xfce = SettingsProvider::from_dirs(std::slice::from_ref(&dir), &["XFCE".into()]);
        assert!(
            xfce.entries()
                .iter()
                .any(|entry| entry.name == "XFCE Settings")
        );
        let _ = fs::remove_dir_all(dir);
    }
}
