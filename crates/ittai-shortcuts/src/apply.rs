//! Native desktop writers, config-file writers, existence checks and removal.
//!
//! Every writer touches only the entry ittai created. Config-file writers make
//! a timestamped backup before they change a file.

use std::fs;
use std::path::{Path, PathBuf};

use crate::combo::Combo;
use crate::conflicts::{format_gvariant_strings, parse_gvariant_strings};
use crate::context::{ShortcutContext, backup_path, desktop_exec_arg};
use crate::desktop::DesktopKind;
use crate::method::{Method, Target};

/// Result of installing a shortcut with one method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedEntry {
    /// Method that installed the shortcut.
    pub method: Method,
    /// Created entry id or path, stored in settings.
    pub entry_id: String,
    /// Canonical binding that was installed.
    pub binding: String,
    /// Extra plain detail, for example the backup path.
    pub detail: String,
}

/// Compositor config files that ittai can append one line to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigKind {
    /// Sway config file.
    Sway,
    /// Hyprland config file.
    Hyprland,
    /// i3 config file.
    I3,
}

impl ConfigKind {
    /// Map a method to a config kind.
    pub fn from_method(method: Method) -> Option<Self> {
        match method {
            Method::Sway => Some(Self::Sway),
            Method::Hyprland => Some(Self::Hyprland),
            Method::I3 => Some(Self::I3),
            _ => None,
        }
    }

    /// Map a config kind to its method.
    pub fn method(self) -> Method {
        match self {
            Self::Sway => Method::Sway,
            Self::Hyprland => Method::Hyprland,
            Self::I3 => Method::I3,
        }
    }
}

/// Path of the compositor config file.
pub fn config_file(kind: ConfigKind, ctx: &ShortcutContext) -> Result<PathBuf, String> {
    let config_home = ctx.config_home()?;
    Ok(match kind {
        ConfigKind::Sway => config_home.join("sway/config"),
        ConfigKind::Hyprland => config_home.join("hypr/hyprland.conf"),
        ConfigKind::I3 => config_home.join("i3/config"),
    })
}

/// The exact binding line for a compositor config file.
pub fn config_exact_line(
    kind: ConfigKind,
    target: Target,
    combo: &Combo,
    ctx: &ShortcutContext,
) -> String {
    let command = ctx.command(target);
    match kind {
        ConfigKind::Sway => format!("bindsym {} exec {command}", combo.sway_binding()),
        ConfigKind::I3 => {
            format!(
                "bindsym {} exec --no-startup-id {command}",
                combo.i3_binding()
            )
        }
        ConfigKind::Hyprland => {
            format!("bind = {}, exec, {command}", combo.hyprland_fields())
        }
    }
}

fn marker_line(target: Target) -> String {
    format!("# ittai shortcut {}", target.entry_id())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let temp = path.with_file_name(format!(".{file_name}.ittai-tmp-{}", std::process::id()));
    fs::write(&temp, bytes).map_err(|error| format!("cannot write {}: {error}", temp.display()))?;
    fs::rename(&temp, path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("cannot replace {}: {error}", path.display())
    })
}

fn reload_compositor(kind: ConfigKind, ctx: &ShortcutContext) {
    let (program, args): (&str, &[&str]) = match kind {
        ConfigKind::Sway => ("swaymsg", &["reload"]),
        ConfigKind::I3 => ("i3-msg", &["reload"]),
        ConfigKind::Hyprland => ("hyprctl", &["reload"]),
    };
    if ctx.find_on_path(program).is_some() {
        let _ = ctx.run_ignore_status(program, args);
    }
}

fn restart_kde_cache(ctx: &ShortcutContext) {
    for program in ["kbuildsycoca6", "kbuildsycoca5"] {
        if ctx.find_on_path(program).is_some() {
            let _ = ctx.run_ignore_status(program, &["--noincremental"]);
            break;
        }
    }
}

/// Append one marked line to a compositor config. Makes a timestamped backup
/// first and reloads the compositor when its tool is available.
pub fn add_config_line(
    kind: ConfigKind,
    target: Target,
    combo: &Combo,
    ctx: &ShortcutContext,
) -> Result<AppliedEntry, String> {
    let path = config_file(kind, ctx)?;
    let existing = match fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    let marker = marker_line(target);
    let line = config_exact_line(kind, target, combo, ctx);
    let mut text = existing
        .as_ref()
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .unwrap_or_default();
    if text.lines().any(|candidate| candidate.trim() == marker) {
        remove_config_block_in_text(&mut text, &marker);
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&marker);
    text.push('\n');
    text.push_str(&line);
    text.push('\n');
    let backup = if let Some(bytes) = &existing {
        let backup = backup_path(&path);
        fs::write(&backup, bytes)
            .map_err(|error| format!("cannot write backup {}: {error}", backup.display()))?;
        Some(backup)
    } else {
        None
    };
    write_atomic(&path, text.as_bytes())?;
    reload_compositor(kind, ctx);
    Ok(AppliedEntry {
        method: kind.method(),
        entry_id: target.entry_id().to_string(),
        binding: combo.display(),
        detail: backup
            .map(|backup| format!("Backup saved to {}", backup.display()))
            .unwrap_or_else(|| format!("Created {}", path.display())),
    })
}

fn remove_config_block_in_text(text: &mut String, marker: &str) -> bool {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut start = None;
    for (index, line) in lines.iter().enumerate() {
        if line.trim() == marker {
            start = Some(index);
            break;
        }
    }
    let Some(start) = start else {
        return false;
    };
    let mut end = start + 1;
    if end < lines.len() {
        let next = lines[end];
        if !next.trim_start().starts_with('#')
            && !next.trim().is_empty()
            && (next.contains("bindsym ") || next.contains("bind ="))
        {
            end += 1;
        }
    }
    let mut result = String::with_capacity(text.len());
    for (index, line) in lines.iter().enumerate() {
        if index < start || index >= end {
            result.push_str(line);
        }
    }
    *text = result;
    true
}

/// Whether the marked config block still exists.
pub fn config_line_exists(
    kind: ConfigKind,
    target: Target,
    combo: &Combo,
    ctx: &ShortcutContext,
) -> Result<bool, String> {
    let path = config_file(kind, ctx)?;
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(false);
    };
    let marker = marker_line(target);
    let line = config_exact_line(kind, target, combo, ctx);
    let has_marker = text.lines().any(|candidate| candidate.trim() == marker);
    let has_line = text.lines().any(|candidate| candidate.trim() == line);
    Ok(has_marker && has_line)
}

/// Remove only the marked line ittai appended to a compositor config.
pub fn remove_config_line(
    kind: ConfigKind,
    target: Target,
    ctx: &ShortcutContext,
) -> Result<bool, String> {
    let path = config_file(kind, ctx)?;
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(false);
    };
    let marker = marker_line(target);
    let mut updated = text;
    let removed = remove_config_block_in_text(&mut updated, &marker);
    if removed {
        write_atomic(&path, updated.as_bytes())?;
        reload_compositor(kind, ctx);
    }
    Ok(removed)
}

fn gsettings_get(ctx: &ShortcutContext, schema: &str, key: &str) -> Result<String, String> {
    ctx.run_ignore_status("gsettings", &["get", schema, key])
}

fn gsettings_set(
    ctx: &ShortcutContext,
    schema: &str,
    key: &str,
    value: &str,
) -> Result<(), String> {
    ctx.run("gsettings", &["set", schema, key, value])
        .map(|_| ())
}

fn gsettings_reset(ctx: &ShortcutContext, schema: &str, key: &str) -> Result<(), String> {
    ctx.run("gsettings", &["reset", schema, key]).map(|_| ())
}

fn keyfile_group_for_schema(schema: &str) -> Option<String> {
    let (_, path) = schema.split_once(':')?;
    Some(path.trim_matches('/').to_string())
}

/// The keyfile backend leaves an empty group behind after `gsettings reset`.
/// Remove that empty group so apply followed by remove restores the exact
/// file bytes in tests and isolated profiles.
fn prune_empty_keyfile_group(ctx: &ShortcutContext, schema: &str) {
    let Some(path) = ctx.gsettings_keyfile() else {
        return;
    };
    let Some(group) = keyfile_group_for_schema(schema) else {
        return;
    };
    let Ok(text) = fs::read_to_string(&path) else {
        return;
    };
    let header = format!("[{group}]");
    let Some(position) = text.find(&header) else {
        return;
    };
    let body_start = position + header.len();
    let next_header = text[body_start..]
        .find("\n[")
        .map(|offset| body_start + offset + 1);
    let end = next_header.unwrap_or(text.len());
    let body = &text[body_start..end];
    if !body.trim().is_empty() {
        return;
    }
    let mut start = position;
    if start > 0 {
        // Drop the blank separator line before the section.
        start -= 1;
    }
    let mut updated = String::with_capacity(text.len());
    updated.push_str(&text[..start]);
    updated.push_str(&text[end..]);
    let _ = fs::write(&path, updated);
}

fn gnome_entry_path(
    base_id: &str,
    existing: &[String],
    target: Target,
    ctx: &ShortcutContext,
) -> String {
    let schema_base = "org.gnome.settings-daemon.plugins.media-keys";
    for suffix in 0..10 {
        let id = if suffix == 0 {
            base_id.to_string()
        } else {
            format!("{base_id}-{suffix}")
        };
        let path =
            format!("/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/{id}/");
        if !existing.contains(&path) {
            return path;
        }
        let schema = format!("{schema_base}.custom-keybinding:{path}");
        let name = gsettings_get(ctx, &schema, "name")
            .map(|value| {
                parse_gvariant_strings(&value)
                    .into_iter()
                    .next()
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        if name == target.name() || name == "ittai" {
            return path;
        }
    }
    format!(
        "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/{base_id}-{}",
        std::process::id()
    )
}

fn apply_gnome(
    target: Target,
    combo: &Combo,
    ctx: &ShortcutContext,
) -> Result<AppliedEntry, String> {
    let schema = "org.gnome.settings-daemon.plugins.media-keys";
    let list_raw = gsettings_get(ctx, schema, "custom-keybindings")?;
    let mut paths = parse_gvariant_strings(&list_raw);
    let path = gnome_entry_path(target.entry_id(), &paths, target, ctx);
    if !paths.contains(&path) {
        paths.push(path.clone());
        gsettings_set(
            ctx,
            schema,
            "custom-keybindings",
            &format_gvariant_strings(&paths),
        )?;
    }
    let child = format!("{schema}.custom-keybinding:{path}");
    gsettings_set(ctx, &child, "name", &format!("'{}'", target.name()))?;
    gsettings_set(
        ctx,
        &child,
        "command",
        &format!("'{}'", ctx.command(target)),
    )?;
    gsettings_set(
        ctx,
        &child,
        "binding",
        &format!("'{}'", combo.gtk_accel(false)),
    )?;
    Ok(AppliedEntry {
        method: Method::Gnome,
        entry_id: path,
        binding: combo.display(),
        detail: String::new(),
    })
}

fn gnome_exists(combo: &Combo, entry_id: &str, ctx: &ShortcutContext) -> Result<bool, String> {
    let schema = "org.gnome.settings-daemon.plugins.media-keys";
    if entry_id.is_empty() {
        return Ok(false);
    }
    let list = parse_gvariant_strings(&gsettings_get(ctx, schema, "custom-keybindings")?);
    if !list.iter().any(|path| path == entry_id) {
        return Ok(false);
    }
    let child = format!("{schema}.custom-keybinding:{entry_id}");
    let binding = gsettings_get(ctx, &child, "binding")?;
    let stored = parse_gvariant_strings(&binding)
        .into_iter()
        .next()
        .unwrap_or_default();
    Ok(stored == combo.gtk_accel(false))
}

fn remove_gnome(entry_id: &str, ctx: &ShortcutContext) -> Result<bool, String> {
    let schema = "org.gnome.settings-daemon.plugins.media-keys";
    if entry_id.is_empty() {
        return Ok(false);
    }
    let mut paths = parse_gvariant_strings(&gsettings_get(ctx, schema, "custom-keybindings")?);
    let before = paths.len();
    paths.retain(|path| path != entry_id);
    let removed = paths.len() != before;
    if removed {
        gsettings_set(
            ctx,
            schema,
            "custom-keybindings",
            &format_gvariant_strings(&paths),
        )?;
    }
    let child = format!("{schema}.custom-keybinding:{entry_id}");
    for key in ["name", "command", "binding"] {
        let _ = gsettings_reset(ctx, &child, key);
    }
    prune_empty_keyfile_group(ctx, &child);
    Ok(removed)
}

const CINNAMON_PARENT: &str = "org.cinnamon.desktop.keybindings";
const CINNAMON_CHILD: &str = "org.cinnamon.desktop.keybindings.custom-keybinding";

fn cinnamon_path(id: &str) -> String {
    format!("/org/cinnamon/desktop/keybindings/custom-keybindings/{id}/")
}

fn apply_cinnamon(
    target: Target,
    combo: &Combo,
    ctx: &ShortcutContext,
) -> Result<AppliedEntry, String> {
    let mut list = parse_gvariant_strings(&gsettings_get(ctx, CINNAMON_PARENT, "custom-list")?);
    let id = target.entry_id().to_string();
    if !list.contains(&id) {
        list.push(id.clone());
        gsettings_set(
            ctx,
            CINNAMON_PARENT,
            "custom-list",
            &format_gvariant_strings(&list),
        )?;
    }
    let child = format!("{CINNAMON_CHILD}:{}", cinnamon_path(&id));
    gsettings_set(ctx, &child, "name", &format!("'{}'", target.name()))?;
    gsettings_set(
        ctx,
        &child,
        "command",
        &format!("'{}'", ctx.command(target)),
    )?;
    gsettings_set(
        ctx,
        &child,
        "binding",
        &format_gvariant_strings(&[combo.gtk_accel(false)]),
    )?;
    Ok(AppliedEntry {
        method: Method::Cinnamon,
        entry_id: id,
        binding: combo.display(),
        detail: String::new(),
    })
}

fn cinnamon_exists(combo: &Combo, entry_id: &str, ctx: &ShortcutContext) -> Result<bool, String> {
    if entry_id.is_empty() {
        return Ok(false);
    }
    let list = parse_gvariant_strings(&gsettings_get(ctx, CINNAMON_PARENT, "custom-list")?);
    if !list.iter().any(|id| id == entry_id) {
        return Ok(false);
    }
    let child = format!("{CINNAMON_CHILD}:{}", cinnamon_path(entry_id));
    let binding = gsettings_get(ctx, &child, "binding")?;
    let stored = parse_gvariant_strings(&binding)
        .into_iter()
        .next()
        .unwrap_or_default();
    Ok(stored == combo.gtk_accel(false))
}

fn remove_cinnamon(entry_id: &str, ctx: &ShortcutContext) -> Result<bool, String> {
    if entry_id.is_empty() {
        return Ok(false);
    }
    let mut list = parse_gvariant_strings(&gsettings_get(ctx, CINNAMON_PARENT, "custom-list")?);
    let before = list.len();
    list.retain(|id| id != entry_id);
    let removed = list.len() != before;
    if removed {
        gsettings_set(
            ctx,
            CINNAMON_PARENT,
            "custom-list",
            &format_gvariant_strings(&list),
        )?;
    }
    let child = format!("{CINNAMON_CHILD}:{}", cinnamon_path(entry_id));
    for key in ["name", "command", "binding"] {
        let _ = gsettings_reset(ctx, &child, key);
    }
    prune_empty_keyfile_group(ctx, &child);
    Ok(removed)
}

const MATE_SCHEMA: &str = "org.mate.control-center.keybinding";

fn mate_path(entry_id: &str) -> String {
    if entry_id.starts_with('/') {
        entry_id.to_string()
    } else {
        format!("/org/mate/desktop/keybindings/{entry_id}/")
    }
}

fn apply_mate(
    target: Target,
    combo: &Combo,
    ctx: &ShortcutContext,
) -> Result<AppliedEntry, String> {
    let path = mate_path(target.entry_id());
    let child = format!("{MATE_SCHEMA}:{path}");
    gsettings_set(ctx, &child, "name", &format!("'{}'", target.name()))?;
    gsettings_set(ctx, &child, "action", &format!("'{}'", ctx.command(target)))?;
    gsettings_set(
        ctx,
        &child,
        "binding",
        &format!("'{}'", combo.gtk_accel(true)),
    )?;
    Ok(AppliedEntry {
        method: Method::Mate,
        entry_id: path,
        binding: combo.display(),
        detail: String::new(),
    })
}

fn mate_exists(combo: &Combo, entry_id: &str, ctx: &ShortcutContext) -> Result<bool, String> {
    if entry_id.is_empty() {
        return Ok(false);
    }
    let child = format!("{MATE_SCHEMA}:{}", mate_path(entry_id));
    let binding = gsettings_get(ctx, &child, "binding")?;
    let stored = parse_gvariant_strings(&binding)
        .into_iter()
        .next()
        .unwrap_or_default();
    Ok(stored == combo.gtk_accel(true))
}

fn remove_mate(entry_id: &str, ctx: &ShortcutContext) -> Result<bool, String> {
    if entry_id.is_empty() {
        return Ok(false);
    }
    let child = format!("{MATE_SCHEMA}:{}", mate_path(entry_id));
    let existed = mate_exists_any(&child, ctx);
    for key in ["name", "action", "binding"] {
        let _ = gsettings_reset(ctx, &child, key);
    }
    prune_empty_keyfile_group(ctx, &child);
    Ok(existed)
}

fn mate_exists_any(schema: &str, ctx: &ShortcutContext) -> bool {
    gsettings_get(ctx, schema, "binding")
        .map(|value| !parse_gvariant_strings(&value).is_empty())
        .unwrap_or(false)
}

fn kde_entry_id(target: Target) -> String {
    format!("{}.desktop", target.entry_id())
}

fn kde_section_lines(target: Target, combo: &Combo, ctx: &ShortcutContext) -> Vec<String> {
    vec![
        format!("_k_friendly_name={}", target.name()),
        format!("_launch={},none,{}", combo.kde(), ctx.command(target)),
    ]
}

fn upsert_ini_section(text: &str, section: &str, lines: &[String]) -> (String, bool) {
    let header = format!("[{section}]");
    let block = format!("{header}\n{}\n", lines.join("\n"));
    if let Some(start) = find_ini_section(text, section) {
        let end = ini_section_end(text, start, header.len());
        let mut updated = String::with_capacity(text.len());
        updated.push_str(&text[..start]);
        updated.push_str(&block);
        updated.push_str(&text[end..]);
        return (updated, false);
    }
    let mut updated = text.to_string();
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&block);
    (updated, text.is_empty())
}

fn find_ini_section(text: &str, section: &str) -> Option<usize> {
    let header = format!("[{section}]");
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        if line.trim() == header {
            return Some(offset);
        }
        offset += line.len();
    }
    None
}

fn ini_section_end(text: &str, start: usize, header_len: usize) -> usize {
    let body_start = start + header_len;
    let rest = &text[body_start..];
    if let Some(relative) = rest.find("\n[") {
        body_start + relative + 1
    } else {
        text.len()
    }
}

fn remove_ini_section(text: &str, section: &str) -> (String, bool) {
    let header = format!("[{section}]");
    let Some(start) = find_ini_section(text, section) else {
        return (text.to_string(), false);
    };
    let end = ini_section_end(text, start, header.len());
    let mut updated = String::with_capacity(text.len());
    updated.push_str(&text[..start]);
    updated.push_str(&text[end..]);
    (updated, true)
}

fn apply_kde(target: Target, combo: &Combo, ctx: &ShortcutContext) -> Result<AppliedEntry, String> {
    let entry_id = kde_entry_id(target);
    let desktop_path = ctx.data_home()?.join("applications").join(&entry_id);
    let exec = format!(
        "{} {}",
        desktop_exec_arg(&ctx.binary),
        desktop_exec_arg(target.command_arg())
    );
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nName={}\nExec={}\nNoDisplay=true\nStartupNotify=false\nX-KDE-GlobalAccel-CommandShortcut=true\n",
        target.name(),
        exec
    );
    write_atomic(&desktop_path, desktop.as_bytes())?;

    let config_path = ctx.config_home()?.join("kglobalshortcutsrc");
    let existing = fs::read_to_string(&config_path).unwrap_or_default();
    let (updated, _) =
        upsert_ini_section(&existing, &entry_id, &kde_section_lines(target, combo, ctx));
    write_atomic(&config_path, updated.as_bytes())?;
    restart_kde_cache(ctx);
    Ok(AppliedEntry {
        method: Method::Kde,
        entry_id,
        binding: combo.display(),
        detail: String::new(),
    })
}

fn kde_exists(combo: &Combo, entry_id: &str, ctx: &ShortcutContext) -> Result<bool, String> {
    if entry_id.is_empty() {
        return Ok(false);
    }
    let desktop_path = ctx.data_home()?.join("applications").join(entry_id);
    if !desktop_path.is_file() {
        return Ok(false);
    }
    let config_path = ctx.config_home()?.join("kglobalshortcutsrc");
    let Ok(text) = fs::read_to_string(config_path) else {
        return Ok(false);
    };
    let Some(start) = find_ini_section(&text, entry_id) else {
        return Ok(false);
    };
    let end = ini_section_end(&text, start, entry_id.len() + 2);
    let section = &text[start..end];
    let active = section.lines().find_map(|line| {
        line.trim()
            .strip_prefix("_launch=")
            .map(|value| value.split(',').next().unwrap_or("").trim())
    });
    Ok(active == Some(combo.kde().as_str()))
}

fn remove_kde(entry_id: &str, ctx: &ShortcutContext) -> Result<bool, String> {
    if entry_id.is_empty() {
        return Ok(false);
    }
    let config_path = ctx.config_home()?.join("kglobalshortcutsrc");
    let mut removed = false;
    if let Ok(text) = fs::read_to_string(&config_path) {
        let (updated, changed) = remove_ini_section(&text, entry_id);
        if changed {
            write_atomic(&config_path, updated.as_bytes())?;
            removed = true;
        }
    }
    let desktop_path = ctx.data_home()?.join("applications").join(entry_id);
    if desktop_path.exists() {
        fs::remove_file(&desktop_path)
            .map_err(|error| format!("cannot remove {}: {error}", desktop_path.display()))?;
        removed = true;
        restart_kde_cache(ctx);
    }
    Ok(removed)
}

fn apply_xfce(
    target: Target,
    combo: &Combo,
    ctx: &ShortcutContext,
) -> Result<AppliedEntry, String> {
    if ctx.find_on_path("xfconf-query").is_none() {
        return Err("xfconf-query was not found".into());
    }
    let property = combo.xfconf_property();
    let command = ctx.command(target);
    let current = ctx
        .run_ignore_status(
            "xfconf-query",
            &["-c", "xfce4-keyboard-shortcuts", "-p", &property],
        )
        .unwrap_or_default()
        .trim()
        .to_string();
    if !current.is_empty() && current != command {
        return Err(format!(
            "XFCE already uses {property} for `{current}`; choose a free combination"
        ));
    }
    if current != command {
        if current.is_empty() {
            ctx.run(
                "xfconf-query",
                &[
                    "-c",
                    "xfce4-keyboard-shortcuts",
                    "-p",
                    &property,
                    "-n",
                    "-t",
                    "string",
                    "-s",
                    &command,
                ],
            )?;
        } else {
            ctx.run(
                "xfconf-query",
                &[
                    "-c",
                    "xfce4-keyboard-shortcuts",
                    "-p",
                    &property,
                    "-s",
                    &command,
                ],
            )?;
        }
    }
    Ok(AppliedEntry {
        method: Method::Xfce,
        entry_id: property,
        binding: combo.display(),
        detail: String::new(),
    })
}

fn xfce_exists(entry_id: &str, target: Target, ctx: &ShortcutContext) -> bool {
    if entry_id.is_empty() {
        return false;
    }
    ctx.run_ignore_status(
        "xfconf-query",
        &["-c", "xfce4-keyboard-shortcuts", "-p", entry_id],
    )
    .map(|value| value.trim() == ctx.command(target))
    .unwrap_or(false)
}

fn remove_xfce(entry_id: &str, target: Target, ctx: &ShortcutContext) -> Result<bool, String> {
    if entry_id.is_empty() {
        return Ok(false);
    }
    let current = ctx
        .run_ignore_status(
            "xfconf-query",
            &["-c", "xfce4-keyboard-shortcuts", "-p", entry_id],
        )
        .unwrap_or_default();
    if current.trim() != ctx.command(target) {
        return Ok(false);
    }
    ctx.run_ignore_status(
        "xfconf-query",
        &["-c", "xfce4-keyboard-shortcuts", "-p", entry_id, "-r"],
    )?;
    Ok(true)
}

/// Install a native or config-file shortcut using the matching writer.
pub fn apply_native(
    desktop: DesktopKind,
    target: Target,
    combo: &Combo,
    ctx: &ShortcutContext,
) -> Result<AppliedEntry, String> {
    match desktop.native_method() {
        Some(Method::Gnome) => apply_gnome(target, combo, ctx),
        Some(Method::Cinnamon) => apply_cinnamon(target, combo, ctx),
        Some(Method::Mate) => apply_mate(target, combo, ctx),
        Some(Method::Kde) => apply_kde(target, combo, ctx),
        Some(Method::Xfce) => apply_xfce(target, combo, ctx),
        _ => Err("this desktop has no native keybinding writer".into()),
    }
}

/// Check that a binding created by `method` still exists.
pub fn binding_exists(
    method: Method,
    target: Target,
    combo: &Combo,
    entry_id: &str,
    ctx: &ShortcutContext,
) -> Result<bool, String> {
    match method {
        Method::Gnome => gnome_exists(combo, entry_id, ctx),
        Method::Cinnamon => cinnamon_exists(combo, entry_id, ctx),
        Method::Mate => mate_exists(combo, entry_id, ctx),
        Method::Kde => kde_exists(combo, entry_id, ctx),
        Method::Xfce => Ok(xfce_exists(entry_id, target, ctx)),
        method if method.is_config_file() => {
            let Some(kind) = ConfigKind::from_method(method) else {
                return Ok(false);
            };
            config_line_exists(kind, target, combo, ctx)
        }
        _ => Ok(false),
    }
}

/// Remove a binding created by `method`. Only touches the stored entry.
pub fn remove_binding(
    method: Method,
    target: Target,
    entry_id: &str,
    ctx: &ShortcutContext,
) -> Result<bool, String> {
    match method {
        Method::Gnome => remove_gnome(entry_id, ctx),
        Method::Cinnamon => remove_cinnamon(entry_id, ctx),
        Method::Mate => remove_mate(entry_id, ctx),
        Method::Kde => remove_kde(entry_id, ctx),
        Method::Xfce => remove_xfce(entry_id, target, ctx),
        method if method.is_config_file() => {
            let Some(kind) = ConfigKind::from_method(method) else {
                return Ok(false);
            };
            remove_config_line(kind, target, ctx)
        }
        _ => Ok(false),
    }
}

/// One copyable manual step shown only when every automatic method failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManualStep {
    /// Short step title.
    pub title: String,
    /// Exact text to copy.
    pub text: String,
}

fn quote_gvariant_string(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// Build exact manual binding instructions for the detected desktop.
pub fn manual_steps(
    desktop: DesktopKind,
    target: Target,
    combo: &Combo,
    ctx: &ShortcutContext,
) -> Vec<ManualStep> {
    let command = ctx.command(target);
    match desktop {
        DesktopKind::Gnome => {
            let schema = "org.gnome.settings-daemon.plugins.media-keys";
            let mut paths = ctx
                .run_ignore_status("gsettings", &["get", schema, "custom-keybindings"])
                .map(|value| parse_gvariant_strings(&value))
                .unwrap_or_default();
            let path = format!(
                "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/{}/",
                target.entry_id()
            );
            if !paths.contains(&path) {
                paths.push(path.clone());
            }
            let list = format_gvariant_strings(&paths);
            let child = format!("{schema}.custom-keybinding:{path}");
            let text = format!(
                "gsettings set {schema} custom-keybindings \"{list}\"\ngsettings set {child} name {}\ngsettings set {child} command {}\ngsettings set {child} binding {}",
                quote_gvariant_string(child_suffix_name(target)),
                quote_gvariant_string(&command),
                quote_gvariant_string(&combo.gtk_accel(false)),
            );
            vec![ManualStep {
                title: "GNOME: run these commands".into(),
                text,
            }]
        }
        DesktopKind::Cinnamon => {
            let id = target.entry_id();
            let child = format!("{CINNAMON_CHILD}:{}", cinnamon_path(id));
            let current = ctx
                .run_ignore_status("gsettings", &["get", CINNAMON_PARENT, "custom-list"])
                .map(|value| parse_gvariant_strings(&value))
                .unwrap_or_default();
            let mut list = current;
            if !list.iter().any(|item| item == id) {
                list.push(id.to_string());
            }
            let text = format!(
                "gsettings set {CINNAMON_PARENT} custom-list \"{}\"\ngsettings set {child} name {}\ngsettings set {child} command {}\ngsettings set {child} binding \"{}\"",
                format_gvariant_strings(&list),
                quote_gvariant_string(target.name()),
                quote_gvariant_string(&command),
                format_gvariant_strings(&[combo.gtk_accel(false)]),
            );
            vec![ManualStep {
                title: "Cinnamon: run these commands".into(),
                text,
            }]
        }
        DesktopKind::Mate => {
            let child = format!("{MATE_SCHEMA}:{}", mate_path(target.entry_id()));
            let text = format!(
                "gsettings set {child} name {}\ngsettings set {child} action {}\ngsettings set {child} binding {}",
                quote_gvariant_string(target.name()),
                quote_gvariant_string(&command),
                quote_gvariant_string(&combo.gtk_accel(true)),
            );
            vec![ManualStep {
                title: "MATE: run these commands".into(),
                text,
            }]
        }
        DesktopKind::Kde => {
            let entry_id = kde_entry_id(target);
            let exec = format!(
                "{} {}",
                desktop_exec_arg(&ctx.binary),
                desktop_exec_arg(target.command_arg())
            );
            let desktop = format!(
                "[Desktop Entry]\nType=Application\nName={}\nExec={}\nNoDisplay=true\nStartupNotify=false\nX-KDE-GlobalAccel-CommandShortcut=true",
                target.name(),
                exec
            );
            let shortcuts = format!(
                "[{entry_id}]\n_k_friendly_name={}\n_launch={},none,{command}",
                target.name(),
                combo.kde()
            );
            vec![
                ManualStep {
                    title: format!("KDE: save ~/.local/share/applications/{entry_id}"),
                    text: desktop,
                },
                ManualStep {
                    title: "KDE: add this to ~/.config/kglobalshortcutsrc".into(),
                    text: shortcuts,
                },
            ]
        }
        DesktopKind::Xfce => {
            let property = combo.xfconf_property();
            let text = format!(
                "xfconf-query -c xfce4-keyboard-shortcuts -p '{property}' -n -t string -s '{command}'"
            );
            vec![ManualStep {
                title: "XFCE: run this command".into(),
                text,
            }]
        }
        DesktopKind::Sway => vec![ManualStep {
            title: "Sway: add this line to ~/.config/sway/config".into(),
            text: config_exact_line(ConfigKind::Sway, target, combo, ctx),
        }],
        DesktopKind::Hyprland => vec![ManualStep {
            title: "Hyprland: add this line to ~/.config/hypr/hyprland.conf".into(),
            text: config_exact_line(ConfigKind::Hyprland, target, combo, ctx),
        }],
        DesktopKind::I3 => vec![ManualStep {
            title: "i3: add this line to ~/.config/i3/config".into(),
            text: config_exact_line(ConfigKind::I3, target, combo, ctx),
        }],
        DesktopKind::Unknown => vec![ManualStep {
            title: "Desktop settings".into(),
            text: format!("Bind {} to the command: {command}", combo.display()),
        }],
    }
}

fn child_suffix_name(target: Target) -> &'static str {
    target.name()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::ShortcutContext;
    use crate::context::test_support::{temp_dir, test_context};
    use std::collections::HashMap;

    #[test]
    fn gnome_writer_uses_keyfile_backend_and_restores_exactly() {
        let root = temp_dir("gnome");
        let mut env = HashMap::new();
        env.insert("HOME".into(), root.display().to_string());
        env.insert(
            "XDG_CONFIG_HOME".into(),
            root.join("config").display().to_string(),
        );
        env.insert("PATH".into(), std::env::var("PATH").unwrap_or_default());
        env.insert("GSETTINGS_BACKEND".into(), "keyfile".into());
        let ctx = ShortcutContext::with_env(env, "ittai");
        // Seed another entry so the custom-keybindings list exists.
        let schema = "org.gnome.settings-daemon.plugins.media-keys";
        let other = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/other/";
        let list = format_gvariant_strings(&[other.to_string()]);
        let output = ctx
            .run("gsettings", &["set", schema, "custom-keybindings", &list])
            .unwrap();
        assert!(output.is_empty());
        let keyfile = ctx.gsettings_keyfile().unwrap();
        let before = fs::read(&keyfile).unwrap();

        let combo = Combo::parse("Ctrl+Alt+Space").unwrap();
        let applied = apply_native(DesktopKind::Gnome, Target::Launcher, &combo, &ctx).unwrap();
        assert_eq!(applied.method, Method::Gnome);
        assert_eq!(
            applied.entry_id,
            "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ittai-toggle/"
        );
        assert!(
            binding_exists(
                Method::Gnome,
                Target::Launcher,
                &combo,
                &applied.entry_id,
                &ctx
            )
            .unwrap()
        );
        assert!(
            !binding_exists(
                Method::Gnome,
                Target::Launcher,
                &Combo::parse("Super+K").unwrap(),
                &applied.entry_id,
                &ctx
            )
            .unwrap()
        );

        // Existing other binding stays untouched in the list.
        let stored = ctx
            .run_ignore_status("gsettings", &["get", schema, "custom-keybindings"])
            .unwrap();
        assert!(stored.contains(other));

        let removed =
            remove_binding(Method::Gnome, Target::Launcher, &applied.entry_id, &ctx).unwrap();
        assert!(removed);
        assert!(
            !binding_exists(
                Method::Gnome,
                Target::Launcher,
                &combo,
                &applied.entry_id,
                &ctx
            )
            .unwrap()
        );
        let after = fs::read(&keyfile).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&before),
            String::from_utf8_lossy(&after)
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn xfce_writer_uses_fake_backend_and_restores_exactly() {
        let root = temp_dir("xfce");
        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let store = root.join("xfconf-store.txt");
        let other = "/commands/custom/<Primary><Alt>t\txfce4-terminal\n";
        fs::write(&store, other).unwrap();
        // Fake xfconf-query backed by a temp text file.
        let script = format!(
            "#!/bin/sh\nstore=\"{}\"\nprop=\"\"\nmode=get\nvalue=\"\"\nwhile [ $# -gt 0 ]; do\n  case \"$1\" in\n    -p) prop=\"$2\"; shift 2;;\n    -s) mode=set; value=\"$2\"; shift 2;;\n    -r) mode=reset; shift;;\n    -n) shift;;\n    -t) shift 2;;\n    -c) shift 2;;\n    *) shift;;\n  esac\ndone\ncase \"$mode\" in\n  get) awk -F '\\t' -v p=\"$prop\" 'index($0, p \"\\t\")==1 {{print $2}}' \"$store\";;\n  set) awk -F '\\t' -v p=\"$prop\" 'index($0, p \"\\t\")!=1' \"$store\" > \"$store.tmp\"; printf '%s\\t%s\\n' \"$prop\" \"$value\" >> \"$store.tmp\"; mv \"$store.tmp\" \"$store\";;\n  reset) awk -F '\\t' -v p=\"$prop\" 'index($0, p \"\\t\")!=1' \"$store\" > \"$store.tmp\"; mv \"$store.tmp\" \"$store\";;\nesac\nexit 0\n",
            store.display()
        );
        let script_path = bin.join("xfconf-query");
        fs::write(&script_path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&script_path).unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&script_path, permissions).unwrap();
        }
        let mut env = HashMap::new();
        env.insert("HOME".into(), root.display().to_string());
        env.insert(
            "XDG_CONFIG_HOME".into(),
            root.join("config").display().to_string(),
        );
        env.insert(
            "PATH".into(),
            format!(
                "{}:{}",
                bin.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        );
        let ctx = ShortcutContext::with_env(env, "ittai");
        let before = fs::read(&store).unwrap();
        let combo = Combo::parse("Ctrl+Alt+Space").unwrap();
        let applied = apply_native(DesktopKind::Xfce, Target::Launcher, &combo, &ctx).unwrap();
        assert_eq!(applied.method, Method::Xfce);
        assert_eq!(applied.entry_id, "/commands/custom/<Primary><Alt>space");
        assert!(
            binding_exists(
                Method::Xfce,
                Target::Launcher,
                &combo,
                &applied.entry_id,
                &ctx
            )
            .unwrap()
        );
        // Conflicting existing shortcut is refused without editing it.
        let conflict = apply_native(
            DesktopKind::Xfce,
            Target::Launcher,
            &Combo::parse("Ctrl+Alt+T").unwrap(),
            &ctx,
        );
        assert!(conflict.is_err());
        let removed =
            remove_binding(Method::Xfce, Target::Launcher, &applied.entry_id, &ctx).unwrap();
        assert!(removed);
        let after = fs::read(&store).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&before),
            String::from_utf8_lossy(&after)
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn kde_writer_apply_and_remove_restore_config_bytes() {
        let root = temp_dir("kde");
        let ctx = test_context(&root);
        let config_dir = ctx.config_home().unwrap();
        fs::create_dir_all(&config_dir).unwrap();
        let shortcuts = config_dir.join("kglobalshortcutsrc");
        let original = "[services][krunner.desktop]\n_launch=Alt+Space\tAlt+Space,KRunner\n";
        fs::write(&shortcuts, original).unwrap();
        let combo = Combo::parse("Ctrl+Alt+Space").unwrap();
        let applied = apply_native(DesktopKind::Kde, Target::Launcher, &combo, &ctx).unwrap();
        assert_eq!(applied.method, Method::Kde);
        assert_eq!(applied.entry_id, "ittai-toggle.desktop");
        let desktop = ctx
            .data_home()
            .unwrap()
            .join("applications/ittai-toggle.desktop");
        assert!(desktop.is_file());
        let text = fs::read_to_string(&desktop).unwrap();
        assert!(text.contains("X-KDE-GlobalAccel-CommandShortcut=true"));
        assert!(
            binding_exists(
                Method::Kde,
                Target::Launcher,
                &combo,
                &applied.entry_id,
                &ctx
            )
            .unwrap()
        );
        let removed =
            remove_binding(Method::Kde, Target::Launcher, &applied.entry_id, &ctx).unwrap();
        assert!(removed);
        assert!(!desktop.exists());
        assert_eq!(fs::read_to_string(&shortcuts).unwrap(), original);
        assert!(
            !binding_exists(
                Method::Kde,
                Target::Launcher,
                &combo,
                &applied.entry_id,
                &ctx
            )
            .unwrap()
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn config_writers_backup_and_restore_bytes_and_self_heal() {
        for (kind, desktop, relative, original) in [
            (
                ConfigKind::Sway,
                DesktopKind::Sway,
                "sway/config",
                "# user config\nbindsym Mod4+Return exec alacritty\n",
            ),
            (
                ConfigKind::Hyprland,
                DesktopKind::Hyprland,
                "hypr/hyprland.conf",
                "# user config\nbind = SUPER, Q, killactive,\n",
            ),
            (
                ConfigKind::I3,
                DesktopKind::I3,
                "i3/config",
                "# user config\nbindsym Mod4+Return exec alacritty\n",
            ),
        ] {
            let root = temp_dir(&format!("config-{desktop:?}"));
            let ctx = test_context(&root);
            let path = config_file(kind, &ctx).unwrap();
            assert_eq!(path, ctx.config_home().unwrap().join(relative));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, original).unwrap();
            let combo = Combo::parse("Ctrl+Alt+Space").unwrap();
            let applied = add_config_line(kind, Target::Launcher, &combo, &ctx).unwrap();
            assert_eq!(applied.entry_id, "ittai-toggle");
            let text = fs::read_to_string(&path).unwrap();
            assert!(text.starts_with(original));
            assert!(text.contains("# ittai shortcut ittai-toggle"));
            assert!(text.contains(&config_exact_line(kind, Target::Launcher, &combo, &ctx)));
            assert!(config_line_exists(kind, Target::Launcher, &combo, &ctx).unwrap());
            let backups: Vec<_> = fs::read_dir(path.parent().unwrap())
                .unwrap()
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry.file_name().to_string_lossy().contains(".bak-"))
                .collect();
            assert_eq!(backups.len(), 1);
            let removed =
                remove_binding(kind.method(), Target::Launcher, &applied.entry_id, &ctx).unwrap();
            assert!(removed);
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
            // Self-healing check: the line is gone, so setup must ask again.
            assert!(!config_line_exists(kind, Target::Launcher, &combo, &ctx).unwrap());
            let _ = fs::remove_dir_all(root);
        }
    }

    #[test]
    fn cinnamon_and_mate_writers_use_fake_gsettings_backend() {
        for (desktop, method) in [
            (DesktopKind::Cinnamon, Method::Cinnamon),
            (DesktopKind::Mate, Method::Mate),
        ] {
            let root = temp_dir(&format!("{method}"));
            let bin = root.join("bin");
            fs::create_dir_all(&bin).unwrap();
            let store = root.join("gsettings-store.txt");
            fs::write(&store, "").unwrap();
            let script = format!(
                "#!/bin/sh\nstore=\"{}\"\nop=\"$1\"; schema=\"$2\"; key=\"$3\"; value=\"$4\"\nkey=\"$schema|$key\"\ncase \"$op\" in\n  get) awk -F '\\t' -v k=\"$key\" 'index($0, k \"\\t\")==1 {{print $2}}' \"$store\";;\n  set) awk -F '\\t' -v k=\"$key\" 'index($0, k \"\\t\")!=1' \"$store\" > \"$store.tmp\"; printf '%s\\t%s\\n' \"$key\" \"$value\" >> \"$store.tmp\"; mv \"$store.tmp\" \"$store\";;\n  reset) awk -F '\\t' -v k=\"$key\" 'index($0, k \"\\t\")!=1' \"$store\" > \"$store.tmp\"; mv \"$store.tmp\" \"$store\";;\nesac\nexit 0\n",
                store.display()
            );
            let script_path = bin.join("gsettings");
            fs::write(&script_path, script).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mut permissions = fs::metadata(&script_path).unwrap().permissions();
                permissions.set_mode(0o755);
                fs::set_permissions(&script_path, permissions).unwrap();
            }
            let mut env = HashMap::new();
            env.insert("HOME".into(), root.display().to_string());
            env.insert(
                "XDG_CONFIG_HOME".into(),
                root.join("config").display().to_string(),
            );
            env.insert(
                "PATH".into(),
                format!(
                    "{}:{}",
                    bin.display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            );
            let ctx = ShortcutContext::with_env(env, "ittai");
            let combo = Combo::parse("Super+K").unwrap();
            let applied = apply_native(desktop, Target::Launcher, &combo, &ctx).unwrap();
            assert_eq!(applied.method, method);
            assert!(
                binding_exists(method, Target::Launcher, &combo, &applied.entry_id, &ctx).unwrap()
            );
            assert!(remove_binding(method, Target::Launcher, &applied.entry_id, &ctx).unwrap());
            assert!(
                !binding_exists(method, Target::Launcher, &combo, &applied.entry_id, &ctx).unwrap()
            );
            let _ = fs::remove_dir_all(root);
        }
    }
}
