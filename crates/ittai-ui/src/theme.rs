//! Theme manager: loads the design tokens, scheme and component CSS, registers
//! the bundled Lucide icons from GResource and follows the system dark mode.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;

use gtk::CssProvider;
use gtk::prelude::*;
use ittai_core::theme::{ThemeMode, ThemeState};

use crate::telemetry;

const TOKENS_CSS: &str = include_str!("../../../assets/styles/tokens.css");
const LIGHT_CSS: &str = include_str!("../../../assets/styles/light.css");
const DARK_CSS: &str = include_str!("../../../assets/styles/dark.css");
const COMPONENTS_CSS: &str = include_str!("../../../assets/styles/components.css");
const RESOURCE_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ittai.gresource"));
const ICON_RESOURCE_PATH: &str = "/io/github/abhijeet-rai/Ittai/icons";

const PRIORITY_TOKENS: u32 = 600;
const PRIORITY_THEME: u32 = 610;
const PRIORITY_COMPONENTS: u32 = 620;

const MANAGED_CLASSES: [&str; 3] = ["ittai-window", "theme-light", "theme-dark"];

type ThemeCallback = Box<dyn Fn(ThemeState)>;

struct Inner {
    tokens: CssProvider,
    light: CssProvider,
    dark: CssProvider,
    components: CssProvider,
    style: adw::StyleManager,
    state: RefCell<ThemeState>,
    display: RefCell<Option<gtk::gdk::Display>>,
    loaded_dark: RefCell<Option<bool>>,
    windows: RefCell<Vec<gtk::glib::WeakRef<gtk::Window>>>,
    persist: Option<ThemeCallback>,
    use_system_motion: Cell<bool>,
}

/// Cloneable handle to the process-wide theme state.
#[derive(Clone)]
pub struct ThemeManager {
    inner: Rc<Inner>,
}

impl Default for ThemeManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Register the icon GResource once per process.
pub fn register_resources() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let bytes = gtk::glib::Bytes::from_static(RESOURCE_BYTES);
        if let Ok(resource) = gtk::gio::Resource::from_data(&bytes) {
            gtk::gio::resources_register(&resource);
        }
    });
}

impl ThemeManager {
    /// Create a manager without persistence.
    pub fn new() -> Self {
        Self::build(None)
    }

    /// Create a manager that saves every applied state through `persist`.
    pub fn with_persist<F: Fn(ThemeState) + 'static>(persist: F) -> Self {
        Self::build(Some(Box::new(persist)))
    }

    fn build(persist: Option<ThemeCallback>) -> Self {
        register_resources();
        let tokens = CssProvider::new();
        tokens.load_from_string(TOKENS_CSS);
        let light = CssProvider::new();
        light.load_from_string(LIGHT_CSS);
        let dark = CssProvider::new();
        dark.load_from_string(DARK_CSS);
        let components = CssProvider::new();
        components.load_from_string(COMPONENTS_CSS);

        let inner = Rc::new(Inner {
            tokens,
            light,
            dark,
            components,
            style: adw::StyleManager::default(),
            state: RefCell::new(ThemeState::default()),
            display: RefCell::new(None),
            loaded_dark: RefCell::new(None),
            windows: RefCell::new(Vec::new()),
            persist,
            use_system_motion: Cell::new(true),
        });
        let manager = Self { inner };

        if let Some(display) = gtk::gdk::Display::default() {
            manager.attach_display(&display);
        }
        let dark_manager = manager.clone();
        manager
            .inner
            .style
            .connect_dark_notify(move |_| dark_manager.reapply());
        manager.reapply();
        manager
    }

    /// Current applied state.
    pub fn state(&self) -> ThemeState {
        *self.inner.state.borrow()
    }

    /// Apply and persist a new state.
    pub fn apply(&self, state: ThemeState) {
        *self.inner.state.borrow_mut() = state;
        if let Some(persist) = &self.inner.persist {
            persist(state);
        }
        self.reapply();
        crate::telemetry::install_watchdog();
    }

    /// Register a window so it gets the theme classes and feel-gate hooks.
    pub fn attach_window(&self, window: &gtk::Window) {
        telemetry::install_watchdog();
        if self.inner.display.borrow().is_none() {
            let display = gtk::prelude::RootExt::display(window);
            self.attach_display(&display);
        }
        window.add_css_class("ittai-window");
        self.inner.windows.borrow_mut().push(window.downgrade());
        self.apply_window(window);
        telemetry::attach_window_hooks(window);
    }

    /// Whether the user's reduced-motion preference is on.
    pub fn reduce_motion(&self) -> bool {
        let state = *self.inner.state.borrow();
        state.reduce_motion || self.system_reduced_motion()
    }

    fn attach_display(&self, display: &gtk::gdk::Display) {
        if self.inner.display.borrow().is_some() {
            return;
        }
        *self.inner.display.borrow_mut() = Some(display.clone());
        if let Ok(theme) = gtk::IconTheme::for_display(display).downcast::<gtk::IconTheme>() {
            theme.add_resource_path(ICON_RESOURCE_PATH);
        }
        gtk::style_context_add_provider_for_display(display, &self.inner.tokens, PRIORITY_TOKENS);
        gtk::style_context_add_provider_for_display(
            display,
            &self.inner.components,
            PRIORITY_COMPONENTS,
        );
        self.reapply();
    }

    fn system_reduced_motion(&self) -> bool {
        if !self.inner.use_system_motion.get() {
            return false;
        }
        gtk::Settings::default()
            .map(|settings| settings.gtk_interface_reduced_motion() == gtk::ReducedMotion::Reduce)
            .unwrap_or(false)
    }

    fn reapply(&self) {
        let state = *self.inner.state.borrow();
        let reduced = state.reduce_motion || self.system_reduced_motion();

        match state.theme {
            ThemeMode::System => self.inner.style.set_color_scheme(adw::ColorScheme::Default),
            ThemeMode::Light => self
                .inner
                .style
                .set_color_scheme(adw::ColorScheme::ForceLight),
            ThemeMode::Dark => self
                .inner
                .style
                .set_color_scheme(adw::ColorScheme::ForceDark),
        }
        let dark = match state.theme {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => self.inner.style.is_dark(),
        };

        let motion = if reduced {
            gtk::ReducedMotion::Reduce
        } else {
            gtk::ReducedMotion::NoPreference
        };
        for provider in [
            &self.inner.tokens,
            &self.inner.light,
            &self.inner.dark,
            &self.inner.components,
        ] {
            provider.set_prefers_reduced_motion(motion);
        }

        if let Some(display) = self.inner.display.borrow().as_ref() {
            let mut loaded = self.inner.loaded_dark.borrow_mut();
            if *loaded != Some(dark) {
                let (add, remove) = if dark {
                    (&self.inner.dark, &self.inner.light)
                } else {
                    (&self.inner.light, &self.inner.dark)
                };
                gtk::style_context_remove_provider_for_display(display, remove);
                gtk::style_context_add_provider_for_display(display, add, PRIORITY_THEME);
                *loaded = Some(dark);
            }
        }

        let mut windows = self.inner.windows.borrow_mut();
        windows.retain(|weak| weak.upgrade().is_some());
        for weak in windows.iter() {
            if let Some(window) = weak.upgrade() {
                self.apply_window_with(&window, dark);
            }
        }
    }

    fn apply_window(&self, window: &gtk::Window) {
        let state = *self.inner.state.borrow();
        let dark = match state.theme {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => self.inner.style.is_dark(),
        };
        self.apply_window_with(window, dark);
    }

    fn apply_window_with(&self, window: &gtk::Window, dark: bool) {
        for class in MANAGED_CLASSES {
            window.remove_css_class(class);
        }
        window.add_css_class("ittai-window");
        window.add_css_class(if dark { "theme-dark" } else { "theme-light" });
    }
}

/// Keeps a settings-file watch alive while a tool window is open. Drop it to
/// stop watching.
pub struct ThemeWatch {
    _monitor: gtk::gio::FileMonitor,
}

/// Watch the directory that holds `settings_path` and call `on_change` when
/// the settings file is created, replaced or written. The callback receives
/// raw change events; callers reload the settings and compare values.
pub fn watch_theme_file<F: Fn() + 'static>(
    settings_path: &Path,
    on_change: F,
) -> Option<ThemeWatch> {
    let parent = settings_path.parent()?;
    if !parent.exists() {
        return None;
    }
    let monitor = gtk::gio::File::for_path(parent)
        .monitor_directory(
            gtk::gio::FileMonitorFlags::NONE,
            gtk::gio::Cancellable::NONE,
        )
        .ok()?;
    let file_name = settings_path.file_name()?.to_os_string();
    monitor.connect_changed(move |_, file, _, event| {
        if !matches!(
            event,
            gtk::gio::FileMonitorEvent::Created
                | gtk::gio::FileMonitorEvent::Changed
                | gtk::gio::FileMonitorEvent::ChangesDoneHint
                | gtk::gio::FileMonitorEvent::Renamed
                | gtk::gio::FileMonitorEvent::MovedIn
        ) {
            return;
        }
        let is_settings = file
            .basename()
            .is_some_and(|name| name.as_os_str() == file_name);
        if is_settings {
            on_change();
        }
    });
    Some(ThemeWatch { _monitor: monitor })
}

/// Add an icon name for a Lucide glyph bundled in GResource.
pub fn icon_name(glyph: &str) -> String {
    format!("ittai-{glyph}-symbolic")
}

/// Build a themed image from the bundled Lucide icon set.
pub fn glyph_image(glyph: &str, pixel_size: i32) -> gtk::Image {
    let image = gtk::Image::from_icon_name(&icon_name(glyph));
    image.set_pixel_size(pixel_size);
    image
}
