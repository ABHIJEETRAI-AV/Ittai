//! File operation plans: the model, validation and execution scheduling.
//! Building and validating a plan never touches the disk.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Maximum file name length in bytes on common Linux filesystems.
pub const MAX_NAME_BYTES: usize = 255;

/// One user-level file operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Operation {
    /// Rename a file or directory in its current folder.
    Rename {
        /// Source path.
        from: PathBuf,
        /// Destination path.
        to: PathBuf,
    },
    /// Move a file or directory, possibly to another folder or volume.
    Move {
        /// Source path.
        from: PathBuf,
        /// Destination path.
        to: PathBuf,
    },
    /// Move a file or directory to the Trash through gio.
    Trash {
        /// Path to send to the Trash.
        path: PathBuf,
    },
    /// Create a new folder. Existing folders are left as they are.
    CreateDir {
        /// Folder path to create.
        path: PathBuf,
    },
}

impl Operation {
    /// Source path that the operation consumes.
    pub fn source(&self) -> &Path {
        match self {
            Self::Rename { from, .. } | Self::Move { from, .. } => from,
            Self::Trash { path, .. } | Self::CreateDir { path } => path,
        }
    }

    /// Destination path for rename and move operations.
    pub fn destination(&self) -> Option<&Path> {
        match self {
            Self::Rename { to, .. } | Self::Move { to, .. } => Some(to),
            Self::CreateDir { path } => Some(path),
            Self::Trash { .. } => None,
        }
    }

    /// Short action label for previews.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Rename { .. } => "Rename",
            Self::Move { .. } => "Move",
            Self::Trash { .. } => "Move to Trash",
            Self::CreateDir { .. } => "Create folder",
        }
    }
}

/// A plan is a list of operations that can be previewed, applied and undone
/// as a whole.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// Operations in the order the user built them.
    pub operations: Vec<Operation>,
}

impl Plan {
    /// Create an empty plan.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an operation.
    pub fn push(&mut self, operation: Operation) {
        self.operations.push(operation);
    }

    /// Number of operations.
    pub fn len(&self) -> usize {
        self.operations.len()
    }

    /// True when the plan has no operations.
    pub fn is_empty(&self) -> bool {
        self.operations.is_empty()
    }

    /// Validate the plan without touching the disk.
    pub fn validate(&self) -> Vec<Issue> {
        validate_plan(self)
    }

    /// True when validation found at least one blocking issue.
    pub fn has_blocking_issues(&self) -> bool {
        self.validate().iter().any(|issue| issue.blocking)
    }
}

/// Kind of validation issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IssueKind {
    /// Source path does not exist.
    MissingSource,
    /// Source and destination are the same path.
    SamePath,
    /// Name is empty, invalid or longer than 255 bytes.
    InvalidName,
    /// Two operations write the same destination.
    Collision,
    /// Destination exists and no operation in the plan moves it away.
    DestinationExists,
    /// Destination folder is missing or not a directory.
    InvalidParent,
    /// Folder permissions do not allow the change.
    PermissionDenied,
    /// Move crosses filesystem boundaries; it will copy then Trash the source.
    CrossDevice,
    /// Rename changes only letter case; a temporary name is used.
    CaseOnlyRename,
    /// Source and destination overlap in a way that would move a folder into itself.
    RecursiveMove,
    /// The volume has no usable Trash folder.
    NoTrash,
}

/// One validation finding. Blocking issues prevent apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    /// Operation index, or None for a plan-wide issue.
    pub index: Option<usize>,
    /// True when apply must refuse the plan.
    pub blocking: bool,
    /// Issue category.
    pub kind: IssueKind,
    /// Human-readable message.
    pub message: String,
}

impl Issue {
    fn new(
        index: Option<usize>,
        blocking: bool,
        kind: IssueKind,
        message: impl Into<String>,
    ) -> Self {
        Self {
            index,
            blocking,
            kind,
            message: message.into(),
        }
    }
}

fn normalized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        normalized(path)
    } else {
        std::env::current_dir()
            .map(|dir| normalized(&dir.join(path)))
            .unwrap_or_else(|_| normalized(path))
    }
}

fn directory_writable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.is_dir() && metadata.permissions().mode() & 0o222 != 0
}

fn case_only_change(from: &Path, to: &Path) -> bool {
    let (Some(a), Some(b)) = (from.file_name(), to.file_name()) else {
        return false;
    };
    a != b && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn name_is_valid(path: &Path) -> Result<(), String> {
    let Some(name) = path.file_name() else {
        return Err("path has no file name".into());
    };
    let bytes = name.as_encoded_bytes();
    if bytes.is_empty() {
        return Err("file name is empty".into());
    }
    if bytes.len() > MAX_NAME_BYTES {
        return Err(format!(
            "file name is {} bytes; the limit is {MAX_NAME_BYTES}",
            bytes.len()
        ));
    }
    if bytes.contains(&0) || bytes.contains(&b'/') {
        return Err("file name contains invalid characters".into());
    }
    Ok(())
}

fn destination_inside_source(from: &Path, to: &Path) -> bool {
    let from = absolute(from);
    let to = absolute(to);
    to != from && to.starts_with(&from)
}

/// Validate a plan without changing anything on disk.
pub fn validate_plan(plan: &Plan) -> Vec<Issue> {
    let mut issues = Vec::new();
    let sources: HashSet<PathBuf> = plan
        .operations
        .iter()
        .filter(|operation| !matches!(operation, Operation::CreateDir { .. }))
        .map(|operation| absolute(operation.source()))
        .collect();
    let mut destinations: HashMap<PathBuf, usize> = HashMap::new();
    let planned_dirs: HashSet<PathBuf> = plan
        .operations
        .iter()
        .filter_map(|operation| match operation {
            Operation::CreateDir { path } => Some(absolute(path)),
            _ => None,
        })
        .collect();

    for (index, operation) in plan.operations.iter().enumerate() {
        match operation {
            Operation::CreateDir { path } => {
                if let Err(message) = name_is_valid(path) {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::InvalidName,
                        message,
                    ));
                }
                if let Ok(meta) = std::fs::symlink_metadata(path)
                    && !meta.is_dir()
                {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::DestinationExists,
                        format!("a file already exists at {}", path.display()),
                    ));
                }
                let parent = path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."));
                if !planned_dirs.contains(&absolute(parent)) {
                    match std::fs::metadata(parent) {
                        Ok(meta) if meta.is_dir() && directory_writable(&meta) => {}
                        Ok(meta) if meta.is_dir() => issues.push(Issue::new(
                            Some(index),
                            true,
                            IssueKind::PermissionDenied,
                            format!("no write permission in folder {}", parent.display()),
                        )),
                        Ok(_) => issues.push(Issue::new(
                            Some(index),
                            true,
                            IssueKind::InvalidParent,
                            format!("parent is not a folder: {}", parent.display()),
                        )),
                        Err(_) => issues.push(Issue::new(
                            Some(index),
                            true,
                            IssueKind::InvalidParent,
                            format!("parent folder does not exist: {}", parent.display()),
                        )),
                    }
                }
                if let Some(previous) = destinations.insert(absolute(path), index) {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::Collision,
                        format!(
                            "{} is also the destination of operation {}",
                            path.display(),
                            previous + 1
                        ),
                    ));
                }
            }
            Operation::Rename { from, to } | Operation::Move { from, to } => {
                let from_abs = absolute(from);
                let to_abs = absolute(to);
                if from_abs == to_abs {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::SamePath,
                        format!("{} and {} are the same path", from.display(), to.display()),
                    ));
                    continue;
                }
                if let Err(message) = name_is_valid(to) {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::InvalidName,
                        message,
                    ));
                }
                if destination_inside_source(from, to) {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::RecursiveMove,
                        format!(
                            "cannot move {} into its own subfolder {}",
                            from.display(),
                            to.display()
                        ),
                    ));
                }
                let source_meta = match std::fs::symlink_metadata(from) {
                    Ok(meta) => meta,
                    Err(_) => {
                        issues.push(Issue::new(
                            Some(index),
                            true,
                            IssueKind::MissingSource,
                            format!("source does not exist: {}", from.display()),
                        ));
                        continue;
                    }
                };
                let Some(parent) = to
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .or(Some(Path::new(".")))
                else {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::InvalidParent,
                        format!("destination has no parent folder: {}", to.display()),
                    ));
                    continue;
                };
                let parent_meta = if planned_dirs.contains(&absolute(parent)) {
                    // The folder is created by this plan: use the nearest
                    // existing ancestor for permission and device checks.
                    let mut ancestor = parent;
                    let mut found = None;
                    loop {
                        if let Ok(meta) = std::fs::metadata(ancestor)
                            && meta.is_dir()
                        {
                            found = Some(meta);
                            break;
                        }
                        match ancestor.parent() {
                            Some(next) if !next.as_os_str().is_empty() => ancestor = next,
                            _ => break,
                        }
                    }
                    match found {
                        Some(meta) => meta,
                        None => {
                            issues.push(Issue::new(
                                Some(index),
                                true,
                                IssueKind::InvalidParent,
                                format!("destination folder does not exist: {}", parent.display()),
                            ));
                            continue;
                        }
                    }
                } else {
                    match std::fs::metadata(parent) {
                        Ok(meta) if meta.is_dir() => meta,
                        Ok(_) => {
                            issues.push(Issue::new(
                                Some(index),
                                true,
                                IssueKind::InvalidParent,
                                format!("destination parent is not a folder: {}", parent.display()),
                            ));
                            continue;
                        }
                        Err(_) => {
                            issues.push(Issue::new(
                                Some(index),
                                true,
                                IssueKind::InvalidParent,
                                format!("destination folder does not exist: {}", parent.display()),
                            ));
                            continue;
                        }
                    }
                };
                if !directory_writable(&parent_meta) {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::PermissionDenied,
                        format!("no write permission in folder {}", parent.display()),
                    ));
                }
                if let Some(source_parent) =
                    from.parent().filter(|path| !path.as_os_str().is_empty())
                    && let Ok(meta) = std::fs::metadata(source_parent)
                    && !directory_writable(&meta)
                {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::PermissionDenied,
                        format!("no write permission in folder {}", source_parent.display()),
                    ));
                }
                {
                    use std::os::unix::fs::MetadataExt;
                    if source_meta.dev() != parent_meta.dev() {
                        issues.push(Issue::new(
                            Some(index),
                            false,
                            IssueKind::CrossDevice,
                            format!(
                                "{} is on another volume: it will be copied, then the source goes to the Trash",
                                from.display()
                            ),
                        ));
                    }
                }
                if case_only_change(from, to) {
                    issues.push(Issue::new(
                        Some(index),
                        false,
                        IssueKind::CaseOnlyRename,
                        format!(
                            "case-only rename: {} will use a temporary name",
                            to.display()
                        ),
                    ));
                }
                if let Some(previous) = destinations.insert(to_abs.clone(), index) {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::Collision,
                        format!(
                            "{} is also the destination of operation {}",
                            to.display(),
                            previous + 1
                        ),
                    ));
                }
                let destination_exists = std::fs::symlink_metadata(to).is_ok();
                if destination_exists && !case_only_change(from, to) && !sources.contains(&to_abs) {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::DestinationExists,
                        format!("destination already exists: {}", to.display()),
                    ));
                }
            }
            Operation::Trash { path } => {
                if std::fs::symlink_metadata(path).is_err() {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::MissingSource,
                        format!("source does not exist: {}", path.display()),
                    ));
                    continue;
                }
                if let Some(parent) = path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    && let Ok(meta) = std::fs::metadata(parent)
                    && !directory_writable(&meta)
                {
                    issues.push(Issue::new(
                        Some(index),
                        true,
                        IssueKind::PermissionDenied,
                        format!("no write permission in folder {}", parent.display()),
                    ));
                }
                if let Err(message) = crate::trash::trash_supported(path) {
                    issues.push(Issue::new(Some(index), true, IssueKind::NoTrash, message));
                }
            }
        }
    }
    issues
}

/// Physical step executed by apply and recorded in the undo journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduledStep {
    /// Rename or same-volume move.
    Rename { from: PathBuf, to: PathBuf },
    /// Copy across volumes. Undo sends the copy to the Trash.
    Copy { from: PathBuf, to: PathBuf },
    /// Move to Trash through gio.
    Trash { path: PathBuf },
    /// Create a folder; skipped when it already exists.
    CreateDir { path: PathBuf },
}

fn unique_temp_path(parent: &Path, reserved: &mut HashSet<PathBuf>, counter: &mut u64) -> PathBuf {
    loop {
        let candidate = parent.join(format!(".ittai-tmp-{}-{}", std::process::id(), *counter));
        *counter += 1;
        let absolute = absolute(&candidate);
        if !reserved.contains(&absolute) && std::fs::symlink_metadata(&candidate).is_err() {
            reserved.insert(absolute);
            return candidate;
        }
    }
}

/// Build the physical execution order. Swaps and cycles use temporary names,
/// moves into paths freed by other operations run after those operations, and
/// cross-volume moves become a copy followed by a Trash step.
///
/// The order is computed without touching the disk.
pub fn schedule_plan(plan: &Plan) -> Vec<ScheduledStep> {
    let mut steps = Vec::new();
    for operation in &plan.operations {
        if let Operation::CreateDir { path } = operation {
            steps.push(ScheduledStep::CreateDir { path: path.clone() });
        }
    }
    let mut pending: Vec<usize> = plan
        .operations
        .iter()
        .enumerate()
        .filter(|(_, operation)| !matches!(operation, Operation::CreateDir { .. }))
        .map(|(index, _)| index)
        .collect();
    let mut current: HashMap<usize, PathBuf> = pending
        .iter()
        .map(|&index| (index, plan.operations[index].source().to_path_buf()))
        .collect();
    let mut reserved: HashSet<PathBuf> = plan
        .operations
        .iter()
        .flat_map(|operation| {
            if matches!(operation, Operation::CreateDir { .. }) {
                return vec![absolute(operation.source())];
            }
            let mut paths = vec![absolute(operation.source())];
            if let Some(destination) = operation.destination() {
                paths.push(absolute(destination));
            }
            paths
        })
        .collect();
    let mut counter = 0u64;

    while !pending.is_empty() {
        // Run trash operations first when they free a path needed by a rename.
        let mut chosen: Option<usize> = None;
        for &index in &pending {
            let operation = &plan.operations[index];
            let target = operation.destination().map(absolute);
            let blocked = match &target {
                Some(target) => pending
                    .iter()
                    .any(|&other| other != index && absolute(&current[&other]) == *target),
                None => false,
            };
            if !blocked {
                // Prefer a Trash operation if another pending rename wants its path.
                let frees_needed = pending.iter().any(|&other| {
                    plan.operations[other]
                        .destination()
                        .map(absolute)
                        .is_some_and(|destination| destination == absolute(&current[&index]))
                });
                if operation.destination().is_none() && frees_needed {
                    chosen = Some(index);
                    break;
                }
                if chosen.is_none() {
                    chosen = Some(index);
                }
            }
        }
        if let Some(index) = chosen {
            pending.retain(|&item| item != index);
            let operation = &plan.operations[index];
            let from = current[&index].clone();
            match operation {
                Operation::Rename { to, .. } | Operation::Move { to, .. } => {
                    let from_abs = absolute(&from);
                    let to_abs = absolute(to);
                    let destination = to.clone();
                    let from_parent = from.parent().unwrap_or_else(|| Path::new("."));
                    let to_parent = to.parent().unwrap_or_else(|| Path::new("."));
                    let cross_device = match (
                        std::fs::symlink_metadata(&from),
                        std::fs::metadata(if to_parent.as_os_str().is_empty() {
                            Path::new(".")
                        } else {
                            to_parent
                        }),
                    ) {
                        (Ok(source_meta), Ok(parent_meta)) => {
                            use std::os::unix::fs::MetadataExt;
                            source_meta.dev() != parent_meta.dev()
                        }
                        _ => false,
                    };
                    if cross_device {
                        steps.push(ScheduledStep::Copy {
                            from: from.clone(),
                            to: destination.clone(),
                        });
                        steps.push(ScheduledStep::Trash { path: from });
                    } else if case_only_change(&from, &to_abs) {
                        let temp = unique_temp_path(from_parent, &mut reserved, &mut counter);
                        steps.push(ScheduledStep::Rename {
                            from: from.clone(),
                            to: temp.clone(),
                        });
                        let _ = from_abs;
                        steps.push(ScheduledStep::Rename {
                            from: temp,
                            to: destination.clone(),
                        });
                    } else {
                        steps.push(ScheduledStep::Rename {
                            from,
                            to: destination,
                        });
                    }
                }
                Operation::Trash { .. } => steps.push(ScheduledStep::Trash { path: from }),
                Operation::CreateDir { .. } => {}
            }
            continue;
        }
        // Every pending operation waits on a path held by another pending
        // operation: break the cycle with a temporary name.
        let index = pending[0];
        let operation = &plan.operations[index];
        let Some(destination) = operation.destination() else {
            // Trash operations never block, so this should not happen.
            pending.remove(0);
            continue;
        };
        let from = current[&index].clone();
        let from_parent = from.parent().unwrap_or_else(|| Path::new("."));
        let temp = unique_temp_path(from_parent, &mut reserved, &mut counter);
        steps.push(ScheduledStep::Rename {
            from: from.clone(),
            to: temp.clone(),
        });
        current.insert(index, temp);
        let _ = destination;
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("ittai-fileops-plan-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn validation_reports_missing_same_collision_and_long_names() {
        let dir = temp_dir("validate");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let missing = Plan {
            operations: vec![Operation::Rename {
                from: dir.join("missing.txt"),
                to: dir.join("x.txt"),
            }],
        };
        assert!(
            missing
                .validate()
                .iter()
                .any(|issue| issue.kind == IssueKind::MissingSource)
        );
        let same = Plan {
            operations: vec![Operation::Rename {
                from: a.clone(),
                to: a.clone(),
            }],
        };
        assert!(
            same.validate()
                .iter()
                .any(|issue| issue.kind == IssueKind::SamePath)
        );
        let exists = Plan {
            operations: vec![Operation::Rename {
                from: a.clone(),
                to: b.clone(),
            }],
        };
        assert!(
            exists
                .validate()
                .iter()
                .any(|issue| issue.kind == IssueKind::DestinationExists)
        );
        let collision = Plan {
            operations: vec![
                Operation::Move {
                    from: a.clone(),
                    to: dir.join("c.txt"),
                },
                Operation::Move {
                    from: b.clone(),
                    to: dir.join("c.txt"),
                },
            ],
        };
        assert!(
            collision
                .validate()
                .iter()
                .any(|issue| issue.kind == IssueKind::Collision)
        );
        let long_name = "x".repeat(300);
        let long = Plan {
            operations: vec![Operation::Rename {
                from: a.clone(),
                to: dir.join(long_name),
            }],
        };
        assert!(
            long.validate()
                .iter()
                .any(|issue| issue.kind == IssueKind::InvalidName)
        );
        let into_self = Plan {
            operations: vec![Operation::Move {
                from: dir.clone(),
                to: dir.join("sub").join("x"),
            }],
        };
        assert!(
            into_self
                .validate()
                .iter()
                .any(|issue| issue.kind == IssueKind::RecursiveMove)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn swaps_and_case_renames_are_valid_and_scheduled() {
        let dir = temp_dir("swap");
        let a = dir.join("a");
        let b = dir.join("b");
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let swap = Plan {
            operations: vec![
                Operation::Rename {
                    from: a.clone(),
                    to: b.clone(),
                },
                Operation::Rename {
                    from: b.clone(),
                    to: a.clone(),
                },
            ],
        };
        let issues = swap.validate();
        assert!(!issues.iter().any(|issue| issue.blocking), "{issues:?}");
        let steps = schedule_plan(&swap);
        assert_eq!(steps.len(), 3);
        let case_only = Plan {
            operations: vec![Operation::Rename {
                from: a.clone(),
                to: dir.join("A"),
            }],
        };
        let issues = case_only.validate();
        assert!(
            issues
                .iter()
                .any(|issue| issue.kind == IssueKind::CaseOnlyRename)
        );
        assert!(!issues.iter().any(|issue| issue.blocking));
        assert_eq!(schedule_plan(&case_only).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn permission_check_flags_read_only_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("perm");
        let locked = dir.join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let plan = Plan {
            operations: vec![Operation::Rename {
                from: dir.join("a.txt"),
                to: locked.join("a.txt"),
            }],
        };
        let issues = plan.validate();
        assert!(
            issues
                .iter()
                .any(|issue| issue.kind == IssueKind::PermissionDenied)
        );
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
