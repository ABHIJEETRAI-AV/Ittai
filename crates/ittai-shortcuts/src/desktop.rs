//! Desktop detection from session environment.

use crate::context::ShortcutContext;
use crate::method::Method;

/// Desktop family that has a native keybinding writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopKind {
    /// GNOME or a GNOME-based session.
    Gnome,
    /// Cinnamon.
    Cinnamon,
    /// MATE.
    Mate,
    /// KDE Plasma.
    Kde,
    /// XFCE.
    Xfce,
    /// Sway.
    Sway,
    /// Hyprland.
    Hyprland,
    /// i3.
    I3,
    /// Unknown desktop.
    Unknown,
}

impl DesktopKind {
    /// Stable name used in settings and docs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gnome => "gnome",
            Self::Cinnamon => "cinnamon",
            Self::Mate => "mate",
            Self::Kde => "kde",
            Self::Xfce => "xfce",
            Self::Sway => "sway",
            Self::Hyprland => "hyprland",
            Self::I3 => "i3",
            Self::Unknown => "unknown",
        }
    }

    /// Detect from environment values.
    pub fn detect<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let get = |name: &str| lookup(name).unwrap_or_default().to_ascii_lowercase();
        let desktop = format!(
            "{} {} {}",
            get("XDG_CURRENT_DESKTOP"),
            get("XDG_SESSION_DESKTOP"),
            get("DESKTOP_SESSION")
        );
        if lookup("SWAYSOCK").is_some_and(|value| !value.is_empty()) || desktop.contains("sway") {
            return Self::Sway;
        }
        if lookup("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|value| !value.is_empty())
            || desktop.contains("hyprland")
        {
            return Self::Hyprland;
        }
        if lookup("I3SOCK").is_some_and(|value| !value.is_empty()) || desktop.contains("i3") {
            return Self::I3;
        }
        if desktop.contains("cinnamon") {
            return Self::Cinnamon;
        }
        if desktop.contains("mate") {
            return Self::Mate;
        }
        if desktop.contains("kde") || desktop.contains("plasma") {
            return Self::Kde;
        }
        if desktop.contains("xfce") {
            return Self::Xfce;
        }
        if desktop.contains("gnome") || desktop.contains("unity") || desktop.contains("ubuntu") {
            return Self::Gnome;
        }
        Self::Unknown
    }

    /// Detect from a shortcut context.
    pub fn from_context(ctx: &ShortcutContext) -> Self {
        Self::detect(|name| ctx.var(name).map(str::to_string))
    }

    /// Native keybinding method for this desktop, when one exists.
    pub fn native_method(self) -> Option<Method> {
        match self {
            Self::Gnome => Some(Method::Gnome),
            Self::Cinnamon => Some(Method::Cinnamon),
            Self::Mate => Some(Method::Mate),
            Self::Kde => Some(Method::Kde),
            Self::Xfce => Some(Method::Xfce),
            _ => None,
        }
    }

    /// Config-file method for this compositor, when one exists.
    pub fn config_method(self) -> Option<Method> {
        match self {
            Self::Sway => Some(Method::Sway),
            Self::Hyprland => Some(Method::Hyprland),
            Self::I3 => Some(Method::I3),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn detect(pairs: &[(&str, &str)]) -> DesktopKind {
        let values: HashMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        DesktopKind::detect(|name| values.get(name).cloned())
    }

    #[test]
    fn detects_from_session_variables() {
        assert_eq!(
            detect(&[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")]),
            DesktopKind::Gnome
        );
        assert_eq!(
            detect(&[("XDG_CURRENT_DESKTOP", "X-Cinnamon")]),
            DesktopKind::Cinnamon
        );
        assert_eq!(
            detect(&[("XDG_CURRENT_DESKTOP", "MATE")]),
            DesktopKind::Mate
        );
        assert_eq!(detect(&[("XDG_CURRENT_DESKTOP", "KDE")]), DesktopKind::Kde);
        assert_eq!(
            detect(&[("XDG_CURRENT_DESKTOP", "XFCE")]),
            DesktopKind::Xfce
        );
        assert_eq!(detect(&[("SWAYSOCK", "/run/sway.sock")]), DesktopKind::Sway);
        assert_eq!(
            detect(&[("HYPRLAND_INSTANCE_SIGNATURE", "abc")]),
            DesktopKind::Hyprland
        );
        assert_eq!(detect(&[("XDG_CURRENT_DESKTOP", "i3")]), DesktopKind::I3);
        assert_eq!(detect(&[]), DesktopKind::Unknown);
    }
}
