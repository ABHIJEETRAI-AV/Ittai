//! Environment and command context. Tests build a context with temporary
//! XDG directories and a keyfile GSettings backend instead of touching the
//! real desktop.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::method::Target;

/// Everything the shortcut writers need from the process environment.
#[derive(Debug, Clone)]
pub struct ShortcutContext {
    /// Environment variables passed to child commands.
    pub env: HashMap<String, String>,
    /// Executable used in keybinding commands (normally the ittai binary).
    pub binary: String,
}

impl ShortcutContext {
    /// Read the current process environment and executable path.
    pub fn from_env() -> Self {
        let mut env = HashMap::new();
        for (key, value) in std::env::vars() {
            env.insert(key, value);
        }
        let binary = std::env::current_exe()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|_| "ittai".to_string());
        Self { env, binary }
    }

    /// Build a context with explicit variables and executable. Used by tests.
    pub fn with_env(env: HashMap<String, String>, binary: impl Into<String>) -> Self {
        Self {
            env,
            binary: binary.into(),
        }
    }

    /// Read an environment variable.
    pub fn var(&self, name: &str) -> Option<&str> {
        self.env
            .get(name)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }

    /// The user home directory.
    pub fn home(&self) -> Result<PathBuf, String> {
        self.var("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| "HOME is not set".to_string())
    }

    fn xdg_dir(&self, var: &str, fallback: &str) -> Result<PathBuf, String> {
        if let Some(value) = self.var(var) {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                return Ok(path);
            }
        }
        Ok(self.home()?.join(fallback))
    }

    /// `$XDG_CONFIG_HOME` or `~/.config`.
    pub fn config_home(&self) -> Result<PathBuf, String> {
        self.xdg_dir("XDG_CONFIG_HOME", ".config")
    }

    /// `$XDG_DATA_HOME` or `~/.local/share`.
    pub fn data_home(&self) -> Result<PathBuf, String> {
        self.xdg_dir("XDG_DATA_HOME", ".local/share")
    }

    /// Whether a program name resolves on the context PATH.
    pub fn find_on_path(&self, program: &str) -> Option<PathBuf> {
        let path = self.var("PATH")?;
        std::env::split_paths(path)
            .map(|dir| dir.join(program))
            .find(|candidate| candidate.is_file())
    }

    /// The command string bound to a target, for example
    /// `/path/to/ittai toggle` or `ittai toggle`.
    pub fn command(&self, target: Target) -> String {
        let executable = if self.binary.contains('/') {
            self.binary.clone()
        } else if let Some(found) = self.find_on_path(&self.binary) {
            found.to_string_lossy().into_owned()
        } else {
            self.binary.clone()
        };
        let quoted = shell_quote(&executable);
        format!("{quoted} {}", target.command_arg())
    }

    /// Run a program with arguments and return stdout on success.
    pub fn run(&self, program: &str, args: &[&str]) -> Result<String, String> {
        let output = self.output(program, args)?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(if stderr.is_empty() {
                format!("`{program}` exited with {}", output.status)
            } else {
                stderr
            })
        }
    }

    /// Run a program, ignoring its exit status, and return stdout.
    pub fn run_ignore_status(&self, program: &str, args: &[&str]) -> Result<String, String> {
        let output = self.output(program, args)?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    fn output(&self, program: &str, args: &[&str]) -> Result<std::process::Output, String> {
        let mut command = Command::new(program);
        command.args(args);
        command.env_clear();
        command.envs(&self.env);
        command.stdin(std::process::Stdio::null());
        command
            .output()
            .map_err(|error| format!("cannot run `{program}`: {error}"))
    }

    /// Path of a settings keyfile when the keyfile GSettings backend is used.
    pub fn gsettings_keyfile(&self) -> Option<PathBuf> {
        if self.var("GSETTINGS_BACKEND") != Some("keyfile") {
            return None;
        }
        let config = self.config_home().ok()?;
        Some(config.join("glib-2.0/settings/keyfile"))
    }
}

/// Quote a shell argument when it contains whitespace or special characters.
pub fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '@' | '+')
        })
    {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

/// Quote one argument for a desktop entry `Exec` key.
pub fn desktop_exec_arg(argument: &str) -> String {
    if !argument.is_empty()
        && argument.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '@' | '+')
        })
    {
        argument.to_string()
    } else {
        let escaped = argument.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }
}

/// A timestamped backup path next to `path`, for example
/// `config.bak-20261220-153045`.
pub fn backup_path(path: &Path) -> PathBuf {
    let stamp = backup_stamp();
    let base = path.as_os_str().to_string_lossy();
    let mut candidate = PathBuf::from(format!("{base}.bak-{stamp}"));
    let mut counter = 2;
    while candidate.exists() {
        candidate = PathBuf::from(format!("{base}.bak-{stamp}-{counter}"));
        counter += 1;
    }
    candidate
}

fn backup_stamp() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    // Convert to UTC date and time without a date crate.
    let days = seconds / 86_400;
    let time = seconds % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        time / 3600,
        (time % 3600) / 60,
        time % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use std::fs;

    pub fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ittai-shortcuts-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub fn test_context(root: &Path) -> ShortcutContext {
        let mut env = HashMap::new();
        env.insert("HOME".into(), root.display().to_string());
        env.insert(
            "XDG_CONFIG_HOME".into(),
            root.join("config").display().to_string(),
        );
        env.insert(
            "XDG_DATA_HOME".into(),
            root.join("data").display().to_string(),
        );
        env.insert("PATH".into(), std::env::var("PATH").unwrap_or_default());
        ShortcutContext::with_env(env, "ittai")
    }
}
