//! Smart File Organizer logic: TOML rules, dry-run plan building and
//! headless apply/undo. Rules match by extension, MIME type, name pattern,
//! size and age. No background watcher: a plan is built only on request.

use std::path::{Component, Path, PathBuf};

use ittai_core::tool::{
    LaunchTarget, QuickAction, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec,
};
use ittai_fileops::{Journal, Operation, Plan, apply::ApplyOptions, apply_plan};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// One organizer rule. Empty or zero fields are not checked. All checked
/// fields must match. Rules are tried in order; the first match wins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// Rule name for previews.
    #[serde(default)]
    pub name: String,
    /// Lower-case extensions without the dot.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// MIME type prefixes such as `image/` or exact types such as
    /// `application/pdf`.
    #[serde(default)]
    pub mime_prefixes: Vec<String>,
    /// Glob for the file name (`*` and `?`); empty matches any name.
    #[serde(default)]
    pub name_pattern: String,
    /// Minimum size in bytes; 0 means no minimum.
    #[serde(default)]
    pub min_size: u64,
    /// Maximum size in bytes; 0 means no maximum.
    #[serde(default)]
    pub max_size: u64,
    /// Minimum age in days; 0 means any age.
    #[serde(default)]
    pub older_than_days: u64,
    /// Maximum age in days; 0 means any age.
    #[serde(default)]
    pub newer_than_days: u64,
    /// Destination folder name relative to the organized folder.
    pub destination: String,
}

/// Rule file model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OrganizerRules {
    /// Rules in match order.
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl OrganizerRules {
    /// Parse a TOML rule file.
    pub fn parse(text: &str) -> Result<Self, String> {
        let parsed: OrganizerRules =
            toml::from_str(text).map_err(|error| format!("rules TOML error: {error}"))?;
        for (index, rule) in parsed.rules.iter().enumerate() {
            validate_destination(&rule.destination)
                .map_err(|error| format!("rule {}: {error}", index + 1))?;
            if rule.min_size > 0 && rule.max_size > 0 && rule.min_size > rule.max_size {
                return Err(format!(
                    "rule {}: min_size is larger than max_size",
                    index + 1
                ));
            }
        }
        Ok(parsed)
    }

    /// Serialize back to TOML for the editor.
    pub fn to_toml(&self) -> Result<String, String> {
        toml::to_string_pretty(self).map_err(|error| format!("cannot write rules: {error}"))
    }
}

/// Default rule set used for Downloads and offered on first run.
pub fn default_rules() -> OrganizerRules {
    let rule = |name: &str, extensions: &[&str], mime: &[&str], destination: &str| Rule {
        name: name.to_string(),
        extensions: extensions.iter().map(|ext| ext.to_string()).collect(),
        mime_prefixes: mime.iter().map(|value| value.to_string()).collect(),
        name_pattern: String::new(),
        min_size: 0,
        max_size: 0,
        older_than_days: 0,
        newer_than_days: 0,
        destination: destination.to_string(),
    };
    OrganizerRules {
        rules: vec![
            rule(
                "Images",
                &[
                    "jpg", "jpeg", "png", "gif", "webp", "bmp", "tiff", "tif", "svg", "heic",
                ],
                &["image/"],
                "Images",
            ),
            rule(
                "Spreadsheets",
                &["xls", "xlsx", "ods", "csv", "tsv"],
                &["text/csv"],
                "Spreadsheets",
            ),
            rule(
                "Presentations",
                &["ppt", "pptx", "odp"],
                &[],
                "Presentations",
            ),
            rule(
                "Documents",
                &["pdf", "doc", "docx", "odt", "rtf", "txt", "md", "epub"],
                &[
                    "application/pdf",
                    "application/msword",
                    "application/vnd.openxmlformats",
                ],
                "Documents",
            ),
            rule(
                "Video",
                &["mp4", "mkv", "avi", "mov", "webm", "m4v"],
                &["video/"],
                "Video",
            ),
            rule(
                "Audio",
                &["mp3", "wav", "flac", "ogg", "m4a", "aac", "opus"],
                &["audio/"],
                "Audio",
            ),
            rule(
                "Archives",
                &["zip", "tar", "gz", "tgz", "7z", "rar", "bz2", "xz"],
                &["application/zip", "application/x-tar", "application/gzip"],
                "Archives",
            ),
            rule(
                "Installers",
                &["deb", "rpm", "appimage", "flatpakref", "exe", "msi"],
                &[],
                "Installers",
            ),
            rule(
                "Code",
                &[
                    "rs", "py", "js", "ts", "json", "toml", "yaml", "yml", "html", "css", "sh",
                    "c", "cpp", "h", "java", "go",
                ],
                &["application/json"],
                "Code",
            ),
            rule(
                "Fonts",
                &["ttf", "otf", "woff", "woff2"],
                &["font/"],
                "Fonts",
            ),
            rule("Other", &[], &[], "Other"),
        ],
    }
}

/// Default rules as TOML.
pub fn default_rules_toml() -> String {
    default_rules()
        .to_toml()
        .unwrap_or_else(|_| "rules = []\n".to_string())
}

/// Default rules file path:
/// `$XDG_CONFIG_HOME/ittai/organizer/rules.toml` or fallback under home.
pub fn rules_path() -> PathBuf {
    match ittai_storage::Paths::from_env() {
        Ok(paths) => paths.config_dir.join("organizer").join("rules.toml"),
        Err(_) => std::env::temp_dir().join("ittai-organizer-rules.toml"),
    }
}

/// Write the default rules file when it does not exist yet.
pub fn ensure_rules_file() -> Result<PathBuf, String> {
    let path = rules_path();
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        std::fs::write(&path, default_rules_toml())
            .map_err(|error| format!("cannot write default rules: {error}"))?;
    }
    Ok(path)
}

/// Basic MIME type lookup from file extension. No extra crate; covers the
/// common everyday types and falls back to `application/octet-stream`.
pub fn mime_for_extension(extension: &str) -> &'static str {
    match extension.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "heic" => "image/heic",
        "pdf" => "application/pdf",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "odp" => "application/vnd.oasis.opendocument.presentation",
        "txt" | "md" | "csv" | "tsv" | "log" => "text/plain",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "json" => "application/json",
        "xml" => "application/xml",
        "zip" => "application/zip",
        "gz" | "tgz" => "application/gzip",
        "tar" => "application/x-tar",
        "7z" => "application/x-7z-compressed",
        "rar" => "application/vnd.rar",
        "bz2" => "application/x-bzip2",
        "xz" => "application/x-xz",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "opus" => "audio/opus",
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "rs" | "py" | "js" | "ts" | "sh" | "c" | "cpp" | "h" | "java" | "go" | "toml" | "yaml"
        | "yml" => "text/plain",
        _ => "application/octet-stream",
    }
}

/// File facts used for rule matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFacts {
    /// File name including extension.
    pub name: String,
    /// Lower-case extension without the dot.
    pub extension: String,
    /// MIME type from extension.
    pub mime: String,
    /// Size in bytes.
    pub size: u64,
    /// Age in whole days at evaluation time.
    pub age_days: u64,
}

fn glob_matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let mut p = 0usize;
    let mut n = 0usize;
    let mut star: Option<usize> = None;
    let mut mark = 0usize;
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            mark = n;
            p += 1;
        } else if let Some(star_pos) = star {
            p = star_pos + 1;
            mark += 1;
            n = mark;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

/// Check one rule against file facts.
pub fn rule_matches(rule: &Rule, file: &FileFacts) -> bool {
    // Type criteria: extension OR MIME match counts. Remaining criteria AND.
    if !rule.extensions.is_empty() || !rule.mime_prefixes.is_empty() {
        let extension_match = rule.extensions.iter().any(|ext| {
            ext.trim_start_matches('.')
                .eq_ignore_ascii_case(&file.extension)
        });
        let mime_match = rule.mime_prefixes.iter().any(|prefix| {
            let prefix = prefix.to_lowercase();
            if prefix.ends_with('/') {
                file.mime.to_lowercase().starts_with(&prefix)
            } else {
                file.mime.to_lowercase() == prefix
            }
        });
        if !extension_match && !mime_match {
            return false;
        }
    }
    if !rule.name_pattern.is_empty() && !glob_matches(&rule.name_pattern, &file.name) {
        return false;
    }
    if rule.min_size > 0 && file.size < rule.min_size {
        return false;
    }
    if rule.max_size > 0 && file.size > rule.max_size {
        return false;
    }
    if rule.older_than_days > 0 && file.age_days < rule.older_than_days {
        return false;
    }
    if rule.newer_than_days > 0 && file.age_days > rule.newer_than_days {
        return false;
    }
    true
}

/// First matching rule for a file.
pub fn matching_rule<'a>(rules: &'a OrganizerRules, file: &FileFacts) -> Option<&'a Rule> {
    rules.rules.iter().find(|rule| rule_matches(rule, file))
}

fn validate_destination(destination: &str) -> Result<(), String> {
    let trimmed = destination.trim();
    if trimmed.is_empty() {
        return Err("destination folder is empty".into());
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return Err(format!(
            "destination `{destination}` must be relative to the folder"
        ));
    }
    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            _ => {
                return Err(format!(
                    "destination `{destination}` must not contain `..` or `.` components"
                ));
            }
        }
    }
    Ok(())
}

/// Build an organize plan for the top-level files of a folder. No changes are
/// made on disk. Hidden files and subfolders are left alone.
pub fn plan_organize(folder: &Path, rules: &OrganizerRules, now_unix: i64) -> Result<Plan, String> {
    let entries = std::fs::read_dir(folder)
        .map_err(|error| format!("cannot read folder {}: {error}", folder.display()))?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("cannot read folder entry: {error}"))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() || meta.file_type().is_symlink() {
            continue;
        }
        files.push((path, name, meta));
    }
    files.sort_by(|a, b| a.1.cmp(&b.1));
    let mut operations = Vec::new();
    let mut created_dirs: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for (path, name, meta) in files {
        let extension = path
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let modified = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(now_unix);
        let age_days = ((now_unix - modified).max(0) / 86_400) as u64;
        let facts = FileFacts {
            mime: mime_for_extension(&extension).to_string(),
            name: name.clone(),
            extension,
            size: meta.len(),
            age_days,
        };
        let Some(rule) = matching_rule(rules, &facts) else {
            continue;
        };
        validate_destination(&rule.destination)
            .map_err(|error| format!("rule `{}`: {error}", rule.name))?;
        let destination_dir = folder.join(rule.destination.trim());
        if !destination_dir.is_dir() && created_dirs.insert(destination_dir.clone()) {
            operations.push(Operation::CreateDir {
                path: destination_dir.clone(),
            });
        }
        let destination = destination_dir.join(&name);
        if destination != path {
            operations.push(Operation::Move {
                from: path,
                to: destination,
            });
        }
    }
    Ok(Plan { operations })
}

/// Tool spec. Optional launcher quick action opens the preview for the
/// Downloads folder; it never applies silently.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "smart-organizer".into(),
        name: "Smart File Organizer".into(),
        short_description: "Sort a folder into subfolders with TOML rules".into(),
        long_description: "Organize the files of a folder into subfolders using TOML rules that match extension, MIME type, name pattern, size and age. Rules are editable in the window. Dry run is the first step and nothing runs in the background. Apply and Undo go through ittai-fileops.".into(),
        category: ToolCategory::Files,
        keywords: vec![
            "organize".into(),
            "organizer".into(),
            "sort".into(),
            "downloads".into(),
            "rules".into(),
        ],
        icon: "organize".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-files".into(),
            args: vec!["run".into(), "smart-organizer".into()],
        },
        file_types: vec![],
        quick_actions: vec![QuickAction {
            id: "organize-downloads".into(),
            label: "Organize Downloads now".into(),
            arguments: vec!["--open-downloads".into()],
        }],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Headless JSON mode. Flags: `--folder=`, `--rules=<path>`, `--apply`,
/// `--undo=<plan id>`, `--journal=<path>`, `--now=<unix seconds>`.
pub fn run_headless(flags: &[String]) -> Result<JsonValue, String> {
    let journal_path = crate::journal_path(flags)?;
    if let Some(plan_id) = crate::flag_value(flags, "undo") {
        let plan_id: i64 = plan_id
            .parse()
            .map_err(|_| "--undo must be a plan id".to_string())?;
        let journal = Journal::open(&journal_path)?;
        let report = journal.undo(plan_id, &mut |_| {}, None)?;
        return Ok(json!({ "tool": "smart-organizer", "undo": report }));
    }
    let folder =
        PathBuf::from(crate::flag_value(flags, "folder").ok_or("--folder=<path> is required")?);
    let rules_text = match crate::flag_value(flags, "rules") {
        Some(path) => std::fs::read_to_string(&path)
            .map_err(|error| format!("cannot read rules {path}: {error}"))?,
        None => default_rules_toml(),
    };
    let rules = OrganizerRules::parse(&rules_text)?;
    let now = crate::flag_value(flags, "now")
        .map(|value| {
            value
                .parse()
                .map_err(|_| "--now must be a number".to_string())
        })
        .transpose()?
        .unwrap_or_else(crate::now_unix);
    let plan = plan_organize(&folder, &rules, now)?;
    let issues = plan.validate();
    let blocking: Vec<String> = issues
        .iter()
        .filter(|issue| issue.blocking)
        .map(|issue| issue.message.clone())
        .collect();
    let mut value = json!({
        "tool": "smart-organizer",
        "folder": folder,
        "operations": plan.operations.iter().map(|operation| json!({
            "kind": operation.label(),
            "from": operation.source(),
            "to": operation.destination(),
        })).collect::<Vec<_>>(),
        "blocking": blocking,
        "issues": issues,
    });
    if crate::has_flag(flags, "apply") {
        if !blocking.is_empty() {
            return Err(blocking.join("; "));
        }
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut progress = |_| {};
        let report = apply_plan(
            &plan,
            &mut ApplyOptions {
                journal_path: &journal_path,
                title: "Organize folder",
                confirmed: true,
                cancel: &cancel,
                progress: &mut progress,
            },
        )?;
        value["apply"] = serde_json::to_value(report).unwrap_or(JsonValue::Null);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = crate::test_temp_dir("organizer", name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn facts(name: &str, size: u64, age_days: u64) -> FileFacts {
        let extension = Path::new(name)
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        FileFacts {
            mime: mime_for_extension(&extension).to_string(),
            name: name.to_string(),
            extension,
            size,
            age_days,
        }
    }

    #[test]
    fn spec_is_valid_with_quick_action() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "smart-organizer");
        assert_eq!(spec.icon, "organize");
        assert_eq!(spec.quick_actions.len(), 1);
        assert_eq!(spec.quick_actions[0].id, "organize-downloads");
        assert_eq!(spec.quick_actions[0].arguments, vec!["--open-downloads"]);
    }

    #[test]
    fn default_rules_parse_and_match_common_files() {
        let rules = OrganizerRules::parse(&default_rules_toml()).unwrap();
        assert!(rules.rules.len() >= 8);
        assert_eq!(
            matching_rule(&rules, &facts("holiday.JPG", 100, 2))
                .unwrap()
                .destination,
            "Images"
        );
        assert_eq!(
            matching_rule(&rules, &facts("report.pdf", 100, 2))
                .unwrap()
                .destination,
            "Documents"
        );
        assert_eq!(
            matching_rule(&rules, &facts("song.mp3", 100, 2))
                .unwrap()
                .destination,
            "Audio"
        );
        assert_eq!(
            matching_rule(&rules, &facts("data.bin", 100, 2))
                .unwrap()
                .destination,
            "Other"
        );
        assert_eq!(
            matching_rule(&rules, &facts("main.rs", 100, 2))
                .unwrap()
                .destination,
            "Code"
        );
        let broken = OrganizerRules::parse("rules = [");
        assert!(broken.is_err());
        let escape = OrganizerRules::parse("[[rules]]\ndestination = \"../out\"\n");
        assert!(escape.is_err());
    }

    #[test]
    fn every_criterion_is_checked() {
        let base = Rule {
            name: "special".into(),
            destination: "Special".into(),
            ..Rule {
                name: String::new(),
                extensions: vec![],
                mime_prefixes: vec![],
                name_pattern: String::new(),
                min_size: 0,
                max_size: 0,
                older_than_days: 0,
                newer_than_days: 0,
                destination: String::new(),
            }
        };
        let by_mime = Rule {
            mime_prefixes: vec!["image/".into()],
            extensions: vec![],
            ..base.clone()
        };
        assert!(!rule_matches(&by_mime, &facts("x.unknown", 1, 0)));
        assert!(rule_matches(&by_mime, &facts("x.png", 1, 0)));
        assert!(!rule_matches(&by_mime, &facts("x.txt", 1, 0)));
        let by_pattern = Rule {
            name_pattern: "invoice-*.pdf".into(),
            ..base.clone()
        };
        assert!(rule_matches(&by_pattern, &facts("Invoice-2024.pdf", 10, 0)));
        assert!(!rule_matches(
            &by_pattern,
            &facts("invoice-2024.txt", 10, 0)
        ));
        let by_size = Rule {
            min_size: 100,
            max_size: 200,
            ..base.clone()
        };
        assert!(!rule_matches(&by_size, &facts("a.bin", 99, 0)));
        assert!(rule_matches(&by_size, &facts("a.bin", 150, 0)));
        assert!(!rule_matches(&by_size, &facts("a.bin", 201, 0)));
        let by_age = Rule {
            older_than_days: 30,
            newer_than_days: 60,
            ..base.clone()
        };
        assert!(!rule_matches(&by_age, &facts("a.bin", 10, 10)));
        assert!(rule_matches(&by_age, &facts("a.bin", 10, 40)));
        assert!(!rule_matches(&by_age, &facts("a.bin", 10, 90)));
        let by_ext = Rule {
            extensions: vec!["GZ".into()],
            ..base
        };
        assert!(rule_matches(&by_ext, &facts("a.gz", 1, 0)));
    }

    #[test]
    fn plan_creates_destinations_and_skips_hidden_and_folders() {
        let dir = temp_dir("plan");
        std::fs::write(dir.join("photo.jpg"), "img").unwrap();
        std::fs::write(dir.join("doc.pdf"), "pdf").unwrap();
        std::fs::write(dir.join(".hidden.txt"), "hidden").unwrap();
        std::fs::write(dir.join("thing.unknownext"), "other").unwrap();
        std::fs::create_dir_all(dir.join("Images")).unwrap();
        let rules = OrganizerRules::parse(&default_rules_toml()).unwrap();
        let plan = plan_organize(&dir, &rules, 1_800_000_000).unwrap();
        let issues = plan.validate();
        assert!(!issues.iter().any(|issue| issue.blocking), "{issues:?}");
        // Images folder already exists, so only Documents and Other are created.
        let created: Vec<_> = plan
            .operations
            .iter()
            .filter_map(|operation| match operation {
                Operation::CreateDir { path } => {
                    Some(path.file_name().unwrap().to_string_lossy().into_owned())
                }
                _ => None,
            })
            .collect();
        assert!(created.contains(&"Documents".to_string()));
        assert!(created.contains(&"Other".to_string()));
        assert!(!created.contains(&"Images".to_string()));
        let moves: Vec<_> = plan
            .operations
            .iter()
            .filter_map(|operation| match operation {
                Operation::Move { from, to } => Some((
                    from.file_name().unwrap().to_string_lossy().into_owned(),
                    to.clone(),
                )),
                _ => None,
            })
            .collect();
        assert_eq!(moves.len(), 3);
        assert!(
            moves
                .iter()
                .any(|(name, to)| name == "photo.jpg" && to.ends_with("Images/photo.jpg"))
        );
        assert!(
            moves
                .iter()
                .any(|(name, to)| name == "doc.pdf" && to.ends_with("Documents/doc.pdf"))
        );
        assert!(!moves.iter().any(|(name, _)| name == ".hidden.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn headless_plan_and_rules_errors() {
        let dir = temp_dir("headless");
        std::fs::write(dir.join("photo.png"), "img").unwrap();
        let flags = vec![
            format!("--folder={}", dir.display()),
            format!("--journal={}", dir.join("journal.db").display()),
        ];
        let value = run_headless(&flags).unwrap();
        assert_eq!(value["tool"], "smart-organizer");
        assert_eq!(value["operations"].as_array().unwrap().len(), 2);
        assert!(run_headless(&["--folder=/nonexistent/xyz".into()]).is_err());
        let bad_rules = dir.join("bad.toml");
        std::fs::write(&bad_rules, "rules = [").unwrap();
        let flags = vec![
            format!("--folder={}", dir.display()),
            format!("--rules={}", bad_rules.display()),
        ];
        assert!(run_headless(&flags).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
