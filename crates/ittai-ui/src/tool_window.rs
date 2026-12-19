//! Standard tool window frame used by every tool in a pack or standalone.

use gtk4 as gtk;
use libadwaita as adw;

use gtk::prelude::*;

/// Log a tool window error to stderr and the ittai log file.
pub fn log_tool_error(message: &str) {
    eprintln!("ittai: {message}");
    if let Ok(paths) = ittai_storage::Paths::from_env() {
        let logger = ittai_storage::Logger::from_env(paths.log_file());
        logger.error(message);
    }
}

/// A tool window with a header bar, content area and ittai theme classes.
pub struct ToolWindow {
    window: adw::ApplicationWindow,
    header: adw::HeaderBar,
    toolbar: adw::ToolbarView,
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

        Self {
            window,
            header,
            toolbar,
        }
    }

    /// Replace the content area. Use this instead of walking the window
    /// children: AdwApplicationWindow wraps its content internally.
    pub fn set_content(&self, content: &impl IsA<gtk::Widget>) {
        self.toolbar.set_content(Some(content));
    }

    /// The toolbar that holds the header and content.
    pub fn toolbar(&self) -> &adw::ToolbarView {
        &self.toolbar
    }

    /// Show a real build error inside the window instead of an empty area.
    pub fn set_error(&self, error: &str) {
        log_tool_error(&format!("tool window error: {error}"));
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.set_child(Some(&crate::widgets::error_state(
            &ittai_core::i18n::tr("This tool could not start"),
            error,
        )));
        self.toolbar.set_content(Some(&scroller));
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
