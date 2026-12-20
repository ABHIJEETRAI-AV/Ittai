//! Key combination parsing, validation and per-desktop formatting.
//!
//! One canonical combination is parsed from user input and desktop config
//! strings, then formatted for each backend: XDG portal triggers, GTK
//! accelerators (GNOME, Cinnamon, MATE, XFCE), KDE key sequences, Sway/i3
//! `bindsym` strings and Hyprland `bind` strings.

use std::fmt;

/// A parsed key combination. `key` is the canonical key name: letters are
/// lower-case, named keys are PascalCase (`Space`, `Return`, `F1`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Combo {
    /// Control modifier.
    pub ctrl: bool,
    /// Alt modifier.
    pub alt: bool,
    /// Shift modifier.
    pub shift: bool,
    /// Super / Meta / Logo modifier.
    pub super_key: bool,
    /// Canonical key name.
    pub key: String,
}

/// Parse error for a key combination string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl std::error::Error for ParseError {}

fn modifier(token: &str) -> Option<(&'static str, u8)> {
    match token.trim().to_ascii_lowercase().as_str() {
        "ctrl" | "control" | "ctl" | "primary" => Some(("ctrl", 0)),
        "alt" | "option" | "mod1" => Some(("alt", 1)),
        "shift" => Some(("shift", 2)),
        "super" | "meta" | "logo" | "win" | "cmd" | "mod4" => Some(("super", 3)),
        _ => None,
    }
}

fn is_modifier_name(token: &str) -> bool {
    matches!(
        token.trim().to_ascii_lowercase().as_str(),
        "ctrl"
            | "control"
            | "ctl"
            | "primary"
            | "alt"
            | "option"
            | "mod1"
            | "shift"
            | "super"
            | "meta"
            | "logo"
            | "win"
            | "cmd"
            | "mod4"
            | "control_l"
            | "control_r"
            | "alt_l"
            | "alt_r"
            | "shift_l"
            | "shift_r"
            | "super_l"
            | "super_r"
            | "meta_l"
            | "meta_r"
            | "iso_level3_shift"
            | "mode_switch"
    )
}

/// Canonical key name from a raw key token. Returns `None` for empty input.
pub fn canonical_key(token: &str) -> Option<String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().count() == 1 {
        let ch = trimmed.chars().next()?;
        if ch.is_ascii_alphanumeric() {
            return Some(ch.to_ascii_lowercase().to_string());
        }
    }
    if is_modifier_name(trimmed) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let named = match lower.as_str() {
        "space" | "spacebar" => "Space",
        "return" | "enter" => "Return",
        "escape" | "esc" => "Escape",
        "tab" => "Tab",
        "backspace" | "back_space" => "BackSpace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "page_up" | "pageup" | "pgup" | "prior" => "Page_Up",
        "page_down" | "pagedown" | "pgdn" | "next" => "Page_Down",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "print" | "printscreen" | "print_screen" => "Print",
        "minus" | "hyphen" | "-" => "minus",
        "equal" | "equals" | "=" => "equal",
        "comma" | "," => "comma",
        "period" | "dot" | "." => "period",
        "slash" | "/" => "slash",
        "backslash" | "\\" => "backslash",
        "semicolon" | ";" => "semicolon",
        "apostrophe" | "quote" | "'" => "apostrophe",
        "grave" | "backtick" | "`" => "grave",
        "bracketleft" | "[" => "bracketleft",
        "bracketright" | "]" => "bracketright",
        "pause" => "Pause",
        "menu" => "Menu",
        "caps_lock" | "capslock" => "Caps_Lock",
        "num_lock" | "numlock" => "Num_Lock",
        "scroll_lock" | "scrolllock" => "Scroll_Lock",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_string());
    }
    if let Some(number) = lower.strip_prefix('f') {
        if let Ok(index) = number.parse::<u8>() {
            if (1..=24).contains(&index) {
                return Some(format!("F{index}"));
            }
        }
    }
    if trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return Some(lower);
    }
    None
}

impl Combo {
    /// Build a combination from flags and a key token.
    pub fn new(
        ctrl: bool,
        alt: bool,
        shift: bool,
        super_key: bool,
        key: &str,
    ) -> Result<Self, ParseError> {
        let key = canonical_key(key).ok_or_else(|| ParseError(format!("unknown key `{key}`")))?;
        Ok(Self {
            ctrl,
            alt,
            shift,
            super_key,
            key,
        })
    }

    /// Parse a combination in `Ctrl+Alt+Key` form. Accepts aliases such as
    /// `Super`, `Meta`, `Logo`, `Control`, `Alt`, `Shift`.
    pub fn parse(input: &str) -> Result<Self, ParseError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(ParseError("the shortcut is empty".into()));
        }
        let tokens: Vec<&str> = input.split('+').map(str::trim).collect();
        if tokens.iter().any(|token| token.is_empty()) {
            return Err(ParseError(format!("invalid shortcut `{input}`")));
        }
        let mut combo = Self {
            ctrl: false,
            alt: false,
            shift: false,
            super_key: false,
            key: String::new(),
        };
        let mut key_token: Option<&str> = None;
        for token in tokens {
            if let Some((name, _)) = modifier(token) {
                match name {
                    "ctrl" => combo.ctrl = true,
                    "alt" => combo.alt = true,
                    "shift" => combo.shift = true,
                    "super" => combo.super_key = true,
                    _ => {}
                }
            } else if is_modifier_name(token) {
                // A bare modifier token such as Control_L is not a key.
                return Err(ParseError("press a key together with the modifier".into()));
            } else if key_token.is_some() {
                return Err(ParseError(format!("more than one key in `{input}`")));
            } else {
                key_token = Some(token);
            }
        }
        let key_token = key_token.ok_or_else(|| ParseError("missing a key".into()))?;
        combo.key = canonical_key(key_token)
            .ok_or_else(|| ParseError(format!("unknown key `{key_token}`")))?;
        Ok(combo)
    }

    /// True when the combination has a real global modifier. Bare keys and
    /// Shift-only combinations are rejected for global shortcuts.
    pub fn is_global(&self) -> bool {
        self.ctrl || self.alt || self.super_key
    }

    /// Human-readable form, for example `Ctrl+Alt+Space`.
    pub fn display(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.super_key {
            parts.push("Super".to_string());
        }
        parts.push(display_key(&self.key));
        parts.join("+")
    }

    /// XDG shortcuts trigger syntax, for example `CTRL+ALT+space`.
    pub fn xdg_trigger(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("CTRL".to_string());
        }
        if self.alt {
            parts.push("ALT".to_string());
        }
        if self.shift {
            parts.push("SHIFT".to_string());
        }
        if self.super_key {
            parts.push("LOGO".to_string());
        }
        parts.push(xkb_key(&self.key));
        parts.join("+")
    }

    /// GTK accelerator syntax, for example `<Control><Alt>space`. MATE and
    /// XFCE use `<Primary>` for Control.
    pub fn gtk_accel(&self, primary: bool) -> String {
        let mut result = String::new();
        if self.ctrl {
            result.push_str(if primary { "<Primary>" } else { "<Control>" });
        }
        if self.alt {
            result.push_str("<Alt>");
        }
        if self.shift {
            result.push_str("<Shift>");
        }
        if self.super_key {
            result.push_str("<Super>");
        }
        result.push_str(&gtk_key(&self.key));
        result
    }

    /// KDE key sequence, for example `Ctrl+Alt+Space`.
    pub fn kde(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.super_key {
            parts.push("Meta".to_string());
        }
        parts.push(kde_key(&self.key));
        parts.join("+")
    }

    /// XFCE xfconf property path for a custom application shortcut.
    pub fn xfconf_property(&self) -> String {
        format!("/commands/custom/{}", self.gtk_accel(true))
    }

    /// Sway binding string, for example `Ctrl+Alt+space`.
    pub fn sway_binding(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.super_key {
            parts.push("Super".to_string());
        }
        parts.push(xkb_key(&self.key));
        parts.join("+")
    }

    /// i3 binding string, using Mod4 for Super.
    pub fn i3_binding(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.super_key {
            parts.push("Mod4".to_string());
        }
        parts.push(xkb_key(&self.key));
        parts.join("+")
    }

    /// Hyprland `bind` modifier and key fields, for example
    /// `CTRL ALT, space`.
    pub fn hyprland_fields(&self) -> String {
        let mut mods = Vec::new();
        if self.ctrl {
            mods.push("CTRL");
        }
        if self.alt {
            mods.push("ALT");
        }
        if self.shift {
            mods.push("SHIFT");
        }
        if self.super_key {
            mods.push("SUPER");
        }
        format!("{}, {}", mods.join(" "), hypr_key(&self.key))
    }

    /// Parse a GTK accelerator such as `<Control><Alt>space` or
    /// `<Primary><Alt>p`.
    pub fn parse_gtk_accel(input: &str) -> Result<Self, ParseError> {
        let mut rest = input.trim();
        let mut combo = Self {
            ctrl: false,
            alt: false,
            shift: false,
            super_key: false,
            key: String::new(),
        };
        while let Some(stripped) = rest.strip_prefix('<') {
            let Some(end) = stripped.find('>') else {
                return Err(ParseError(format!("invalid accelerator `{input}`")));
            };
            let modifier = &stripped[..end];
            rest = &stripped[end + 1..];
            match modifier.to_ascii_lowercase().as_str() {
                "control" | "primary" | "ctrl" => combo.ctrl = true,
                "alt" | "mod1" => combo.alt = true,
                "shift" => combo.shift = true,
                "super" | "mod4" | "meta" => combo.super_key = true,
                "release" => {}
                other => return Err(ParseError(format!("unknown modifier `{other}`"))),
            }
        }
        if rest.is_empty() {
            return Err(ParseError(format!("missing key in `{input}`")));
        }
        combo.key =
            canonical_key(rest).ok_or_else(|| ParseError(format!("unknown key `{rest}`")))?;
        Ok(combo)
    }

    /// Parse a KDE key sequence such as `Ctrl+Alt+Space` or `Meta+K`.
    pub fn parse_kde(input: &str) -> Result<Self, ParseError> {
        Self::parse(input)
    }

    /// Parse the modifier and key fields of a Hyprland `bind =` line.
    pub fn parse_hyprland_fields(modifiers: &str, key: &str) -> Result<Self, ParseError> {
        let mut combo = Self {
            ctrl: false,
            alt: false,
            shift: false,
            super_key: false,
            key: String::new(),
        };
        for token in modifiers.split_whitespace() {
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => combo.ctrl = true,
                "alt" | "mod1" => combo.alt = true,
                "shift" => combo.shift = true,
                "super" | "meta" | "mod4" | "logo" => combo.super_key = true,
                "" => {}
                other => return Err(ParseError(format!("unknown Hyprland modifier `{other}`"))),
            }
        }
        combo.key = canonical_key(key).ok_or_else(|| ParseError(format!("unknown key `{key}`")))?;
        Ok(combo)
    }
}

fn display_key(key: &str) -> String {
    if key.chars().count() == 1 {
        return key.to_ascii_uppercase();
    }
    match key {
        "minus" => "-".into(),
        "equal" => "=".into(),
        "comma" => ",".into(),
        "period" => ".".into(),
        "slash" => "/".into(),
        "backslash" => "\\".into(),
        "semicolon" => ";".into(),
        "apostrophe" => "'".into(),
        "grave" => "`".into(),
        "bracketleft" => "[".into(),
        "bracketright" => "]".into(),
        "BackSpace" => "Backspace".into(),
        "Page_Up" => "Page Up".into(),
        "Page_Down" => "Page Down".into(),
        other => other.to_string(),
    }
}

fn xkb_key(key: &str) -> String {
    if key.chars().count() == 1 {
        return key.to_ascii_lowercase();
    }
    match key {
        "Space" => "space".into(),
        "minus" => "minus".into(),
        "equal" => "equal".into(),
        "comma" => "comma".into(),
        "period" => "period".into(),
        "slash" => "slash".into(),
        "backslash" => "backslash".into(),
        "semicolon" => "semicolon".into(),
        "apostrophe" => "apostrophe".into(),
        "grave" => "grave".into(),
        "bracketleft" => "bracketleft".into(),
        "bracketright" => "bracketright".into(),
        other => other.to_string(),
    }
}

fn gtk_key(key: &str) -> String {
    xkb_key(key)
}

fn kde_key(key: &str) -> String {
    if key.chars().count() == 1 {
        return key.to_ascii_uppercase();
    }
    match key {
        "minus" => "-".into(),
        "equal" => "=".into(),
        "comma" => ",".into(),
        "period" => ".".into(),
        "slash" => "/".into(),
        "backslash" => "\\".into(),
        "semicolon" => ";".into(),
        "apostrophe" => "'".into(),
        "grave" => "`".into(),
        "bracketleft" => "[".into(),
        "bracketright" => "]".into(),
        other => other.to_string(),
    }
}

fn hypr_key(key: &str) -> String {
    if key.chars().count() == 1 {
        return key.to_ascii_uppercase();
    }
    xkb_key(key)
}

/// Candidates offered as suggestion chips, in preference order.
pub const SUGGESTION_CANDIDATES: [&str; 4] =
    ["Ctrl+Alt+Space", "Super+K", "Ctrl+Space", "Alt+Space"];

/// Convert a GDK key name (from `gdk::Key::name`) to canonical key token.
pub fn canonical_from_gdk_name(name: &str) -> Option<String> {
    canonical_key(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes_aliases() {
        let combo = Combo::parse("control + alt_l + space").unwrap_err();
        assert!(combo.0.contains("press a key") || combo.0.contains("unknown"));

        let combo = Combo::parse("ctrl+alt+space").unwrap();
        assert_eq!(combo.display(), "Ctrl+Alt+Space");
        assert!(combo.is_global());
        assert_eq!(combo.xdg_trigger(), "CTRL+ALT+space");
        assert_eq!(combo.gtk_accel(false), "<Control><Alt>space");
        assert_eq!(combo.gtk_accel(true), "<Primary><Alt>space");
        assert_eq!(combo.kde(), "Ctrl+Alt+Space");
        assert_eq!(
            combo.xfconf_property(),
            "/commands/custom/<Primary><Alt>space"
        );
        assert_eq!(combo.sway_binding(), "Ctrl+Alt+space");
        assert_eq!(combo.i3_binding(), "Ctrl+Alt+space");
        assert_eq!(combo.hyprland_fields(), "CTRL ALT, space");

        let super_k = Combo::parse("Super+k").unwrap();
        assert_eq!(super_k.display(), "Super+K");
        assert_eq!(super_k.xdg_trigger(), "LOGO+k");
        assert_eq!(super_k.gtk_accel(false), "<Super>k");
        assert_eq!(super_k.kde(), "Meta+K");
        assert_eq!(super_k.xfconf_property(), "/commands/custom/<Super>k");
        assert_eq!(super_k.i3_binding(), "Mod4+k");
        assert_eq!(super_k.hyprland_fields(), "SUPER, K");

        let meta = Combo::parse("meta+shift+ctrl+return").unwrap();
        assert_eq!(meta.display(), "Ctrl+Shift+Super+Return");
        assert_eq!(meta.xdg_trigger(), "CTRL+SHIFT+LOGO+Return");
        assert_eq!(meta.gtk_accel(false), "<Control><Shift><Super>Return");
        assert_eq!(meta.kde(), "Ctrl+Shift+Meta+Return");
    }

    #[test]
    fn rejects_bare_keys_and_shift_only() {
        for input in ["k", "F5", "space", "Shift+k", "Shift+Alt"] {
            match Combo::parse(input) {
                Ok(combo) => {
                    if combo.key.is_empty() || input == "Shift+Alt" {
                        assert!(!combo.is_global());
                    } else {
                        assert!(!combo.is_global(), "{input} should not be global");
                    }
                }
                Err(_) => {}
            }
        }
        let shift_only = Combo::parse("Shift+K").unwrap();
        assert!(!shift_only.is_global());
        assert!(Combo::parse("").is_err());
        assert!(Combo::parse("Ctrl+").is_err());
        assert!(Combo::parse("Ctrl+Alt").is_err());
        assert!(Combo::parse("Ctrl+Alt+k+j").is_err());
    }

    #[test]
    fn parses_gtk_accelerators() {
        let combo = Combo::parse_gtk_accel("<Control><Alt>space").unwrap();
        assert_eq!(combo.display(), "Ctrl+Alt+Space");
        let mate = Combo::parse_gtk_accel("<Primary><Alt>p").unwrap();
        assert_eq!(mate.display(), "Ctrl+Alt+P");
        let super_key = Combo::parse_gtk_accel("<Super>q").unwrap();
        assert_eq!(super_key.display(), "Super+Q");
        let bare = Combo::parse_gtk_accel("space").unwrap();
        assert!(!bare.is_global());
    }

    #[test]
    fn canonical_from_gdk_names() {
        assert_eq!(canonical_from_gdk_name("space").as_deref(), Some("Space"));
        assert_eq!(canonical_from_gdk_name("K").as_deref(), Some("k"));
        assert_eq!(canonical_from_gdk_name("Return").as_deref(), Some("Return"));
        assert_eq!(canonical_from_gdk_name("Super_L"), None);
    }
}
