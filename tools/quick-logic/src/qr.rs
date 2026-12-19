//! QR Studio logic: payload builders for URL, text, Wi-Fi, contact card and
//! email, QR generation with error correction levels, PNG/SVG rendering,
//! decoding from PNG/images, and a SQLite history that never stores Wi-Fi
//! passwords unless the user opts in.

use std::io::Cursor;

use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use qrcode::QrCode;
use qrcode::render::svg;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// Kind of QR payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum QrKind {
    /// Website link.
    Url,
    /// Plain text.
    Text,
    /// Wi-Fi network credentials.
    Wifi,
    /// Contact card (vCard 3.0).
    Contact,
    /// Email with optional subject and body.
    Email,
}

impl QrKind {
    /// Stable storage and history label.
    pub fn key(self) -> &'static str {
        match self {
            Self::Url => "url",
            Self::Text => "text",
            Self::Wifi => "wifi",
            Self::Contact => "contact",
            Self::Email => "email",
        }
    }
}

/// QR error correction level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum QrEc {
    /// About 7% recovery.
    L,
    /// About 15% recovery (default).
    #[default]
    M,
    /// About 25% recovery.
    Q,
    /// About 30% recovery.
    H,
}

impl QrEc {
    fn to_qrcode(self) -> qrcode::EcLevel {
        match self {
            Self::L => qrcode::EcLevel::L,
            Self::M => qrcode::EcLevel::M,
            Self::Q => qrcode::EcLevel::Q,
            Self::H => qrcode::EcLevel::H,
        }
    }
}

/// Wi-Fi fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiFields {
    /// Network name (SSID).
    pub ssid: String,
    /// Password or passphrase.
    pub password: String,
    /// Security type: `WPA`, `WEP` or `nopass`.
    pub security: String,
    /// Hidden network flag.
    pub hidden: bool,
}

/// Escape a Wi-Fi value for the `WIFI:` format: backslash, semicolon, comma,
/// colon and double quote get a backslash.
pub fn escape_wifi(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if matches!(ch, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Unescape one Wi-Fi field value.
fn unescape_wifi(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Build a `WIFI:` payload with proper escaping.
pub fn build_wifi(fields: &WifiFields) -> Result<String, String> {
    if fields.ssid.trim().is_empty() {
        return Err("Wi-Fi network name is empty".into());
    }
    let security = match fields.security.to_ascii_uppercase().as_str() {
        "WPA" | "WPA2" | "WPA3" | "WPA/WPA2" | "WPA2/WPA3" => "WPA",
        "WEP" => "WEP",
        "NOPASS" | "NONE" | "" => "nopass",
        other => return Err(format!("unknown Wi-Fi security type `{other}`")),
    };
    let mut out = format!("WIFI:T:{security};S:{};", escape_wifi(&fields.ssid));
    if security != "nopass" {
        out.push_str(&format!("P:{};", escape_wifi(&fields.password)));
    }
    if fields.hidden {
        out.push_str("H:true;");
    }
    out.push(';');
    Ok(out)
}

/// Parse a `WIFI:` payload back into fields (used for tests and editing).
pub fn parse_wifi(payload: &str) -> Result<WifiFields, String> {
    let body = payload
        .strip_prefix("WIFI:")
        .ok_or("not a WIFI: payload")?
        .trim_end_matches(';');
    let mut fields = WifiFields {
        ssid: String::new(),
        password: String::new(),
        security: "nopass".into(),
        hidden: false,
    };
    let mut current = String::new();
    let mut parts = Vec::new();
    let mut escaped = false;
    for ch in body.chars() {
        if escaped {
            current.push('\\');
            current.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ';' {
            parts.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    if escaped {
        return Err("dangling escape in Wi-Fi payload".into());
    }
    if !current.is_empty() {
        parts.push(current);
    }
    for part in parts {
        let Some((key, value)) = part.split_once(':') else {
            continue;
        };
        let value = unescape_wifi(value);
        match key {
            "T" => {
                fields.security = if value.eq_ignore_ascii_case("nopass") || value.is_empty() {
                    "nopass".into()
                } else {
                    value.to_ascii_uppercase()
                };
            }
            "S" => fields.ssid = value,
            "P" => fields.password = value,
            "H" => fields.hidden = value.eq_ignore_ascii_case("true") || value == "1",
            _ => {}
        }
    }
    if fields.ssid.is_empty() {
        return Err("Wi-Fi payload has no SSID".into());
    }
    Ok(fields)
}

/// Escape a vCard text value (comma, semicolon, backslash, newline).
pub fn escape_vcard(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(ch),
        }
    }
    out
}

/// Contact card fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ContactFields {
    /// Given name.
    pub first: String,
    /// Family name.
    pub last: String,
    /// Organization.
    pub organization: String,
    /// Phone number.
    pub phone: String,
    /// Email address.
    pub email: String,
    /// Website URL.
    pub website: String,
}

/// Build a vCard 3.0 payload.
pub fn build_contact(fields: &ContactFields) -> Result<String, String> {
    if fields.first.trim().is_empty()
        && fields.last.trim().is_empty()
        && fields.organization.trim().is_empty()
        && fields.phone.trim().is_empty()
        && fields.email.trim().is_empty()
    {
        return Err("contact needs at least a name, organization, phone or email".into());
    }
    let mut lines = vec!["BEGIN:VCARD".to_string(), "VERSION:3.0".to_string()];
    lines.push(format!(
        "N:{};{};;;",
        escape_vcard(fields.last.trim()),
        escape_vcard(fields.first.trim())
    ));
    let full_name = format!("{} {}", fields.first.trim(), fields.last.trim());
    if !full_name.trim().is_empty() {
        lines.push(format!("FN:{}", escape_vcard(full_name.trim())));
    }
    if !fields.organization.trim().is_empty() {
        lines.push(format!("ORG:{}", escape_vcard(fields.organization.trim())));
    }
    if !fields.phone.trim().is_empty() {
        lines.push(format!(
            "TEL;TYPE=CELL:{}",
            escape_vcard(fields.phone.trim())
        ));
    }
    if !fields.email.trim().is_empty() {
        lines.push(format!("EMAIL:{}", escape_vcard(fields.email.trim())));
    }
    if !fields.website.trim().is_empty() {
        lines.push(format!("URL:{}", escape_vcard(fields.website.trim())));
    }
    lines.push("END:VCARD".to_string());
    Ok(lines.join("\n"))
}

fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Build a `mailto:` payload with encoded subject and body.
pub fn build_email(to: &str, subject: &str, body: &str) -> Result<String, String> {
    let to = to.trim();
    if to.is_empty() || !to.contains('@') || to.contains(char::is_whitespace) {
        return Err("email address is not valid".into());
    }
    let mut out = format!("mailto:{}", percent_encode(to));
    let mut params = Vec::new();
    if !subject.trim().is_empty() {
        params.push(format!("subject={}", percent_encode(subject.trim())));
    }
    if !body.is_empty() {
        params.push(format!("body={}", percent_encode(body)));
    }
    if !params.is_empty() {
        out.push('?');
        out.push_str(&params.join("&"));
    }
    Ok(out)
}

/// Validate and normalize a URL payload.
pub fn build_url(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("URL is empty".into());
    }
    if trimmed.len() > 4096 {
        return Err("URL is too long for a QR code".into());
    }
    if trimmed.chars().any(|ch| ch == '\n' || ch == '\r') {
        return Err("URL must be one line".into());
    }
    Ok(trimmed.to_string())
}

/// Validate a plain text payload.
pub fn build_text(input: &str) -> Result<String, String> {
    if input.is_empty() {
        return Err("text is empty".into());
    }
    if input.len() > 8000 {
        return Err("text is too long for a QR code".into());
    }
    Ok(input.to_string())
}

/// Generate the module matrix for a payload.
pub fn matrix(data: &str, ec: QrEc) -> Result<Vec<Vec<bool>>, String> {
    if data.is_empty() {
        return Err("QR content is empty".into());
    }
    let code = QrCode::with_error_correction_level(data.as_bytes(), ec.to_qrcode())
        .map_err(|error| format!("cannot generate QR code: {error}"))?;
    let width = code.width();
    let colors = code.to_colors();
    let mut rows = Vec::with_capacity(width);
    for y in 0..width {
        let mut row = Vec::with_capacity(width);
        for x in 0..width {
            row.push(colors[y * width + x] == qrcode::Color::Dark);
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Render a QR code as an RGB PNG. `size` is the requested minimum edge in
/// pixels; the actual edge is rounded up to whole modules with a 4-module
/// quiet zone. Clamped to 32..=4096.
pub fn render_png(data: &str, ec: QrEc, size: u32) -> Result<Vec<u8>, String> {
    let rows = matrix(data, ec)?;
    let modules = rows.len() as u32;
    let quiet = 4u32;
    let total_modules = modules + quiet * 2;
    let requested = size.clamp(32, 4096);
    let scale = (requested / total_modules).max(1);
    let side = total_modules * scale;
    let mut pixels = vec![255u8; (side * side * 3) as usize];
    for (y, row) in rows.iter().enumerate() {
        for (x, dark) in row.iter().enumerate() {
            if !*dark {
                continue;
            }
            let px = (x as u32 + quiet) * scale;
            let py = (y as u32 + quiet) * scale;
            for dy in 0..scale {
                for dx in 0..scale {
                    let index = (((py + dy) * side + px + dx) * 3) as usize;
                    pixels[index] = 0;
                    pixels[index + 1] = 0;
                    pixels[index + 2] = 0;
                }
            }
        }
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, side, side);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|error| format!("cannot write PNG header: {error}"))?;
        writer
            .write_image_data(&pixels)
            .map_err(|error| format!("cannot write PNG data: {error}"))?;
    }
    Ok(out)
}

/// Render a QR code as SVG text. `size` sets the minimum edge in pixels.
pub fn render_svg(data: &str, ec: QrEc, size: u32) -> Result<String, String> {
    if data.is_empty() {
        return Err("QR content is empty".into());
    }
    let code = QrCode::with_error_correction_level(data.as_bytes(), ec.to_qrcode())
        .map_err(|error| format!("cannot generate QR code: {error}"))?;
    let requested = size.clamp(32, 4096);
    let svg = code
        .render::<svg::Color>()
        .min_dimensions(requested, requested)
        .quiet_zone(true)
        .build();
    Ok(svg)
}

const MAX_SCAN_DIMENSION: usize = 4096;
const MAX_SCAN_PIXELS: usize = 16_000_000;

/// Decode QR codes from RGBA pixels. Untrusted size limits apply.
pub fn decode_rgba(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<String>, String> {
    if width == 0 || height == 0 {
        return Err("image is empty".into());
    }
    if width > MAX_SCAN_DIMENSION || height > MAX_SCAN_DIMENSION || width * height > MAX_SCAN_PIXELS
    {
        return Err("image is too large to scan".into());
    }
    if rgba.len() < width * height * 4 {
        return Err("image data is shorter than its size".into());
    }
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        let index = (y * width + x) * 4;
        let r = f64::from(rgba[index]);
        let g = f64::from(rgba[index + 1]);
        let b = f64::from(rgba[index + 2]);
        let alpha = f64::from(rgba[index + 3]) / 255.0;
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        (luma * alpha + 255.0 * (1.0 - alpha))
            .round()
            .clamp(0.0, 255.0) as u8
    });
    let grids = image.detect_grids();
    let mut found = Vec::new();
    let mut last_error = String::new();
    for grid in grids {
        match grid.decode() {
            Ok((_meta, content)) => found.push(content),
            Err(error) => last_error = error.to_string(),
        }
    }
    if found.is_empty() {
        if last_error.is_empty() {
            Err("no QR code found in the image".into())
        } else {
            Err(format!("QR code could not be read: {last_error}"))
        }
    } else {
        Ok(found)
    }
}

/// Decode QR codes from PNG bytes.
pub fn decode_png(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.len() > 20 * 1024 * 1024 {
        return Err("image file is too large to scan".into());
    }
    let decoder = png::Decoder::new(Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|error| format!("cannot read PNG: {error}"))?;
    let info = reader.info();
    let width = info.width as usize;
    let height = info.height as usize;
    if width > MAX_SCAN_DIMENSION || height > MAX_SCAN_DIMENSION || width * height > MAX_SCAN_PIXELS
    {
        return Err("image is too large to scan".into());
    }
    let mut buffer = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|error| format!("cannot decode PNG: {error}"))?;
    let data = &buffer[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(width * height * 4);
            for pixel in data.as_chunks::<3>().0 {
                out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(width * height * 4);
            for &value in data {
                out.extend_from_slice(&[value, value, value, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(width * height * 4);
            for pixel in data.as_chunks::<2>().0 {
                out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
            out
        }
        png::ColorType::Indexed => {
            return Err("indexed PNG images are not supported; save as RGB or RGBA".into());
        }
    };
    decode_rgba(width, height, &rgba)
}

/// One history entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// Row id.
    pub id: i64,
    /// Payload kind key.
    pub kind: String,
    /// Short label such as the URL or Wi-Fi SSID.
    pub label: String,
    /// Payload; Wi-Fi passwords are redacted unless opted in.
    pub payload: String,
    /// Creation time in unix seconds.
    pub created_unix: i64,
}

/// Replace the Wi-Fi password field with an empty value before saving.
pub fn redact_wifi(payload: &str) -> String {
    let Some(body) = payload.strip_prefix("WIFI:") else {
        return payload.to_string();
    };
    let mut out = String::from("WIFI:");
    let mut segment = String::new();
    let mut escaped = false;
    for ch in body.chars() {
        if escaped {
            segment.push('\\');
            segment.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == ';' {
            if let Some(rest) = segment.strip_prefix("P:") {
                let _ = rest;
                segment.clear();
                segment.push_str("P:");
            }
            out.push_str(&segment);
            out.push(';');
            segment.clear();
        } else {
            segment.push(ch);
        }
    }
    if escaped {
        segment.push('\\');
    }
    out.push_str(&segment);
    out
}

/// SQLite QR history store.
pub struct QrHistory {
    connection: Connection,
}

impl QrHistory {
    /// Open or create the history database at a path.
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        let connection =
            Connection::open(path).map_err(|error| format!("cannot open QR history: {error}"))?;
        let store = Self { connection };
        store.init()?;
        Ok(store)
    }

    /// In-memory store for tests.
    pub fn open_in_memory() -> Result<Self, String> {
        let connection = Connection::open_in_memory()
            .map_err(|error| format!("cannot open QR history: {error}"))?;
        let store = Self { connection };
        store.init()?;
        Ok(store)
    }

    fn init(&self) -> Result<(), String> {
        self.connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS qr_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    kind TEXT NOT NULL,
                    label TEXT NOT NULL,
                    payload TEXT NOT NULL,
                    created_unix INTEGER NOT NULL
                );",
            )
            .map_err(|error| format!("cannot prepare QR history: {error}"))
    }

    /// Save a generated payload. Wi-Fi passwords are removed unless
    /// `save_wifi_password` is true.
    pub fn save(
        &self,
        kind: QrKind,
        label: &str,
        payload: &str,
        created_unix: i64,
        save_wifi_password: bool,
    ) -> Result<i64, String> {
        let stored_payload = if kind == QrKind::Wifi && !save_wifi_password {
            redact_wifi(payload)
        } else {
            payload.to_string()
        };
        let stored_label = if kind == QrKind::Wifi && !save_wifi_password {
            redact_wifi(label)
        } else {
            label.to_string()
        };
        self.connection
            .execute(
                "INSERT INTO qr_history(kind, label, payload, created_unix) VALUES (?1, ?2, ?3, ?4)",
                params![kind.key(), stored_label, stored_payload, created_unix],
            )
            .map_err(|error| format!("cannot save QR history: {error}"))?;
        Ok(self.connection.last_insert_rowid())
    }

    /// History entries, newest first.
    pub fn list(&self, limit: usize) -> Result<Vec<HistoryEntry>, String> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT id, kind, label, payload, created_unix FROM qr_history
                 ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|error| format!("cannot read QR history: {error}"))?;
        let rows = statement
            .query_map(params![limit as i64], |row| {
                Ok(HistoryEntry {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    label: row.get(2)?,
                    payload: row.get(3)?,
                    created_unix: row.get(4)?,
                })
            })
            .map_err(|error| format!("cannot read QR history: {error}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|error| format!("cannot read QR history: {error}"))?);
        }
        Ok(out)
    }

    /// Remove one history entry.
    pub fn delete(&self, id: i64) -> Result<(), String> {
        self.connection
            .execute("DELETE FROM qr_history WHERE id = ?1", params![id])
            .map_err(|error| format!("cannot remove QR history: {error}"))?;
        Ok(())
    }
}

/// History database path.
pub fn history_path() -> std::path::PathBuf {
    ittai_storage::Paths::from_env()
        .map(|paths| paths.data_dir.join("quick").join("qr-history.db"))
        .unwrap_or_else(|_| std::env::temp_dir().join("ittai-qr-history.db"))
}

/// Tool spec for QR Studio.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "qr-studio".into(),
        name: "QR Studio".into(),
        short_description: "Generate and scan QR codes, including Wi-Fi and contacts".into(),
        long_description: "Generate QR codes from URL, text, Wi-Fi credentials, contact cards and email with live preview, error correction levels and PNG/SVG export with a size option plus copy image. Wi-Fi payload fields are escaped and passwords never enter history unless you opt in. Scan QR codes from an image file or the clipboard image. Webcam scanning needs PipeWire or GStreamer and is planned as an optional official plugin instead of a heavy default dependency; screen-region scanning is wired after Prompt 8.".into(),
        category: ToolCategory::Images,
        keywords: vec![
            "qr".into(),
            "qrcode".into(),
            "wifi".into(),
            "contact".into(),
            "scan".into(),
        ],
        icon: "qr-studio".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-quick".into(),
            args: vec!["run".into(), "qr-studio".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

fn flag_of(flags: &[String], name: &str) -> Option<String> {
    let prefix = format!("--{name}=");
    flags
        .iter()
        .find_map(|flag| flag.strip_prefix(&prefix).map(str::to_string))
}

/// Headless JSON mode: build and export QR payloads or scan a PNG file.
/// Flags: `--kind=url|text|wifi|contact|email`, `--text=`, `--url=`,
/// `--ssid=`, `--password=`, `--security=`, `--hidden`, `--first=`, `--last=`,
/// `--org=`, `--phone=`, `--email=`, `--website=`, `--to=`, `--subject=`,
/// `--body=`, `--ec=l|m|q|h`, `--size=`, `--save-png=<path>`,
/// `--save-svg=<path>`, `--scan=<png path>`, `--history-db=<path>`,
/// `--save-history`, `--save-wifi-password`.
pub fn run_headless(flags: &[String]) -> Result<JsonValue, String> {
    if let Some(scan) = flag_of(flags, "scan") {
        let bytes = std::fs::read(&scan).map_err(|error| format!("cannot read {scan}: {error}"))?;
        let codes = decode_png(&bytes)?;
        return Ok(json!({ "tool": "qr-studio", "scan": scan, "codes": codes }));
    }
    let kind = match flag_of(flags, "kind").as_deref().unwrap_or("text") {
        "url" => QrKind::Url,
        "text" => QrKind::Text,
        "wifi" => QrKind::Wifi,
        "contact" => QrKind::Contact,
        "email" => QrKind::Email,
        other => return Err(format!("unknown QR kind `{other}`")),
    };
    let has = |name: &str| flags.iter().any(|flag| flag == &format!("--{name}"));
    let (payload, label) = match kind {
        QrKind::Url => {
            let payload = build_url(
                &flag_of(flags, "url")
                    .or_else(|| flag_of(flags, "text"))
                    .unwrap_or_default(),
            )?;
            let label = payload.clone();
            (payload, label)
        }
        QrKind::Text => {
            let payload = build_text(&flag_of(flags, "text").unwrap_or_default())?;
            let label = payload
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(48)
                .collect::<String>();
            (payload, label)
        }
        QrKind::Wifi => {
            let fields = WifiFields {
                ssid: flag_of(flags, "ssid").unwrap_or_default(),
                password: flag_of(flags, "password").unwrap_or_default(),
                security: flag_of(flags, "security").unwrap_or_else(|| "WPA".into()),
                hidden: has("hidden"),
            };
            let payload = build_wifi(&fields)?;
            (payload, fields.ssid)
        }
        QrKind::Contact => {
            let fields = ContactFields {
                first: flag_of(flags, "first").unwrap_or_default(),
                last: flag_of(flags, "last").unwrap_or_default(),
                organization: flag_of(flags, "org").unwrap_or_default(),
                phone: flag_of(flags, "phone").unwrap_or_default(),
                email: flag_of(flags, "email").unwrap_or_default(),
                website: flag_of(flags, "website").unwrap_or_default(),
            };
            let label = format!("{} {}", fields.first.trim(), fields.last.trim())
                .trim()
                .to_string();
            let payload = build_contact(&fields)?;
            (
                payload,
                if label.is_empty() {
                    fields.organization
                } else {
                    label
                },
            )
        }
        QrKind::Email => {
            let to = flag_of(flags, "to")
                .or_else(|| flag_of(flags, "email"))
                .unwrap_or_default();
            let payload = build_email(
                &to,
                &flag_of(flags, "subject").unwrap_or_default(),
                &flag_of(flags, "body").unwrap_or_default(),
            )?;
            (payload, to)
        }
    };
    let ec = match flag_of(flags, "ec").as_deref().unwrap_or("m") {
        "l" | "L" => QrEc::L,
        "m" | "M" => QrEc::M,
        "q" | "Q" => QrEc::Q,
        "h" | "H" => QrEc::H,
        other => return Err(format!("unknown error correction level `{other}`")),
    };
    let size: u32 = flag_of(flags, "size")
        .map(|value| {
            value
                .parse()
                .map_err(|_| "--size must be a number".to_string())
        })
        .transpose()?
        .unwrap_or(256);
    let png = render_png(&payload, ec, size)?;
    let svg = render_svg(&payload, ec, size)?;
    if let Some(path) = flag_of(flags, "save-png") {
        std::fs::write(&path, &png).map_err(|error| format!("cannot write {path}: {error}"))?;
    }
    if let Some(path) = flag_of(flags, "save-svg") {
        std::fs::write(&path, svg.as_bytes())
            .map_err(|error| format!("cannot write {path}: {error}"))?;
    }
    let mut history_id = None;
    if has("save-history") {
        let db_path = flag_of(flags, "history-db")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(history_path);
        let history = QrHistory::open(&db_path)?;
        history_id = Some(history.save(kind, &label, &payload, 0, has("save-wifi-password"))?);
    }
    Ok(json!({
        "tool": "qr-studio",
        "kind": kind.key(),
        "label": label,
        "payload": payload,
        "ec": format!("{ec:?}"),
        "size": size,
        "png_bytes": png.len(),
        "svg_bytes": svg.len(),
        "history_id": history_id,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_escaping_roundtrip_and_formats() {
        let tricky = WifiFields {
            ssid: r#"Cafe;Net "5G", guest: \1"#.into(),
            password: r#"p;w,o:r\d"q"#.into(),
            security: "WPA".into(),
            hidden: true,
        };
        let payload = build_wifi(&tricky).unwrap();
        assert_eq!(
            payload,
            r#"WIFI:T:WPA;S:Cafe\;Net \"5G\"\, guest\: \\1;P:p\;w\,o\:r\\d\"q;H:true;;"#
        );
        assert_eq!(escape_wifi(r#"a;b,c:d"e\f"#), r#"a\;b\,c\:d\"e\\f"#);
        let parsed = parse_wifi(&payload).unwrap();
        assert_eq!(parsed, tricky);
        let open = WifiFields {
            ssid: "OpenNet".into(),
            password: String::new(),
            security: "nopass".into(),
            hidden: false,
        };
        let payload = build_wifi(&open).unwrap();
        assert_eq!(payload, "WIFI:T:nopass;S:OpenNet;;");
        assert_eq!(parse_wifi(&payload).unwrap(), open);
        let wep = WifiFields {
            ssid: "Old".into(),
            password: "abc".into(),
            security: "wep".into(),
            hidden: false,
        };
        let payload = build_wifi(&wep).unwrap();
        assert_eq!(payload, "WIFI:T:WEP;S:Old;P:abc;;");
        assert!(
            build_wifi(&WifiFields {
                ssid: "  ".into(),
                ..wep.clone()
            })
            .is_err()
        );
        assert!(
            build_wifi(&WifiFields {
                security: "magic".into(),
                ..wep
            })
            .is_err()
        );
    }

    #[test]
    fn contact_and_email_formats() {
        let contact = build_contact(&ContactFields {
            first: "Ada".into(),
            last: "Lovelace".into(),
            organization: "Analytical, Engines; Ltd".into(),
            phone: "+44 20 1234".into(),
            email: "ada@example.com".into(),
            website: String::new(),
        })
        .unwrap();
        assert_eq!(
            contact,
            "BEGIN:VCARD\nVERSION:3.0\nN:Lovelace;Ada;;;\nFN:Ada Lovelace\nORG:Analytical\\, Engines\\; Ltd\nTEL;TYPE=CELL:+44 20 1234\nEMAIL:ada@example.com\nEND:VCARD"
        );
        assert_eq!(escape_vcard("a,b;c\\d\ne"), "a\\,b\\;c\\\\d\\ne");
        assert!(build_contact(&ContactFields::default()).is_err());
        let email = build_email("ada@example.com", "Hello & bye", "Line 1\nLine 2").unwrap();
        assert_eq!(
            email,
            "mailto:ada%40example.com?subject=Hello%20%26%20bye&body=Line%201%0ALine%202"
        );
        assert_eq!(
            build_email("ada@example.com", "", "").unwrap(),
            "mailto:ada%40example.com"
        );
        assert!(build_email("not-an-email", "x", "y").is_err());
        assert!(build_email("a b@example.com", "x", "y").is_err());
        assert_eq!(
            build_url("  https://example.com/a?b=1 ").unwrap(),
            "https://example.com/a?b=1"
        );
        assert!(build_url("   ").is_err());
        assert!(build_url("a\nb").is_err());
        assert_eq!(build_text("hello").unwrap(), "hello");
        assert!(build_text("").is_err());
        assert!(build_text(&"x".repeat(8001)).is_err());
    }

    #[test]
    fn qr_png_svg_roundtrip_through_scanner() {
        for (ec, payload) in [
            (QrEc::L, "https://example.com/ittai"),
            (QrEc::M, "hello QR world"),
            (QrEc::Q, "WIFI:T:WPA;S:Home;P:secret123;;"),
            (
                QrEc::H,
                "BEGIN:VCARD\nVERSION:3.0\nN:Lovelace;Ada;;;\nFN:Ada Lovelace\nEND:VCARD",
            ),
        ] {
            let png = render_png(payload, ec, 320).unwrap();
            assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
            let decoded = decode_png(&png).unwrap();
            assert_eq!(decoded, vec![payload.to_string()], "ec {ec:?}");
            let svg = render_svg(payload, ec, 256).unwrap();
            assert!(svg.starts_with("<?xml"), "{}", &svg[..20.min(svg.len())]);
            assert!(svg.contains("<svg"));
            assert!(svg.contains("</svg>"));
        }
        let rows = matrix("size test", QrEc::M).unwrap();
        assert_eq!(rows.len(), rows[0].len());
        assert!(rows.len() >= 21);
        // Size option produces a larger image.
        let small = render_png("size test", QrEc::M, 64).unwrap();
        let large = render_png("size test", QrEc::M, 1024).unwrap();
        assert!(large.len() > small.len());
        assert!(decode_png(&large).unwrap()[0] == "size test");
        assert!(render_png("", QrEc::M, 100).is_err());
        assert!(render_svg("", QrEc::M, 100).is_err());
    }

    #[test]
    fn scanner_rejects_bad_images_and_finds_nothing_in_blank() {
        assert!(decode_png(b"not a png").is_err());
        let blank = vec![255u8; 64 * 64 * 4];
        let error = decode_rgba(64, 64, &blank).unwrap_err();
        assert!(error.contains("no QR code"));
        assert!(decode_rgba(0, 0, &[]).is_err());
        assert!(decode_rgba(10, 10, &[0u8; 4]).is_err());
        assert!(decode_rgba(5000, 10, &[]).is_err());
    }

    #[test]
    fn history_never_stores_wifi_password_unless_enabled() {
        let store = QrHistory::open_in_memory().unwrap();
        let wifi = build_wifi(&WifiFields {
            ssid: "Home;Net".into(),
            password: "super-secret".into(),
            security: "WPA".into(),
            hidden: false,
        })
        .unwrap();
        let id = store
            .save(QrKind::Wifi, "Home;Net", &wifi, 100, false)
            .unwrap();
        let entry = &store.list(10).unwrap()[0];
        assert_eq!(entry.id, id);
        assert!(!entry.payload.contains("super-secret"));
        assert!(!entry.label.contains("super-secret"));
        assert!(entry.payload.contains("S:Home\\;Net"));
        assert!(entry.payload.contains("P:;"));
        assert_eq!(parse_wifi(&entry.payload).unwrap().ssid, "Home;Net");
        // Saving with opt-in keeps the password.
        store
            .save(QrKind::Wifi, "Home;Net", &wifi, 101, true)
            .unwrap();
        let latest = &store.list(10).unwrap()[0];
        assert!(latest.payload.contains("super-secret"));
        // Other kinds are untouched.
        store
            .save(
                QrKind::Url,
                "https://example.com",
                "https://example.com",
                102,
                false,
            )
            .unwrap();
        let entries = store.list(10).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].kind, "url");
        store.delete(entries[0].id).unwrap();
        assert_eq!(store.list(10).unwrap().len(), 2);
        assert_eq!(redact_wifi(&wifi), "WIFI:T:WPA;S:Home\\;Net;P:;;");
    }
}
