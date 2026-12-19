//! Standard tool window frame used by every tool in a pack or standalone.

use gtk4 as gtk;
use libadwaita as adw;

use gtk::prelude::*;

/// A tool window with a header bar, content area and ittai theme classes.
pub struct ToolWindow {
    window: adw::ApplicationWindow,
    header: adw::HeaderBar,
}

impl ToolWindow {
    /// Create a tool window. The caller shows it and attaches the theme manager.
    pub fn new(app: &adw::Application, title: &str, content: &impl IsA<gtk::Widget>) -> Self {
        let header = adw::HeaderBar::new();
        header.add_css_class("ittai-header");
        header.set_decoration_layout(Some(":minimize,maximize,close"));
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
        window.set_icon_name(Some("io.github.abhijeet-rai.Ittai"));

        Self { window, header }
    }

    /// The underlying window.
    pub fn window(&self) -> &adw::ApplicationWindow {
        &self.window
    }

    /// The header bar, for tool specific quick actions.
    pub fn header(&self) -> &adw::HeaderBar {
        &self.header
    }

    /// Add a button to the tool header quick actions.
    pub fn add_header_button<F: Fn() + 'static>(
        &self,
        icon_name: &str,
        label: &str,
        on_click: F,
    ) -> gtk::Button {
        let button = crate::tool_support::header_button(icon_name, label, on_click);
        self.header.pack_end(&button);
        button
    }

    /// Add any widget to the tool header quick actions.
    pub fn add_header_widget(&self, widget: &impl IsA<gtk::Widget>) {
        self.header.pack_end(widget);
    }

    /// Set a compact size and undecorated look for floating tools.
    pub fn set_compact(&self, width: i32, height: i32) {
        self.window.set_default_size(width, height);
    }

    /// Present the window.
    pub fn present(&self) {
        self.window.present();
    }
}
