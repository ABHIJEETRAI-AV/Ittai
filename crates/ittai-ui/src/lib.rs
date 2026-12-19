//! Shared GTK4 and libadwaita widgets for ittai.

pub mod display_font;
pub mod motifs;
pub mod plan_preview;
pub mod telemetry;
pub mod theme;
pub mod tool_runtime;
pub mod tool_support;
pub mod tool_window;
pub mod widgets;

pub use display_font::{DISPLAY_FONT_FAMILY, ensure_display_font};
pub use motifs::{Motif, MotifKind, PatternBackground, PatternKind};
pub use plan_preview::{PlanPreview, PreviewRow, preview_rows};
pub use theme::{
    ThemeManager, ThemeWatch, glyph_image, glyph_key, icon_name, register_resources, riso_glyph,
    riso_glyph_from_name, watch_theme_file,
};
pub use tool_runtime::{
    MIN_VISIBLE_WIDGETS, WidgetDump, dump_visible_widgets, run_tool_application,
};
pub use tool_support::{
    ToolSettings, accept_file_drop, accept_text_drop, copy_to_clipboard, header_button,
    install_standard_shortcuts, open_preferences_window, remember_window_size, show_help_dialog,
};
pub use tool_window::ToolWindow;
pub use widgets::{
    BadgeTone, SearchEntry, Toast, ToggleRow, ToolCard, badge, brand_mark, button,
    capability_notice, card, card_list, card_tight, empty_state, error_state, glyph_button,
    hairline, icon_tile, primary_button, section_header, set_glyph_icon,
};
