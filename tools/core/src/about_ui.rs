//! About ittai window.

use std::process::ExitCode;

use gtk4 as gtk;
use ittai_plugin_sdk::{
    RunRequest, ThemeManager, ToolWindow, brand_mark, card, icon_tile, load_theme_state,
    section_header, tr, watch_theme,
};
use libadwaita as adw;

use gtk::prelude::*;
use ittai_plugin_sdk::ToolCategory;

fn info_row(title: &str, value: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row.add_css_class("ittai-setting-row");
    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("ittai-setting-title");
    title_label.set_xalign(0.0);
    title_label.set_size_request(150, -1);
    row.append(&title_label);
    let value_label = gtk::Label::new(Some(value));
    value_label.add_css_class("ittai-setting-description");
    value_label.set_xalign(0.0);
    value_label.set_hexpand(true);
    value_label.set_wrap(true);
    value_label.set_selectable(true);
    row.append(&value_label);
    row
}

/// Build the About window content.
pub fn build_content() -> gtk::Box {
    let info = ittai_core_logic::about::info();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 24);
    content.set_margin_top(32);
    content.set_margin_bottom(32);
    content.set_margin_start(32);
    content.set_margin_end(32);
    content.set_halign(gtk::Align::Center);
    content.set_size_request(560, -1);

    let hero = gtk::Box::new(gtk::Orientation::Vertical, 12);
    hero.append(&brand_mark());
    hero.append(&icon_tile("star", ToolCategory::System, true));

    let title = gtk::Label::new(Some(&tr("About ittai")));
    title.add_css_class("ittai-page-title");
    title.set_xalign(0.0);
    hero.append(&title);

    let version = gtk::Label::new(Some(&format!("ittai {}", info.version)));
    version.add_css_class("ittai-page-description");
    version.set_xalign(0.0);
    hero.append(&version);

    let description = gtk::Label::new(Some(&tr(
        "A private, offline-first toolbox for everyday document, image, media and system tasks.",
    )));
    description.add_css_class("ittai-page-description");
    description.set_xalign(0.0);
    description.set_wrap(true);
    description.set_max_width_chars(60);
    hero.append(&description);
    content.append(&hero);

    content.append(&section_header(&tr("Build information"), None, None));

    let details = card();
    details.add_css_class("list");
    details.append(&info_row(&tr("Version"), &info.version));
    details.append(&info_row(&tr("License"), &info.license));
    details.append(&info_row(&tr("Authors"), &info.authors.join(", ")));
    details.append(&info_row(&tr("Toolkit"), &tr(&info.toolkit)));
    details.append(&info_row(&tr("Privacy"), &tr(&info.privacy)));
    content.append(&details);

    content.append(&section_header(&tr("This window"), None, None));
    let note = gtk::Label::new(Some(&tr(
        "About ittai runs from the ittai-tools-core pack as its own process. Closing this window ends the process.",
    )));
    note.add_css_class("ittai-page-description");
    note.set_xalign(0.0);
    note.set_wrap(true);
    note.set_max_width_chars(60);
    content.append(&note);

    content
}

/// Handle `run about`: JSON output with `--json`, the window otherwise.
/// File validation and JSON text come from the GUI-free `ittai-core-logic`.
pub fn run_request(request: &RunRequest) -> ExitCode {
    if request.json {
        match ittai_core_logic::about::run_json(&request.files) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("about: {error}");
                ExitCode::from(2)
            }
        }
    } else if let Err(error) = ittai_core_logic::about::validate_files(&request.files) {
        eprintln!("about: {error}");
        ExitCode::from(2)
    } else {
        run_app()
    }
}

/// Run the About window as its own process.
pub fn run_app() -> ExitCode {
    let app = adw::Application::builder()
        .application_id("io.github.abhijeet-rai.Ittai.Tools.Core.About")
        .flags(adw::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let manager = ThemeManager::new();
        manager.apply(load_theme_state());
        let content = build_content();
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
        scroller.set_child(Some(&content));
        let window = ToolWindow::new(app, &tr("About ittai"), &scroller);
        manager.attach_window(window.window().upcast_ref::<gtk::Window>());

        // Follow theme and glass changes saved by the dashboard while open.
        let watch = watch_theme({
            let manager = manager.clone();
            move |state| manager.apply(state)
        });
        if let Some(watch) = watch {
            window.window().connect_close_request(move |_| {
                let _held = &watch;
                gtk::glib::Propagation::Proceed
            });
        }

        window.present();
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}
