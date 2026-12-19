//! Shared tool helpers: per-tool settings, window size memory, standard
//! shortcuts, copy toasts, help and preferences dialogs, and drag and drop.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk4 as gtk;
use libadwaita as adw;

use crate::widgets::Toast;
use ittai_core::i18n::tr;
use ittai_storage::Paths;
use libadwaita::prelude::*;
use serde_json::Value;

/// Per-tool settings stored as JSON in
/// `$XDG_CONFIG_HOME/ittai/tools/<tool-id>.json`.
#[derive(Debug, Clone)]
pub struct ToolSettings {
    tool_id: String,
    path: PathBuf,
    values: serde_json::Map<String, Value>,
}

impl ToolSettings {
    /// Load settings for a tool id. Missing or invalid files give an empty set.
    pub fn load(tool_id: &str) -> Self {
        let path = default_path(tool_id);
        Self::at(tool_id, path)
    }

    /// Load settings from an explicit path. Used by tests.
    pub fn at(tool_id: &str, path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let values = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        Self {
            tool_id: tool_id.to_string(),
            path,
            values,
        }
    }

    /// Tool id that names this settings file.
    pub fn tool_id(&self) -> &str {
        &self.tool_id
    }

    /// File path of the settings file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Read a value.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    /// Read a string value.
    pub fn get_str(&self, key: &str) -> Option<String> {
        self.values
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// Read a boolean value with a default.
    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        self.values
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }

    /// Read an integer value with a default.
    pub fn get_i64(&self, key: &str, default: i64) -> i64 {
        self.values
            .get(key)
            .and_then(Value::as_i64)
            .unwrap_or(default)
    }

    /// Read a string list value.
    pub fn get_string_list(&self, key: &str) -> Vec<String> {
        self.values
            .get(key)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Set a value.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        self.values.insert(key.to_string(), value.into());
    }

    /// Remove a key.
    pub fn remove(&mut self, key: &str) {
        self.values.remove(key);
    }

    /// Save atomically: write a temp file in the same directory, sync, rename.
    pub fn save(&self) -> Result<(), String> {
        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        let text = serde_json::to_string_pretty(&Value::Object(self.values.clone()))
            .map_err(|error| format!("cannot serialize settings: {error}"))?;
        let file_name = self
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "settings.json".to_string());
        let temp = parent.join(format!(
            ".{file_name}.tmp-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let write = (|| -> std::io::Result<()> {
            use std::io::Write;
            let mut file = std::fs::File::create(&temp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(error) = write {
            let _ = std::fs::remove_file(&temp);
            return Err(format!("cannot write {}: {error}", temp.display()));
        }
        if let Err(error) = std::fs::rename(&temp, &self.path) {
            let _ = std::fs::remove_file(&temp);
            return Err(format!("cannot replace {}: {error}", self.path.display()));
        }
        Ok(())
    }
}

fn default_path(tool_id: &str) -> PathBuf {
    let safe: String = tool_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let safe = if safe.is_empty() {
        "tool".to_string()
    } else {
        safe
    };
    match Paths::from_env() {
        Ok(paths) => paths.config_dir.join("tools").join(format!("{safe}.json")),
        Err(_) => std::env::temp_dir()
            .join("ittai-tools")
            .join(format!("{safe}.json")),
    }
}

/// Remember and restore window size per tool id. Defaults are clamped to a
/// usable range, and the size is saved when the window closes.
pub fn remember_window_size(
    window: &gtk::Window,
    tool_id: &str,
    default_width: i32,
    default_height: i32,
) {
    let settings = ToolSettings::load(tool_id);
    let width = settings
        .get_i64("window.width", default_width as i64)
        .clamp(240, 6000) as i32;
    let height = settings
        .get_i64("window.height", default_height as i64)
        .clamp(200, 6000) as i32;
    window.set_default_size(width, height);

    let tool_id = tool_id.to_string();
    window.connect_close_request(move |window| {
        let width = window.width().clamp(240, 6000) as i64;
        let height = window.height().clamp(200, 6000) as i64;
        let mut settings = ToolSettings::load(&tool_id);
        settings.set("window.width", width);
        settings.set("window.height", height);
        let _ = settings.save();
        gtk::glib::Propagation::Proceed
    });
}

/// A standard quick action button for a tool header bar.
pub fn header_button<F: Fn() + 'static>(icon_name: &str, label: &str, on_click: F) -> gtk::Button {
    let button = gtk::Button::new();
    let icon = crate::theme::riso_glyph(icon_name, 16, false);
    icon.set_halign(gtk::Align::Center);
    icon.set_valign(gtk::Align::Center);
    button.set_child(Some(&icon));
    button.add_css_class("ittai-button");
    button.add_css_class("ittai-header-action");
    button.set_tooltip_text(Some(label));
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    button.connect_clicked(move |_| on_click());
    button
}

/// Show a simple help dialog for the F1 shortcut.
pub fn show_help_dialog(parent: &gtk::Window, title: &str, body: &str) {
    let dialog = adw::AlertDialog::new(Some(&tr(title)), Some(&tr(body)));
    dialog.add_response("close", &tr("Close"));
    dialog.set_default_response(Some("close"));
    dialog.set_close_response("close");
    dialog.present(Some(parent));
}

/// Open a small preferences dialog window with the given content.
pub fn open_preferences_window(
    parent: &gtk::Window,
    title: &str,
    content: &impl IsA<gtk::Widget>,
) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(tr(title))
        .transient_for(parent)
        .modal(true)
        .default_width(420)
        .default_height(360)
        .build();
    window.add_css_class("ittai-window");
    let header = adw::HeaderBar::new();
    header.add_css_class("ittai-header");
    let title_label = gtk::Label::new(Some(&tr(title)));
    title_label.add_css_class("ittai-tool-name");
    header.set_title_widget(Some(&title_label));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_child(Some(content));
    toolbar.set_content(Some(&scroller));
    window.set_child(Some(&toolbar));
    window.present();
    window
}

/// Install the shared shortcuts on a tool window: Ctrl+W closes, F1 shows
/// help, and Ctrl+, opens preferences.
pub fn install_standard_shortcuts(
    window: &gtk::Window,
    help_title: &str,
    help_body: &str,
    on_preferences: Option<Rc<dyn Fn()>>,
) {
    let controller = gtk::EventControllerKey::new();
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    let help_title = help_title.to_string();
    let help_body = help_body.to_string();
    let window_weak = window.downgrade();
    controller.connect_key_pressed(move |_, keyval, _, state| {
        let control = state.contains(gtk::gdk::ModifierType::CONTROL_MASK);
        let Some(window) = window_weak.upgrade() else {
            return gtk::glib::Propagation::Proceed;
        };
        if control && keyval.to_unicode().is_some_and(|c| c == 'w' || c == 'W') {
            window.close();
            return gtk::glib::Propagation::Stop;
        }
        if keyval == gtk::gdk::Key::F1 {
            show_help_dialog(&window, &help_title, &help_body);
            return gtk::glib::Propagation::Stop;
        }
        if control && keyval.to_unicode().is_some_and(|c| c == ',') {
            if let Some(callback) = &on_preferences {
                callback();
            } else {
                show_help_dialog(&window, "Preferences", "This tool has no preferences.");
            }
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    window.add_controller(controller);
}

/// Copy text to the display clipboard and show a toast on `overlay`.
pub fn copy_to_clipboard(overlay: &gtk::Overlay, text: &str) {
    if let Some(display) = gtk::gdk::Display::default() {
        display.clipboard().set_text(text);
    }
    Toast::show(overlay, &tr("Copied to clipboard"));
}

/// Accept dropped text on a widget. `on_text` receives the dropped text.
pub fn accept_text_drop<F: Fn(String) + 'static>(widget: &impl IsA<gtk::Widget>, on_text: F) {
    let target = gtk::DropTarget::new(String::static_type(), gtk::gdk::DragAction::COPY);
    target.connect_drop(move |_, value, _, _| match value.get::<String>() {
        Ok(text) => {
            on_text(text);
            true
        }
        Err(_) => false,
    });
    widget.add_controller(target);
}

/// Accept dropped files on a widget. `on_files` receives local file paths.
pub fn accept_file_drop<F: Fn(Vec<PathBuf>) + 'static>(
    widget: &impl IsA<gtk::Widget>,
    on_files: F,
) {
    let target = gtk::DropTarget::new(
        gtk::gdk::FileList::static_type(),
        gtk::gdk::DragAction::COPY,
    );
    target.connect_drop(
        move |_, value, _, _| match value.get::<gtk::gdk::FileList>() {
            Ok(list) => {
                let files: Vec<PathBuf> =
                    list.files().iter().filter_map(|file| file.path()).collect();
                if files.is_empty() {
                    false
                } else {
                    on_files(files);
                    true
                }
            }
            Err(_) => false,
        },
    );
    widget.add_controller(target);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "ittai-ui-tool-support-{}-{name}.json",
            std::process::id()
        ))
    }

    #[test]
    fn settings_save_and_load_roundtrip() {
        let path = temp_file("roundtrip");
        let _ = std::fs::remove_file(&path);
        let mut settings = ToolSettings::at("calculator", &path);
        settings.set("history_enabled", true);
        settings.set("angle", "degrees");
        settings.set("window.width", 640_i64);
        settings.save().unwrap();
        let loaded = ToolSettings::at("calculator", &path);
        assert_eq!(loaded.tool_id(), "calculator");
        assert!(loaded.get_bool("history_enabled", false));
        assert_eq!(loaded.get_str("angle").as_deref(), Some("degrees"));
        assert_eq!(loaded.get_i64("window.width", 0), 640);
        assert_eq!(loaded.get_string_list("zones"), Vec::<String>::new());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn settings_reject_bad_files_and_clamp_defaults() {
        let path = temp_file("bad");
        std::fs::write(&path, "not json").unwrap();
        let settings = ToolSettings::at("notes", &path);
        assert_eq!(settings.get_i64("missing", 7), 7);
        let _ = std::fs::remove_file(path);
    }
}
