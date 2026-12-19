//! Text Toolbox logic: counts, case conversion, line tools, JSON formatting and
//! validation with line/column errors. GUI-free and safe for big inputs.

use std::fmt;

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// Maximum input size in bytes for headless mode and file drops.
pub const MAX_INPUT_BYTES: usize = 20 * 1024 * 1024;

/// Tool spec for Text Toolbox.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "text-toolbox".into(),
        name: "Text Toolbox".into(),
        short_description: "Counts, case, lines, JSON and Markdown preview".into(),
        long_description: "Work with text without freezing: word and character counts, case conversion, duplicate line removal, trim and clean, sort lines, JSON format and validation with line and column errors, and a native Markdown preview. Large text runs on a worker thread with progress and cancel.".into(),
        category: ToolCategory::Text,
        keywords: vec![
            "text".into(),
            "word count".into(),
            "character count".into(),
            "case".into(),
            "sort lines".into(),
            "dedupe".into(),
            "json".into(),
            "markdown".into(),
        ],
        icon: "text-tools".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-essentials".into(),
            args: vec!["run".into(), "text-toolbox".into()],
        },
        file_types: vec![
            "text/plain".into(),
            "application/json".into(),
            "text/markdown".into(),
            ".txt".into(),
            ".json".into(),
            ".md".into(),
        ],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Text statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextStats {
    /// Total characters, including spaces.
    pub chars: usize,
    /// Characters without whitespace.
    pub chars_without_spaces: usize,
    /// Words separated by whitespace.
    pub words: usize,
    /// Lines.
    pub lines: usize,
    /// Sentences ended by `.`, `!` or `?`.
    pub sentences: usize,
    /// UTF-8 bytes.
    pub bytes: usize,
}

/// Count characters, words, lines and sentences.
pub fn stats(text: &str) -> TextStats {
    let chars = text.chars().count();
    let chars_without_spaces = text.chars().filter(|ch| !ch.is_whitespace()).count();
    let words = text.split_whitespace().count();
    let lines = if text.is_empty() {
        0
    } else {
        text.lines().count().max(1)
    };
    let mut sentences = 0usize;
    let mut in_sentence = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            in_sentence = true;
        } else if matches!(ch, '.' | '!' | '?') && in_sentence {
            sentences += 1;
            in_sentence = false;
        }
    }
    TextStats {
        chars,
        chars_without_spaces,
        words,
        lines,
        sentences,
        bytes: text.len(),
    }
}

/// Case conversion styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CaseStyle {
    /// ALL UPPERCASE.
    Upper,
    /// all lowercase.
    Lower,
    /// Every Word Capitalized.
    Title,
    /// Sentence case: first letter of each sentence.
    Sentence,
    /// snake_case.
    Snake,
    /// kebab-case.
    Kebab,
    /// camelCase.
    Camel,
}

impl CaseStyle {
    /// Stable name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Upper => "upper",
            Self::Lower => "lower",
            Self::Title => "title",
            Self::Sentence => "sentence",
            Self::Snake => "snake",
            Self::Kebab => "kebab",
            Self::Camel => "camel",
        }
    }
}

/// Convert text to a case style. Unicode-aware for upper and lower.
pub fn convert_case(text: &str, style: CaseStyle) -> String {
    convert_case_progress(text, style, &mut |_| true).unwrap_or_default()
}

/// Case conversion with progress (0.0 to 1.0) and cancel. Returns `None` when
/// the callback returns `false`.
pub fn convert_case_progress(
    text: &str,
    style: CaseStyle,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Option<String> {
    if matches!(style, CaseStyle::Upper | CaseStyle::Lower) {
        if !progress(0.5) {
            return None;
        }
        let out = match style {
            CaseStyle::Upper => text.to_uppercase(),
            _ => text.to_lowercase(),
        };
        if !progress(1.0) {
            return None;
        }
        return Some(out);
    }
    if matches!(
        style,
        CaseStyle::Snake | CaseStyle::Kebab | CaseStyle::Camel
    ) {
        if !progress(0.5) {
            return None;
        }
        let out = convert_separator_case(text, style);
        if !progress(1.0) {
            return None;
        }
        return Some(out);
    }
    let total = text.len().max(1);
    let mut out = String::with_capacity(text.len());
    let mut consumed = 0usize;
    let mut new_word = true;
    let mut start = true;
    for segment in text.split_inclusive('\n') {
        consumed += segment.len();
        for ch in segment.chars() {
            match style {
                CaseStyle::Title => {
                    if ch.is_alphanumeric() {
                        if new_word {
                            out.extend(ch.to_uppercase());
                            new_word = false;
                        } else {
                            out.extend(ch.to_lowercase());
                        }
                    } else {
                        out.push(ch);
                        new_word = true;
                    }
                }
                CaseStyle::Sentence => {
                    if ch.is_alphanumeric() {
                        if start {
                            out.extend(ch.to_uppercase());
                            start = false;
                        } else {
                            out.extend(ch.to_lowercase());
                        }
                    } else {
                        out.push(ch);
                        if matches!(ch, '.' | '!' | '?' | '\n') {
                            start = true;
                        }
                    }
                }
                _ => {}
            }
        }
        if !progress(consumed as f32 / total as f32) {
            return None;
        }
    }
    Some(out)
}

fn convert_separator_case(text: &str, style: CaseStyle) -> String {
    let words = split_words(text);
    match style {
        CaseStyle::Snake => words.join("_"),
        CaseStyle::Kebab => words.join("-"),
        CaseStyle::Camel => {
            let mut out = String::new();
            for (index, word) in words.iter().enumerate() {
                if index == 0 {
                    out.push_str(word);
                } else {
                    let mut chars = word.chars();
                    if let Some(first) = chars.next() {
                        out.extend(first.to_uppercase());
                        out.push_str(chars.as_str());
                    }
                }
            }
            out
        }
        _ => String::new(),
    }
}

fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if ch.is_uppercase() && previous_lower && !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            for lower in ch.to_lowercase() {
                current.push(lower);
            }
            previous_lower = ch.is_lowercase() || ch.is_numeric();
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
            previous_lower = false;
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Remove duplicate lines, keeping the first occurrence and original order.
pub fn remove_duplicate_lines(text: &str, ignore_case: bool, trim: bool) -> String {
    remove_duplicate_lines_progress(text, ignore_case, trim, &mut |_| true).unwrap_or_default()
}

/// Duplicate line removal with progress and cancel.
pub fn remove_duplicate_lines_progress(
    text: &str,
    ignore_case: bool,
    trim: bool,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Option<String> {
    let total = text.len().max(1);
    let mut consumed = 0usize;
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<&str> = Vec::new();
    for line in text.lines() {
        consumed += line.len() + 1;
        let key = if trim { line.trim() } else { line };
        let normalized = if ignore_case {
            key.to_lowercase()
        } else {
            key.to_string()
        };
        if seen.insert(normalized) {
            out.push(if trim { line.trim() } else { line });
        }
        if consumed % 8192 < line.len() + 1 && !progress(consumed as f32 / total as f32) {
            return None;
        }
    }
    let mut result = out.join("\n");
    if text.ends_with('\n') && !result.is_empty() && !result.ends_with('\n') {
        result.push('\n');
    }
    if !progress(1.0) {
        return None;
    }
    Some(result)
}

/// Trim spaces at both ends of every line and drop leading/trailing blank lines.
pub fn trim_lines(text: &str) -> String {
    trim_lines_progress(text, &mut |_| true).unwrap_or_default()
}

/// Line trimming with progress and cancel.
pub fn trim_lines_progress(text: &str, progress: &mut dyn FnMut(f32) -> bool) -> Option<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let total = normalized.len().max(1);
    let mut consumed = 0usize;
    let mut lines: Vec<&str> = Vec::new();
    for line in normalized.lines() {
        consumed += line.len() + 1;
        lines.push(line.trim());
        if !progress(consumed as f32 / total as f32) {
            return None;
        }
    }
    let start = lines
        .iter()
        .position(|line| !line.is_empty())
        .unwrap_or(lines.len());
    let end = lines
        .iter()
        .rposition(|line| !line.is_empty())
        .map(|index| index + 1)
        .unwrap_or(start);
    if !progress(1.0) {
        return None;
    }
    if start >= end {
        return Some(String::new());
    }
    Some(lines[start..end].join("\n"))
}

/// Clean formatting: normalize newlines, collapse runs of spaces and tabs,
/// trim line ends and reduce repeated blank lines to one.
pub fn clean_formatting(text: &str) -> String {
    clean_formatting_progress(text, &mut |_| true).unwrap_or_default()
}

/// Clean formatting with progress and cancel.
pub fn clean_formatting_progress(
    text: &str,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Option<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let total = normalized.len().max(1);
    let mut consumed = 0usize;
    let mut out = String::with_capacity(normalized.len());
    let mut last_blank = true;
    for line in normalized.lines() {
        consumed += line.len() + 1;
        let mut cleaned = String::with_capacity(line.len());
        let mut in_space = false;
        for ch in line.chars() {
            if ch == ' ' || ch == '\t' {
                if !in_space {
                    cleaned.push(' ');
                    in_space = true;
                }
            } else {
                cleaned.push(ch);
                in_space = false;
            }
        }
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            if !last_blank {
                out.push('\n');
                last_blank = true;
            }
        } else {
            out.push_str(trimmed);
            out.push('\n');
            last_blank = false;
        }
        if !progress(consumed as f32 / total as f32) {
            return None;
        }
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    if out == "\n" {
        out.clear();
    }
    if !progress(1.0) {
        return None;
    }
    Some(out.trim_end_matches('\n').to_string())
}

/// Sort lines. `case_sensitive` chooses byte/character order; insensitive
/// compares lowercase forms. Ties keep a stable order.
pub fn sort_lines(text: &str, descending: bool, case_sensitive: bool) -> String {
    sort_lines_progress(text, descending, case_sensitive, &mut |_| true).unwrap_or_default()
}

/// Line sorting with progress and cancel.
pub fn sort_lines_progress(
    text: &str,
    descending: bool,
    case_sensitive: bool,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Option<String> {
    let mut lines: Vec<&str> = text.lines().collect();
    if !progress(0.3) {
        return None;
    }
    if case_sensitive {
        lines.sort();
    } else {
        lines.sort_by_key(|line| line.to_lowercase());
    }
    if !progress(0.8) {
        return None;
    }
    if descending {
        lines.reverse();
    }
    let mut result = lines.join("\n");
    if text.ends_with('\n') && !result.is_empty() && !result.ends_with('\n') {
        result.push('\n');
    }
    if !progress(1.0) {
        return None;
    }
    Some(result)
}

/// JSON parse error with 1-based line and column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    /// 1-based line number.
    pub line: usize,
    /// 1-based column number.
    pub column: usize,
    /// Parser message.
    pub message: String,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.message
        )
    }
}

impl std::error::Error for JsonError {}

fn json_error(error: serde_json::Error) -> JsonError {
    JsonError {
        line: error.line().max(1),
        column: error.column().max(1),
        message: error.to_string(),
    }
}

/// Validate JSON and report line and column on error.
pub fn validate_json(text: &str) -> Result<(), JsonError> {
    serde_json::from_str::<JsonValue>(text)
        .map(|_| ())
        .map_err(json_error)
}

/// Format JSON with two-space indentation.
pub fn format_json(text: &str) -> Result<String, JsonError> {
    let value: JsonValue = serde_json::from_str(text).map_err(json_error)?;
    serde_json::to_string_pretty(&value).map_err(|error| JsonError {
        line: 1,
        column: 1,
        message: error.to_string(),
    })
}

/// Run the headless `--json` mode. Reads text from stdin. The operation flag
/// selects the function; `--stats` is the default.
pub fn run_headless(stdin: &str, flags: &[String]) -> Result<JsonValue, String> {
    if stdin.len() > MAX_INPUT_BYTES {
        return Err(format!("input is larger than {MAX_INPUT_BYTES} bytes"));
    }
    let flag = |name: &str| flags.iter().any(|item| item == name);
    if flag("--format-json") {
        return match format_json(stdin) {
            Ok(text) => {
                Ok(json!({"tool": "text-toolbox", "operation": "format-json", "text": text}))
            }
            Err(error) => Err(format!("invalid JSON: {error}")),
        };
    }
    if flag("--validate-json") {
        return match validate_json(stdin) {
            Ok(()) => {
                Ok(json!({"tool": "text-toolbox", "operation": "validate-json", "valid": true}))
            }
            Err(error) => Err(format!("invalid JSON: {error}")),
        };
    }
    let case_flag = [
        ("--upper", CaseStyle::Upper),
        ("--lower", CaseStyle::Lower),
        ("--title", CaseStyle::Title),
        ("--sentence", CaseStyle::Sentence),
        ("--snake", CaseStyle::Snake),
        ("--kebab", CaseStyle::Kebab),
        ("--camel", CaseStyle::Camel),
    ];
    for (name, style) in case_flag {
        if flag(name) {
            return Ok(json!({
                "tool": "text-toolbox",
                "operation": style.as_str(),
                "text": convert_case(stdin, style),
            }));
        }
    }
    if flag("--dedupe") || flag("--dedupe-ci") {
        return Ok(json!({
            "tool": "text-toolbox",
            "operation": "dedupe",
            "text": remove_duplicate_lines(stdin, flag("--dedupe-ci"), false),
        }));
    }
    if flag("--trim") {
        return Ok(json!({
            "tool": "text-toolbox",
            "operation": "trim",
            "text": trim_lines(stdin),
        }));
    }
    if flag("--clean") {
        return Ok(json!({
            "tool": "text-toolbox",
            "operation": "clean",
            "text": clean_formatting(stdin),
        }));
    }
    if flag("--sort") || flag("--sort-desc") {
        return Ok(json!({
            "tool": "text-toolbox",
            "operation": "sort",
            "text": sort_lines(stdin, flag("--sort-desc"), true),
        }));
    }
    let stats = stats(stdin);
    Ok(json!({
        "tool": "text-toolbox",
        "operation": "stats",
        "stats": stats,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "text-toolbox");
        assert!(!spec.file_types.is_empty());
    }

    #[test]
    fn counts_words_characters_lines_and_sentences() {
        let text = "Hello world.\nSecond line! Third?";
        let counts = stats(text);
        assert_eq!(counts.words, 5);
        assert_eq!(counts.lines, 2);
        assert_eq!(counts.sentences, 3);
        assert_eq!(counts.chars, text.chars().count());
        assert_eq!(counts.bytes, text.len());
        assert_eq!(counts.chars_without_spaces, counts.chars - 4);
        let unicode = stats("héllo wörld");
        assert_eq!(unicode.words, 2);
        assert_eq!(unicode.chars, 11);
        assert_eq!(stats("").lines, 0);
    }

    #[test]
    fn converts_cases() {
        assert_eq!(convert_case("Hello World", CaseStyle::Upper), "HELLO WORLD");
        assert_eq!(convert_case("Hello World", CaseStyle::Lower), "hello world");
        assert_eq!(convert_case("hello world", CaseStyle::Title), "Hello World");
        assert_eq!(
            convert_case("HELLO. WORLD! again", CaseStyle::Sentence),
            "Hello. World! Again"
        );
        assert_eq!(
            convert_case("helloWorld again", CaseStyle::Snake),
            "hello_world_again"
        );
        assert_eq!(convert_case("Hello World", CaseStyle::Kebab), "hello-world");
        assert_eq!(convert_case("hello_world", CaseStyle::Camel), "helloWorld");
    }

    #[test]
    fn dedupe_trim_clean_and_sort() {
        let dupes = "b\na\nB\na\n\n";
        assert_eq!(remove_duplicate_lines(dupes, false, false), "b\na\nB\n");
        assert_eq!(remove_duplicate_lines(dupes, true, false), "b\na\n");
        assert_eq!(remove_duplicate_lines(" a \n a\nb", false, true), "a\nb");

        assert_eq!(trim_lines("  \n  a  \n\t b\t\n\n"), "a\nb");
        assert_eq!(
            clean_formatting("a   b\t c\r\n\r\n\r\n  d  \n"),
            "a b c\n\nd"
        );
        assert_eq!(sort_lines("b\na\nC\n", false, false), "a\nb\nC\n");
        assert_eq!(sort_lines("b\na\nC\n", true, true), "b\na\nC\n");
    }

    #[test]
    fn json_format_and_errors_have_line_and_column() {
        let formatted = format_json(r#"{"a":1,"b":[true,false]}"#).unwrap();
        assert!(formatted.contains("\n  \"a\": 1"));
        assert!(validate_json("{\"a\": [1, 2]}").is_ok());

        let error = validate_json("{\n  \"a\": 1,\n  \"b\": }\n").unwrap_err();
        assert_eq!(error.line, 3);
        assert!(error.column >= 7, "column {}", error.column);
        assert!(error.to_string().contains("line 3, column"));
        assert!(format_json("{").is_err());
        assert!(validate_json("").is_err());
    }

    #[test]
    fn large_text_operations_complete() {
        let mut big = String::new();
        for index in 0..100_000 {
            big.push_str(&format!("line {}\n", 100_000 - index));
        }
        let stats = stats(&big);
        assert_eq!(stats.lines, 100_000);
        let sorted = sort_lines(&big, false, true);
        assert!(sorted.starts_with("line 1\n"));
        let deduped = remove_duplicate_lines("x\nx\ny\n", false, false);
        assert_eq!(deduped, "x\ny\n");
    }

    #[test]
    fn headless_operations_return_json() {
        let value = run_headless("one two", &[]).unwrap();
        assert_eq!(value["operation"], "stats");
        assert_eq!(value["stats"]["words"], 2);
        let value = run_headless("abc", &["--upper".into()]).unwrap();
        assert_eq!(value["text"], "ABC");
        let value = run_headless("{\"a\":1}", &["--format-json".into()]).unwrap();
        assert!(value["text"].as_str().unwrap().contains("\"a\": 1"));
        assert!(run_headless("{bad", &["--validate-json".into()]).is_err());
    }
}
