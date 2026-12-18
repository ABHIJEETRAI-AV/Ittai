//! Theme manager: loads the design tokens, scheme and component CSS and
//! applies accent, glass and reduced-motion state to registered windows.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;

use gtk::CssProvider;
use gtk::prelude::*;
use ittai_core::theme::{GlassMode, ThemeMode, ThemeState};

const TOKENS_CSS: &str = include_str!("../../../assets/styles/tokens.css");
const LIGHT_CSS: &str = include_str!("../../../assets/styles/light.css");
const DARK_CSS: &str = include_str!("../../../assets/styles/dark.css");
const COMPONENTS_CSS: &str = include_str!("../../../assets/styles/components.css");

const PRIORITY_TOKENS: u32 = 600;
const PRIORITY_THEME: u32 = 610;
const PRIORITY_COMPONENTS: u32 = 620;

/// Classes that this manager owns on window roots.
const MANAGED_CLASSES: [&str; 12] = [
    "accent-indigo",
    "accent-violet",
    "accent-electric-blue",
    "accent-cyan",
    "accent-amber",
    "glass-auto",
    "glass-blur",
    "glass-translucent",
    "glass-solid",
    "ittai-window",
    "theme-light",
    "theme-dark",
];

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
        let contrast_manager = manager.clone();
        manager
            .inner
            .style
            .connect_high_contrast_notify(move |_| contrast_manager.reapply());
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
    }

    /// Register a window so it gets the theme classes.
    pub fn attach_window(&self, window: &gtk::Window) {
        if self.inner.display.borrow().is_none() {
            let display = gtk::prelude::RootExt::display(window);
            self.attach_display(&display);
        }
        window.add_css_class("ittai-window");
        self.inner.windows.borrow_mut().push(window.downgrade());
        self.apply_window(window);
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
        let high_contrast = self.inner.style.is_high_contrast();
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
                self.apply_window_with(&window, state, dark, high_contrast);
            }
        }
    }

    fn apply_window(&self, window: &gtk::Window) {
        let state = *self.inner.state.borrow();
        let high_contrast = self.inner.style.is_high_contrast();
        let dark = match state.theme {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => self.inner.style.is_dark(),
        };
        self.apply_window_with(window, state, dark, high_contrast);
    }

    fn apply_window_with(
        &self,
        window: &gtk::Window,
        state: ThemeState,
        dark: bool,
        high_contrast: bool,
    ) {
        for class in MANAGED_CLASSES {
            window.remove_css_class(class);
        }
        window.add_css_class("ittai-window");
        window.add_css_class(state.accent.css_class());
        window.add_css_class(if dark { "theme-dark" } else { "theme-light" });
        for class in glass_classes(state.glass, high_contrast) {
            window.add_css_class(class);
        }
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
///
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

/// CSS classes for the selected glass mode.
pub fn glass_classes(mode: GlassMode, high_contrast: bool) -> Vec<&'static str> {
    match mode {
        GlassMode::Auto if high_contrast => vec!["glass-solid"],
        GlassMode::Auto => vec!["glass-auto", "glass-blur"],
        GlassMode::Translucent => vec!["glass-translucent"],
        GlassMode::Solid => vec!["glass-solid"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_classes_cover_every_mode() {
        assert_eq!(
            glass_classes(GlassMode::Auto, false),
            vec!["glass-auto", "glass-blur"]
        );
        assert_eq!(glass_classes(GlassMode::Auto, true), vec!["glass-solid"]);
        assert_eq!(
            glass_classes(GlassMode::Translucent, false),
            vec!["glass-translucent"]
        );
        assert_eq!(glass_classes(GlassMode::Solid, false), vec!["glass-solid"]);
    }
}
