//! Trash helpers. Removal uses `gio::File::trash`, never unlink.

use std::path::{Path, PathBuf};

use gio::prelude::*;

fn uid() -> u32 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|text| {
            text.lines()
                .find(|line| line.starts_with("Uid:"))
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
        })
        .unwrap_or(0)
}

/// Home Trash directory from `$XDG_DATA_HOME/Trash` or `~/.local/share/Trash`.
pub fn home_trash() -> PathBuf {
    if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(data).join("Trash");
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join(".local/share/Trash")
}

fn nearest_existing_device(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    let mut current = Some(path);
    while let Some(candidate) = current {
        if let Ok(meta) = std::fs::metadata(candidate) {
            return Some(meta.dev());
        }
        current = candidate.parent();
    }
    None
}

fn topdir_trash(path: &Path) -> Option<PathBuf> {
    let user = uid().to_string();
    let mut current = path.parent();
    while let Some(candidate) = current {
        let shared = candidate.join(".Trash").join(&user);
        if shared.is_dir() {
            return Some(shared);
        }
        let private = candidate.join(format!(".Trash-{user}"));
        if private.is_dir() {
            return Some(private);
        }
        current = candidate.parent();
    }
    None
}

/// Check that the volume holding `path` has a usable Trash folder.
/// Returns a clear error when the volume has none.
pub fn trash_supported(path: &Path) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let Some(volume_dev) = nearest_existing_device(parent) else {
        return Err(format!("cannot find the volume for {}", path.display()));
    };
    let home = home_trash();
    if let Some(home_dev) = nearest_existing_device(&home)
        && home_dev == volume_dev
    {
        return Ok(());
    }
    if topdir_trash(path).is_some() {
        return Ok(());
    }
    Err(format!(
        "the volume holding {} has no Trash folder; ittai refuses to delete files there. Create .Trash-{} in the volume root or move the files manually.",
        path.display(),
        uid()
    ))
}

/// Move one path to the Trash through gio. Returns the trashed file path so
/// Undo can restore it.
pub fn trash_path(path: &Path) -> Result<PathBuf, String> {
    trash_supported(path)?;
    let absolute = std::path::absolute(path).map_err(|error| error.to_string())?;
    let file = gio::File::for_path(&absolute);
    file.trash(gio::Cancellable::NONE)
        .map_err(|error| format!("cannot move {} to the Trash: {error}", path.display()))?;
    find_trashed(&absolute).ok_or_else(|| {
        format!(
            "{} moved to the Trash, but its Trash entry could not be located for Undo",
            path.display()
        )
    })
}

fn percent_encode_path(path: &Path) -> String {
    let mut out = String::new();
    for byte in path.to_string_lossy().as_bytes() {
        let keep = byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~');
        if keep {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn trash_roots(path: &Path) -> Vec<PathBuf> {
    let mut roots = vec![home_trash()];
    if let Some(top) = topdir_trash(path)
        && !roots.contains(&top)
    {
        roots.push(top);
    }
    roots
}

/// Find the Trash copy of an original absolute path.
pub fn find_trashed(original: &Path) -> Option<PathBuf> {
    let encoded = percent_encode_path(original);
    let needle = format!("Path={encoded}");
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for root in trash_roots(original) {
        let info_dir = root.join("info");
        let files_dir = root.join("files");
        let Ok(entries) = std::fs::read_dir(&info_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let info_path = entry.path();
            if info_path.extension().and_then(|ext| ext.to_str()) != Some("trashinfo") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&info_path) else {
                continue;
            };
            if !text.lines().any(|line| line.trim_end() == needle) {
                continue;
            }
            let Some(file_name) = info_path.file_stem() else {
                continue;
            };
            let candidate = files_dir.join(file_name);
            if std::fs::symlink_metadata(&candidate).is_err() {
                continue;
            }
            let modified = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            if best.as_ref().is_none_or(|(time, _)| modified >= *time) {
                best = Some((modified, candidate));
            }
        }
    }
    best.map(|(_, path)| path)
}

/// Remove a stale `.trashinfo` sidecar after a file was restored from Trash.
fn remove_trash_info(trashed: &Path) {
    let Some(files_dir) = trashed.parent() else {
        return;
    };
    if files_dir.file_name().and_then(|name| name.to_str()) != Some("files") {
        return;
    }
    let Some(root) = files_dir.parent() else {
        return;
    };
    let Some(name) = trashed.file_name() else {
        return;
    };
    let mut info_name = name.to_os_string();
    info_name.push(".trashinfo");
    let _ = std::fs::remove_file(root.join("info").join(info_name));
}

/// Restore a trashed path to its original location.
pub fn restore_from_trash(trashed: &Path, original: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(original).is_ok() {
        return Err(format!("{} already exists", original.display()));
    }
    if std::fs::symlink_metadata(trashed).is_err() {
        return Err(format!("trashed copy is missing: {}", trashed.display()));
    }
    if let Some(parent) = original
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        && !parent.is_dir()
    {
        return Err(format!("original folder is missing: {}", parent.display()));
    }
    std::fs::rename(trashed, original).map_err(|error| {
        format!(
            "cannot restore {} from {}: {error}",
            original.display(),
            trashed.display()
        )
    })?;
    remove_trash_info(trashed);
    Ok(())
}
