//! Shared GTK4 and libadwaita widgets for ittai.

pub mod plan_preview;
pub mod telemetry;
pub mod theme;
pub mod tool_runtime;
pub mod tool_support;
pub mod tool_window;
pub mod widgets;

pub use plan_preview::{PlanPreview, PreviewRow, preview_rows};
pub use theme::{
    ThemeManager, ThemeWatch, glyph_image, icon_name, register_resources, watch_theme_file,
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
    capability_notice, card, card_list, card_tight, empty_state, error_state, hairline, icon_tile,
    primary_button, section_header,
};
