//! Minimal XDG desktop entry parser shared by the app and settings providers.

use std::fs;
use std::path::{Path, PathBuf};

/// One desktop action such as "New private window".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopAction {
    /// Action id from the `Actions=` list.
    pub id: String,
    /// Localized action name.
    pub name: String,
    /// Exec line from the action section, empty when absent.
    pub exec: String,
}

/// Parsed application entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    /// Desktop file id (file name without `.desktop`).
    pub id: String,
    /// File path.
    pub path: PathBuf,
    /// Display name.
    pub name: String,
    /// Comment or description.
    pub comment: String,
    /// Icon name.
    pub icon: String,
    /// Exec line.
    pub exec: String,
    /// Keywords joined by semicolons.
    pub keywords: Vec<String>,
    /// Categories.
    pub categories: Vec<String>,
    /// NoDisplay flag.
    pub no_display: bool,
    /// OnlyShowIn list.
    pub only_show_in: Vec<String>,
    /// Desktop actions.
    pub actions: Vec<DesktopAction>,
    /// Type value (Application, Link, Directory).
    pub entry_type: String,
}

impl DesktopEntry {
    /// Whether `OnlyShowIn` accepts the current desktop list.
    pub fn shown_on(&self, desktops: &[String]) -> bool {
        if self.only_show_in.is_empty() {
            return true;
        }
        self.only_show_in.iter().any(|allowed| {
            desktops
                .iter()
                .any(|desktop| desktop.eq_ignore_ascii_case(allowed))
        })
    }

    /// Command and arguments after removing field codes.
    pub fn command(&self) -> Option<(String, Vec<String>)> {
        split_exec(&self.exec)
    }
}

fn unquote(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                if let Some(next) = chars.next() {
                    match next {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        's' => out.push(' '),
                        other => out.push(other),
                    }
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Split an Exec line into program and arguments. Field codes are removed.
pub fn split_exec(exec: &str) -> Option<(String, Vec<String>)> {
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = exec.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(ch) = chars.next() {
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            } else if ch == '\\' {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            ' ' | '\t' => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                    if tokens.len() >= 64 {
                        return None;
                    }
                }
            }
            '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens.retain(|token| {
        !matches!(
            token.as_str(),
            "%f" | "%F"
                | "%u"
                | "%U"
                | "%d"
                | "%D"
                | "%n"
                | "%N"
                | "%i"
                | "%c"
                | "%k"
                | "%v"
                | "%m"
        )
    });
    let program = tokens.first()?.clone();
    Some((program, tokens[1..].to_vec()))
}

/// Parse one desktop file.
pub fn parse_desktop_file(path: &Path, id: &str) -> Option<DesktopEntry> {
    let text = fs::read_to_string(path).ok()?;
    let mut entry = DesktopEntry {
        id: id.to_string(),
        path: path.to_path_buf(),
        name: String::new(),
        comment: String::new(),
        icon: String::new(),
        exec: String::new(),
        keywords: Vec::new(),
        categories: Vec::new(),
        no_display: false,
        only_show_in: Vec::new(),
        actions: Vec::new(),
        entry_type: String::new(),
    };
    let mut section = String::new();
    let mut action_ids: Vec<String> = Vec::new();
    let mut action_names: Vec<(String, String)> = Vec::new();
    let mut action_execs: Vec<(String, String)> = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = unquote(value.trim());
        if section == "Desktop Entry" {
            // Skip localized variants such as Name[de].
            if key.contains('[') {
                continue;
            }
            match key {
                "Name" => entry.name = value,
                "Comment" => entry.comment = value,
                "Icon" => entry.icon = value,
                "Exec" => entry.exec = value,
                "Keywords" => {
                    entry.keywords = value
                        .split(';')
                        .map(str::trim)
                        .filter(|part| !part.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                "Categories" => {
                    entry.categories = value
                        .split(';')
                        .map(str::trim)
                        .filter(|part| !part.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                "NoDisplay" => entry.no_display = value == "true",
                "Hidden" => {
                    if value == "true" {
                        return None;
                    }
                }
                "OnlyShowIn" => {
                    entry.only_show_in = value
                        .split(';')
                        .map(str::trim)
                        .filter(|part| !part.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                "Actions" => {
                    action_ids = value
                        .split(';')
                        .map(str::trim)
                        .filter(|part| !part.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                "Type" => entry.entry_type = value,
                _ => {}
            }
        } else if let Some(action_id) = section.strip_prefix("Desktop Action ") {
            if key == "Name" {
                action_names.push((action_id.to_string(), value));
            } else if key == "Exec" {
                action_execs.push((action_id.to_string(), value));
            }
        }
    }
    if entry.name.is_empty() || entry.entry_type != "Application" {
        return None;
    }
    for action_id in action_ids {
        let name = action_names
            .iter()
            .find(|(id, _)| id == &action_id)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| action_id.clone());
        let exec = action_execs
            .iter()
            .find(|(id, _)| id == &action_id)
            .map(|(_, exec)| exec.clone())
            .unwrap_or_default();
        entry.actions.push(DesktopAction {
            id: action_id,
            name,
            exec,
        });
    }
    Some(entry)
}

/// Parse all `.desktop` files in one directory, sorted by id. Earlier entries
/// win when the same id appears twice.
pub fn parse_desktop_dir(dir: &Path) -> Vec<DesktopEntry> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = read
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "desktop"))
        .collect();
    paths.sort();
    let mut entries = Vec::new();
    for path in paths {
        let Some(id) = path.file_name().map(|name| {
            name.to_string_lossy()
                .trim_end_matches(".desktop")
                .to_string()
        }) else {
            continue;
        };
        if let Some(entry) = parse_desktop_file(&path, &id) {
            entries.push(entry);
        }
    }
    entries
}

/// XDG application directories, including Flatpak exports and Snap entries.
pub fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(data_home) = std::env::var("XDG_DATA_HOME")
        && Path::new(&data_home).is_absolute()
    {
        dirs.push(PathBuf::from(data_home).join("applications"));
    } else if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(&home).join(".local/share/applications"));
        dirs.push(PathBuf::from(&home).join(".local/share/flatpak/exports/share/applications"));
    }
    let data_dirs =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    for dir in data_dirs.split(':').filter(|part| !part.is_empty()) {
        dirs.push(PathBuf::from(dir).join("applications"));
    }
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    dirs.push(PathBuf::from("/var/lib/snapd/desktop/applications"));
    dirs
}

/// Current desktop names from `XDG_CURRENT_DESKTOP`.
pub fn current_desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

/// Load entries from several directories with earlier directories winning.
pub fn load_desktop_entries(dirs: &[PathBuf], desktops: &[String]) -> Vec<DesktopEntry> {
    let mut seen = std::collections::HashSet::new();
    let mut entries = Vec::new();
    for dir in dirs {
        for entry in parse_desktop_dir(dir) {
            if seen.insert(entry.id.clone()) && entry.shown_on(desktops) {
                entries.push(entry);
            }
        }
    }
    entries
}
