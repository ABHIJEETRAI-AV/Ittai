//! Local launcher usage counts for frecency ranking, stored as JSON under the
//! XDG state directory.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use ittai_core::provider::ResultGroup;
use ittai_index::ranking::{UsageMap, usage_key};
use ittai_storage::Paths;

fn usage_path() -> Option<PathBuf> {
    Paths::from_env()
        .ok()
        .map(|paths| paths.state_dir.join("search-usage.json"))
}

/// Load the usage map. Missing or invalid files give an empty map.
pub fn load() -> UsageMap {
    let Some(path) = usage_path() else {
        return HashMap::new();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save(path: &PathBuf, usage: &UsageMap) {
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(text) = serde_json::to_string(usage) else {
        return;
    };
    let temp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
}

/// Record one use and update the JSON file on a background thread.
pub fn record(group: ResultGroup, id: &str) {
    let key = usage_key(group, id);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    std::thread::spawn(move || {
        let Some(path) = usage_path() else {
            return;
        };
        let mut usage = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<UsageMap>(&text).ok())
            .unwrap_or_default();
        let entry = usage.entry(key).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = now;
        save(&path, &usage);
    });
}
