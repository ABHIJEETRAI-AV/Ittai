//! Check that user-visible UI strings go through the translation function.
//!
//! The scanner looks for direct string literals in common GTK text setters and
//! constructors. Brand names are the only allowed exceptions. Run with
//! `cargo test -p ittai-core --test translation_check`.

use std::fs;
use std::path::{Path, PathBuf};

/// Literal brand words that stay the same in every language.
const ALLOWED_LITERALS: [&str; 2] = ["ittai", "Ittai"];

/// Call fragments that take a user-visible string as their first literal.
const UI_LITERAL_PATTERNS: [&str; 10] = [
    "Label::new(Some(\"",
    "Button::with_label(\"",
    ".set_label(\"",
    ".set_title(\"",
    ".set_placeholder_text(Some(\"",
    ".set_tooltip_text(\"",
    ".set_text(\"",
    ".set_markup(\"",
    ".set_subtitle(\"",
    "gtk::Label::new(Some(\"",
];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/ittai-core lives two levels below the workspace root")
        .to_path_buf()
}

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            collect_rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Return the literal text right after the opening quote, if `line` has one
/// of the raw UI patterns.
fn raw_ui_literal(line: &str) -> Option<String> {
    for pattern in UI_LITERAL_PATTERNS {
        if let Some(start) = line.find(pattern) {
            let rest = &line[start + pattern.len()..];
            let end = rest.find('"').unwrap_or(rest.len());
            return Some(rest[..end].to_string());
        }
    }
    None
}

#[test]
fn ui_strings_use_translation_function() {
    let root = workspace_root();
    let mut files = Vec::new();
    for dir in ["apps", "crates", "tools"] {
        collect_rust_files(&root.join(dir), &mut files);
    }
    files.sort();
    assert!(!files.is_empty(), "no Rust sources found under {root:?}");

    let mut violations = Vec::new();
    let mut scanned_lines = 0usize;
    for file in &files {
        let relative = file
            .strip_prefix(&root)
            .unwrap_or(file)
            .display()
            .to_string();
        // Integration tests and fixtures may assert on literal UI text.
        if relative.contains("/tests/") || relative.contains("/examples/") {
            continue;
        }
        let text = fs::read_to_string(file).unwrap_or_default();
        let mut in_tests = false;
        for (number, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed == "#[cfg(test)]" {
                in_tests = true;
            }
            if in_tests {
                continue;
            }
            scanned_lines += 1;
            if let Some(literal) = raw_ui_literal(line) {
                let allowed = ALLOWED_LITERALS.contains(&literal.as_str())
                    || literal.is_empty()
                    || literal.starts_with('{'); // format string start, text follows with tr
                if !allowed {
                    violations.push(format!(
                        "{relative}:{}: raw UI string `{}` must use ittai_core::i18n::tr",
                        number + 1,
                        literal
                    ));
                }
            }
        }
    }
    eprintln!("scanned {scanned_lines} UI source lines");
    assert!(
        violations.is_empty(),
        "UI strings bypass the translation function:\n{}",
        violations.join("\n")
    );
}

#[test]
fn scanner_detects_a_bypass_and_allows_translation() {
    assert_eq!(
        raw_ui_literal("    let label = gtk::Label::new(Some(\"Hello\"));"),
        Some("Hello".to_string())
    );
    assert_eq!(
        raw_ui_literal("    let label = gtk::Label::new(Some(&tr(\"Hello\")));"),
        None
    );
    assert_eq!(
        raw_ui_literal("    let button = gtk::Button::with_label(\"Save\");"),
        Some("Save".to_string())
    );
    assert_eq!(
        raw_ui_literal("    let title = gtk::Label::new(Some(&format!(\"{}\", tr(\"Hi\"))));"),
        None
    );
}
