//! Shared tool window runner: theme, live theme watch, build-error fallback,
//! `--dump-widgets` diagnostics and smoke screenshots.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use gtk4 as gtk;
use libadwaita as adw;

use gtk::prelude::*;
use ittai_core::theme::ThemeState;
use ittai_storage::Paths;
use ittai_storage::settings::SettingsStore;

use crate::theme::{ThemeManager, ThemeWatch, watch_theme_file};
use crate::tool_window::{ToolWindow, log_tool_error};

/// Minimum number of visible widgets required inside a tool content area.
pub const MIN_VISIBLE_WIDGETS: usize = 5;

/// Visible widget tree report from `--dump-widgets`.
#[derive(Debug, Clone)]
pub struct WidgetDump {
    /// Printed tree, one widget per line.
    pub text: String,
    /// Number of visible widgets in the whole window.
    pub visible_total: usize,
    /// Number of visible widgets inside the tool content area.
    pub visible_content: usize,
}

fn load_theme_state() -> ThemeState {
    let store = Paths::from_env()
        .map(|paths| SettingsStore::new(paths.settings_file()))
        .unwrap_or_else(|_| SettingsStore::new(std::env::temp_dir().join("ittai-settings.toml")));
    let settings = store.load().unwrap_or_default();
    ThemeState {
        theme: settings.theme,
        reduce_motion: settings.reduce_motion,
    }
}

fn watch_theme<F: Fn(ThemeState) + 'static>(on_change: F) -> Option<ThemeWatch> {
    let paths = Paths::from_env().ok()?;
    let path = paths.settings_file();
    let last = Rc::new(Cell::new(load_theme_state()));
    watch_theme_file(&path, move || {
        let next = load_theme_state();
        if next != last.get() {
            last.set(next);
            on_change(next);
        }
    })
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic while building the tool window".to_string()
    }
}

fn find_toolbar(widget: &gtk::Widget) -> Option<adw::ToolbarView> {
    if let Some(toolbar) = widget.downcast_ref::<adw::ToolbarView>() {
        return Some(toolbar.clone());
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(found) = find_toolbar(&current) {
            return Some(found);
        }
        child = current.next_sibling();
    }
    None
}

fn accessible_name(widget: &gtk::Widget) -> String {
    if let Some(label) = widget.downcast_ref::<gtk::Label>() {
        return label.text().to_string();
    }
    if let Some(button) = widget.downcast_ref::<gtk::Button>()
        && let Some(label) = button.label()
        && !label.is_empty()
    {
        return label.to_string();
    }
    if let Some(search) = widget.downcast_ref::<gtk::SearchEntry>()
        && let Some(placeholder) = search.placeholder_text()
    {
        return placeholder.to_string();
    }
    if let Some(entry) = widget.downcast_ref::<gtk::Entry>()
        && let Some(placeholder) = entry.placeholder_text()
    {
        return placeholder.to_string();
    }
    if let Some(drop) = widget.downcast_ref::<gtk::DropDown>()
        && let Some(selected) = drop.selected_item()
        && let Some(text) = selected.downcast_ref::<gtk::StringObject>()
    {
        return text.string().to_string();
    }
    if let Some(tooltip) = widget.tooltip_text() {
        return tooltip.to_string();
    }
    String::new()
}

fn collect_visible(
    root: &gtk::Widget,
    widget: &gtk::Widget,
    depth: usize,
    lines: &mut Vec<String>,
    total: &mut usize,
) {
    if !widget.is_visible() {
        return;
    }
    *total += 1;
    let type_name = widget.type_().name();
    let name = accessible_name(widget);
    let bounds = widget.compute_bounds(root);
    let (x, y, width, height) = bounds
        .map(|rect| {
            (
                rect.x().round() as i32,
                rect.y().round() as i32,
                rect.width().round() as i32,
                rect.height().round() as i32,
            )
        })
        .unwrap_or((0, 0, 0, 0));
    let name_text = if name.is_empty() {
        "-".to_string()
    } else {
        name.replace('\n', " ")
    };
    lines.push(format!(
        "{}{} name=\"{}\" alloc={},{},{},{}",
        "  ".repeat(depth),
        type_name,
        name_text,
        x,
        y,
        width,
        height
    ));
    let mut child = widget.first_child();
    while let Some(current) = child {
        collect_visible(root, &current, depth + 1, lines, total);
        child = current.next_sibling();
    }
}

/// Dump every visible widget under `window` with type, accessible name and
/// allocation. Also count visible widgets inside the tool content area.
pub fn dump_visible_widgets(window: &gtk::Window, label: &str) -> WidgetDump {
    let mut lines = Vec::new();
    let mut visible_total = 0usize;
    let root = window.upcast_ref::<gtk::Widget>();
    collect_visible(root, root, 0, &mut lines, &mut visible_total);

    let mut visible_content = 0usize;
    if let Some(toolbar) = find_toolbar(window.upcast_ref::<gtk::Widget>())
        && let Some(content) = toolbar.content()
    {
        let mut ignored_lines = Vec::new();
        count_visible(&content, &mut visible_content, &mut ignored_lines);
    }

    let mut text = String::new();
    text.push_str(&format!(
        "ittai: dump-widgets tool={label} visible_total={visible_total} visible_content={visible_content}\n"
    ));
    for line in lines {
        text.push_str(&line);
        text.push('\n');
    }
    WidgetDump {
        text,
        visible_total,
        visible_content,
    }
}

fn count_visible(widget: &gtk::Widget, total: &mut usize, lines: &mut Vec<String>) {
    if !widget.is_visible() {
        return;
    }
    *total += 1;
    lines.push(format!(
        "{} name=\"{}\"",
        widget.type_().name(),
        accessible_name(widget).replace('\n', " ")
    ));
    let mut child = widget.first_child();
    while let Some(current) = child {
        count_visible(&current, total, lines);
        child = current.next_sibling();
    }
}

fn save_window_snapshot(window: &adw::ApplicationWindow, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let width = window.width().max(1);
    let height = window.height().max(1);
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let snapshot = gtk::Snapshot::new();
    gtk::gdk::prelude::PaintableExt::snapshot(
        &paintable,
        &snapshot,
        f64::from(width),
        f64::from(height),
    );
    let node = snapshot
        .to_node()
        .ok_or_else(|| "empty render node".to_string())?;
    let renderer = gtk::gsk::CairoRenderer::new();
    let display = gtk::prelude::RootExt::display(window);
    let _ = renderer.realize_for_display(&display);
    let texture = renderer.render_texture(&node, None);
    renderer.unrealize();
    texture
        .save_to_png(path)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Run one tool window as its own process. The window closes the process when
/// it is closed, theme changes are followed while open, build failures show an
/// ErrorState with the real error, and `--dump-widgets` prints the visible
/// widget tree before closing.
pub fn run_tool_application<F>(app_id: &'static str, dump_widgets: bool, build: F) -> ExitCode
where
    F: FnOnce(&adw::Application) -> adw::ApplicationWindow + 'static,
{
    let app = adw::Application::builder()
        .application_id(app_id)
        .flags(adw::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let build = RefCell::new(Some(build));
    let failed = Rc::new(Cell::new(false));
    let failed_activate = failed.clone();
    app.connect_activate(move |app| {
        let manager = ThemeManager::new();
        manager.apply(load_theme_state());
        let Some(build) = build.borrow_mut().take() else {
            return;
        };
        let window = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(app))) {
            Ok(window) => window,
            Err(payload) => {
                let message = panic_message(payload);
                log_tool_error(&format!("tool window build failed: {message}"));
                let placeholder = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let fallback = ToolWindow::new(app, &ittai_core::i18n::tr("Tool error"), &placeholder);
                fallback.set_error(&message);
                fallback.window().clone()
            }
        };
        manager.attach_window(window.upcast_ref::<gtk::Window>());
        let watch = watch_theme({
            let manager = manager.clone();
            move |state| manager.apply(state)
        });
        if let Some(watch) = watch {
            window.connect_close_request(move |_| {
                let _held = &watch;
                gtk::glib::Propagation::Proceed
            });
        }

        let shot_path = std::env::var_os("ITTAI_SMOKE_SHOT").map(PathBuf::from);
        if dump_widgets || shot_path.is_some() {
            let window_for_diagnostics = window.clone();
            let app_for_diagnostics = app.clone();
            let failed = failed_activate.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(700), move || {
                if let Some(path) = &shot_path
                    && let Err(error) = save_window_snapshot(&window_for_diagnostics, path)
                {
                    eprintln!("ittai: cannot save window screenshot: {error}");
                    failed.set(true);
                }
                if dump_widgets {
                    let dump = dump_visible_widgets(
                        window_for_diagnostics.upcast_ref::<gtk::Window>(),
                        app_id,
                    );
                    println!("{}", dump.text);
                    if dump.visible_content < MIN_VISIBLE_WIDGETS {
                        eprintln!(
                            "ittai: dump-widgets failed: {} visible content widget(s), need at least {}",
                            dump.visible_content, MIN_VISIBLE_WIDGETS
                        );
                        failed.set(true);
                    }
                }
                window_for_diagnostics.close();
                app_for_diagnostics.quit();
            });
        }
        window.present();
    });
    let code = app.run_with_args::<&str>(&[]).get();
    if failed.get() {
        ExitCode::FAILURE
    } else {
        ExitCode::from(code)
    }
}
