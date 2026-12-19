//! Desktop portal helpers: GlobalShortcuts trigger constant, Background
//! portal autostart, XDG autostart fallback and per-desktop shortcut help.
//!
//! Portal calls are async and use ashpd with its `async-io` feature; callers
//! run them on the glib main context with `glib::spawn_future_local`.

use std::fs;
use std::path::{Path, PathBuf};

use ittai_platform::{PlatformCapabilities, SessionType};
use serde::{Deserialize, Serialize};

pub use ashpd;

/// Shortcut id used with the GlobalShortcuts portal.
pub const SHORTCUT_ID: &str = "toggle-launcher";
/// Shortcut description shown by the portal.
pub const SHORTCUT_DESCRIPTION: &str = "Toggle the ittai launcher";
/// Proposed trigger in XDG shortcuts trigger syntax.
pub const PREFERRED_TRIGGER: &str = "CTRL+ALT+space";
/// Human-readable version of [`PREFERRED_TRIGGER`].
pub const PREFERRED_TRIGGER_LABEL: &str = "Ctrl+Alt+Space";

/// Autostart desktop file basename.
pub const AUTOSTART_FILE: &str = "io.github.abhijeet-rai.Ittai.Host.desktop";

/// Result of asking the Background portal for autostart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutostartPortalResult {
    /// Portal accepted the request.
    Accepted {
        /// Portal says the app will auto-start.
        auto_start: bool,
        /// Portal says the app may run in the background.
        run_in_background: bool,
    },
    /// User or portal refused/cancelled the request.
    Refused(String),
    /// Portal could not be reached or returned an error.
    Error(String),
}

/// Ask the Background portal to autostart the host command.
pub async fn request_portal_autostart(command: Vec<String>) -> AutostartPortalResult {
    use ashpd::desktop::background::Background;

    let request = match Background::request()
        .reason("Start ittai in the background so the launcher shortcut works.")
        .auto_start(true)
        .dbus_activatable(false)
        .command(command)
        .send()
        .await
    {
        Ok(request) => request,
        Err(error) => return AutostartPortalResult::Error(error.to_string()),
    };
    match request.response() {
        Ok(response) => AutostartPortalResult::Accepted {
            auto_start: response.auto_start(),
            run_in_background: response.run_in_background(),
        },
        Err(ashpd::Error::Response(error)) => AutostartPortalResult::Refused(format!(
            "The desktop portal refused or cancelled the request ({error})."
        )),
        Err(error) => AutostartPortalResult::Error(error.to_string()),
    }
}

/// Result of a color pick through the Screenshot portal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedColor {
    /// Red 0..255.
    pub r: u8,
    /// Green 0..255.
    pub g: u8,
    /// Blue 0..255.
    pub b: u8,
}

/// Ask the desktop portal to pick a pixel color (`org.freedesktop.portal.Screenshot.PickColor`).
pub async fn pick_color() -> Result<PickedColor, String> {
    use ashpd::desktop::Color;
    let request = Color::pick()
        .send()
        .await
        .map_err(|error| format!("color portal is not available: {error}"))?;
    let response = request
        .response()
        .map_err(|error| format!("color picking was cancelled or refused: {error}"))?;
    let to_u8 = |value: f64| -> u8 { (value.clamp(0.0, 1.0) * 255.0).round() as u8 };
    Ok(PickedColor {
        r: to_u8(response.red()),
        g: to_u8(response.green()),
        b: to_u8(response.blue()),
    })
}

/// Path of the XDG autostart file for the host.
pub fn autostart_path() -> Result<PathBuf, String> {
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".config"))
        })
        .ok_or_else(|| "cannot resolve XDG_CONFIG_HOME or HOME".to_string())?;
    Ok(config_home.join("autostart").join(AUTOSTART_FILE))
}

/// Quote one `Exec` argument for a desktop entry when needed.
pub fn desktop_exec_arg(argument: &str) -> String {
    if !argument.is_empty()
        && argument
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '@'))
    {
        argument.to_string()
    } else {
        let escaped = argument.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }
}

/// Render the XDG autostart desktop entry for a host command.
pub fn render_autostart_desktop(command: &[String]) -> String {
    let exec: Vec<String> = command.iter().map(|arg| desktop_exec_arg(arg)).collect();
    format!(
        "[Desktop Entry]\nType=Application\nName=Ittai\nComment=Start the ittai background host at login\nExec={}\nHidden=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        exec.join(" ")
    )
}

/// Write the XDG autostart file atomically.
pub fn write_xdg_autostart(command: &[String]) -> Result<PathBuf, String> {
    let path = autostart_path()?;
    write_autostart_at(&path, command)?;
    Ok(path)
}

/// Write an XDG autostart file at a specific path. Used by tests.
pub fn write_autostart_at(path: &Path, command: &[String]) -> Result<(), String> {
    if command.is_empty() {
        return Err("autostart command is empty".into());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let temp = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&temp, render_autostart_desktop(command))
        .map_err(|error| format!("cannot write {}: {error}", temp.display()))?;
    fs::rename(&temp, path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("cannot replace {}: {error}", path.display())
    })
}

/// Remove the XDG autostart file. Returns true when a file was removed.
pub fn remove_xdg_autostart() -> Result<bool, String> {
    let path = autostart_path()?;
    remove_autostart_at(&path)
}

/// Remove an autostart file at a specific path. Used by tests.
pub fn remove_autostart_at(path: &Path) -> Result<bool, String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("cannot remove {}: {error}", path.display())),
    }
}

/// Whether the XDG autostart file exists.
pub fn xdg_autostart_enabled() -> bool {
    autostart_path().map(|path| path.is_file()).unwrap_or(false)
}

/// Shortcut help shown when the GlobalShortcuts portal is unavailable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutHelp {
    /// Notice title.
    pub title: String,
    /// Exact steps for the detected desktop.
    pub detail: String,
}

fn desktop_key(caps: &PlatformCapabilities) -> String {
    format!(
        "{} {}",
        caps.desktop.as_deref().unwrap_or_default(),
        caps.compositor.as_deref().unwrap_or_default()
    )
    .to_ascii_lowercase()
}

/// Build a capability notice with exact binding steps for the detected
/// desktop.
pub fn shortcut_help(caps: &PlatformCapabilities) -> ShortcutHelp {
    let key = desktop_key(caps);
    let title = "Global shortcut needs a desktop keybinding".to_string();
    let detail = if key.contains("gnome") || key.contains("unity") {
        "The GlobalShortcuts portal is unavailable. In GNOME Settings > Keyboard > View and Customize Shortcuts > Custom Shortcuts, add a shortcut named ittai with command `ittai toggle` and press Ctrl+Alt+Space. Or run the gsettings commands in docs/shortcuts.md.".to_string()
    } else if key.contains("kde") || key.contains("plasma") || key.contains("kwin") {
        "The GlobalShortcuts portal is unavailable. In System Settings > Keyboard > Shortcuts, choose Add New > Command or Script, set the command to `ittai toggle`, and assign Ctrl+Alt+Space.".to_string()
    } else if key.contains("sway") {
        "The GlobalShortcuts portal is unavailable. Add `bindsym Ctrl+Alt+space exec ittai toggle` to ~/.config/sway/config and reload Sway.".to_string()
    } else if key.contains("hyprland") {
        "The GlobalShortcuts portal is unavailable. Add `bind = CTRL ALT, space, exec, ittai toggle` to ~/.config/hypr/hyprland.conf.".to_string()
    } else if key.contains("i3") {
        "The GlobalShortcuts portal is unavailable. Add `bindsym Ctrl+Alt+space exec --no-startup-id ittai toggle` to ~/.config/i3/config and reload i3.".to_string()
    } else if key.contains("xfce") {
        "The GlobalShortcuts portal is unavailable. In Settings Manager > Keyboard > Application Shortcuts, add command `ittai toggle` and press Ctrl+Alt+Space, or run the xfconf-query command in docs/shortcuts.md.".to_string()
    } else if key.contains("cinnamon") {
        "The GlobalShortcuts portal is unavailable. In System Settings > Keyboard > Shortcuts > Custom Shortcuts, add command `ittai toggle` and press Ctrl+Alt+Space.".to_string()
    } else if key.contains("mate") {
        "The GlobalShortcuts portal is unavailable. In MATE Control Center > Keyboard Shortcuts > Custom Shortcuts, add command `ittai toggle` and press Ctrl+Alt+Space.".to_string()
    } else if key.contains("cosmic") {
        "The GlobalShortcuts portal is unavailable. In COSMIC Settings > Keyboard > Shortcuts, add a custom shortcut with command `ittai toggle` and key Ctrl+Alt+Space.".to_string()
    } else {
        "The GlobalShortcuts portal is unavailable. Bind the command `ittai toggle` to Ctrl+Alt+Space in your desktop keyboard settings. Copy-paste steps for GNOME, KDE, Sway, Hyprland, i3, XFCE, Cinnamon, MATE and COSMIC are in docs/shortcuts.md.".to_string()
    };
    ShortcutHelp { title, detail }
}

/// Whether the desktop session can beat-portal keybindings. Kept for tests
/// and docs.
pub fn is_wayland(caps: &PlatformCapabilities) -> bool {
    caps.session_type == SessionType::Wayland
}

#[cfg(test)]
mod tests {
    use super::*;
    use ittai_platform::{ClipboardBackends, PlatformCapabilities, Portals, SystemBinaries};

    fn caps(desktop: &str, compositor: &str) -> PlatformCapabilities {
        PlatformCapabilities {
            session_type: SessionType::Wayland,
            desktop: Some(desktop.into()),
            compositor: Some(compositor.into()),
            portals: Portals::default(),
            layer_shell: false,
            clipboard: ClipboardBackends {
                x11: false,
                wlr_data_control: false,
                ext_data_control: false,
            },
            binaries: SystemBinaries {
                tesseract: None,
                qpdf: None,
                gs: None,
                poppler: None,
                ffmpeg: None,
                bwrap: None,
                wl_clipboard: None,
            },
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ittai-portals-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn shortcut_help_names_the_detected_desktop() {
        let gnome = shortcut_help(&caps("ubuntu:GNOME", "GNOME (Mutter)"));
        assert!(gnome.detail.contains("ittai toggle"));
        assert!(gnome.detail.contains("gsettings") || gnome.detail.contains("GNOME Settings"));
        let sway = shortcut_help(&caps("sway", "Sway"));
        assert!(
            sway.detail
                .contains("bindsym Ctrl+Alt+space exec ittai toggle")
        );
        let hypr = shortcut_help(&caps("Hyprland", "Hyprland"));
        assert!(
            hypr.detail
                .contains("bind = CTRL ALT, space, exec, ittai toggle")
        );
        let i3 = shortcut_help(&caps("i3", "i3"));
        assert!(i3.detail.contains("exec --no-startup-id ittai toggle"));
        let unknown = shortcut_help(&caps("Other", "Other"));
        assert!(unknown.detail.contains("docs/shortcuts.md"));
    }

    #[test]
    fn xdg_autostart_file_writes_and_removes() {
        let dir = temp_dir("autostart");
        let path = dir.join("autostart").join(AUTOSTART_FILE);
        write_autostart_at(&path, &["/usr/bin/ittai-host".into()]).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("Exec=/usr/bin/ittai-host"));
        assert!(text.contains("X-GNOME-Autostart-enabled=true"));
        assert!(text.contains("NoDisplay=true"));
        assert!(remove_autostart_at(&path).unwrap());
        assert!(!path.exists());
        assert!(!remove_autostart_at(&path).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn desktop_exec_quotes_spaces() {
        assert_eq!(
            desktop_exec_arg("/usr/bin/ittai-host"),
            "/usr/bin/ittai-host"
        );
        assert_eq!(
            desktop_exec_arg("/home/ada/My Apps/ittai-host"),
            "\"/home/ada/My Apps/ittai-host\""
        );
        let desktop = render_autostart_desktop(&["/home/ada/My Apps/ittai-host".into()]);
        assert!(desktop.contains("Exec=\"/home/ada/My Apps/ittai-host\""));
    }
}
