//! Lazy loading for the bundled display typeface (Bricolage Grotesque ExtraBold,
//! SIL Open Font License 1.1). The subset covers Basic Latin, Latin-1 and common
//! punctuation. It is extracted to the cache on first window attach and added
//! to Pango's font map; body text stays on the system font.

use std::path::PathBuf;
use std::sync::OnceLock;

use gtk::prelude::*;
use gtk4 as gtk;
use ittai_storage::Paths;

const FONT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/BricolageGrotesque-ExtraBold.ttf");
const FONT_FILE: &str = "BricolageGrotesque-ExtraBold.ttf";

/// CSS family name of the bundled display typeface.
pub const DISPLAY_FONT_FAMILY: &str = "Bricolage Grotesque";

static REGISTERED: OnceLock<()> = OnceLock::new();

fn font_path() -> PathBuf {
    Paths::from_env()
        .map(|paths| paths.cache_dir.join("fonts").join(FONT_FILE))
        .unwrap_or_else(|_| std::env::temp_dir().join("ittai-fonts").join(FONT_FILE))
}

/// Register the bundled display font with Pango for `widget`'s font map. This
/// runs once per process on the first attached window. Returns an error string
/// when the cache cannot be written or Pango rejects the font file.
pub fn ensure_display_font(widget: &impl IsA<gtk::Widget>) -> Result<(), String> {
    if REGISTERED.get().is_some() {
        return Ok(());
    }
    let path = font_path();
    let needs_write = std::fs::metadata(&path)
        .map(|meta| meta.len() != FONT_BYTES.len() as u64)
        .unwrap_or(true);
    if needs_write {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create font cache: {error}"))?;
        }
        std::fs::write(&path, FONT_BYTES)
            .map_err(|error| format!("cannot write display font: {error}"))?;
    }
    let font_map = widget
        .pango_context()
        .font_map()
        .or_else(|| widget.font_map())
        .ok_or_else(|| "widget has no Pango font map".to_string())?;
    font_map
        .add_font_file(&path)
        .map_err(|error| format!("cannot register display font: {error}"))?;
    let _ = REGISTERED.set(());
    Ok(())
}
