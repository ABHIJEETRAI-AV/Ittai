//! Bulk File Renamer logic: replace text or regex, prefix/suffix, sequential
//! numbering with padding and start value, case conversion, extension handling
//! and optional dates from modified time or EXIF.

use std::path::{Path, PathBuf};

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use ittai_fileops::{Journal, Operation, Plan, apply::ApplyOptions, apply_plan};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

use crate::media;

/// Case conversion modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CaseMode {
    /// Keep the original case.
    #[default]
    None,
    /// All lower case.
    Lower,
    /// All upper case.
    Upper,
    /// Capitalize each word.
    Title,
    /// Capitalize the first letter only.
    Sentence,
}

/// Where the date prefix comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DateSource {
    /// File modified time.
    Modified,
    /// EXIF capture date when available, otherwise modified time.
    Exif,
}

/// All renamer options.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameOptions {
    /// Find text or regex.
    pub find: String,
    /// Replacement text. Regex captures like `$1` work with regex mode.
    pub replace: String,
    /// Treat `find` as a regular expression.
    pub use_regex: bool,
    /// Prefix added after replacement and case conversion.
    pub prefix: String,
    /// Suffix added after replacement and case conversion.
    pub suffix: String,
    /// Add a sequential number.
    pub numbering: bool,
    /// First number.
    pub number_start: u64,
    /// Step between numbers.
    pub number_step: u64,
    /// Zero padding width.
    pub number_padding: usize,
    /// Put the number after the name instead of before it.
    pub number_after: bool,
    /// Case conversion.
    pub case: CaseMode,
    /// New extension without the dot. None keeps the extension, Some("")
    /// removes it.
    pub new_extension: Option<String>,
    /// Add a `YYYY-MM-DD_` date prefix from this source.
    pub date_source: Option<DateSource>,
}

impl Default for RenameOptions {
    fn default() -> Self {
        Self {
            find: String::new(),
            replace: String::new(),
            use_regex: false,
            prefix: String::new(),
            suffix: String::new(),
            numbering: false,
            number_start: 1,
            number_step: 1,
            number_padding: 3,
            number_after: false,
            case: CaseMode::None,
            new_extension: None,
            date_source: None,
        }
    }
}

fn apply_case(text: &str, case: CaseMode) -> String {
    match case {
        CaseMode::None => text.to_string(),
        CaseMode::Lower => text.to_lowercase(),
        CaseMode::Upper => text.to_uppercase(),
        CaseMode::Title => text
            .split_whitespace()
            .map(|word| {
                let mut chars = word.chars();
                match chars.next() {
                    Some(first) => {
                        format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase())
                    }
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
        CaseMode::Sentence => {
            let mut chars = text.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase()),
                None => String::new(),
            }
        }
    }
}

/// Build a rename plan for the given files. Files are numbered in the order
/// given. Nothing on disk is changed.
pub fn plan_rename(files: &[PathBuf], options: &RenameOptions) -> Result<Plan, String> {
    let regex = if options.use_regex && !options.find.is_empty() {
        Some(
            Regex::new(&options.find)
                .map_err(|error| format!("bad regular expression: {error}"))?,
        )
    } else {
        None
    };
    let width = options.number_padding.min(12);
    let mut operations = Vec::new();
    for (index, path) in files.iter().enumerate() {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let original_ext = path
            .extension()
            .map(|ext| ext.to_string_lossy().into_owned());
        let stem = match &original_ext {
            Some(ext) => file_name
                .strip_suffix(&format!(".{ext}"))
                .unwrap_or(&file_name)
                .to_string(),
            None => file_name.clone(),
        };
        // 1. Replace text or regex.
        let mut new_stem = if let Some(regex) = &regex {
            regex
                .replace_all(&stem, options.replace.as_str())
                .into_owned()
        } else if options.find.is_empty() {
            stem.clone()
        } else {
            stem.replace(&options.find, &options.replace)
        };
        // 2. Case conversion.
        new_stem = apply_case(&new_stem, options.case);
        // 3. Prefix and suffix.
        if !options.prefix.is_empty() {
            new_stem = format!("{}{}", options.prefix, new_stem);
        }
        if !options.suffix.is_empty() {
            new_stem = format!("{}{}", new_stem, options.suffix);
        }
        // 4. Date prefix.
        if let Some(source) = options.date_source {
            let date = media::capture_date(path, source == DateSource::Exif);
            if let Some(date) = date {
                new_stem = format!("{date}_{new_stem}");
            }
        }
        // 5. Numbering.
        if options.numbering {
            let number = options
                .number_start
                .saturating_add((index as u64).saturating_mul(options.number_step));
            let formatted = format!("{number:0width$}");
            if options.number_after {
                new_stem = format!("{new_stem}_{formatted}");
            } else {
                new_stem = format!("{formatted}_{new_stem}");
            }
        }
        // 6. Extension handling.
        let final_ext = match &options.new_extension {
            None => original_ext,
            Some(value) => {
                let trimmed = value.trim().trim_start_matches('.');
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
        };
        let new_name = match final_ext {
            Some(ext) if !ext.is_empty() => format!("{new_stem}.{ext}"),
            _ => new_stem,
        };
        if new_name.is_empty() {
            return Err(format!(
                "rename of {} would give an empty name",
                path.display()
            ));
        }
        let destination = parent.join(&new_name);
        if destination != *path {
            operations.push(Operation::Rename {
                from: path.clone(),
                to: destination,
            });
        }
    }
    Ok(Plan { operations })
}

/// Tool spec for Bulk File Renamer.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "bulk-renamer".into(),
        name: "Bulk File Renamer".into(),
        short_description: "Rename many files with live preview and undo".into(),
        long_description: "Rename files in a folder with text or regex replacement, prefix and suffix, sequential numbering, case conversion, extension handling and optional dates from modified time or EXIF. Shows a live before and after preview with conflict detection, applies through ittai-fileops only after confirmation and supports Undo.".into(),
        category: ToolCategory::Files,
        keywords: vec![
            "rename".into(),
            "renamer".into(),
            "batch".into(),
            "files".into(),
            "regex".into(),
        ],
        icon: "rename".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-files".into(),
            args: vec!["run".into(), "bulk-renamer".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

fn parse_options(flags: &[String]) -> Result<RenameOptions, String> {
    let mut options = RenameOptions {
        find: crate::flag_value(flags, "find").unwrap_or_default(),
        replace: crate::flag_value(flags, "replace").unwrap_or_default(),
        use_regex: crate::has_flag(flags, "regex"),
        prefix: crate::flag_value(flags, "prefix").unwrap_or_default(),
        suffix: crate::flag_value(flags, "suffix").unwrap_or_default(),
        numbering: crate::has_flag(flags, "number"),
        number_start: crate::flag_value(flags, "start")
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| "--start must be a number".to_string())
            })
            .transpose()?
            .unwrap_or(1),
        number_step: crate::flag_value(flags, "step")
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| "--step must be a number".to_string())
            })
            .transpose()?
            .unwrap_or(1),
        number_padding: crate::flag_value(flags, "padding")
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| "--padding must be a number".to_string())
            })
            .transpose()?
            .unwrap_or(3),
        number_after: crate::has_flag(flags, "number-after"),
        case: match crate::flag_value(flags, "case").as_deref() {
            None | Some("none") => CaseMode::None,
            Some("lower") => CaseMode::Lower,
            Some("upper") => CaseMode::Upper,
            Some("title") => CaseMode::Title,
            Some("sentence") => CaseMode::Sentence,
            Some(other) => return Err(format!("unknown --case value `{other}`")),
        },
        new_extension: crate::flag_value(flags, "ext"),
        date_source: match crate::flag_value(flags, "date").as_deref() {
            None => None,
            Some("modified") => Some(DateSource::Modified),
            Some("exif") => Some(DateSource::Exif),
            Some(other) => return Err(format!("unknown --date value `{other}`")),
        },
    };
    if options.number_padding < 1 {
        options.number_padding = 1;
    }
    let _ = &mut options;
    Ok(options)
}

/// Headless JSON mode. Flags: `--folder=`, `--find=`, `--replace=`, `--regex`,
/// `--prefix=`, `--suffix=`, `--number`, `--start=`, `--step=`, `--padding=`,
/// `--number-after`, `--case=`, `--ext=`, `--date=modified|exif`, `--apply`,
/// `--undo=<plan id>`, `--journal=<path>`.
pub fn run_headless(flags: &[String]) -> Result<JsonValue, String> {
    let journal_path = crate::journal_path(flags)?;
    if let Some(plan_id) = crate::flag_value(flags, "undo") {
        let plan_id: i64 = plan_id
            .parse()
            .map_err(|_| "--undo must be a plan id".to_string())?;
        let journal = Journal::open(&journal_path)?;
        let report = journal.undo(plan_id, &mut |_| {}, None)?;
        return Ok(json!({ "tool": "bulk-renamer", "undo": report }));
    }
    let folder =
        PathBuf::from(crate::flag_value(flags, "folder").ok_or("--folder=<path> is required")?);
    let options = parse_options(flags)?;
    let files = crate::folder_files(&folder)?;
    let plan = plan_rename(&files, &options)?;
    let issues = plan.validate();
    let blocking: Vec<String> = issues
        .iter()
        .filter(|issue| issue.blocking)
        .map(|issue| issue.message.clone())
        .collect();
    let mut value = json!({
        "tool": "bulk-renamer",
        "folder": folder,
        "files": files.len(),
        "operations": plan.operations.iter().map(|operation| json!({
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
                title: "Bulk rename",
                confirmed: true,
                cancel: &cancel,
                progress: &mut progress,
            },
        )?;
        value["apply"] = serde_json::to_value(report).unwrap_or(JsonValue::Null);
    }
    Ok(value)
}

/// Headless JSON dispatch from stdin (unused) and flags.
pub fn run_json(flags: &[String]) -> Result<JsonValue, String> {
    run_headless(flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = crate::test_temp_dir("renamer", name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_files(dir: &Path, names: &[&str]) -> Vec<PathBuf> {
        names
            .iter()
            .map(|name| {
                let path = dir.join(name);
                std::fs::write(&path, name).unwrap();
                path
            })
            .collect()
    }

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "bulk-renamer");
        assert_eq!(spec.icon, "rename");
        assert_eq!(spec.launch.binary, "ittai-tools-files");
    }

    #[test]
    fn replace_regex_prefix_suffix_and_case() {
        let dir = temp_dir("replace");
        let files = write_files(&dir, &["IMG_001.jpg", "IMG_002.jpg", "note.txt"]);
        let options = RenameOptions {
            find: r"IMG_(\d+)".into(),
            replace: "photo-$1".into(),
            use_regex: true,
            prefix: "trip-".into(),
            suffix: "-edit".into(),
            case: CaseMode::Lower,
            ..Default::default()
        };
        let plan = plan_rename(&files[..2], &options).unwrap();
        let names: Vec<_> = plan
            .operations
            .iter()
            .map(|op| {
                op.destination()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(
            names,
            vec!["trip-photo-001-edit.jpg", "trip-photo-002-edit.jpg"]
        );
        assert!(plan.validate().iter().all(|issue| !issue.blocking));
        let literal = RenameOptions {
            find: "IMG".into(),
            replace: "PIC".into(),
            ..Default::default()
        };
        let plan = plan_rename(&files, &literal).unwrap();
        assert_eq!(plan.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn numbering_padding_start_step_and_position() {
        let dir = temp_dir("number");
        let files = write_files(&dir, &["b.txt", "a.txt", "c.txt"]);
        let options = RenameOptions {
            numbering: true,
            number_start: 10,
            number_step: 5,
            number_padding: 4,
            ..Default::default()
        };
        let plan = plan_rename(&files, &options).unwrap();
        let names: Vec<_> = plan
            .operations
            .iter()
            .map(|op| {
                op.destination()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, vec!["0010_b.txt", "0015_a.txt", "0020_c.txt"]);
        let after = RenameOptions {
            number_after: true,
            ..options
        };
        let plan = plan_rename(&files, &after).unwrap();
        let first = plan.operations[0]
            .destination()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(first, "b_0010.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn case_modes_and_extension_handling() {
        let dir = temp_dir("case");
        let files = write_files(&dir, &["hello world.TXT", "mixed.txt"]);
        let upper = RenameOptions {
            case: CaseMode::Upper,
            ..Default::default()
        };
        let plan = plan_rename(&files, &upper).unwrap();
        assert_eq!(
            plan.operations[0]
                .destination()
                .unwrap()
                .file_name()
                .unwrap(),
            "HELLO WORLD.TXT"
        );
        let title = RenameOptions {
            case: CaseMode::Title,
            ..Default::default()
        };
        assert_eq!(apply_case("hello world", title.case), "Hello World");
        let sentence = RenameOptions {
            case: CaseMode::Sentence,
            ..Default::default()
        };
        assert_eq!(apply_case("hELLO wORLD", sentence.case), "Hello world");
        let change_ext = RenameOptions {
            new_extension: Some("md".into()),
            ..Default::default()
        };
        let plan = plan_rename(&files[..1], &change_ext).unwrap();
        assert_eq!(
            plan.operations[0]
                .destination()
                .unwrap()
                .file_name()
                .unwrap(),
            "hello world.md"
        );
        let remove_ext = RenameOptions {
            new_extension: Some(String::new()),
            ..Default::default()
        };
        let plan = plan_rename(&files[..1], &remove_ext).unwrap();
        assert_eq!(
            plan.operations[0]
                .destination()
                .unwrap()
                .file_name()
                .unwrap(),
            "hello world"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn date_from_modified_and_exif() {
        let dir = temp_dir("date");
        let photo = dir.join("photo.jpg");
        std::fs::write(&photo, crate::media::fake_jpeg_with_exif("2023-05-06")).unwrap();
        let plain = dir.join("plain.txt");
        std::fs::write(&plain, "text").unwrap();
        let today = media::modified_date(&plain).unwrap();
        let options = RenameOptions {
            date_source: Some(DateSource::Modified),
            prefix: "d_".into(),
            ..Default::default()
        };
        let plan = plan_rename(std::slice::from_ref(&plain), &options).unwrap();
        assert_eq!(
            plan.operations[0]
                .destination()
                .unwrap()
                .file_name()
                .unwrap(),
            format!("{today}_d_plain.txt").as_str()
        );
        let exif = RenameOptions {
            date_source: Some(DateSource::Exif),
            ..Default::default()
        };
        let plan = plan_rename(&[photo.clone(), plain.clone()], &exif).unwrap();
        let names: Vec<_> = plan
            .operations
            .iter()
            .map(|op| {
                op.destination()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names[0], "2023-05-06_photo.jpg");
        assert_eq!(names[1], format!("{today}_plain.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conflicts_are_detected_before_apply() {
        let dir = temp_dir("conflict");
        let files = write_files(&dir, &["a.txt", "b.txt"]);
        let options = RenameOptions {
            find: "a".into(),
            replace: "b".into(),
            ..Default::default()
        };
        let plan = plan_rename(&files, &options).unwrap();
        let issues = plan.validate();
        assert!(issues.iter().any(|issue| issue.blocking));
        let collapse = RenameOptions {
            find: "a".into(),
            replace: "x".into(),
            ..Default::default()
        };
        let plan = plan_rename(&files, &collapse).unwrap();
        assert!(plan.validate().iter().all(|issue| !issue.blocking));
        // Two files renamed to the same destination.
        let two = RenameOptions {
            prefix: "same-".into(),
            numbering: false,
            ..Default::default()
        };
        let plan = plan_rename(&files, &two).unwrap();
        assert_eq!(plan.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn headless_reports_plan_and_errors() {
        let dir = temp_dir("headless");
        let _ = write_files(&dir, &["One.txt", "Two.txt"]);
        let flags = vec![format!("--folder={}", dir.display()), "--case=lower".into()];
        let value = run_headless(&flags).unwrap();
        assert_eq!(value["tool"], "bulk-renamer");
        assert_eq!(value["operations"].as_array().unwrap().len(), 2);
        assert_eq!(value["blocking"].as_array().unwrap().len(), 0);
        assert!(run_headless(&["--find=x".into()]).is_err());
        let bad = vec![
            format!("--folder={}", dir.display()),
            "--regex".into(),
            "--find=(".into(),
        ];
        assert!(run_headless(&bad).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
