//! Render the dashboard Home page to a PNG for design review.
//!
//! Usage: cargo run -p ittai --example dashboard_screenshot -- \
//!   --theme light|dark [--page home|tools|settings] [--seed] --out <file.png>

use std::cell::RefCell;
use std::process::ExitCode;

use gtk::gsk::prelude::*;
use gtk::prelude::*;
use gtk4 as gtk;
use ittai::dashboard::{self, Page};
use ittai_core::theme::{ThemeMode, ThemeState};
use libadwaita as adw;

fn parse_arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let theme = match parse_arg(&args, "--theme").as_deref() {
        Some("dark") => ThemeMode::Dark,
        Some("light") => ThemeMode::Light,
        _ => ThemeMode::System,
    };
    let Some(out) = parse_arg(&args, "--out") else {
        eprintln!(
            "usage: dashboard_screenshot --theme light|dark [--page home|tools|settings] [--seed] --out <file.png>"
        );
        return ExitCode::from(2);
    };
    let page = parse_arg(&args, "--page")
        .as_deref()
        .and_then(Page::from_name)
        .unwrap_or(Page::Home);
    let seed = if args.iter().any(|arg| arg == "--seed") {
        Some((
            vec!["calculator".to_string(), "quick-notes".to_string()],
            vec![
                "bulk-renamer".to_string(),
                "qr-studio".to_string(),
                "color-picker".to_string(),
                "system-monitor".to_string(),
            ],
        ))
    } else {
        None
    };

    let app = adw::Application::builder()
        .application_id("io.github.abhijeet-rai.Ittai.Preview")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let seed_slot = RefCell::new(seed);
    app.connect_activate(move |app| {
        let (window, show_page) = dashboard::present_preview(
            app,
            ThemeState {
                theme,
                reduce_motion: true,
            },
            seed_slot.borrow_mut().take(),
        );
        show_page(page);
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
