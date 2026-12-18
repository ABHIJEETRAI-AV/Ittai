//! Widget gallery: shows every ittai-ui widget and lets you switch theme and
//! glass mode live.
//!
//! Run interactively:
//!   cargo run -p ittai-ui --example gallery
//!
//! Render one combination offscreen:
//!   cargo run -p ittai-ui --example gallery -- --theme dark --glass solid --out /tmp/gallery.png
//!
//! Options: --theme system|light|dark, --glass auto|translucent|solid,
//! --reduce-motion, --out <file>.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use gtk4 as gtk;
use libadwaita as adw;
use libadwaita::prelude::*;

use ittai_core::i18n::tr;
use ittai_core::theme::{GlassMode, ThemeMode, ThemeState};
use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};
use ittai_ui::{
    BadgeTone, SearchEntry, ThemeManager, Toast, ToggleRow, ToolCard, badge, brand_mark, button,
    capability_notice, card, card_list, card_tight, empty_state, hairline, icon_tile,
    primary_button, section_header,
};

struct Options {
    state: ThemeState,
    out: Option<PathBuf>,
}

fn parse_args() -> Result<Options, String> {
    let mut state = ThemeState::default();
    let mut out = None;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut index = 0;
    while index < args.len() {
        let key = args[index].as_str();
        let value = args.get(index + 1).cloned();
        match key {
            "--theme" => {
                state.theme = match value.as_deref() {
                    Some("system") => ThemeMode::System,
                    Some("light") => ThemeMode::Light,
                    Some("dark") => ThemeMode::Dark,
                    _ => return Err("--theme needs system, light or dark".into()),
                };
                index += 2;
            }
            "--glass" => {
                state.glass = match value.as_deref() {
                    Some("auto") => GlassMode::Auto,
                    Some("translucent") => GlassMode::Translucent,
                    Some("solid") => GlassMode::Solid,
                    _ => return Err("--glass needs auto, translucent or solid".into()),
                };
                index += 2;
            }
            "--reduce-motion" => {
                state.reduce_motion = true;
                index += 1;
            }
            "--out" => {
                out = Some(PathBuf::from(value.ok_or("--out needs a file path")?));
                index += 2;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(Options { state, out })
}

fn sample_spec() -> ToolSpec {
    ToolSpec {
        id: "sample-tool".into(),
        name: "Sample tool".into(),
        short_description: "A tool card with a glyph, name, description and badge".into(),
        long_description: String::new(),
        category: ToolCategory::Documents,
        keywords: vec!["sample".into()],
        icon: "merge".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-core".into(),
            args: vec!["run".into(), "about".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

fn controls_row(theme: &ThemeManager, initial: ThemeState) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("ittai-setting-row");

    let theme_labels = [tr("System"), tr("Light"), tr("Dark")];
    let theme_refs: Vec<&str> = theme_labels.iter().map(String::as_str).collect();
    let theme_dropdown = gtk::DropDown::from_strings(&theme_refs);
    let theme_index = match initial.theme {
        ThemeMode::System => 0,
        ThemeMode::Light => 1,
        ThemeMode::Dark => 2,
    };
    theme_dropdown.set_selected(theme_index);
    theme_dropdown.update_property(&[gtk::accessible::Property::Label(&tr("Theme"))]);
    {
        let theme = theme.clone();
        theme_dropdown.connect_selected_notify(move |dropdown| {
            let mode = match dropdown.selected() {
                1 => ThemeMode::Light,
                2 => ThemeMode::Dark,
                _ => ThemeMode::System,
            };
            let mut next = theme.state();
            next.theme = mode;
            theme.apply(next);
        });
    }
    row.append(&theme_dropdown);

    let glass_labels = [tr("Auto"), tr("Translucent only"), tr("Solid")];
    let glass_refs: Vec<&str> = glass_labels.iter().map(String::as_str).collect();
    let glass_dropdown = gtk::DropDown::from_strings(&glass_refs);
    let glass_index = match initial.glass {
        GlassMode::Auto => 0,
        GlassMode::Translucent => 1,
        GlassMode::Solid => 2,
    };
    glass_dropdown.set_selected(glass_index);
    glass_dropdown.update_property(&[gtk::accessible::Property::Label(&tr("Glass surfaces"))]);
    {
        let theme = theme.clone();
        glass_dropdown.connect_selected_notify(move |dropdown| {
            let mode = match dropdown.selected() {
                1 => GlassMode::Translucent,
                2 => GlassMode::Solid,
                _ => GlassMode::Auto,
            };
            let mut next = theme.state();
            next.glass = mode;
            theme.apply(next);
        });
    }
    row.append(&glass_dropdown);

    let motion = ToggleRow::new(
        &tr("Reduce motion"),
        &tr("Turn off non-essential animations and transitions."),
        initial.reduce_motion,
        {
            let theme = theme.clone();
            move |active| {
                let mut next = theme.state();
                next.reduce_motion = active;
                theme.apply(next);
            }
        },
    );
    motion.widget().set_hexpand(true);
    row.append(motion.widget());
    row
}

fn build_gallery(theme: &ThemeManager, initial: ThemeState) -> gtk::Overlay {
    let overlay = gtk::Overlay::new();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(24);
    content.set_margin_end(24);

    let brand = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let app_icon = gtk::Image::from_icon_name("io.github.abhijeet-rai.Ittai");
    app_icon.set_pixel_size(36);
    app_icon.update_property(&[gtk::accessible::Property::Label(&tr("ittai app icon"))]);
    brand.append(&app_icon);
    brand.append(&brand_mark());
    content.append(&brand);

    let title = gtk::Label::new(Some(&tr("Widget gallery")));
    title.add_css_class("ittai-page-title");
    title.set_xalign(0.0);
    content.append(&title);
    let subtitle = gtk::Label::new(Some(&tr(
        "Every shared widget in the current theme, accent and glass mode.",
    )));
    subtitle.add_css_class("ittai-page-description");
    subtitle.set_xalign(0.0);
    content.append(&subtitle);

    content.append(&controls_row(theme, initial));

    let trailing = badge(&tr("Example"), BadgeTone::Accent);
    content.append(&section_header(
        &tr("Section header"),
        Some(&tr(
            "SectionHeader with title, subtitle and a trailing badge.",
        )),
        Some(trailing.upcast_ref::<gtk::Widget>()),
    ));
    content.append(&hairline());

    // Card, card_tight and card_list.
    let sample_card = card();
    let card_title = gtk::Label::new(Some(&tr("Card")));
    card_title.add_css_class("ittai-section-title");
    card_title.set_xalign(0.0);
    sample_card.append(&card_title);
    let card_text = gtk::Label::new(Some(&tr(
        "Glass container with 24 px padding, a hairline border and elevation 1.",
    )));
    card_text.add_css_class("ittai-page-description");
    card_text.set_xalign(0.0);
    card_text.set_wrap(true);
    sample_card.append(&card_text);
    content.append(&sample_card);

    let tight = card_tight();
    let tight_label = gtk::Label::new(Some(&tr("card_tight: glass card with 16 px padding.")));
    tight_label.set_xalign(0.0);
    tight.append(&tight_label);
    content.append(&tight);

    let list = card_list();
    let list_label = gtk::Label::new(Some(&tr(
        "card_list: glass card with 8 px padding for rows.",
    )));
    list_label.set_xalign(0.0);
    list.append(&list_label);
    content.append(&list);

    // ToolCard.
    let tools = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let tool_card = ToolCard::new(&sample_spec(), &tr("Documents"), || {});
    tools.append(tool_card.widget());
    content.append(&tools);

    // SearchEntry and buttons.
    let search_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let search = SearchEntry::new(&tr("Search tools"), &tr("Search tools"), |_| {});
    search_row.append(search.widget());
    content.append(&search_row);

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let toast_overlay = overlay.clone();
    buttons.append(&primary_button(&tr("Show toast"), move || {
        Toast::show(&toast_overlay, &tr("Sample toast message"));
    }));
    buttons.append(&button(&tr("Secondary button"), || {}));
    content.append(&buttons);

    // CapabilityNotice.
    content.append(&capability_notice(
        &tr("Capability notice"),
        &tr(
            "Amber banner used when a system binary or desktop portal is missing. It states what to install or change.",
        ),
        Some((&tr("Example action"), || {})),
    ));

    // EmptyState.
    let empty = empty_state(
        "system-search-symbolic",
        &tr("Empty state"),
        &tr("Centered card used when a page or search has nothing to show."),
        Some(&button(&tr("Clear search"), || {})),
    );
    empty.set_vexpand(false);
    content.append(&empty);

    // Icon tiles for every category.
    let tiles = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    for (icon, category) in [
        ("merge", ToolCategory::Documents),
        ("image", ToolCategory::Images),
        ("video", ToolCategory::Media),
        ("text", ToolCategory::Text),
        ("hash", ToolCategory::Files),
        ("star", ToolCategory::System),
    ] {
        tiles.append(&icon_tile(icon, category, false));
    }
    content.append(&tiles);

    let scroller = gtk::ScrolledWindow::new();
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_child(Some(&content));
    overlay.set_child(Some(&scroller));
    overlay
}

fn main() -> ExitCode {
    let options = match parse_args() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("gallery: {error}");
            return ExitCode::from(2);
        }
    };

    let app = adw::Application::builder()
        .application_id("io.github.abhijeet-rai.Ittai.WidgetGallery")
        .flags(adw::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_startup(|_| {
        gtk::Window::set_default_icon_name("io.github.abhijeet-rai.Ittai");
    });
    app.connect_activate(move |app| {
        let theme = ThemeManager::new();
        theme.apply(options.state);
        let overlay = build_gallery(&theme, options.state);
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(tr("ittai widget gallery"))
            .default_width(920)
            .default_height(1280)
            .content(&overlay)
            .build();
        window.add_css_class("ittai-window");
        theme.attach_window(window.upcast_ref::<gtk::Window>());
        window.present();
        Toast::show(&overlay, &tr("Sample toast message"));

        if let Some(out) = options.out.clone() {
            let app = app.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(600), move || {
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
                    eprintln!("gallery: cannot snapshot window");
                    std::process::exit(1);
                };
                let renderer = gtk::gsk::CairoRenderer::new();
                let _ = renderer.realize(None);
                let viewport = gtk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
                let texture = renderer.render_texture(&node, Some(&viewport));
                renderer.unrealize();
                match texture.save_to_png(&out) {
                    Ok(()) => println!("wrote {} ({}x{})", out.display(), width, height),
                    Err(error) => {
                        eprintln!("gallery: cannot save {}: {error}", out.display());
                        std::process::exit(1);
                    }
                }
                app.quit();
            });
        }
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}
