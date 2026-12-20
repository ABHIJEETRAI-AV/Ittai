//! File provider backed by the SQLite index.

use std::path::{Path, PathBuf};

use gio::prelude::*;
use ittai_core::provider::{LauncherAction, LauncherResult, ResultGroup, ResultProvider};

use crate::db::FileIndex;
use crate::model::{FileHit, format_date, format_size, glyph_for, short_path};
use crate::scan::index_db_path;

/// Provider for indexed files and folders.
#[derive(Debug, Clone)]
pub struct FilesProvider {
    index_dir: PathBuf,
    home: Option<PathBuf>,
    content_enabled: bool,
}

impl FilesProvider {
    /// Build a provider for one index directory.
    pub fn new(index_dir: PathBuf) -> Self {
        let home = std::env::var("HOME").ok().map(PathBuf::from);
        Self {
            index_dir,
            home,
            content_enabled: false,
        }
    }

    /// Override the home directory used to shorten paths (tests).
    pub fn with_home(mut self, home: Option<PathBuf>) -> Self {
        self.home = home;
        self
    }

    /// Enable merging opted-in content hits.
    pub fn with_content_search(mut self, enabled: bool) -> Self {
        self.content_enabled = enabled;
        self
    }

    /// Search the index directly. Returns an error when no index exists.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<FileHit>, String> {
        let path = index_db_path(&self.index_dir);
        if !path.is_file() {
            return Err("index is not built yet".into());
        }
        let index = FileIndex::open(&path)?;
        let mut hits = index.search(query, limit)?;
        if hits.is_empty() && limit > 0 {
            // One adjacent transposition recovers common typos such as
            // "reprot" for "report".
            let trimmed = query.trim();
            let chars: Vec<char> = trimmed.chars().collect();
            let mut variants = Vec::new();
            for index in 0..chars.len().saturating_sub(1) {
                if chars[index] == chars[index + 1] {
                    continue;
                }
                let mut swapped = chars.clone();
                swapped.swap(index, index + 1);
                let candidate: String = swapped.into_iter().collect();
                if candidate.chars().count() >= 3 {
                    variants.push(candidate);
                }
                if variants.len() >= 4 {
                    break;
                }
            }
            for variant in variants {
                if let Ok(found) = index.search(&variant, limit)
                    && !found.is_empty()
                {
                    hits = found;
                    break;
                }
            }
        }
        if self.content_enabled
            && hits.len() < limit
            && let Ok(content_hits) = index.search_content(query, limit)
        {
            for hit in content_hits {
                if !hits
                    .iter()
                    .any(|existing| existing.record.path == hit.record.path)
                {
                    hits.push(hit);
                }
            }
            hits.sort_by_key(|hit| std::cmp::Reverse(hit.score));
            hits.truncate(limit);
        }
        Ok(hits)
    }

    fn to_result(&self, hit: &FileHit) -> LauncherResult {
        let record = &hit.record;
        let path_text = record.path.display().to_string();
        let kind_size = if record.is_dir {
            "Folder".to_string()
        } else {
            format_size(record.size)
        };
        let date = format_date(record.mtime);
        let subtitle = if date.is_empty() {
            format!(
                "{} · {kind_size}",
                short_path(&record.path, self.home.as_deref())
            )
        } else {
            format!(
                "{} · {kind_size} · {date}",
                short_path(&record.path, self.home.as_deref())
            )
        };
        LauncherResult {
            group: ResultGroup::Files,
            id: path_text.clone(),
            title: record.name.clone(),
            subtitle,
            icon: glyph_for(record).into(),
            origin_badge: if record.is_dir { "Folder" } else { "File" }.into(),
            primary_action: LauncherAction {
                id: "open".into(),
                label: "Open".into(),
                arguments: vec![path_text.clone()],
            },
            quick_actions: vec![
                LauncherAction {
                    id: "open-folder".into(),
                    label: "Open containing folder".into(),
                    arguments: vec![path_text.clone()],
                },
                LauncherAction {
                    id: "copy-path".into(),
                    label: "Copy path".into(),
                    arguments: vec![path_text.clone()],
                },
                LauncherAction {
                    id: "quick-look".into(),
                    label: "Quick Look".into(),
                    arguments: vec![path_text.clone()],
                },
                LauncherAction {
                    id: "rename".into(),
                    label: "Rename with ittai".into(),
                    arguments: vec![path_text.clone()],
                },
                LauncherAction {
                    id: "trash".into(),
                    label: "Move to Trash".into(),
                    arguments: vec![path_text],
                },
            ],
            score: hit.score,
        }
    }
}

impl ResultProvider for FilesProvider {
    fn query(&self, text: &str, limit: usize) -> Vec<LauncherResult> {
        let Ok(hits) = self.search(text, limit) else {
            return Vec::new();
        };
        hits.iter().map(|hit| self.to_result(hit)).collect()
    }
}

/// Open a file with the desktop default app.
pub fn open_path(path: &Path) -> Result<(), String> {
    let file = gio::File::for_path(path);
    let uri = file.uri();
    gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>)
        .map_err(|error| error.to_string())
}

/// Open the containing folder with the desktop file manager.
pub fn open_containing_folder(path: &Path) -> Result<(), String> {
    let folder = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    open_path(folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::IndexConfig;
    use crate::scan::build_index;
    use std::fs;

    #[test]
    fn file_rows_rank_downloads_and_accept_a_small_typo() {
        let dir = std::env::temp_dir().join(format!("ittai-index-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = dir.join("home");
        fs::create_dir_all(home.join("Documents")).unwrap();
        fs::create_dir_all(home.join("Downloads")).unwrap();
        fs::write(home.join("Documents/report.pdf"), b"%PDF-1.4").unwrap();
        fs::write(home.join("Downloads/report-final.pdf"), b"%PDF-1.4").unwrap();
        let index_dir = dir.join("index");
        let mut config = IndexConfig::new(&index_dir, vec![home.clone()]);
        config.excluded_paths.clear();
        build_index(&index_dir, &config, false).unwrap();
        let provider = FilesProvider::new(index_dir.clone()).with_home(Some(home.clone()));
        let results = provider.query("report", 10);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].group, ResultGroup::Files);
        assert!(results[0].id.contains("Downloads"), "{results:?}");
        assert!(results[0].subtitle.contains("~"), "{}", results[0].subtitle);
        let actions: Vec<&str> = results[0]
            .quick_actions
            .iter()
            .map(|action| action.id.as_str())
            .collect();
        assert_eq!(
            actions,
            vec!["open-folder", "copy-path", "quick-look", "rename", "trash"]
        );
        let typo = provider.query("reprot", 10);
        assert_eq!(typo.len(), 2, "{typo:?}");
        let missing = FilesProvider::new(dir.join("missing")).query("report", 10);
        assert!(missing.is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
