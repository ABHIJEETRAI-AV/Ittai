//! Shared GTK4 and libadwaita widgets for ittai.

pub mod theme;
pub mod tool_window;
pub mod widgets;

pub use theme::{ThemeManager, ThemeWatch, glass_classes, watch_theme_file};
pub use tool_window::ToolWindow;
pub use widgets::{
    BadgeTone, SearchEntry, Toast, ToggleRow, ToolCard, badge, brand_mark, button,
    capability_notice, card, card_list, card_tight, empty_state, hairline, icon_tile,
    primary_button, section_header,
};
