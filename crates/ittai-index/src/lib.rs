//! File index and launcher providers: apps, settings, files and answers.
//!
//! The index is local SQLite with an FTS5 trigram table. Builds write to a
//! temporary file and swap atomically. All queries run without GTK.

pub mod db;
pub mod model;
pub mod providers;
pub mod ranking;
pub mod scan;

pub use db::FileIndex;
pub use model::{
    BUILD_DB_NAME, BuildOutcome, DEFAULT_CONTENT_MAX_BYTES, DirTotals, FileHit, FileRecord,
    INDEX_DB_NAME, INDEX_DIR_NAME, IndexConfig, IndexStatus, PAUSE_FILE, STATUS_FILE,
};
pub use scan::{
    apply_file_changes, build_index, delta_scan, index_db_path, index_size_bytes, is_fresh,
    is_paused, open_index, read_status, set_paused, wipe_index, write_status,
};

use ittai_storage::Paths;

/// Resolve the default index directory from the process XDG paths.
pub fn default_index_dir() -> Result<std::path::PathBuf, String> {
    let paths = Paths::from_env().map_err(|error| error.to_string())?;
    Ok(paths.data_dir.join(INDEX_DIR_NAME))
}

/// Index directory used by tests or callers that already resolved paths.
pub fn index_dir_for(paths: &Paths) -> std::path::PathBuf {
    paths.data_dir.join(INDEX_DIR_NAME)
}

/// Build an index config from `[search]` settings and the home directory.
pub fn config_from_settings(
    index_dir: &std::path::Path,
    settings: &ittai_storage::SearchSettings,
    home: Option<&std::path::Path>,
) -> IndexConfig {
    let roots = if settings.include_folders.is_empty() {
        home.map(model::default_roots).unwrap_or_default()
    } else {
        settings.include_folders.clone()
    };
    let mut config = IndexConfig::new(index_dir, roots);
    config.excluded_paths = settings.exclude_folders.clone();
    config.content_roots = settings.content_folders.clone();
    config.content_max_bytes = settings.content_max_bytes.max(1024);
    config
}
