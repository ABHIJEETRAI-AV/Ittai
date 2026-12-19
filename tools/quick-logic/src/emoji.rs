//! Bundled compact emoji and symbol dataset, lazy-loaded on first use.
//! Search works by name and keywords, plus categories, skin tones, recents and
//! favorites. The public `search` function is also the launcher entry point.

use std::sync::OnceLock;

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// The bundled dataset text, one entry per line: char<TAB>name<TAB>keywords<TAB>category.
pub const DATASET_TEXT: &str = include_str!("../data/emoji.tsv");

/// Size of the bundled dataset in bytes.
pub const DATASET_BYTES: usize = DATASET_TEXT.len();

/// One emoji or symbol entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Emoji {
    /// The character.
    pub character: &'static str,
    /// Lower-case descriptive name.
    pub name: &'static str,
    /// Comma-separated extra keywords.
    pub keywords: &'static str,
    /// Category name.
    pub category: &'static str,
}

impl Emoji {
    /// True when the entry is a pictograph emoji and not a plain symbol.
    pub fn is_emoji(&self) -> bool {
        self.character
            .chars()
            .next()
            .is_some_and(|ch| ch as u32 >= 0x1F000)
    }
}

fn parse_dataset() -> Vec<Emoji> {
    let mut entries = Vec::new();
    for line in DATASET_TEXT.lines() {
        let mut parts = line.split('\t');
        let (Some(character), Some(name), Some(keywords), Some(category)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if character.is_empty() || name.is_empty() {
            continue;
        }
        entries.push(Emoji {
            character,
            name,
            keywords,
            category,
        });
    }
    entries
}

static DATASET: OnceLock<Vec<Emoji>> = OnceLock::new();

/// Get the dataset, parsing the bundled TSV the first time it is needed.
pub fn dataset() -> &'static [Emoji] {
    DATASET.get_or_init(parse_dataset).as_slice()
}

/// All category names in display order.
pub fn categories() -> Vec<&'static str> {
    vec![
        "Smileys & People",
        "Animals & Nature",
        "Food & Drink",
        "Activity",
        "Travel & Places",
        "Objects",
        "Symbols",
        "Special characters",
        "Math",
        "Arrows",
        "Currency",
        "Latin",
    ]
}

/// Search entries by query across names, keywords and categories. An empty
/// query returns the first entries. Used by the picker and by the launcher.
pub fn search(query: &str, limit: usize) -> Vec<Emoji> {
    search_with(query, None, limit)
}

/// Search within one category when `category` is set.
pub fn search_with(query: &str, category: Option<&str>, limit: usize) -> Vec<Emoji> {
    let needle = query.trim().to_lowercase();
    let terms: Vec<&str> = needle.split_whitespace().collect();
    let mut scored: Vec<(u32, Emoji)> = Vec::new();
    for entry in dataset() {
        if let Some(category) = category
            && entry.category != category
        {
            continue;
        }
        if terms.is_empty() {
            scored.push((1, *entry));
            continue;
        }
        let name = entry.name.to_lowercase();
        let keywords = entry.keywords.to_lowercase();
        let category_text = entry.category.to_lowercase();
        let mut score = 0u32;
        let mut matched_all = true;
        for term in &terms {
            if entry.character == *term {
                score += 100;
            } else if name == *term {
                score += 80;
            } else if name.starts_with(term) {
                score += 60;
            } else if keywords.split(',').any(|word| word.trim() == *term) {
                score += 55;
            } else if name.split_whitespace().any(|word| word.starts_with(term)) {
                score += 45;
            } else if name.contains(term) {
                score += 30;
            } else if keywords.contains(term) {
                score += 25;
            } else if category_text.contains(term) {
                score += 10;
            } else {
                matched_all = false;
                break;
            }
        }
        if matched_all {
            scored.push((score, *entry));
        }
    }
    scored.sort_by_key(|item| std::cmp::Reverse(item.0));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, entry)| entry)
        .collect()
}

/// Skin tone modifiers in preference order. Tone 0 means default.
pub const SKIN_TONES: [&str; 6] = ["", "🏻", "🏼", "🏽", "🏾", "🏿"];

/// Human base emoji that accept a skin tone modifier.
const TONE_CAPABLE: &[char] = &[
    '👍', '👎', '👋', '👏', '🙏', '💪', '🤝', '☝', '✌', '✊', '👊', '🖐', '✋', '🖖', '🤟', '🤘',
    '🤙', '👌', '🤌', '🤏', '🤞', '🤛', '🤜', '👐', '🙌', '👤', '👥', '🧑', '👶', '👦', '👧', '👨',
    '👩', '🧓', '👴', '👵', '👱', '💁', '🙋', '🙍', '🙎', '🤦', '🤷', '🙆', '🙅', '💃', '🕺', '🧍',
    '🧎', '🚶', '🏃', '🧘', '👯', '🛀', '🛌',
];

/// Apply a skin tone index (0..=5) to a character when it supports tones.
pub fn apply_skin_tone(character: &str, tone: usize) -> String {
    let modifier = SKIN_TONES.get(tone).copied().unwrap_or("");
    if modifier.is_empty() {
        return character.to_string();
    }
    let mut chars = character.chars();
    match (chars.next(), chars.next()) {
        (Some(base), None) if TONE_CAPABLE.contains(&base) => format!("{base}{modifier}"),
        _ => character.to_string(),
    }
}

/// SQLite store for favorite and recent emoji.
pub struct EmojiStore {
    connection: Connection,
}

impl EmojiStore {
    /// Open or create the store at a path.
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        let connection =
            Connection::open(path).map_err(|error| format!("cannot open emoji store: {error}"))?;
        let store = Self { connection };
        store.init()?;
        Ok(store)
    }

    /// In-memory store for tests.
    pub fn open_in_memory() -> Result<Self, String> {
        let connection = Connection::open_in_memory()
            .map_err(|error| format!("cannot open emoji store: {error}"))?;
        let store = Self { connection };
        store.init()?;
        Ok(store)
    }

    fn init(&self) -> Result<(), String> {
        self.connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS emoji_favorites (
                    character TEXT PRIMARY KEY,
                    added_unix INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS emoji_recents (
                    character TEXT PRIMARY KEY,
                    used_unix INTEGER NOT NULL
                );",
            )
            .map_err(|error| format!("cannot prepare emoji store: {error}"))
    }

    /// Toggle favorite state and return the new state.
    pub fn toggle_favorite(&self, character: &str, now_unix: i64) -> Result<bool, String> {
        if self.is_favorite(character)? {
            self.connection
                .execute(
                    "DELETE FROM emoji_favorites WHERE character = ?1",
                    params![character],
                )
                .map_err(|error| format!("cannot update favorites: {error}"))?;
            Ok(false)
        } else {
            self.connection
                .execute(
                    "INSERT OR REPLACE INTO emoji_favorites(character, added_unix) VALUES (?1, ?2)",
                    params![character, now_unix],
                )
                .map_err(|error| format!("cannot update favorites: {error}"))?;
            Ok(true)
        }
    }

    /// True when the character is a favorite.
    pub fn is_favorite(&self, character: &str) -> Result<bool, String> {
        let count: i64 = self
            .connection
            .query_row(
                "SELECT COUNT(*) FROM emoji_favorites WHERE character = ?1",
                params![character],
                |row| row.get(0),
            )
            .map_err(|error| format!("cannot read favorites: {error}"))?;
        Ok(count > 0)
    }

    /// Favorites, newest first.
    pub fn favorites(&self) -> Result<Vec<String>, String> {
        let mut statement = self
            .connection
            .prepare("SELECT character FROM emoji_favorites ORDER BY added_unix DESC")
            .map_err(|error| format!("cannot read favorites: {error}"))?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| format!("cannot read favorites: {error}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|error| format!("cannot read favorites: {error}"))?);
        }
        Ok(out)
    }

    /// Record use of a character, keeping the most recent 36 entries.
    pub fn add_recent(&self, character: &str, now_unix: i64) -> Result<(), String> {
        self.connection
            .execute(
                "INSERT INTO emoji_recents(character, used_unix) VALUES (?1, ?2)
                 ON CONFLICT(character) DO UPDATE SET used_unix = excluded.used_unix",
                params![character, now_unix],
            )
            .map_err(|error| format!("cannot save recent emoji: {error}"))?;
        self.connection
            .execute(
                "DELETE FROM emoji_recents WHERE character NOT IN (
                    SELECT character FROM emoji_recents ORDER BY used_unix DESC LIMIT 36
                )",
                [],
            )
            .map_err(|error| format!("cannot trim recent emoji: {error}"))?;
        Ok(())
    }

    /// Recent characters, newest first.
    pub fn recents(&self) -> Result<Vec<String>, String> {
        let mut statement = self
            .connection
            .prepare("SELECT character FROM emoji_recents ORDER BY used_unix DESC")
            .map_err(|error| format!("cannot read recent emoji: {error}"))?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| format!("cannot read recent emoji: {error}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|error| format!("cannot read recent emoji: {error}"))?);
        }
        Ok(out)
    }
}

/// Auto-paste support. On Wayland there is no general way to type into the
/// focused window of another app. On X11 with `xdotool` installed we can send
/// Ctrl+V after copying.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoPasteSupport {
    /// True when auto-paste can work.
    pub available: bool,
    /// Short reason shown in the UI.
    pub detail: String,
}

/// Detect auto-paste support from environment facts (testable headless).
pub fn detect_autopaste(
    session_type: Option<&str>,
    display_set: bool,
    xdotool_found: bool,
) -> AutoPasteSupport {
    let is_wayland = session_type
        .map(|value| value.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || session_type.is_none();
    if is_wayland {
        AutoPasteSupport {
            available: false,
            detail: "Auto-paste is not supported on Wayland. The picker copies the character to the clipboard so you can paste it yourself.".into(),
        }
    } else if !display_set {
        AutoPasteSupport {
            available: false,
            detail: "Auto-paste needs an X11 display. The picker copies the selected character to the clipboard.".into(),
        }
    } else if !xdotool_found {
        AutoPasteSupport {
            available: false,
            detail: "Auto-paste on X11 needs xdotool (sudo apt install -y xdotool). Without it the picker only copies to the clipboard.".into(),
        }
    } else {
        AutoPasteSupport {
            available: true,
            detail: "Auto-paste works on X11 with xdotool. Selecting a character copies it and sends Ctrl+V.".into(),
        }
    }
}

/// SQLite path for favorites and recents.
pub fn store_path() -> std::path::PathBuf {
    ittai_storage::Paths::from_env()
        .map(|paths| paths.data_dir.join("quick").join("emoji.db"))
        .unwrap_or_else(|_| std::env::temp_dir().join("ittai-emoji.db"))
}

/// Tool spec for Emoji and Symbol Picker.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "emoji-picker".into(),
        name: "Emoji Picker".into(),
        short_description: "Search emoji, symbols and special characters".into(),
        long_description: "Search emoji by name and keywords, plus special characters, math symbols, arrows, currency and Latin extensions from a bundled compact dataset loaded on first use. Skin tone preference, categories, recents and favorites are kept in SQLite. Selecting copies the character to the clipboard; auto-paste works only on X11 with xdotool and the UI explains that Wayland has no general auto-paste.".into(),
        category: ToolCategory::Text,
        keywords: vec![
            "emoji".into(),
            "symbols".into(),
            "unicode".into(),
            "characters".into(),
            "picker".into(),
        ],
        icon: "emoji-picker".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-quick".into(),
            args: vec!["run".into(), "emoji-picker".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Headless search: `--query=`, `--category=`, `--limit=`.
pub fn run_headless(flags: &[String]) -> Result<JsonValue, String> {
    let value_of = |name: &str| -> Option<String> {
        let prefix = format!("--{name}=");
        flags
            .iter()
            .find_map(|flag| flag.strip_prefix(&prefix).map(str::to_string))
    };
    let query = value_of("query").unwrap_or_default();
    let category = value_of("category");
    let limit = value_of("limit")
        .map(|value| {
            value
                .parse::<usize>()
                .map_err(|_| "--limit must be a number".to_string())
        })
        .transpose()?
        .unwrap_or(40)
        .min(500);
    let results: Vec<Emoji> = match category.as_deref() {
        Some(category) => search_with(&query, Some(category), limit),
        None => search(&query, limit),
    };
    Ok(json!({
        "tool": "emoji-picker",
        "query": query,
        "category": category,
        "dataset_bytes": DATASET_BYTES,
        "dataset_count": dataset().len(),
        "results": results,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dataset_is_compact_and_parses() {
        const {
            assert!(DATASET_BYTES > 40_000 && DATASET_BYTES < 200_000);
        }
        let entries = dataset();
        assert!(entries.len() > 2000, "{}", entries.len());
        assert!(entries.iter().all(|entry| !entry.character.is_empty()));
        assert!(entries.iter().any(|entry| entry.character == "😀"));
        assert!(entries.iter().any(|entry| entry.category == "Math"));
        assert!(entries.iter().any(|entry| entry.category == "Currency"));
        assert!(entries.iter().any(|entry| entry.category == "Latin"));
        assert!(categories().len() >= 10);
    }

    #[test]
    fn search_by_name_keyword_category_and_symbols() {
        let smile = search("smile", 20);
        assert!(smile.iter().any(|entry| entry.character == "😀"));
        assert!(
            search("grin", 10)
                .iter()
                .any(|entry| entry.character == "😀")
        );
        assert!(
            search("euro", 10)
                .iter()
                .any(|entry| entry.character == "€")
        );
        assert!(
            search("infinity", 10)
                .iter()
                .any(|entry| entry.character == "∞")
        );
        assert!(
            search("rightwards arrow", 10)
                .iter()
                .any(|entry| !entry.character.is_empty())
        );
        let arrows = search_with("", Some("Arrows"), 500);
        assert!(!arrows.is_empty());
        assert!(arrows.iter().all(|entry| entry.category == "Arrows"));
        assert!(search_with("euro", Some("Arrows"), 5).is_empty());
        assert!(search("definitelynotanemojiword", 10).is_empty());
        assert_eq!(search("😀", 5)[0].character, "😀");
        let latin = search_with("", Some("Latin"), 500);
        assert!(latin.iter().any(|entry| entry.character == "é"));
        let maths = search_with("", Some("Math"), 500);
        assert!(maths.iter().any(|entry| entry.character == "∑"));
    }

    #[test]
    fn skin_tones_apply_only_to_supported_emoji() {
        assert_eq!(apply_skin_tone("👍", 1), "👍🏻");
        assert_eq!(apply_skin_tone("👍", 5), "👍🏿");
        assert_eq!(apply_skin_tone("👋", 2), "👋🏼");
        assert_eq!(apply_skin_tone("👍", 0), "👍");
        assert_eq!(apply_skin_tone("🔥", 3), "🔥");
        assert_eq!(apply_skin_tone("✌", 4), "✌🏾");
        assert_eq!(apply_skin_tone("→", 2), "→");
        assert_eq!(apply_skin_tone("👍", 99), "👍");
    }

    #[test]
    fn favorites_and_recents_store() {
        let store = EmojiStore::open_in_memory().unwrap();
        assert!(!store.is_favorite("😀").unwrap());
        assert!(store.toggle_favorite("😀", 10).unwrap());
        assert!(store.is_favorite("😀").unwrap());
        assert!(store.toggle_favorite("🔥", 11).unwrap());
        assert_eq!(store.favorites().unwrap(), vec!["🔥", "😀"]);
        assert!(!store.toggle_favorite("😀", 12).unwrap());
        assert_eq!(store.favorites().unwrap(), vec!["🔥"]);
        store.add_recent("😀", 100).unwrap();
        store.add_recent("🎉", 101).unwrap();
        store.add_recent("😀", 102).unwrap();
        assert_eq!(store.recents().unwrap(), vec!["😀", "🎉"]);
    }

    #[test]
    fn autopaste_detection_is_honest() {
        let wayland = detect_autopaste(Some("wayland"), true, true);
        assert!(!wayland.available);
        assert!(wayland.detail.contains("Wayland"));
        let x11_missing = detect_autopaste(Some("x11"), true, false);
        assert!(!x11_missing.available);
        assert!(x11_missing.detail.contains("xdotool"));
        let x11_ready = detect_autopaste(Some("x11"), true, true);
        assert!(x11_ready.available);
        let no_display = detect_autopaste(Some("x11"), false, true);
        assert!(!no_display.available);
    }
}
