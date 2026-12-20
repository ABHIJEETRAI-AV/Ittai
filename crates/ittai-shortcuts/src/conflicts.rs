//! Read existing desktop shortcuts and detect conflicts with a chosen
//! combination. Parsers are pure functions so tests use fixture configs.

use std::collections::HashMap;
use std::fs;

use crate::combo::{Combo, SUGGESTION_CANDIDATES};
use crate::context::ShortcutContext;
use crate::desktop::DesktopKind;

/// One existing key binding from a desktop configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingEntry {
    /// Parsed combination.
    pub combo: Combo,
    /// Human-readable action name.
    pub action: String,
    /// Desktop or schema that owns the binding.
    pub source: String,
    /// True when the entry belongs to ittai itself.
    pub ours: bool,
}

/// Find a conflicting binding, ignoring entries that belong to ittai.
pub fn find_conflict<'a>(combo: &Combo, entries: &'a [BindingEntry]) -> Option<&'a BindingEntry> {
    entries
        .iter()
        .find(|entry| !entry.ours && &entry.combo == combo)
}

/// Return the free suggestion candidates in preference order.
pub fn suggest_free(entries: &[BindingEntry]) -> Vec<Combo> {
    SUGGESTION_CANDIDATES
        .iter()
        .filter_map(|candidate| Combo::parse(candidate).ok())
        .filter(|combo| find_conflict(combo, entries).is_none())
        .collect()
}

/// Warning shown for Ctrl+K even when no desktop binding uses it.
pub fn common_app_warning(combo: &Combo) -> Option<&'static str> {
    if combo.ctrl && !combo.alt && !combo.super_key && !combo.shift && combo.key == "k" {
        Some("Ctrl+K is used by browsers, Slack and editors.")
    } else {
        None
    }
}

fn is_ours_action(action: &str) -> bool {
    let lower = action.to_ascii_lowercase();
    lower.starts_with("ittai")
        || lower.contains("ittai-toggle")
        || lower.contains("ittai-dashboard")
}

/// Parse a GVariant string value: either a single quoted string or an array
/// of quoted strings such as `['<Control><Alt>t', '']`.
pub fn parse_gvariant_strings(value: &str) -> Vec<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "@as []" || trimmed == "[]" {
        return Vec::new();
    }
    let body = trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(trimmed);
    let mut results = Vec::new();
    let mut chars = body.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\'' && ch != '"' {
            continue;
        }
        let quote = ch;
        let mut text = String::new();
        while let Some(next) = chars.next() {
            if next == '\\' {
                if let Some(escaped) = chars.next() {
                    text.push(escaped);
                }
            } else if next == quote {
                break;
            } else {
                text.push(next);
            }
        }
        results.push(text);
    }
    results
}

/// Format a list of strings as a GVariant string array.
pub fn format_gvariant_strings(values: &[String]) -> String {
    let escaped: Vec<String> = values
        .iter()
        .map(|value| format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'")))
        .collect();
    format!("[{}]", escaped.join(", "))
}

fn split_gsettings_line(line: &str) -> Option<(&str, &str, &str)> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let mut parts = line.splitn(3, char::is_whitespace);
    let schema = parts.next()?.trim();
    let rest = line[schema.len()..].trim_start();
    if rest.is_empty() {
        return None;
    }
    let mut parts = rest.splitn(2, char::is_whitespace);
    let key = parts.next()?.trim();
    let value = parts.next().unwrap_or("").trim();
    Some((schema, key, value))
}

/// Parse `gsettings list-recursively` output. Custom keybinding entries use
/// their `name` value as the action name.
pub fn parse_gsettings_snapshot(text: &str, source: &str) -> Vec<BindingEntry> {
    let mut names: HashMap<String, String> = HashMap::new();
    for line in text.lines() {
        let Some((schema, key, value)) = split_gsettings_line(line) else {
            continue;
        };
        if key == "name"
            && let Some((_, path)) = schema.split_once(':')
        {
            let name = parse_gvariant_strings(value)
                .into_iter()
                .next()
                .unwrap_or_default();
            if !name.is_empty() {
                names.insert(path.to_string(), name);
            }
        }
    }
    let mut entries = Vec::new();
    for line in text.lines() {
        let Some((schema, key, value)) = split_gsettings_line(line) else {
            continue;
        };
        if key == "name" || key == "command" || key == "action" {
            continue;
        }
        let custom_path = schema.split_once(':').map(|(_, path)| path.to_string());
        if key == "custom-keybindings" || key == "custom-list" {
            continue;
        }
        let action = if let Some(path) = &custom_path {
            names.get(path).cloned().unwrap_or_else(|| path.clone())
        } else {
            key.to_string()
        };
        let ours = custom_path.as_deref().is_some_and(is_ours_action) || is_ours_action(&action);
        for raw in parse_gvariant_strings(value) {
            if let Ok(combo) = Combo::parse_gtk_accel(&raw)
                && combo.is_global()
            {
                entries.push(BindingEntry {
                    combo,
                    action: action.clone(),
                    source: source.to_string(),
                    ours,
                });
            }
        }
    }
    entries
}

/// Parse a KDE `kglobalshortcutsrc` file.
pub fn parse_kde_shortcutsrc(text: &str, source: &str) -> Vec<BindingEntry> {
    let mut entries = Vec::new();
    let mut section = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].replace("][", " / ");
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let active = value.split(',').next().unwrap_or("").trim();
        if active.is_empty() || active.eq_ignore_ascii_case("none") {
            continue;
        }
        let action = format!("{section}: {key}");
        let ours = section.to_ascii_lowercase().contains("ittai-");
        for piece in active.split('\t') {
            if let Ok(combo) = Combo::parse_kde(piece)
                && combo.is_global()
            {
                entries.push(BindingEntry {
                    combo,
                    action: action.clone(),
                    source: source.to_string(),
                    ours,
                });
            }
        }
    }
    entries
}

/// Parse `xfconf-query -c xfce4-keyboard-shortcuts -l -v` output.
pub fn parse_xfconf_listing(text: &str, source: &str) -> Vec<BindingEntry> {
    let mut entries = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        let split_at = line.find(char::is_whitespace);
        let (property, value) = match split_at {
            Some(index) => (&line[..index], line[index..].trim()),
            None => (line, ""),
        };
        let Some(key_part) = property.rsplit('/').next() else {
            continue;
        };
        if key_part.is_empty() {
            continue;
        }
        let Ok(combo) = Combo::parse_gtk_accel(key_part) else {
            continue;
        };
        if !combo.is_global() {
            continue;
        }
        let action = if value.is_empty() {
            property.to_string()
        } else {
            format!("{property} -> {value}")
        };
        entries.push(BindingEntry {
            combo,
            action,
            source: source.to_string(),
            ours: value.contains("ittai"),
        });
    }
    entries
}

/// Parse Sway or i3 config `bindsym` lines.
pub fn parse_sway_config(text: &str, source: &str) -> Vec<BindingEntry> {
    let mut entries = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut tokens = trimmed.split_whitespace();
        if tokens.next() != Some("bindsym") {
            continue;
        }
        let mut combo_token = None;
        let mut rest_tokens = Vec::new();
        for token in tokens {
            if combo_token.is_none() && token.starts_with("--") {
                continue;
            }
            if combo_token.is_none() {
                combo_token = Some(token);
            } else {
                rest_tokens.push(token);
            }
        }
        let Some(combo_token) = combo_token else {
            continue;
        };
        let Ok(combo) = Combo::parse(combo_token) else {
            continue;
        };
        if !combo.is_global() {
            continue;
        }
        let action = rest_tokens.join(" ");
        entries.push(BindingEntry {
            combo,
            source: source.to_string(),
            ours: action.contains("ittai toggle"),
            action,
        });
    }
    entries
}

/// Parse Hyprland config `bind` lines.
pub fn parse_hyprland_config(text: &str, source: &str) -> Vec<BindingEntry> {
    let mut entries = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((left, right)) = trimmed.split_once('=') else {
            continue;
        };
        let keyword = left.trim();
        if !keyword.starts_with("bind") || keyword == "bindm" {
            continue;
        }
        let mut fields = right.splitn(3, ',');
        let modifiers = fields.next().unwrap_or("");
        let key = fields.next().unwrap_or("").trim();
        let dispatcher = fields.next().unwrap_or("").trim();
        if key.is_empty() || key.contains("mouse") {
            continue;
        }
        let Ok(combo) = Combo::parse_hyprland_fields(modifiers.trim(), key) else {
            continue;
        };
        if !combo.is_global() {
            continue;
        }
        entries.push(BindingEntry {
            combo,
            source: source.to_string(),
            ours: dispatcher.contains("ittai toggle"),
            action: dispatcher.to_string(),
        });
    }
    entries
}

/// Parse `dconf dump /org/mate/desktop/keybindings/` output.
pub fn parse_mate_dconf_dump(text: &str, source: &str) -> Vec<BindingEntry> {
    let mut entries = Vec::new();
    let mut sections: Vec<(String, HashMap<String, String>)> = Vec::new();
    let mut current: Option<(String, HashMap<String, String>)> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if let Some(section) = current.take() {
                sections.push(section);
            }
            current = Some((trimmed[1..trimmed.len() - 1].to_string(), HashMap::new()));
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        if let Some((_, values)) = current.as_mut() {
            let unquoted = parse_gvariant_strings(value)
                .into_iter()
                .next()
                .unwrap_or_else(|| value.trim().to_string());
            values.insert(key.trim().to_string(), unquoted);
        }
    }
    if let Some(section) = current.take() {
        sections.push(section);
    }
    for (section, values) in sections {
        let Some(binding) = values.get("binding") else {
            continue;
        };
        let Ok(combo) = Combo::parse_gtk_accel(binding) else {
            continue;
        };
        if !combo.is_global() {
            continue;
        }
        let name = values
            .get("name")
            .filter(|value| !value.is_empty())
            .cloned()
            .unwrap_or_else(|| {
                values
                    .get("action")
                    .cloned()
                    .unwrap_or_else(|| section.clone())
            });
        entries.push(BindingEntry {
            combo,
            ours: is_ours_action(&name),
            action: name,
            source: source.to_string(),
        });
    }
    entries
}

fn gnome_custom_paths(ctx: &ShortcutContext, schema: &str, key: &str) -> Vec<String> {
    let output = ctx
        .run_ignore_status("gsettings", &["get", schema, key])
        .unwrap_or_default();
    parse_gvariant_strings(&output)
}

/// Read existing bindings for the detected desktop. Missing tools or config
/// files return an empty list instead of blocking setup.
pub fn read_desktop_bindings(kind: DesktopKind, ctx: &ShortcutContext) -> Vec<BindingEntry> {
    let mut entries = Vec::new();
    match kind {
        DesktopKind::Gnome => {
            for schema in [
                "org.gnome.settings-daemon.plugins.media-keys",
                "org.gnome.desktop.wm.keybindings",
                "org.gnome.shell.keybindings",
                "org.gnome.mutter.keybindings",
                "org.gnome.mutter.wayland.keybindings",
            ] {
                if let Ok(text) = ctx.run_ignore_status("gsettings", &["list-recursively", schema])
                {
                    entries.extend(parse_gsettings_snapshot(&text, "gnome"));
                }
            }
            for path in gnome_custom_paths(
                ctx,
                "org.gnome.settings-daemon.plugins.media-keys",
                "custom-keybindings",
            ) {
                let schema = format!(
                    "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{path}"
                );
                if let Ok(text) = ctx.run_ignore_status("gsettings", &["list-recursively", &schema])
                {
                    entries.extend(parse_gsettings_snapshot(&text, "gnome"));
                }
            }
        }
        DesktopKind::Cinnamon => {
            for schema in [
                "org.cinnamon.desktop.keybindings",
                "org.cinnamon.desktop.keybindings.media-keys",
                "org.cinnamon.desktop.keybindings.wm",
            ] {
                if let Ok(text) = ctx.run_ignore_status("gsettings", &["list-recursively", schema])
                {
                    entries.extend(parse_gsettings_snapshot(&text, "cinnamon"));
                }
            }
            for id in gnome_custom_paths(ctx, "org.cinnamon.desktop.keybindings", "custom-list") {
                let path = if id.starts_with('/') {
                    id.clone()
                } else {
                    format!("/org/cinnamon/desktop/keybindings/custom-keybindings/{id}/")
                };
                let schema = format!("org.cinnamon.desktop.keybindings.custom-keybinding:{path}");
                if let Ok(text) = ctx.run_ignore_status("gsettings", &["list-recursively", &schema])
                {
                    entries.extend(parse_gsettings_snapshot(&text, "cinnamon"));
                }
            }
        }
        DesktopKind::Mate => {
            if let Ok(text) =
                ctx.run_ignore_status("dconf", &["dump", "/org/mate/desktop/keybindings/"])
            {
                entries.extend(parse_mate_dconf_dump(&text, "mate"));
            }
        }
        DesktopKind::Kde => {
            if let Ok(config_home) = ctx.config_home() {
                let path = config_home.join("kglobalshortcutsrc");
                if let Ok(text) = fs::read_to_string(path) {
                    entries.extend(parse_kde_shortcutsrc(&text, "kde"));
                }
            }
        }
        DesktopKind::Xfce => {
            if let Ok(text) = ctx.run_ignore_status(
                "xfconf-query",
                &["-c", "xfce4-keyboard-shortcuts", "-l", "-v"],
            ) {
                entries.extend(parse_xfconf_listing(&text, "xfce"));
            }
        }
        DesktopKind::Sway => {
            if let Ok(path) = crate::apply::config_file(MethodConfig::Sway, ctx)
                && let Ok(text) = fs::read_to_string(path)
            {
                entries.extend(parse_sway_config(&text, "sway"));
            }
        }
        DesktopKind::I3 => {
            if let Ok(path) = crate::apply::config_file(MethodConfig::I3, ctx)
                && let Ok(text) = fs::read_to_string(path)
            {
                entries.extend(parse_sway_config(&text, "i3"));
            }
        }
        DesktopKind::Hyprland => {
            if let Ok(path) = crate::apply::config_file(MethodConfig::Hyprland, ctx)
                && let Ok(text) = fs::read_to_string(path)
            {
                entries.extend(parse_hyprland_config(&text, "hyprland"));
            }
        }
        DesktopKind::Unknown => {}
    }
    entries
}

/// Config methods needed by conflict reading, re-exported from apply.
pub(crate) use crate::apply::ConfigKind as MethodConfig;

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(text: &str) -> Combo {
        Combo::parse(text).unwrap()
    }

    #[test]
    fn parses_gvariant_arrays_and_strings() {
        assert_eq!(parse_gvariant_strings("@as []"), Vec::<String>::new());
        assert_eq!(
            parse_gvariant_strings("['<Control><Alt>t', '']"),
            vec!["<Control><Alt>t".to_string(), String::new()]
        );
        assert_eq!(
            parse_gvariant_strings("'<Super>k'"),
            vec!["<Super>k".to_string()]
        );
        assert_eq!(
            format_gvariant_strings(&["/a/".into(), "/b/".into()]),
            "['/a/', '/b/']"
        );
    }

    #[test]
    fn detects_gnome_conflicts_from_fixture() {
        let snapshot = "\
org.gnome.desktop.wm.keybindings activate-window-menu ['<Alt>space']
org.gnome.desktop.wm.keybindings close ['<Alt>F4']
org.gnome.settings-daemon.plugins.media-keys home ['<Super>Home']
org.gnome.settings-daemon.plugins.media-keys custom-keybindings ['/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/other/']
org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/other/ name 'Terminal'
org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/other/ command 'xterm'
org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/other/ binding '<Control><Alt>t'
org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ittai-toggle/ name 'ittai'
org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/ittai-toggle/ binding '<Control><Alt>space'
";
        let entries = parse_gsettings_snapshot(snapshot, "gnome");
        let alt_space = find_conflict(&combo("Alt+Space"), &entries).unwrap();
        assert_eq!(alt_space.action, "activate-window-menu");
        let ctrl_alt_t = find_conflict(&combo("Ctrl+Alt+T"), &entries).unwrap();
        assert_eq!(ctrl_alt_t.action, "Terminal");
        // Our own custom entry is ignored.
        assert!(find_conflict(&combo("Ctrl+Alt+Space"), &entries).is_none());
        let free = suggest_free(&entries);
        assert_eq!(free[0], combo("Ctrl+Alt+Space"));
        assert!(free.iter().any(|candidate| candidate == &combo("Super+K")));
        assert!(
            !free
                .iter()
                .any(|candidate| candidate == &combo("Alt+Space"))
        );
    }

    #[test]
    fn detects_kde_conflicts_from_fixture() {
        let fixture = "\
[services][krunner.desktop]
_launch=Alt+Space\tAlt+Space,KRunner

[org.kde.kglobalaccel][kwin]
Window Close=Alt+F4,Alt+F4,Close Window

[ittai-toggle.desktop]
_k_friendly_name=ittai
_launch=Ctrl+Alt+Space,none,/usr/bin/ittai toggle
";
        let entries = parse_kde_shortcutsrc(fixture, "kde");
        assert_eq!(
            find_conflict(&combo("Alt+Space"), &entries).unwrap().action,
            "services / krunner.desktop: _launch"
        );
        assert_eq!(
            find_conflict(&combo("Alt+F4"), &entries).unwrap().action,
            "org.kde.kglobalaccel / kwin: Window Close"
        );
        assert!(find_conflict(&combo("Ctrl+Alt+Space"), &entries).is_none());
    }

    #[test]
    fn detects_xfce_conflicts_from_fixture() {
        let fixture = "\
/commands/custom/<Primary><Alt>t                      xfce4-terminal
/commands/default/<Super>e                           thunar
/xfwm4/custom/<Alt>F4                                close_window_key
/commands/custom/<Primary><Alt>space                 /usr/bin/ittai toggle
";
        let entries = parse_xfconf_listing(fixture, "xfce");
        assert_eq!(
            find_conflict(&combo("Ctrl+Alt+T"), &entries)
                .unwrap()
                .action,
            "/commands/custom/<Primary><Alt>t -> xfce4-terminal"
        );
        assert!(find_conflict(&combo("Super+E"), &entries).is_some());
        assert!(find_conflict(&combo("Alt+F4"), &entries).is_some());
        assert!(find_conflict(&combo("Ctrl+Alt+Space"), &entries).is_none());
    }

    #[test]
    fn detects_compositor_config_conflicts_from_fixtures() {
        let sway = "\
# comment
set $mod Mod4
bindsym $mod+Return exec alacritty
bindsym Ctrl+Alt+T exec xterm
bindsym --to-code Ctrl+Alt+space exec /usr/bin/ittai toggle
";
        let entries = parse_sway_config(sway, "sway");
        assert!(find_conflict(&combo("Ctrl+Alt+T"), &entries).is_some());
        assert!(find_conflict(&combo("Ctrl+Alt+Space"), &entries).is_none());

        let hypr = "\
bind = SUPER, Q, killactive,
bind = CTRL ALT, T, exec, alacritty
bind = CTRL ALT, space, exec, /usr/bin/ittai toggle
";
        let entries = parse_hyprland_config(hypr, "hyprland");
        assert_eq!(
            find_conflict(&combo("Ctrl+Alt+T"), &entries)
                .unwrap()
                .action,
            "exec, alacritty"
        );
        assert!(find_conflict(&combo("Super+Q"), &entries).is_some());
        assert!(find_conflict(&combo("Ctrl+Alt+Space"), &entries).is_none());
    }

    #[test]
    fn detects_mate_conflicts_from_dconf_dump() {
        let dump = "\
[custom0]
name='Browser'
binding='<Primary><Alt>b'
action='firefox'

[custom-ittai-toggle]
name='ittai'
binding='<Primary><Alt>space'
action='/usr/bin/ittai toggle'
";
        let entries = parse_mate_dconf_dump(dump, "mate");
        assert_eq!(
            find_conflict(&combo("Ctrl+Alt+B"), &entries)
                .unwrap()
                .action,
            "Browser"
        );
        assert!(find_conflict(&combo("Ctrl+Alt+Space"), &entries).is_none());
    }

    #[test]
    fn warns_about_ctrl_k_in_common_apps() {
        assert!(common_app_warning(&combo("Ctrl+K")).is_some());
        assert!(common_app_warning(&combo("Ctrl+Alt+K")).is_none());
        assert!(common_app_warning(&combo("Super+K")).is_none());
    }
}
