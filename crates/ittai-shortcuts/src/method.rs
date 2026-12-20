//! Shortcut methods, targets and plain-language labels.

use std::fmt;

/// One way to install a shortcut, in fallback order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// XDG GlobalShortcuts desktop portal.
    Portal,
    /// GNOME custom keybinding through gsettings.
    Gnome,
    /// Cinnamon custom keybinding through gsettings.
    Cinnamon,
    /// MATE custom keybinding through gsettings.
    Mate,
    /// KDE Plasma command shortcut desktop entry plus kglobalshortcutsrc.
    Kde,
    /// XFCE custom command shortcut through xfconf.
    Xfce,
    /// X11 key grab inside the daemon.
    X11,
    /// Sway config bindsym line.
    Sway,
    /// Hyprland config bind line.
    Hyprland,
    /// i3 config bindsym line.
    I3,
}

impl Method {
    /// Stable settings and IPC name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Portal => "portal",
            Self::Gnome => "gnome",
            Self::Cinnamon => "cinnamon",
            Self::Mate => "mate",
            Self::Kde => "kde",
            Self::Xfce => "xfce",
            Self::X11 => "x11",
            Self::Sway => "sway",
            Self::Hyprland => "hyprland",
            Self::I3 => "i3",
        }
    }

    /// Parse a stable method name.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        Some(match value {
            "portal" => Self::Portal,
            "gnome" => Self::Gnome,
            "cinnamon" => Self::Cinnamon,
            "mate" => Self::Mate,
            "kde" => Self::Kde,
            "xfce" => Self::Xfce,
            "x11" => Self::X11,
            "sway" => Self::Sway,
            "hyprland" => Self::Hyprland,
            "i3" => Self::I3,
            _ => return None,
        })
    }

    /// Plain words shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Self::Portal => "Desktop portal",
            Self::Gnome => "GNOME custom shortcut",
            Self::Cinnamon => "Cinnamon custom shortcut",
            Self::Mate => "MATE custom shortcut",
            Self::Kde => "KDE Plasma global shortcut",
            Self::Xfce => "XFCE keyboard shortcut",
            Self::X11 => "X11 key grab in the ittai daemon",
            Self::Sway => "Sway config line",
            Self::Hyprland => "Hyprland config line",
            Self::I3 => "i3 config line",
        }
    }

    /// One plain sentence for the setup window after a method succeeds.
    pub fn explanation(self) -> &'static str {
        match self {
            Self::Portal => {
                "The desktop portal shortcut works while ittai runs in the background at login."
            }
            Self::Gnome => "ittai added a custom shortcut in GNOME settings.",
            Self::Cinnamon => "ittai added a custom shortcut in Cinnamon settings.",
            Self::Mate => "ittai added a custom shortcut in MATE settings.",
            Self::Kde => "ittai added a command shortcut in KDE Plasma settings.",
            Self::Xfce => "ittai added a command shortcut in XFCE settings.",
            Self::X11 => "The ittai daemon grabs the key directly in this X11 session.",
            Self::Sway => "ittai appended one line to your Sway config.",
            Self::Hyprland => "ittai appended one line to your Hyprland config.",
            Self::I3 => "ittai appended one line to your i3 config.",
        }
    }

    /// Whether this method is a native desktop keybinding.
    pub fn is_native(self) -> bool {
        matches!(
            self,
            Self::Gnome | Self::Cinnamon | Self::Mate | Self::Kde | Self::Xfce
        )
    }

    /// Whether this method edits a compositor config file.
    pub fn is_config_file(self) -> bool {
        matches!(self, Self::Sway | Self::Hyprland | Self::I3)
    }
}

impl fmt::Display for Method {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.as_str())
    }
}

/// Which ittai action a shortcut runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    /// Show or hide the launcher.
    Launcher,
    /// Open the dashboard.
    Dashboard,
}

impl Target {
    /// Stable settings and IPC name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Launcher => "launcher",
            Self::Dashboard => "dashboard",
        }
    }

    /// Parse a stable target name.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "launcher" => Some(Self::Launcher),
            "dashboard" => Some(Self::Dashboard),
            _ => None,
        }
    }

    /// Command line argument passed to ittai.
    pub fn command_arg(self) -> &'static str {
        match self {
            Self::Launcher => "toggle",
            Self::Dashboard => "toggle-dashboard",
        }
    }

    /// Portal shortcut id.
    pub fn portal_id(self) -> &'static str {
        match self {
            Self::Launcher => "toggle-launcher",
            Self::Dashboard => "open-dashboard",
        }
    }

    /// Portal shortcut description.
    pub fn portal_description(self) -> &'static str {
        match self {
            Self::Launcher => "Show or hide the ittai launcher",
            Self::Dashboard => "Open the ittai dashboard",
        }
    }

    /// Entry id base used for custom keybindings and config markers.
    pub fn entry_id(self) -> &'static str {
        match self {
            Self::Launcher => "ittai-toggle",
            Self::Dashboard => "ittai-dashboard",
        }
    }

    /// Friendly name written into desktop entries.
    pub fn name(self) -> &'static str {
        match self {
            Self::Launcher => "ittai",
            Self::Dashboard => "ittai dashboard",
        }
    }
}
