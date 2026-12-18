//! Standard tool window frame used by every tool in a pack or standalone.

use gtk4 as gtk;
use libadwaita as adw;

use gtk::prelude::*;

/// A tool window with a header bar, content area and ittai theme classes.
pub struct ToolWindow {
    window: adw::ApplicationWindow,
}

impl ToolWindow {
    /// Create a tool window. The caller shows it and attaches the theme manager.
    pub fn new(app: &adw::Application, title: &str, content: &impl IsA<gtk::Widget>) -> Self {
        let header = adw::HeaderBar::new();
        header.add_css_class("ittai-header");
        let title_label = gtk::Label::new(Some(title));
        title_label.add_css_class("ittai-tool-name");
        header.set_title_widget(Some(&title_label));

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(content));

        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(title)
            .default_width(760)
            .default_height(560)
            .content(&toolbar)
            .build();
        window.add_css_class("ittai-window");

        Self { window }
    }

    /// The underlying window.
    pub fn window(&self) -> &adw::ApplicationWindow {
        &self.window
    }

    /// Present the window.
    pub fn present(&self) {
        self.window.present();
    }
}
