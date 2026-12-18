//! Platform detection, capability report and distro install hints.
//!
//! The host calls [`cached`] (30 second cache) and `ittai doctor` prints
//! [`render_doctor_report`]. Detection never needs root and never fails: a
//! missing portal bus or binary is reported as unavailable.

use std::fmt;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gio::prelude::ApplicationExt;
use serde::{Deserialize, Serialize};

/// Cache lifetime for capability detection.
pub const CACHE_TTL: Duration = Duration::from_secs(30);

static CACHE: Mutex<Option<(Instant, PlatformCapabilities)>> = Mutex::new(None);

/// Session type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionType {
    /// Wayland session.
    Wayland,
    /// X11 session.
    X11,
    /// Neither variable is set.
    Unknown,
}

impl SessionType {
    /// Lowercase name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wayland => "wayland",
            Self::X11 => "x11",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for SessionType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Portal interface availability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Portals {
    /// `org.freedesktop.portal.GlobalShortcuts`.
    pub global_shortcuts: bool,
    /// `org.freedesktop.portal.Screenshot`.
    pub screenshot: bool,
    /// `org.freedesktop.portal.ScreenCast`.
    pub screencast: bool,
    /// `org.freedesktop.portal.FileChooser`.
    pub file_chooser: bool,
    /// `org.freedesktop.portal.Background`.
    pub background: bool,
    /// `org.freedesktop.portal.Notification`.
    pub notification: bool,
    /// `org.freedesktop.portal.Camera`.
    pub camera: bool,
}

impl Portals {
    /// All tracked interfaces and their status, in report order.
    pub fn entries(&self) -> [(&'static str, bool); 7] {
        [
            ("GlobalShortcuts", self.global_shortcuts),
            ("Screenshot", self.screenshot),
            ("ScreenCast", self.screencast),
            ("FileChooser", self.file_chooser),
            ("Background", self.background),
            ("Notification", self.notification),
            ("Camera", self.camera),
        ]
    }

    /// Names of unavailable interfaces.
    pub fn missing(&self) -> Vec<&'static str> {
        self.entries()
            .into_iter()
            .filter(|(_, ok)| !ok)
            .map(|(name, _)| name)
            .collect()
    }
}

/// Available clipboard backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardBackends {
    /// X11 clipboard via `xclip` or `xsel` with `DISPLAY` set.
    pub x11: bool,
    /// `zwlr-data-control-unstable-v1` through `wl-clipboard`.
    pub wlr_data_control: bool,
    /// `ext-data-control-v1` through `wl-clipboard`.
    pub ext_data_control: bool,
}

impl ClipboardBackends {
    /// True when any clipboard backend is available.
    pub fn any(&self) -> bool {
        self.x11 || self.wlr_data_control || self.ext_data_control
    }

    /// Best clipboard backend for tools that shell out.
    pub fn preferred(&self) -> ClipboardBackend {
        if self.ext_data_control {
            ClipboardBackend::ExtDataControl
        } else if self.wlr_data_control {
            ClipboardBackend::WlrDataControl
        } else if self.x11 {
            ClipboardBackend::X11
        } else {
            ClipboardBackend::None
        }
    }
}

/// One clipboard backend option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClipboardBackend {
    /// X11.
    X11,
    /// wlr data-control protocol.
    WlrDataControl,
    /// ext data-control protocol.
    ExtDataControl,
    /// No backend available.
    None,
}

impl fmt::Display for ClipboardBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::X11 => "x11",
            Self::WlrDataControl => "wlr-data-control",
            Self::ExtDataControl => "ext-data-control",
            Self::None => "none",
        };
        f.write_str(name)
    }
}

/// Tesseract binary and installed languages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TesseractInfo {
    /// Resolved binary path.
    pub path: PathBuf,
    /// Language codes reported by `tesseract --list-langs`.
    pub languages: Vec<String>,
}

/// External system binaries used by tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemBinaries {
    /// OCR engine with installed languages.
    pub tesseract: Option<TesseractInfo>,
    /// `qpdf`.
    pub qpdf: Option<PathBuf>,
    /// Ghostscript `gs`.
    pub gs: Option<PathBuf>,
    /// Poppler `pdftoppm`.
    pub poppler: Option<PathBuf>,
    /// `ffmpeg`.
    pub ffmpeg: Option<PathBuf>,
    /// `bwrap`.
    pub bwrap: Option<PathBuf>,
    /// `wl-clipboard` (`wl-copy` and `wl-paste`).
    pub wl_clipboard: Option<PathBuf>,
}

impl SystemBinaries {
    /// Pairs of (report name, present) for binary checks.
    pub fn entries(&self) -> [(&'static str, bool); 7] {
        [
            ("tesseract", self.tesseract.is_some()),
            ("qpdf", self.qpdf.is_some()),
            ("gs", self.gs.is_some()),
            ("poppler (pdftoppm)", self.poppler.is_some()),
            ("ffmpeg", self.ffmpeg.is_some()),
            ("bwrap", self.bwrap.is_some()),
            ("wl-clipboard", self.wl_clipboard.is_some()),
        ]
    }
}

/// One capability report. Serialized by `ittai doctor --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformCapabilities {
    /// Wayland or X11 session.
    pub session_type: SessionType,
    /// Desktop name from `XDG_CURRENT_DESKTOP`, for example `ubuntu:GNOME`.
    pub desktop: Option<String>,
    /// Detected compositor, for example `GNOME (Mutter)`.
    pub compositor: Option<String>,
    /// Portal interfaces exposed by `org.freedesktop.portal.Desktop`.
    pub portals: Portals,
    /// Whether the compositor supports `zwlr_layer_shell_v1`.
    pub layer_shell: bool,
    /// Clipboard backend options.
    pub clipboard: ClipboardBackends,
    /// System binaries found on `PATH`.
    pub binaries: SystemBinaries,
}

/// Detect current platform capabilities without caching.
pub fn detect() -> PlatformCapabilities {
    let get = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let path_var = std::env::var("PATH").unwrap_or_default();
    let binaries = detect_binaries(&path_var);
    detect_from(&get, &binaries, &query_portal_xml())
}

fn detect_from(
    get: &dyn Fn(&str) -> Option<String>,
    binaries: &SystemBinaries,
    portal_xml: &str,
) -> PlatformCapabilities {
    let session_type = session_from_env(get);
    let desktop = get("XDG_CURRENT_DESKTOP").or_else(|| get("XDG_SESSION_DESKTOP"));
    let compositor = compositor_from_env(get, session_type);
    let portals = parse_portal_xml(portal_xml);
    let layer_shell = layer_shell_supported(session_type, compositor.as_deref());
    let clipboard = detect_clipboard(get, session_type, compositor.as_deref(), binaries);
    PlatformCapabilities {
        session_type,
        desktop,
        compositor,
        portals,
        layer_shell,
        clipboard,
        binaries: binaries.clone(),
    }
}

/// Cached capability detection. The cache lives for 30 seconds.
pub fn cached() -> PlatformCapabilities {
    if let Ok(guard) = CACHE.lock() {
        if let Some((at, caps)) = guard.as_ref()
            && at.elapsed() < CACHE_TTL
        {
            return caps.clone();
        }
        drop(guard);
        let caps = detect();
        if let Ok(mut guard) = CACHE.lock() {
            *guard = Some((Instant::now(), caps.clone()));
        }
        return caps;
    }
    detect()
}

/// Clear the capability cache.
pub fn invalidate_cache() {
    if let Ok(mut guard) = CACHE.lock() {
        *guard = None;
    }
}

fn session_from_env(get: &dyn Fn(&str) -> Option<String>) -> SessionType {
    if let Some(kind) = get("XDG_SESSION_TYPE") {
        match kind.to_ascii_lowercase().as_str() {
            "wayland" => return SessionType::Wayland,
            "x11" => return SessionType::X11,
            _ => {}
        }
    }
    if get("WAYLAND_DISPLAY").is_some() {
        SessionType::Wayland
    } else if get("DISPLAY").is_some() {
        SessionType::X11
    } else {
        SessionType::Unknown
    }
}

fn compositor_from_env(
    get: &dyn Fn(&str) -> Option<String>,
    session: SessionType,
) -> Option<String> {
    if get("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        return Some("Hyprland".into());
    }
    if get("SWAYSOCK").is_some() {
        return Some("Sway".into());
    }
    let desktop = format!(
        "{} {}",
        get("XDG_CURRENT_DESKTOP").unwrap_or_default(),
        get("XDG_SESSION_DESKTOP").unwrap_or_default()
    )
    .to_ascii_lowercase();
    let named = if desktop.contains("gnome") || desktop.contains("unity") {
        Some(if session == SessionType::Wayland {
            "GNOME (Mutter)"
        } else {
            "GNOME (Mutter on X11)"
        })
    } else if desktop.contains("kde") || desktop.contains("plasma") {
        Some("KDE Plasma (KWin)")
    } else if desktop.contains("xfce") {
        Some("Xfce (Xfwm)")
    } else if desktop.contains("mate") {
        Some("MATE (Marco)")
    } else if desktop.contains("cinnamon") {
        Some("Cinnamon (Muffin)")
    } else {
        None
    };
    named.map(str::to_string)
}

fn layer_shell_supported(session: SessionType, compositor: Option<&str>) -> bool {
    if session != SessionType::Wayland {
        return false;
    }
    let Some(compositor) = compositor else {
        return false;
    };
    let lower = compositor.to_ascii_lowercase();
    [
        "kwin", "kde", "hyprland", "sway", "river", "wayfire", "labwc", "wlroots",
    ]
    .iter()
    .any(|name| lower.contains(name))
}

fn detect_clipboard(
    get: &dyn Fn(&str) -> Option<String>,
    session: SessionType,
    compositor: Option<&str>,
    binaries: &SystemBinaries,
) -> ClipboardBackends {
    let path_var = std::env::var("PATH").unwrap_or_default();
    let has_x_tool =
        find_in_path("xclip", &path_var).is_some() || find_in_path("xsel", &path_var).is_some();
    let x11 = get("DISPLAY").is_some() && has_x_tool;

    let proto = compositor_protocols();
    let comp = compositor.unwrap_or_default().to_ascii_lowercase();
    let wlroots_compositor = ["hyprland", "sway", "river", "wayfire", "labwc"]
        .iter()
        .any(|name| comp.contains(name));
    let klassic = comp.contains("kwin") || comp.contains("kde");

    let wl_clipboard = binaries.wl_clipboard.is_some();
    let wlr_data_control =
        wl_clipboard && (proto.wlr || (session == SessionType::Wayland && wlroots_compositor));
    let ext_data_control = wl_clipboard
        && (proto.ext
            || (session == SessionType::Wayland && klassic && kwin_has_ext_data_control()));

    ClipboardBackends {
        x11,
        wlr_data_control,
        ext_data_control,
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct CompositorProtocols {
    wlr: bool,
    ext: bool,
}

/// Look for data-control protocol names in installed compositor libraries.
fn compositor_protocols() -> CompositorProtocols {
    let mut found = CompositorProtocols::default();
    for dir in [
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
        "/usr/lib",
        "/usr/lib64",
    ] {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let interesting = (name.starts_with("libmutter-")
                || name.starts_with("libweston-")
                || name.starts_with("libkwin"))
                && name.contains(".so");
            if !interesting {
                continue;
            }
            if let Ok(bytes) = fs::read(entry.path()) {
                found.wlr |= contains_bytes(&bytes, b"zwlr_data_control_manager_v1");
                found.ext |= contains_bytes(&bytes, b"ext_data_control_manager_v1");
            }
        }
    }
    found
}

fn kwin_has_ext_data_control() -> bool {
    compositor_protocols().ext
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn query_portal_xml() -> String {
    let Ok(connection) = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>) else {
        return String::new();
    };
    let reply = connection.call_sync(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.DBus.Introspectable",
        "Introspect",
        None,
        gio::glib::VariantTy::new("(s)").ok(),
        gio::DBusCallFlags::NONE,
        800,
        None::<&gio::Cancellable>,
    );
    match reply {
        Ok(value) => value
            .get::<(String,)>()
            .map(|(xml,)| xml)
            .unwrap_or_default(),
        Err(_) => String::new(),
    }
}

/// Parse a D-Bus introspection XML document for ittai portal interfaces.
pub fn parse_portal_xml(xml: &str) -> Portals {
    let has = |interface: &str| {
        xml.contains(&format!("interface name=\"{interface}\""))
            || xml.contains(&format!("interface name='{interface}'"))
    };
    Portals {
        global_shortcuts: has("org.freedesktop.portal.GlobalShortcuts"),
        screenshot: has("org.freedesktop.portal.Screenshot"),
        screencast: has("org.freedesktop.portal.ScreenCast"),
        file_chooser: has("org.freedesktop.portal.FileChooser"),
        background: has("org.freedesktop.portal.Background"),
        notification: has("org.freedesktop.portal.Notification"),
        camera: has("org.freedesktop.portal.Camera"),
    }
}

fn detect_binaries(path_var: &str) -> SystemBinaries {
    let tesseract = find_in_path("tesseract", path_var).map(|path| {
        let languages = tesseract_languages(&path);
        TesseractInfo { path, languages }
    });
    let wl_clipboard = if find_in_path("wl-copy", path_var).is_some()
        && find_in_path("wl-paste", path_var).is_some()
    {
        find_in_path("wl-copy", path_var)
    } else {
        None
    };
    SystemBinaries {
        tesseract,
        qpdf: find_in_path("qpdf", path_var),
        gs: find_in_path("gs", path_var),
        poppler: find_in_path("pdftoppm", path_var),
        ffmpeg: find_in_path("ffmpeg", path_var),
        bwrap: find_in_path("bwrap", path_var),
        wl_clipboard,
    }
}

/// Parse `tesseract --list-langs` output (stdout and stderr combined).
pub fn parse_tesseract_langs(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("List of available languages")
                && !line.ends_with(':')
        })
        .filter(|line| {
            !line.contains(' ')
                && line
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/' | '.'))
        })
        .map(str::to_string)
        .collect()
}

fn tesseract_languages(binary: &Path) -> Vec<String> {
    let Ok(output) = Command::new(binary).arg("--list-langs").output() else {
        return Vec::new();
    };
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    parse_tesseract_langs(&text)
}

/// Build a desktop notification with a title and body.
pub fn notification(title: &str, body: &str) -> gio::Notification {
    let notification = gio::Notification::new(title);
    notification.set_body(Some(body));
    notification
}

/// Send a notification through a GApplication. The host and tools pass their
/// application; a missing notification daemon is handled by the desktop.
pub fn send_notification(
    application: &impl gio::prelude::IsA<gio::Application>,
    id: &str,
    notification: &gio::Notification,
) {
    application.send_notification(Some(id), notification);
}

/// Withdraw a notification that was sent with [`send_notification`].
pub fn withdraw_notification(application: &impl gio::prelude::IsA<gio::Application>, id: &str) {
    application.withdraw_notification(id);
}

/// Find an executable in a `PATH`-style string.
pub fn find_in_path(name: &str, path_var: &str) -> Option<PathBuf> {
    for dir in path_var.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join(name);
        if let Ok(metadata) = fs::metadata(&candidate)
            && metadata.is_file()
            && metadata.permissions().mode() & 0o111 != 0
        {
            return Some(candidate);
        }
    }
    None
}

/// Linux distribution family for install hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DistroFamily {
    /// Debian, Ubuntu, Linux Mint (apt).
    Debian,
    /// Fedora, RHEL, openSUSE? RHEL-family (dnf).
    Fedora,
    /// Arch, Manjaro, EndeavourOS (pacman).
    Arch,
    /// openSUSE and SUSE (zypper).
    Suse,
    /// Unknown distribution.
    Unknown,
}

impl DistroFamily {
    /// Readable family and package manager name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Debian => "Debian/Ubuntu (apt)",
            Self::Fedora => "Fedora/RHEL (dnf)",
            Self::Arch => "Arch (pacman)",
            Self::Suse => "openSUSE/SUSE (zypper)",
            Self::Unknown => "Unknown distribution",
        }
    }

    /// One-line install command for package names, if the tool is known.
    pub fn install_command(self, packages: &[&str]) -> Option<String> {
        if packages.is_empty() {
            return None;
        }
        let joined = packages.join(" ");
        Some(match self {
            Self::Debian => format!("sudo apt install -y {joined}"),
            Self::Fedora => format!("sudo dnf install -y {joined}"),
            Self::Arch => format!("sudo pacman -S --needed {joined}"),
            Self::Suse => format!("sudo zypper install -y {joined}"),
            Self::Unknown => return None,
        })
    }
}

/// Detect the distribution family from `/etc/os-release`.
pub fn distro_family() -> DistroFamily {
    match fs::read_to_string("/etc/os-release") {
        Ok(text) => parse_os_release(&text),
        Err(_) => DistroFamily::Unknown,
    }
}

/// Parse `/etc/os-release` text into a distro family.
pub fn parse_os_release(text: &str) -> DistroFamily {
    let mut id = String::new();
    let mut like = String::new();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("ID=") {
            id = value.trim_matches('"').to_ascii_lowercase();
        } else if let Some(value) = line.strip_prefix("ID_LIKE=") {
            like = value.trim_matches('"').to_ascii_lowercase();
        }
    }
    let haystack = format!("{id} {like}");
    if haystack
        .split_whitespace()
        .any(|word| matches!(word, "debian" | "ubuntu" | "linuxmint" | "pop" | "raspbian"))
    {
        DistroFamily::Debian
    } else if haystack
        .split_whitespace()
        .any(|word| matches!(word, "fedora" | "rhel" | "centos" | "rocky" | "almalinux"))
    {
        DistroFamily::Fedora
    } else if haystack
        .split_whitespace()
        .any(|word| matches!(word, "arch" | "manjaro" | "endeavouros"))
    {
        DistroFamily::Arch
    } else if haystack.split_whitespace().any(|word| {
        matches!(
            word,
            "suse" | "opensuse" | "sles" | "suse-leap" | "opensuse-leap"
        )
    }) {
        DistroFamily::Suse
    } else {
        DistroFamily::Unknown
    }
}

/// One missing item and its install hint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorHint {
    /// Missing capability or binary name.
    pub item: String,
    /// Human-readable install hint for the detected distro family.
    pub hint: String,
}

fn package_for(family: DistroFamily, package: &str) -> String {
    let name = match (package, family) {
        ("poppler", DistroFamily::Arch) => "poppler",
        ("poppler", DistroFamily::Suse) => "poppler-tools",
        ("poppler", _) => "poppler-utils",
        ("tesseract", _) => "tesseract-ocr",
        ("bwrap", _) => "bubblewrap",
        (other, _) => other,
    };
    name.to_string()
}

fn portal_backend_package(caps: &PlatformCapabilities) -> &'static str {
    let desktop = caps
        .desktop
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let compositor = caps
        .compositor
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if desktop.contains("kde") || desktop.contains("plasma") || compositor.contains("kwin") {
        "xdg-desktop-portal-kde"
    } else if desktop.contains("gnome") || compositor.contains("gnome") {
        "xdg-desktop-portal-gnome"
    } else {
        "xdg-desktop-portal"
    }
}

fn package_hint(family: DistroFamily, packages: &[&str]) -> String {
    let names: Vec<String> = packages
        .iter()
        .map(|name| package_for(family, name))
        .collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    match family.install_command(&refs) {
        Some(command) => command,
        None => format!("install with your package manager: {}", refs.join(" ")),
    }
}

/// Build one install hint per missing item for a distro family.
pub fn install_hints(caps: &PlatformCapabilities, family: DistroFamily) -> Vec<DoctorHint> {
    let mut hints = Vec::new();

    let missing_portals = caps.portals.missing();
    if !missing_portals.is_empty() {
        let backend = portal_backend_package(caps);
        let hint = package_hint(family, &[backend]);
        for name in missing_portals {
            hints.push(DoctorHint {
                item: format!("portal {name}"),
                hint: hint.clone(),
            });
        }
    }

    if !caps.layer_shell && caps.session_type == SessionType::Wayland {
        hints.push(DoctorHint {
            item: "layer-shell".into(),
            hint: "wlr-layer-shell is not supported by this compositor; use KDE Plasma (KWin), Sway or Hyprland for panels and overlays (GNOME has no public layer-shell API)".into(),
        });
    }

    if let Some(tesseract) = &caps.binaries.tesseract {
        if tesseract.languages.is_empty() {
            hints.push(DoctorHint {
                item: "tesseract languages".into(),
                hint: package_hint(family, &["tesseract-ocr-eng"]),
            });
        }
    } else {
        hints.push(DoctorHint {
            item: "tesseract".into(),
            hint: package_hint(family, &["tesseract"]),
        });
    }

    for (name, package, present) in [
        ("qpdf", "qpdf", caps.binaries.qpdf.is_some()),
        ("gs", "ghostscript", caps.binaries.gs.is_some()),
        ("poppler", "poppler", caps.binaries.poppler.is_some()),
        ("ffmpeg", "ffmpeg", caps.binaries.ffmpeg.is_some()),
        ("bwrap", "bwrap", caps.binaries.bwrap.is_some()),
    ] {
        if !present {
            hints.push(DoctorHint {
                item: name.into(),
                hint: package_hint(family, &[package]),
            });
        }
    }

    if caps.binaries.wl_clipboard.is_none() {
        hints.push(DoctorHint {
            item: "wl-clipboard".into(),
            hint: package_hint(family, &["wl-clipboard"]),
        });
    }

    if !caps.clipboard.any() {
        let packages: &[&str] = match caps.session_type {
            SessionType::Wayland => &["wl-clipboard"],
            SessionType::X11 => &["xclip"],
            SessionType::Unknown => &["wl-clipboard", "xclip"],
        };
        // Avoid a duplicate hint when every suggested package is already
        // reported missing as a binary.
        let duplicate = packages.len() == 1
            && packages[0] == "wl-clipboard"
            && caps.binaries.wl_clipboard.is_none();
        if !duplicate {
            hints.push(DoctorHint {
                item: "clipboard backend".into(),
                hint: package_hint(family, packages),
            });
        }
    }

    hints
}

/// Render the readable `ittai doctor` report.
pub fn render_doctor_report(caps: &PlatformCapabilities, family: DistroFamily) -> String {
    let mut out = String::new();
    out.push_str("ittai doctor\n\n");

    out.push_str("Platform\n");
    out.push_str(&format!("  Session: {}\n", caps.session_type));
    out.push_str(&format!(
        "  Desktop: {}\n",
        caps.desktop.as_deref().unwrap_or("unknown")
    ));
    out.push_str(&format!(
        "  Compositor: {}\n",
        caps.compositor.as_deref().unwrap_or("unknown")
    ));
    out.push_str(&format!(
        "  Layer-shell: {}\n",
        if caps.layer_shell {
            "supported"
        } else {
            "unsupported"
        }
    ));

    out.push_str("\nPortals (org.freedesktop.portal.Desktop)\n");
    for (name, available) in caps.portals.entries() {
        out.push_str(&format!(
            "  [{}] {name}\n",
            if available { "ok " } else { "no " }
        ));
    }

    out.push_str("\nClipboard backends\n");
    out.push_str(&format!(
        "  X11: {}\n",
        if caps.clipboard.x11 {
            "available"
        } else {
            "unavailable"
        }
    ));
    out.push_str(&format!(
        "  wlr data-control: {}\n",
        if caps.clipboard.wlr_data_control {
            "available"
        } else {
            "unavailable"
        }
    ));
    out.push_str(&format!(
        "  ext data-control: {}\n",
        if caps.clipboard.ext_data_control {
            "available"
        } else {
            "unavailable"
        }
    ));
    out.push_str(&format!("  Preferred: {}\n", caps.clipboard.preferred()));

    out.push_str("\nSystem binaries\n");
    let show = |path: &Option<PathBuf>| match path {
        Some(path) => format!("found ({})", path.display()),
        None => "missing".to_string(),
    };
    match &caps.binaries.tesseract {
        Some(info) => {
            let langs = if info.languages.is_empty() {
                "no languages".to_string()
            } else {
                info.languages.join(", ")
            };
            out.push_str(&format!(
                "  tesseract: found ({}) languages: {langs}\n",
                info.path.display()
            ));
        }
        None => out.push_str("  tesseract: missing\n"),
    }
    out.push_str(&format!("  qpdf: {}\n", show(&caps.binaries.qpdf)));
    out.push_str(&format!("  gs: {}\n", show(&caps.binaries.gs)));
    out.push_str(&format!(
        "  poppler (pdftoppm): {}\n",
        show(&caps.binaries.poppler)
    ));
    out.push_str(&format!("  ffmpeg: {}\n", show(&caps.binaries.ffmpeg)));
    out.push_str(&format!("  bwrap: {}\n", show(&caps.binaries.bwrap)));
    out.push_str(&format!(
        "  wl-clipboard: {}\n",
        show(&caps.binaries.wl_clipboard)
    ));

    let hints = install_hints(caps, family);
    out.push_str(&format!("\nInstall hints ({})\n", family.label()));
    if hints.is_empty() {
        out.push_str("  All checks passed. Nothing to install.\n");
    } else {
        for hint in hints {
            out.push_str(&format!("  {}: {}\n", hint.item, hint.hint));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_binaries() -> SystemBinaries {
        SystemBinaries {
            tesseract: None,
            qpdf: None,
            gs: None,
            poppler: None,
            ffmpeg: None,
            bwrap: None,
            wl_clipboard: None,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ittai-platform-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_portal_interfaces() {
        let xml = r#"
            <node>
              <interface name="org.freedesktop.portal.Screenshot">
                <method name="Screenshot"/>
              </interface>
              <interface name="org.freedesktop.portal.Notification"/>
              <interface name='org.freedesktop.portal.Camera'/>
              <interface name="org.freedesktop.DBus.Properties"/>
            </node>
        "#;
        let portals = parse_portal_xml(xml);
        assert!(portals.screenshot);
        assert!(portals.notification);
        assert!(portals.camera);
        assert!(!portals.global_shortcuts);
        assert!(!portals.file_chooser);
        assert_eq!(
            portals.missing(),
            vec!["GlobalShortcuts", "ScreenCast", "FileChooser", "Background"]
        );
        let none = parse_portal_xml("");
        assert_eq!(none.missing().len(), 7);
    }

    #[test]
    fn parses_tesseract_languages() {
        let output =
            "List of available languages in /usr/share/tesseract-ocr/5/tessdata/ (2):\neng\nosd\n";
        assert_eq!(parse_tesseract_langs(output), vec!["eng", "osd"]);

        let stderr_only = "List of available languages (3):\ndeu\neng\nfra\n";
        assert_eq!(
            parse_tesseract_langs(stderr_only),
            vec!["deu", "eng", "fra"]
        );
        assert!(parse_tesseract_langs("Error opening data file").is_empty());
    }

    #[test]
    fn session_and_compositor_detection() {
        let vars = |pairs: &[(&str, &str)]| {
            let map: std::collections::HashMap<String, String> = pairs
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect();
            move |key: &str| map.get(key).cloned()
        };

        let wayland = vars(&[
            ("XDG_SESSION_TYPE", "wayland"),
            ("XDG_CURRENT_DESKTOP", "ubuntu:GNOME"),
            ("WAYLAND_DISPLAY", "wayland-0"),
        ]);
        assert_eq!(session_from_env(&wayland), SessionType::Wayland);
        let compositor = compositor_from_env(&wayland, SessionType::Wayland);
        assert_eq!(compositor.as_deref(), Some("GNOME (Mutter)"));
        assert!(!layer_shell_supported(
            SessionType::Wayland,
            compositor.as_deref()
        ));

        let fallback = vars(&[("DISPLAY", ":0")]);
        assert_eq!(session_from_env(&fallback), SessionType::X11);
        assert_eq!(
            session_from_env(&vars(&[("WAYLAND_DISPLAY", "wayland-1")])),
            SessionType::Wayland
        );
        assert_eq!(session_from_env(&vars(&[])), SessionType::Unknown);

        let sway = vars(&[("SWAYSOCK", "/run/user/1000/sway.sock")]);
        let sway_comp = compositor_from_env(&sway, SessionType::Wayland);
        assert_eq!(sway_comp.as_deref(), Some("Sway"));
        assert!(layer_shell_supported(
            SessionType::Wayland,
            sway_comp.as_deref()
        ));
        assert!(!layer_shell_supported(SessionType::X11, Some("Sway")));

        let hypr = vars(&[("HYPRLAND_INSTANCE_SIGNATURE", "abc")]);
        let hypr_comp = compositor_from_env(&hypr, SessionType::Wayland);
        assert_eq!(hypr_comp.as_deref(), Some("Hyprland"));
        assert!(layer_shell_supported(
            SessionType::Wayland,
            hypr_comp.as_deref()
        ));
    }

    #[test]
    fn clipboard_backends_follow_tools_and_protocols() {
        let wayland = |key: &str| match key {
            "DISPLAY" => Some(":0".into()),
            "XDG_SESSION_TYPE" => Some("wayland".into()),
            _ => None,
        };
        let mut binaries = empty_binaries();
        let none = detect_clipboard(
            &wayland,
            SessionType::Wayland,
            Some("GNOME (Mutter)"),
            &binaries,
        );
        assert!(!none.any());
        assert_eq!(none.preferred(), ClipboardBackend::None);

        binaries.wl_clipboard = Some(PathBuf::from("/usr/bin/wl-copy"));
        let gnome = detect_clipboard(
            &wayland,
            SessionType::Wayland,
            Some("GNOME (Mutter)"),
            &binaries,
        );
        assert!(!gnome.wlr_data_control);
        assert!(!gnome.ext_data_control);

        let sway = detect_clipboard(&wayland, SessionType::Wayland, Some("Sway"), &binaries);
        assert!(sway.wlr_data_control);
        assert_eq!(sway.preferred(), ClipboardBackend::WlrDataControl);
    }

    #[test]
    fn finds_executables_in_path() {
        let dir = temp_dir("path");
        let bin = dir.join("demo-tool");
        fs::write(&bin, "#!/bin/sh\n").unwrap();
        let mut perms = fs::metadata(&bin).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&bin, perms).unwrap();

        let not_exec = dir.join("not-exec");
        fs::write(&not_exec, "").unwrap();
        let mut perms = fs::metadata(&not_exec).unwrap().permissions();
        perms.set_mode(0o644);
        fs::set_permissions(&not_exec, perms).unwrap();

        let path_var = format!("{}:/nonexistent", dir.display());
        assert_eq!(find_in_path("demo-tool", &path_var), Some(bin));
        assert!(find_in_path("not-exec", &path_var).is_none());
        assert!(find_in_path("missing-tool", &path_var).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn parses_distro_families() {
        let ubuntu = "NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n";
        assert_eq!(parse_os_release(ubuntu), DistroFamily::Debian);
        assert_eq!(
            parse_os_release("ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n"),
            DistroFamily::Fedora
        );
        assert_eq!(
            parse_os_release("ID=endeavouros\nID_LIKE=arch\n"),
            DistroFamily::Arch
        );
        assert_eq!(
            parse_os_release("ID=\"opensuse-leap\"\nID_LIKE=\"suse opensuse\"\n"),
            DistroFamily::Suse
        );
        assert_eq!(parse_os_release("ID=plan9\n"), DistroFamily::Unknown);
    }

    #[test]
    fn doctor_report_lists_missing_items_with_hints() {
        let caps = PlatformCapabilities {
            session_type: SessionType::Wayland,
            desktop: Some("ubuntu:GNOME".into()),
            compositor: Some("GNOME (Mutter)".into()),
            portals: Portals {
                notification: true,
                camera: true,
                ..Portals::default()
            },
            layer_shell: false,
            clipboard: ClipboardBackends {
                x11: false,
                wlr_data_control: false,
                ext_data_control: false,
            },
            binaries: empty_binaries(),
        };
        let hints = install_hints(&caps, DistroFamily::Debian);
        assert!(
            hints
                .iter()
                .any(|h| h.item == "qpdf" && h.hint.contains("sudo apt install -y qpdf"))
        );
        assert!(
            hints
                .iter()
                .any(|h| h.item == "tesseract" && h.hint.contains("tesseract-ocr"))
        );
        assert!(
            hints
                .iter()
                .any(|h| h.item == "poppler" && h.hint.contains("poppler-utils"))
        );
        assert!(hints.iter().any(|h| h.item == "portal Screenshot"));
        assert!(hints.iter().any(|h| h.item == "layer-shell"));
        // wl-clipboard missing already covers clipboard backend.
        assert!(!hints.iter().any(|h| h.item == "clipboard backend"));

        let arch = install_hints(&caps, DistroFamily::Arch);
        assert!(
            arch.iter()
                .any(|h| h.item == "poppler" && h.hint.contains("sudo pacman -S --needed poppler"))
        );
        let fedora = install_hints(&caps, DistroFamily::Fedora);
        assert!(
            fedora
                .iter()
                .any(|h| h.item == "qpdf" && h.hint.contains("sudo dnf install -y qpdf"))
        );

        let report = render_doctor_report(&caps, DistroFamily::Debian);
        assert!(report.contains("Session: wayland"));
        assert!(report.contains("[ok ] Notification"));
        assert!(report.contains("[no ] GlobalShortcuts"));
        assert!(report.contains("Layer-shell: unsupported"));
        assert!(report.contains("Install hints (Debian/Ubuntu (apt))"));
        assert!(report.contains("qpdf: sudo apt install -y qpdf"));
    }

    #[test]
    fn report_succeeds_with_everything_present() {
        let caps = PlatformCapabilities {
            session_type: SessionType::Wayland,
            desktop: Some("KDE".into()),
            compositor: Some("KDE Plasma (KWin)".into()),
            portals: Portals {
                global_shortcuts: true,
                screenshot: true,
                screencast: true,
                file_chooser: true,
                background: true,
                notification: true,
                camera: true,
            },
            layer_shell: true,
            clipboard: ClipboardBackends {
                x11: true,
                wlr_data_control: false,
                ext_data_control: true,
            },
            binaries: SystemBinaries {
                tesseract: Some(TesseractInfo {
                    path: PathBuf::from("/usr/bin/tesseract"),
                    languages: vec!["eng".into()],
                }),
                qpdf: Some(PathBuf::from("/usr/bin/qpdf")),
                gs: Some(PathBuf::from("/usr/bin/gs")),
                poppler: Some(PathBuf::from("/usr/bin/pdftoppm")),
                ffmpeg: Some(PathBuf::from("/usr/bin/ffmpeg")),
                bwrap: Some(PathBuf::from("/usr/bin/bwrap")),
                wl_clipboard: Some(PathBuf::from("/usr/bin/wl-copy")),
            },
        };
        assert!(install_hints(&caps, DistroFamily::Debian).is_empty());
        let report = render_doctor_report(&caps, DistroFamily::Debian);
        assert!(report.contains("All checks passed."));
        assert!(report.contains("languages: eng"));
        assert!(report.contains("Preferred: ext-data-control"));
    }

    #[test]
    fn cache_returns_valid_data() {
        invalidate_cache();
        let first = cached();
        let second = cached();
        assert_eq!(first, second);
        // Detection itself must never panic, even in a headless environment.
        let direct = detect();
        assert!(direct.portals.entries().len() == 7);
        assert_eq!(direct.binaries.entries().len(), 7);
    }

    #[test]
    fn finds_protocol_marker_bytes() {
        assert!(contains_bytes(
            b"abczwlr_data_control_manager_v1xyz",
            b"zwlr_data_control_manager_v1"
        ));
        assert!(!contains_bytes(b"abc", b"zwlr_data_control_manager_v1"));
        assert!(!contains_bytes(b"abc", b""));
    }
}
