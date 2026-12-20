//! Render the launcher window to a PNG for design review.
//!
//! Usage: cargo run -p ittai --example launcher_screenshot -- \
//!   --theme light|dark --out <file.png>

use std::process::ExitCode;
use std::rc::Rc;

use gtk::gsk::prelude::*;
use gtk::prelude::*;
use gtk4 as gtk;
use ittai::launcher_ui::{Launcher, LauncherContext};
use ittai_core::index::ToolIndex;
use ittai_core::provider::{ToolIndexProvider, query_within_budget};
use ittai_core::search::ToolUsage;
use ittai_core::theme::{ThemeMode, ThemeState};
use ittai_ui::ThemeManager;
use libadwaita as adw;

fn parse_arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let theme_mode = match parse_arg(&args, "--theme").as_deref() {
        Some("dark") => ThemeMode::Dark,
        Some("light") => ThemeMode::Light,
        _ => ThemeMode::System,
    };
    let Some(out) = parse_arg(&args, "--out") else {
        eprintln!("usage: launcher_screenshot --theme light|dark --out <file.png>");
        return ExitCode::from(2);
    };

    let app = adw::Application::builder()
        .application_id("io.github.abhijeet-rai.Ittai.LauncherPreview")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let theme = ThemeManager::new();
        theme.apply(ThemeState {
            theme: theme_mode,
            reduce_motion: true,
        });
        let index = ToolIndex::embedded().unwrap_or_else(|error| {
            eprintln!("launcher_screenshot: cannot load index: {error}");
            ToolIndex {
                version: ittai_core::index::INDEX_VERSION,
                tools: Vec::new(),
            }
        });
        let usage = std::collections::HashMap::<String, ToolUsage>::new();
        let index_for_query = index.clone();
        let usage_for_query = usage.clone();
        let context = LauncherContext {
            query: Rc::new(move |text: &str, limit: usize| {
                let provider =
                    ToolIndexProvider::new(index_for_query.clone(), usage_for_query.clone(), 0);
                query_within_budget(&provider, text, limit)
            }),
            query_files: std::sync::Arc::new(|_, _| Vec::new()),
            files_status: Rc::new(|_| None),
            on_launch: Rc::new(|_| {}),
            on_dismiss: Rc::new(|| {}),
            theme,
        };
        let launcher = Rc::new(Launcher::new(
            Some(app.upcast_ref::<gtk::Application>()),
            context,
        ));
        launcher.show(None, "", "preview", None);
        let window = launcher.window().clone();
        let out = out.clone();
        let app = app.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || {
            let width = window.width().max(1);
            let height = window.height().max(1);
            let paintable = gtk::WidgetPaintable::new(Some(&window));
            let snapshot = gtk::Snapshot::new();
            gtk::gdk::prelude::PaintableExt::snapshot(
                &paintable,
                &snapshot,
                f64::from(width),
                f64::from(height),
            );
            let Some(node) = snapshot.to_node() else {
                eprintln!("screenshot: empty render node");
                app.quit();
                return;
            };
            let renderer = gtk::gsk::CairoRenderer::new();
            let display = gtk::prelude::WidgetExt::display(&window);
            let _ = renderer.realize_for_display(&display);
            let texture = renderer.render_texture(&node, None);
            renderer.unrealize();
            match texture.save_to_png(&out) {
                Ok(()) => println!("wrote {} ({}x{})", out, width, height),
                Err(error) => eprintln!("screenshot: cannot write {out}: {error}"),
            }
            app.quit();
        });
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}
