//! Color math and palette storage: HEX, RGB, HSL and OKLCH conversion, WCAG
//! contrast checks, recent colors and named palettes in SQLite with GPL and
//! plain text export.

use ittai_core::tool::{
    LaunchTarget, PortalInterface, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec,
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

/// 8-bit sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb {
    /// Red 0..255.
    pub r: u8,
    /// Green 0..255.
    pub g: u8,
    /// Blue 0..255.
    pub b: u8,
}

/// HSL color with hue 0..360 and saturation/lightness 0..100.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Hsl {
    /// Hue in degrees.
    pub h: f64,
    /// Saturation in percent.
    pub s: f64,
    /// Lightness in percent.
    pub l: f64,
}

/// OKLCH color: perceptual lightness 0..1, chroma, hue in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Oklch {
    /// Lightness 0..1.
    pub l: f64,
    /// Chroma.
    pub c: f64,
    /// Hue in degrees.
    pub h: f64,
}

impl Rgb {
    /// Parse `#rgb`, `#rrggbb` or the same without `#`.
    pub fn parse_hex(input: &str) -> Result<Self, String> {
        let text = input.trim().trim_start_matches('#');
        let bytes = text.as_bytes();
        if bytes.len() != 3 && bytes.len() != 6 {
            return Err(format!("invalid HEX color `{input}`: use #RGB or #RRGGBB"));
        }
        let parse = |part: &str| -> Result<u8, String> {
            u8::from_str_radix(part, 16)
                .map_err(|_| format!("invalid HEX color `{input}`: use hex digits 0-9 and A-F"))
        };
        if bytes.len() == 3 {
            let mut values = [0u8; 3];
            for (index, &byte) in bytes.iter().enumerate() {
                let digit = (byte as char).to_digit(16).ok_or_else(|| {
                    format!("invalid HEX color `{input}`: use hex digits 0-9 and A-F")
                })? as u8;
                values[index] = digit * 17;
            }
            Ok(Self {
                r: values[0],
                g: values[1],
                b: values[2],
            })
        } else {
            let mut values = [0u8; 3];
            for (index, chunk) in text.as_bytes().chunks(2).enumerate() {
                let part =
                    std::str::from_utf8(chunk).map_err(|_| "invalid HEX color".to_string())?;
                values[index] = parse(part)?;
            }
            Ok(Self {
                r: values[0],
                g: values[1],
                b: values[2],
            })
        }
    }

    /// Uppercase `#RRGGBB`.
    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// `rgb(r, g, b)` string.
    pub fn rgb_string(self) -> String {
        format!("rgb({}, {}, {})", self.r, self.g, self.b)
    }

    /// Convert to HSL.
    pub fn to_hsl(self) -> Hsl {
        let r = f64::from(self.r) / 255.0;
        let g = f64::from(self.g) / 255.0;
        let b = f64::from(self.b) / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) / 2.0;
        let delta = max - min;
        if delta <= f64::EPSILON {
            return Hsl {
                h: 0.0,
                s: 0.0,
                l: l * 100.0,
            };
        }
        let s = delta / (1.0 - (2.0 * l - 1.0).abs());
        let h = if (max - r).abs() < f64::EPSILON {
            60.0 * (((g - b) / delta) % 6.0)
        } else if (max - g).abs() < f64::EPSILON {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        Hsl {
            h: ((h % 360.0) + 360.0) % 360.0,
            s: s * 100.0,
            l: l * 100.0,
        }
    }

    /// Convert to OKLCH using the standard OKLab matrix for sRGB.
    pub fn to_oklch(self) -> Oklch {
        let linear = |channel: u8| -> f64 {
            let c = f64::from(channel) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let r = linear(self.r);
        let g = linear(self.g);
        let b = linear(self.b);
        let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
        let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
        let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;
        let l_ = l.cbrt();
        let m_ = m.cbrt();
        let s_ = s.cbrt();
        let ok_l = 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_;
        let ok_a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_;
        let ok_b = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_;
        let c = ok_a.hypot(ok_b);
        let mut h = ok_b.atan2(ok_a).to_degrees();
        if h < 0.0 {
            h += 360.0;
        }
        Oklch {
            l: ok_l,
            c,
            h: if c < 1e-9 { 0.0 } else { h },
        }
    }
}

impl Hsl {
    /// Convert HSL to sRGB.
    pub fn to_rgb(self) -> Rgb {
        let h = (self.h % 360.0 + 360.0) % 360.0;
        let s = self.s.clamp(0.0, 100.0) / 100.0;
        let l = self.l.clamp(0.0, 100.0) / 100.0;
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = l - c / 2.0;
        let (r, g, b) = match h {
            value if value < 60.0 => (c, x, 0.0),
            value if value < 120.0 => (x, c, 0.0),
            value if value < 180.0 => (0.0, c, x),
            value if value < 240.0 => (0.0, x, c),
            value if value < 300.0 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let to_u8 = |value: f64| ((value + m).clamp(0.0, 1.0) * 255.0).round() as u8;
        Rgb {
            r: to_u8(r),
            g: to_u8(g),
            b: to_u8(b),
        }
    }

    /// `hsl(h, s%, l%)` string.
    pub fn format(self) -> String {
        format!("hsl({:.1}, {:.1}%, {:.1}%)", self.h, self.s, self.l)
    }
}

impl Oklch {
    /// Convert OKLCH back to sRGB, clamped to the sRGB gamut.
    pub fn to_rgb(self) -> Rgb {
        let a = self.c * self.h.to_radians().cos();
        let b = self.c * self.h.to_radians().sin();
        let l_ = self.l + 0.3963377774 * a + 0.2158037573 * b;
        let m_ = self.l - 0.1055613458 * a - 0.0638541728 * b;
        let s_ = self.l - 0.0894841775 * a - 1.2914855480 * b;
        let l = l_ * l_ * l_;
        let m = m_ * m_ * m_;
        let s = s_ * s_ * s_;
        let r = 4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
        let g = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
        let b = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;
        let encode = |value: f64| -> u8 {
            let c = value.clamp(0.0, 1.0);
            let gamma = if c <= 0.0031308 {
                12.92 * c
            } else {
                1.055 * c.powf(1.0 / 2.4) - 0.055
            };
            (gamma.clamp(0.0, 1.0) * 255.0).round() as u8
        };
        Rgb {
            r: encode(r),
            g: encode(g),
            b: encode(b),
        }
    }

    /// `oklch(l c h)` string.
    pub fn format(self) -> String {
        format!("oklch({:.3} {:.3} {:.1})", self.l, self.c, self.h)
    }
}

/// WCAG relative luminance of an sRGB color.
pub fn relative_luminance(color: Rgb) -> f64 {
    let channel = |value: u8| -> f64 {
        let c = f64::from(value) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// WCAG contrast ratio between two colors, 1.0 to 21.0.
pub fn contrast_ratio(first: Rgb, second: Rgb) -> f64 {
    let a = relative_luminance(first);
    let b = relative_luminance(second);
    let lighter = a.max(b);
    let darker = a.min(b);
    (lighter + 0.05) / (darker + 0.05)
}

/// WCAG pass/fail results for a color pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContrastReport {
    /// Ratio from 1.0 to 21.0.
    pub ratio: f64,
    /// Normal text AA (>= 4.5).
    pub aa_normal: bool,
    /// Normal text AAA (>= 7.0).
    pub aaa_normal: bool,
    /// Large text AA (>= 3.0).
    pub aa_large: bool,
    /// Large text AAA (>= 4.5).
    pub aaa_large: bool,
}

/// Evaluate WCAG thresholds for two colors.
pub fn contrast_report(first: Rgb, second: Rgb) -> ContrastReport {
    let ratio = contrast_ratio(first, second);
    ContrastReport {
        ratio,
        aa_normal: ratio >= 4.5,
        aaa_normal: ratio >= 7.0,
        aa_large: ratio >= 3.0,
        aaa_large: ratio >= 4.5,
    }
}

/// One color in a palette.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaletteEntry {
    /// Uppercase `#RRGGBB`.
    pub hex: String,
    /// Optional color name.
    pub name: String,
}

/// Export a palette in GIMP GPL format.
pub fn palette_to_gpl(name: &str, entries: &[PaletteEntry]) -> Result<String, String> {
    let mut out = String::from("GIMP Palette\n");
    out.push_str(&format!("Name: {}\n", name.replace('\n', " ")));
    out.push_str("Columns: 0\n#\n");
    for entry in entries {
        let rgb = Rgb::parse_hex(&entry.hex)?;
        if entry.name.is_empty() {
            out.push_str(&format!("{:3} {:3} {:3}\n", rgb.r, rgb.g, rgb.b));
        } else {
            out.push_str(&format!(
                "{:3} {:3} {:3}\t{}\n",
                rgb.r,
                rgb.g,
                rgb.b,
                entry.name.replace('\n', " ")
            ));
        }
    }
    Ok(out)
}

/// Export a palette as plain text, one color per line.
pub fn palette_to_plain(entries: &[PaletteEntry]) -> Result<String, String> {
    let mut out = String::new();
    for entry in entries {
        let rgb = Rgb::parse_hex(&entry.hex)?;
        if entry.name.is_empty() {
            out.push_str(&format!("{}\n", rgb.hex()));
        } else {
            out.push_str(&format!(
                "{}\t{}\n",
                rgb.hex(),
                entry.name.replace('\n', " ")
            ));
        }
    }
    Ok(out)
}

/// SQLite store for recent colors and named palettes.
pub struct ColorStore {
    connection: Connection,
}

impl ColorStore {
    /// Open or create a palette database at a path.
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        let connection =
            Connection::open(path).map_err(|error| format!("cannot open color store: {error}"))?;
        let store = Self { connection };
        store.init()?;
        Ok(store)
    }

    /// In-memory store for tests.
    pub fn open_in_memory() -> Result<Self, String> {
        let connection = Connection::open_in_memory()
            .map_err(|error| format!("cannot open color store: {error}"))?;
        let store = Self { connection };
        store.init()?;
        Ok(store)
    }

    fn init(&self) -> Result<(), String> {
        self.connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS recent_colors (
                    hex TEXT PRIMARY KEY,
                    used_unix INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS palettes (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    created_unix INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS palette_colors (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    palette_id INTEGER NOT NULL,
                    hex TEXT NOT NULL,
                    name TEXT NOT NULL DEFAULT '',
                    FOREIGN KEY (palette_id) REFERENCES palettes(id) ON DELETE CASCADE
                );",
            )
            .map_err(|error| format!("cannot prepare color store: {error}"))
    }

    /// Remember a recent color, newest first, keeping at most 24 entries.
    pub fn add_recent(&self, hex: &str, now_unix: i64) -> Result<(), String> {
        let normalized = Rgb::parse_hex(hex)?.hex();
        self.connection
            .execute(
                "INSERT INTO recent_colors(hex, used_unix) VALUES (?1, ?2)
                 ON CONFLICT(hex) DO UPDATE SET used_unix = excluded.used_unix",
                params![normalized, now_unix],
            )
            .map_err(|error| format!("cannot save recent color: {error}"))?;
        self.connection
            .execute(
                "DELETE FROM recent_colors WHERE hex NOT IN (
                    SELECT hex FROM recent_colors ORDER BY used_unix DESC LIMIT 24
                )",
                [],
            )
            .map_err(|error| format!("cannot trim recent colors: {error}"))?;
        Ok(())
    }

    /// Recent colors, newest first.
    pub fn recent(&self) -> Result<Vec<String>, String> {
        let mut statement = self
            .connection
            .prepare("SELECT hex FROM recent_colors ORDER BY used_unix DESC")
            .map_err(|error| format!("cannot read recent colors: {error}"))?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| format!("cannot read recent colors: {error}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|error| format!("cannot read recent colors: {error}"))?);
        }
        Ok(out)
    }

    /// Create a named palette and return its id. Existing names are reused.
    pub fn create_palette(&self, name: &str, now_unix: i64) -> Result<i64, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("palette name is empty".into());
        }
        self.connection
            .execute(
                "INSERT OR IGNORE INTO palettes(name, created_unix) VALUES (?1, ?2)",
                params![trimmed, now_unix],
            )
            .map_err(|error| format!("cannot create palette: {error}"))?;
        self.connection
            .query_row(
                "SELECT id FROM palettes WHERE name = ?1",
                params![trimmed],
                |row| row.get(0),
            )
            .map_err(|error| format!("cannot find palette: {error}"))
    }

    /// Named palettes with ids, oldest first.
    pub fn palettes(&self) -> Result<Vec<(i64, String)>, String> {
        let mut statement = self
            .connection
            .prepare("SELECT id, name FROM palettes ORDER BY id")
            .map_err(|error| format!("cannot read palettes: {error}"))?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|error| format!("cannot read palettes: {error}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|error| format!("cannot read palettes: {error}"))?);
        }
        Ok(out)
    }

    /// Add a color to a palette.
    pub fn add_palette_color(&self, palette_id: i64, hex: &str, name: &str) -> Result<(), String> {
        let normalized = Rgb::parse_hex(hex)?.hex();
        self.connection
            .execute(
                "DELETE FROM palette_colors WHERE palette_id = ?1 AND hex = ?2",
                params![palette_id, normalized],
            )
            .map_err(|error| format!("cannot update palette color: {error}"))?;
        self.connection
            .execute(
                "INSERT INTO palette_colors(palette_id, hex, name) VALUES (?1, ?2, ?3)",
                params![palette_id, normalized, name.trim()],
            )
            .map_err(|error| format!("cannot add palette color: {error}"))?;
        Ok(())
    }

    /// Remove a color from a palette.
    pub fn remove_palette_color(&self, palette_id: i64, hex: &str) -> Result<usize, String> {
        let normalized = Rgb::parse_hex(hex)?.hex();
        self.connection
            .execute(
                "DELETE FROM palette_colors WHERE palette_id = ?1 AND hex = ?2",
                params![palette_id, normalized],
            )
            .map_err(|error| format!("cannot remove palette color: {error}"))
    }

    /// Colors of a palette in insertion order.
    pub fn palette_colors(&self, palette_id: i64) -> Result<Vec<PaletteEntry>, String> {
        let mut statement = self
            .connection
            .prepare("SELECT hex, name FROM palette_colors WHERE palette_id = ?1 ORDER BY id")
            .map_err(|error| format!("cannot read palette colors: {error}"))?;
        let rows = statement
            .query_map(params![palette_id], |row| {
                Ok(PaletteEntry {
                    hex: row.get(0)?,
                    name: row.get(1)?,
                })
            })
            .map_err(|error| format!("cannot read palette colors: {error}"))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|error| format!("cannot read palette colors: {error}"))?);
        }
        Ok(out)
    }

    /// Palette name and colors by id.
    pub fn palette_export_data(
        &self,
        palette_id: i64,
    ) -> Result<(String, Vec<PaletteEntry>), String> {
        let name: String = self
            .connection
            .query_row(
                "SELECT name FROM palettes WHERE id = ?1",
                params![palette_id],
                |row| row.get(0),
            )
            .map_err(|error| format!("palette not found: {error}"))?;
        Ok((name, self.palette_colors(palette_id)?))
    }

    /// Export GPL text for a palette.
    pub fn export_gpl(&self, palette_id: i64) -> Result<String, String> {
        let (name, entries) = self.palette_export_data(palette_id)?;
        palette_to_gpl(&name, &entries)
    }

    /// Export plain text for a palette.
    pub fn export_plain(&self, palette_id: i64) -> Result<String, String> {
        let (_, entries) = self.palette_export_data(palette_id)?;
        palette_to_plain(&entries)
    }
}

/// SQLite path for palettes and recent colors.
pub fn store_path() -> std::path::PathBuf {
    ittai_storage::Paths::from_env()
        .map(|paths| paths.data_dir.join("quick").join("colors.db"))
        .unwrap_or_else(|_| std::env::temp_dir().join("ittai-colors.db"))
}

/// Tool spec for Color Picker.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "color-picker".into(),
        name: "Color Picker".into(),
        short_description: "Pick colors, convert formats and check contrast".into(),
        long_description: "Pick a color from the screen through the desktop portal (PickColor) or with manual entry and the color dialog. Shows HEX, RGB, HSL and OKLCH with one-click copy, stores recent colors and named palettes in SQLite, exports palettes as GPL and plain text, and checks WCAG contrast with AA and AAA results. If the portal is unavailable a capability notice explains it and manual tools keep working.".into(),
        category: ToolCategory::Images,
        keywords: vec![
            "color".into(),
            "colour".into(),
            "picker".into(),
            "palette".into(),
            "contrast".into(),
            "wcag".into(),
        ],
        icon: "color-picker".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-quick".into(),
            args: vec!["run".into(), "color-picker".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities {
            portals: vec![PortalInterface::Screenshot],
            ..ToolCapabilities::default()
        },
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Headless JSON mode: `--input=<hex>`, `--contrast=<hex>,<hex>`,
/// `--gpl=<name>:<hex>,<hex>` or `--plain=<hex>,<hex>`.
pub fn run_headless(flags: &[String]) -> Result<JsonValue, String> {
    let value_of = |name: &str| -> Option<String> {
        let prefix = format!("--{name}=");
        flags
            .iter()
            .find_map(|flag| flag.strip_prefix(&prefix).map(str::to_string))
    };
    if let Some(input) = value_of("input") {
        let rgb = Rgb::parse_hex(&input)?;
        let hsl = rgb.to_hsl();
        let oklch = rgb.to_oklch();
        return Ok(json!({
            "tool": "color-picker",
            "hex": rgb.hex(),
            "rgb": rgb.rgb_string(),
            "hsl": hsl.format(),
            "oklch": oklch.format(),
            "components": { "r": rgb.r, "g": rgb.g, "b": rgb.b, "h": hsl.h, "s": hsl.s, "l": hsl.l, "ok_l": oklch.l, "ok_c": oklch.c, "ok_h": oklch.h },
        }));
    }
    if let Some(pair) = value_of("contrast") {
        let (a, b) = pair
            .split_once(',')
            .ok_or("--contrast needs <color>,<color>")?;
        let report = contrast_report(Rgb::parse_hex(a)?, Rgb::parse_hex(b)?);
        return Ok(json!({
            "tool": "color-picker",
            "contrast": report,
            "ratio": format!("{:.2}:1", report.ratio),
        }));
    }
    if let Some(spec) = value_of("gpl") {
        let (name, colors) = spec
            .split_once(':')
            .ok_or("--gpl needs <name>:<hex>,<hex>")?;
        let entries = parse_color_list(colors)?;
        return Ok(json!({ "tool": "color-picker", "gpl": palette_to_gpl(name, &entries)? }));
    }
    if let Some(colors) = value_of("plain") {
        let entries = parse_color_list(&colors)?;
        return Ok(json!({ "tool": "color-picker", "plain": palette_to_plain(&entries)? }));
    }
    Err("pass --input=<hex>, --contrast=<a>,<b>, --gpl=<name>:<colors> or --plain=<colors>".into())
}

fn parse_color_list(text: &str) -> Result<Vec<PaletteEntry>, String> {
    let mut entries = Vec::new();
    for part in text.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let rgb = Rgb::parse_hex(trimmed)?;
        entries.push(PaletteEntry {
            hex: rgb.hex(),
            name: String::new(),
        });
    }
    if entries.is_empty() {
        return Err("no colors given".into());
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_rgb_roundtrip_and_errors() {
        let red = Rgb::parse_hex("#FF0000").unwrap();
        assert_eq!(red, Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(red.hex(), "#FF0000");
        assert_eq!(red.rgb_string(), "rgb(255, 0, 0)");
        assert_eq!(Rgb::parse_hex("#f0a").unwrap().hex(), "#FF00AA");
        assert_eq!(
            Rgb::parse_hex("0a1b2c").unwrap(),
            Rgb {
                r: 10,
                g: 27,
                b: 44
            }
        );
        assert!(Rgb::parse_hex("#12").is_err());
        assert!(Rgb::parse_hex("#GGGGGG").is_err());
        assert!(Rgb::parse_hex("").is_err());
    }

    #[test]
    fn hsl_conversion_roundtrip() {
        for color in [
            Rgb { r: 255, g: 0, b: 0 },
            Rgb { r: 0, g: 255, b: 0 },
            Rgb { r: 0, g: 0, b: 255 },
            Rgb {
                r: 18,
                g: 52,
                b: 86,
            },
            Rgb {
                r: 128,
                g: 128,
                b: 128,
            },
            Rgb { r: 0, g: 0, b: 0 },
            Rgb {
                r: 255,
                g: 255,
                b: 255,
            },
        ] {
            let roundtrip = color.to_hsl().to_rgb();
            assert!(
                roundtrip.r.abs_diff(color.r) <= 1
                    && roundtrip.g.abs_diff(color.g) <= 1
                    && roundtrip.b.abs_diff(color.b) <= 1,
                "{color:?} -> {:?} -> {roundtrip:?}",
                color.to_hsl()
            );
        }
        let red = Rgb { r: 255, g: 0, b: 0 }.to_hsl();
        assert!((red.h - 0.0).abs() < 0.001);
        assert!((red.s - 100.0).abs() < 0.001);
        assert!((red.l - 50.0).abs() < 0.001);
        assert_eq!(red.format(), "hsl(0.0, 100.0%, 50.0%)");
        let white = Rgb {
            r: 255,
            g: 255,
            b: 255,
        }
        .to_hsl();
        assert_eq!(white.s, 0.0);
        assert_eq!(white.l, 100.0);
        assert_eq!(
            Hsl {
                h: 120.0,
                s: 100.0,
                l: 50.0
            }
            .to_rgb(),
            Rgb { r: 0, g: 255, b: 0 }
        );
    }

    #[test]
    fn oklch_known_values_and_roundtrip() {
        let white = Rgb {
            r: 255,
            g: 255,
            b: 255,
        }
        .to_oklch();
        assert!((white.l - 1.0).abs() < 0.01);
        assert!(white.c < 0.01);
        let black = Rgb { r: 0, g: 0, b: 0 }.to_oklch();
        assert!(black.l < 0.01);
        assert!(black.c < 0.01);
        let red = Rgb { r: 255, g: 0, b: 0 }.to_oklch();
        assert!((red.l - 0.628).abs() < 0.02, "l {}", red.l);
        assert!((red.c - 0.258).abs() < 0.02, "c {}", red.c);
        assert!((red.h - 29.2).abs() < 1.5, "h {}", red.h);
        for color in [
            Rgb { r: 255, g: 0, b: 0 },
            Rgb {
                r: 18,
                g: 52,
                b: 86,
            },
            Rgb {
                r: 120,
                g: 200,
                b: 90,
            },
            Rgb { r: 1, g: 2, b: 3 },
            Rgb {
                r: 240,
                g: 230,
                b: 220,
            },
        ] {
            let back = color.to_oklch().to_rgb();
            assert!(
                back.r.abs_diff(color.r) <= 2
                    && back.g.abs_diff(color.g) <= 2
                    && back.b.abs_diff(color.b) <= 2,
                "{color:?} -> {:?} -> {back:?}",
                color.to_oklch()
            );
        }
        let formatted = red.format();
        assert!(formatted.starts_with("oklch("), "{formatted}");
        assert!(formatted.contains(' '));
    }

    #[test]
    fn wcag_contrast_aa_and_aaa() {
        let black = Rgb { r: 0, g: 0, b: 0 };
        let white = Rgb {
            r: 255,
            g: 255,
            b: 255,
        };
        let ratio = contrast_ratio(black, white);
        assert!((ratio - 21.0).abs() < 0.01, "ratio {ratio}");
        let report = contrast_report(black, white);
        assert!(report.aa_normal && report.aaa_normal && report.aa_large && report.aaa_large);
        let gray = Rgb {
            r: 110,
            g: 110,
            b: 110,
        };
        let report = contrast_report(gray, white);
        assert!(report.aa_normal);
        assert!(!report.aaa_normal);
        assert!(report.aa_large);
        let report = contrast_report(gray, gray);
        assert_eq!(report.ratio, 1.0);
        assert!(!report.aa_normal && !report.aaa_normal && !report.aa_large && !report.aaa_large);
    }

    #[test]
    fn palettes_recent_export_and_gpl() {
        let store = ColorStore::open_in_memory().unwrap();
        for (index, hex) in ["#ff0000", "#00FF00", "#ff0000", "#0000FF"]
            .iter()
            .enumerate()
        {
            store.add_recent(hex, 100 + index as i64).unwrap();
        }
        let recent = store.recent().unwrap();
        assert_eq!(recent, vec!["#0000FF", "#FF0000", "#00FF00"]);
        let id = store.create_palette("Brand", 10).unwrap();
        assert_eq!(id, store.create_palette("Brand", 11).unwrap());
        assert!(store.create_palette("  ", 11).is_err());
        store.add_palette_color(id, "#ff0000", "Red").unwrap();
        store.add_palette_color(id, "0f0", "").unwrap();
        store.add_palette_color(id, "#00FF00", "Green").unwrap();
        let entries = store.palette_colors(id).unwrap();
        assert_eq!(entries.len(), 2);
        let gpl = store.export_gpl(id).unwrap();
        assert!(gpl.starts_with("GIMP Palette\nName: Brand\nColumns: 0\n#\n"));
        assert!(gpl.contains("255   0   0\tRed\n"));
        assert!(gpl.contains("  0 255   0\tGreen\n"));
        let plain = store.export_plain(id).unwrap();
        assert!(plain.contains("#FF0000\tRed\n"));
        assert!(plain.contains("#00FF00\tGreen\n"));
        assert_eq!(store.remove_palette_color(id, "#00FF00").unwrap(), 1);
        assert_eq!(store.palette_colors(id).unwrap().len(), 1);
        assert_eq!(store.palettes().unwrap(), vec![(id, "Brand".to_string())]);
        // Recent list is capped at 24.
        for index in 0..30 {
            store
                .add_recent(&format!("#{:02X}0000", index + 1), 200 + index)
                .unwrap();
        }
        assert_eq!(store.recent().unwrap().len(), 24);
    }
}
