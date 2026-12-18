//! Offscreen dashboard screenshots for docs and visual review.
//!
//! Usage:
//!   cargo run -p ittai-dashboard --example screenshot -- --theme light --page home --out /tmp/home.png
//! Options: --theme light|dark, --accent indigo|violet|electric-blue|cyan|amber,
//! --glass auto|translucent|solid, --reduce-motion, --page <stack-name>, --out <file>.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use gtk::gsk::prelude::*;
use gtk::prelude::*;
use gtk4 as gtk;
use libadwaita as adw;

use ittai_core::theme::{AccentColor, GlassMode, ThemeMode, ThemeState};
use ittai_dashboard::Page;

struct Options {
    theme: ThemeMode,
    accent: AccentColor,
    glass: GlassMode,
    reduce_motion: bool,
    page: Page,
    out: PathBuf,
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        theme: ThemeMode::Light,
        accent: AccentColor::Indigo,
        glass: GlassMode::Auto,
        reduce_motion: false,
        page: Page::Home,
        out: PathBuf::new(),
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut index = 0;
    while index < args.len() {
        let key = args[index].as_str();
        let value = args.get(index + 1).cloned();
        match key {
            "--theme" => {
                options.theme = match value.as_deref() {
                    Some("light") => ThemeMode::Light,
                    Some("dark") => ThemeMode::Dark,
                    Some("system") => ThemeMode::System,
                    _ => return Err("--theme needs light, dark or system".into()),
                };
                index += 2;
            }
            "--accent" => {
                options.accent = match value.as_deref() {
                    Some("indigo") => AccentColor::Indigo,
                    Some("violet") => AccentColor::Violet,
                    Some("electric-blue") => AccentColor::ElectricBlue,
                    Some("cyan") => AccentColor::Cyan,
                    Some("amber") => AccentColor::Amber,
                    _ => return Err("unknown accent".into()),
                };
                index += 2;
            }
            "--glass" => {
                options.glass = match value.as_deref() {
                    Some("auto") => GlassMode::Auto,
                    Some("translucent") => GlassMode::Translucent,
                    Some("solid") => GlassMode::Solid,
                    _ => return Err("--glass needs auto, translucent or solid".into()),
                };
                index += 2;
            }
            "--reduce-motion" => {
                options.reduce_motion = true;
                index += 1;
            }
            "--page" => {
                options.page = value
                    .as_deref()
                    .and_then(Page::from_name)
                    .ok_or("unknown page")?;
                index += 2;
            }
            "--out" => {
                options.out = PathBuf::from(value.ok_or("--out needs a path")?);
                index += 2;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    if options.out.as_os_str().is_empty() {
        return Err("missing --out <file>".into());
    }
    Ok(options)
}

fn main() -> ExitCode {
    let options = match parse_args() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("screenshot: {error}");
            return ExitCode::from(2);
        }
    };

    let app = adw::Application::builder()
        .application_id("io.github.abhijeet-rai.Ittai.DashboardPreview")
        .flags(adw::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_startup(|_| {
        gtk::Window::set_default_icon_name("io.github.abhijeet-rai.Ittai");
    });
    app.connect_activate(move |app| {
        let theme_state = ThemeState {
            theme: options.theme,
            accent: options.accent,
            glass: options.glass,
            reduce_motion: options.reduce_motion,
        };
        let (window, show_page) = ittai_dashboard::present_preview(app, theme_state);
        show_page(options.page);

        let app = app.clone();
        let out = options.out.clone();
        gtk::glib::timeout_add_local_once(Duration::from_millis(700), move || {
            let width = window.width().max(1);
            let height = window.height().max(1);
            let paintable = gtk::WidgetPaintable::new(Some(&window));
            let snapshot = gtk::Snapshot::new();
            gtk::gdk::prelude::PaintableExt::snapshot(
                &paintable,
                &snapshot,
                width as f64,
                height as f64,
            );
            let Some(node) = snapshot.to_node() else {
                eprintln!("screenshot: cannot snapshot window");
                std::process::exit(1);
            };
            let renderer = gtk::gsk::CairoRenderer::new();
            let _ = renderer.realize(None);
            let viewport = gtk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
            let texture = renderer.render_texture(&node, Some(&viewport));
            renderer.unrealize();
            match texture.save_to_png(&out) {
                Ok(()) => {
                    println!("wrote {} ({}x{})", out.display(), width, height);
                }
                Err(error) => {
                    eprintln!("screenshot: cannot save {}: {error}", out.display());
                    std::process::exit(1);
                }
            }
            app.quit();
        });
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}
