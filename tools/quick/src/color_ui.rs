//! Color Picker window: portal PickColor when available (with a capability
//! notice fallback), manual hex entry, GTK color dialog, HEX/RGB/HSL/OKLCH
//! copy rows, recent colors, palettes with GPL/plain export and WCAG contrast.

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;

use gtk4 as gtk;
use ittai_plugin_sdk::{ToolWindow, capability_notice, tr};
use libadwaita as adw;

use adw::prelude::*;

use ittai_quick_logic::color::{
    ColorStore, PaletteEntry, Rgb, contrast_report, palette_to_gpl, palette_to_plain, store_path,
};

use crate::common;

const DEFAULT_CONTRAST_HEX: &str = "#FFFFFF";
const DEFAULT_CURRENT_HEX: &str = "#3F72FF";

struct State {
    current: Rgb,
    contrast: Rgb,
}

/// Open the window.
pub fn run(_flags: &[String], dump_widgets: bool) -> ExitCode {
    common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Quick.ColorPicker",
        dump_widgets,
        build_window,
    )
}

fn build_window(app: &adw::Application) -> adw::ApplicationWindow {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);

    let store = match ColorStore::open(&store_path()) {
        Ok(store) => Some(Rc::new(store)),
        Err(error) => {
            eprintln!("color store: {error}");
            None
        }
    };

    let notice = capability_notice(
        &tr("Screen color picking is not available"),
        &tr(
            "The desktop portal PickColor call failed or is not available here. Manual HEX entry and the color dialog still work.",
        ),
        None::<(&str, fn())>,
    );
    notice.set_visible(false);
    root.append(&notice);

    // Current color swatch and hex entry.
    let swatch = gtk::DrawingArea::new();
    swatch.set_content_height(48);
    swatch.set_hexpand(true);
    let state = Rc::new(RefCell::new(State {
        current: Rgb {
            r: 63,
            g: 114,
            b: 255,
        },
        contrast: Rgb {
            r: 255,
            g: 255,
            b: 255,
        },
    }));
    let state_for_swatch = state.clone();
    swatch.set_draw_func(move |_, cr, width, height| {
        let color = state_for_swatch.borrow().current;
        cr.set_source_rgb(
            f64::from(color.r) / 255.0,
            f64::from(color.g) / 255.0,
            f64::from(color.b) / 255.0,
        );
        cr.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
        let _ = cr.fill();
    });
    root.append(&swatch);

    let hex_entry = gtk::Entry::new();
    hex_entry.set_placeholder_text(Some(&tr("Enter HEX, for example #3B82F6")));
    hex_entry.set_hexpand(true);
    let pick_button = gtk::Button::with_label(&tr("Pick from screen"));
    pick_button.add_css_class("suggested-action");
    let dialog_button = gtk::Button::with_label(&tr("Color dialog"));
    let pick_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    pick_row.append(&hex_entry);
    pick_row.append(&pick_button);
    pick_row.append(&dialog_button);
    root.append(&pick_row);

    // Format rows with Copy buttons.
    let formats = gtk::Grid::new();
    formats.set_column_spacing(8);
    formats.set_row_spacing(6);
    let mut format_labels: Vec<gtk::Label> = Vec::new();
    let mut copy_buttons: Vec<gtk::Button> = Vec::new();
    for (row, title) in [tr("HEX"), tr("RGB"), tr("HSL"), tr("OKLCH")]
        .iter()
        .enumerate()
    {
        let caption = gtk::Label::new(Some(title));
        caption.set_xalign(0.0);
        caption.set_width_chars(8);
        formats.attach(&caption, 0, row as i32, 1, 1);
        let value = gtk::Label::new(None);
        value.set_xalign(0.0);
        value.set_selectable(true);
        value.set_hexpand(true);
        formats.attach(&value, 1, row as i32, 1, 1);
        let copy = gtk::Button::with_label(&tr("Copy"));
        formats.attach(&copy, 2, row as i32, 1, 1);
        format_labels.push(value);
        copy_buttons.push(copy);
    }
    root.append(&formats);
    let status = gtk::Label::new(Some(&tr("Ready")));
    status.add_css_class("ittai-status");
    status.set_xalign(0.0);
    status.set_wrap(true);
    root.append(&status);

    // Recent colors.
    let recent_title = gtk::Label::new(Some(&tr("Recent colors")));
    recent_title.set_xalign(0.0);
    root.append(&recent_title);
    let recent_box = gtk::FlowBox::new();
    recent_box.set_selection_mode(gtk::SelectionMode::None);
    recent_box.set_max_children_per_line(12);
    root.append(&recent_box);

    // Palettes.
    let preview = gtk::Frame::new(Some(&tr("Named palettes")));
    let palette_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    palette_box.set_margin_top(6);
    palette_box.set_margin_bottom(6);
    palette_box.set_margin_start(6);
    palette_box.set_margin_end(6);
    let palette_names: Rc<RefCell<Vec<(i64, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let palette_drop = gtk::DropDown::from_strings(&["No palettes yet"]);
    let palette_name = gtk::Entry::new();
    palette_name.set_placeholder_text(Some(&tr("New palette name")));
    let create_button = gtk::Button::with_label(&tr("Create"));
    let add_button = gtk::Button::with_label(&tr("Add current color"));
    let export_gpl_button = gtk::Button::with_label(&tr("Export GPL"));
    let export_plain_button = gtk::Button::with_label(&tr("Export plain text"));
    let palette_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    palette_row.append(&palette_drop);
    palette_row.append(&palette_name);
    palette_row.append(&create_button);
    let palette_actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    palette_actions.append(&add_button);
    palette_actions.append(&export_gpl_button);
    palette_actions.append(&export_plain_button);
    let palette_list = gtk::ListBox::new();
    palette_list.set_selection_mode(gtk::SelectionMode::None);
    let palette_scroll = gtk::ScrolledWindow::new();
    palette_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    palette_scroll.set_min_content_height(110);
    palette_scroll.set_child(Some(&palette_list));
    palette_box.append(&palette_row);
    palette_box.append(&palette_actions);
    palette_box.append(&palette_scroll);
    preview.set_child(Some(&palette_box));
    root.append(&preview);

    // WCAG contrast checker.
    let contrast_frame = gtk::Frame::new(Some(&tr("WCAG contrast checker")));
    let contrast_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    contrast_box.set_margin_top(6);
    contrast_box.set_margin_bottom(6);
    contrast_box.set_margin_start(6);
    contrast_box.set_margin_end(6);
    let contrast_entry = gtk::Entry::new();
    contrast_entry.set_placeholder_text(Some(&tr("Second color, for example #FFFFFF")));
    contrast_entry.set_text(DEFAULT_CONTRAST_HEX);
    let contrast_dialog_button = gtk::Button::with_label(&tr("Color dialog"));
    let contrast_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    contrast_row.append(&contrast_entry);
    contrast_row.append(&contrast_dialog_button);
    let contrast_label = gtk::Label::new(None);
    contrast_label.set_xalign(0.0);
    contrast_label.set_wrap(true);
    contrast_box.append(&contrast_row);
    contrast_box.append(&contrast_label);
    contrast_frame.set_child(Some(&contrast_box));
    root.append(&contrast_frame);

    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&root));
    let title = tr("Color Picker");
    let tool_window = ToolWindow::new(app, &title, &scroll);
    let window = tool_window.window().clone();
    tool_window.set_compact(780, 860);

    // Refresh helper.
    let state_refresh = state.clone();
    let hex_refresh = hex_entry.clone();
    let labels_refresh: Rc<Vec<gtk::Label>> = Rc::new(format_labels);
    let contrast_label_refresh = contrast_label.clone();
    let swatch_refresh = swatch.clone();
    let refresh: Rc<dyn Fn()> = Rc::new(move || {
        let values = state_refresh.borrow();
        let rgb = values.current;
        labels_refresh[0].set_text(&rgb.hex());
        labels_refresh[1].set_text(&rgb.rgb_string());
        labels_refresh[2].set_text(&rgb.to_hsl().format());
        labels_refresh[3].set_text(&rgb.to_oklch().format());
        let contrast_rgb = values.contrast;
        let report = contrast_report(rgb, contrast_rgb);
        let pass = |value: bool| if value { tr("pass") } else { tr("fail") };
        let text = format!(
            "{}: {:.2}:1\n{} {}: {}   {} {}: {}\n{} {}: {}   {} {}: {}",
            tr("Contrast ratio"),
            report.ratio,
            tr("AA normal text"),
            tr("4.5 or more"),
            pass(report.aa_normal),
            tr("AAA normal text"),
            tr("7 or more"),
            pass(report.aaa_normal),
            tr("AA large text"),
            tr("3 or more"),
            pass(report.aa_large),
            tr("AAA large text"),
            tr("4.5 or more"),
            pass(report.aaa_large),
        );
        contrast_label_refresh.set_text(&text);
        let _ = &hex_refresh;
        swatch_refresh.queue_draw();
    });
    let refresh_for_store = {
        let refresh = refresh.clone();
        let status = status.clone();
        let recent_box = recent_box.clone();
        let store = store.clone();
        let state_store = state.clone();
        let state_recent = state.clone();
        let refresh_recent = refresh.clone();
        move |save_recent: bool| {
            refresh();
            if save_recent && let Some(store) = &store {
                let after = store.add_recent(&state_store.borrow().current.hex(), now_unix());
                if let Err(error) = after {
                    status.set_text(&error);
                }
                rebuild_recent(&recent_box, store, &state_recent, &refresh_recent);
            }
        }
    };

    // Set current color from hex text.
    {
        let state = state.clone();
        let notice = notice.clone();
        let status = status.clone();
        let refresh_store = refresh_for_store.clone();
        hex_entry.connect_changed(move |entry| {
            let text = entry.text().to_string();
            match Rgb::parse_hex(&text) {
                Ok(rgb) => {
                    state.borrow_mut().current = rgb;
                    refresh_store(true);
                    notice.set_visible(false);
                    let message = format!("{}: {}", tr("Color"), rgb.hex());
                    status.set_text(&message);
                }
                Err(error) => {
                    status.set_text(&error);
                }
            }
        });
    }
    // Pick through the desktop portal.
    {
        let state = state.clone();
        let hex_entry = hex_entry.clone();
        let notice = notice.clone();
        let status = status.clone();
        let refresh_store = refresh_for_store.clone();
        pick_button.connect_clicked(move |_| {
            let state = state.clone();
            let hex_entry = hex_entry.clone();
            let notice = notice.clone();
            let status = status.clone();
            let refresh_store = refresh_store.clone();
            let status_start = status.clone();
            let picking = tr("Pick a color on the screen...");
            status_start.set_text(&picking);
            gtk::glib::spawn_future_local(async move {
                match ittai_portals::pick_color().await {
                    Ok(picked) => {
                        let rgb = Rgb {
                            r: picked.r,
                            g: picked.g,
                            b: picked.b,
                        };
                        state.borrow_mut().current = rgb;
                        hex_entry.set_text(&rgb.hex());
                        notice.set_visible(false);
                        refresh_store(true);
                        let text = format!("{}: {}", tr("Picked color"), rgb.hex());
                        status.set_text(&text);
                    }
                    Err(error) => {
                        notice.set_visible(true);
                        let text = format!("{}: {error}", tr("Screen color pick failed"));
                        status.set_text(&text);
                    }
                }
            });
        });
    }
    // GTK color dialog.
    {
        let state = state.clone();
        let hex_entry = hex_entry.clone();
        let refresh_store = refresh_for_store.clone();
        let window_for = window.clone();
        let status = status.clone();
        dialog_button.connect_clicked(move |_| {
            let dialog = gtk::ColorDialog::new();
            dialog.set_title(&tr("Choose a color"));
            dialog.set_with_alpha(false);
            let state = state.clone();
            let hex_entry = hex_entry.clone();
            let refresh_store = refresh_store.clone();
            let status = status.clone();
            let window_for = window_for.clone();
            dialog.choose_rgba(
                Some(&window_for),
                None::<&gtk::gdk::RGBA>,
                None::<&gtk::gio::Cancellable>,
                move |result| {
                    if let Ok(rgba) = result {
                        let to_u8 = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                        let rgb = Rgb {
                            r: to_u8(rgba.red()),
                            g: to_u8(rgba.green()),
                            b: to_u8(rgba.blue()),
                        };
                        state.borrow_mut().current = rgb;
                        hex_entry.set_text(&rgb.hex());
                        refresh_store(true);
                        let text = format!("{}: {}", tr("Chosen color"), rgb.hex());
                        status.set_text(&text);
                    }
                },
            );
        });
    }
    // Copy buttons.
    for (index, button) in copy_buttons.iter().enumerate() {
        let state = state.clone();
        let status = status.clone();
        button.connect_clicked(move |_| {
            let rgb = state.borrow().current;
            let text = match index {
                0 => rgb.hex(),
                1 => rgb.rgb_string(),
                2 => rgb.to_hsl().format(),
                _ => rgb.to_oklch().format(),
            };
            common::copy_text(&text);
            status.set_text(&format!("{}: {text}", tr("Copied")));
        });
    }
    // Contrast color entry and dialog.
    {
        let state = state.clone();
        let status = status.clone();
        let refresh = refresh.clone();
        contrast_entry.connect_changed(move |entry| match Rgb::parse_hex(entry.text().as_ref()) {
            Ok(rgb) => {
                state.borrow_mut().contrast = rgb;
                refresh();
            }
            Err(error) => status.set_text(&error),
        });
    }
    {
        let state = state.clone();
        let contrast_entry = contrast_entry.clone();
        let refresh = refresh.clone();
        let window_for = window.clone();
        contrast_dialog_button.connect_clicked(move |_| {
            let dialog = gtk::ColorDialog::new();
            dialog.set_with_alpha(false);
            let state = state.clone();
            let contrast_entry = contrast_entry.clone();
            let refresh = refresh.clone();
            let window_for = window_for.clone();
            dialog.choose_rgba(
                Some(&window_for),
                None::<&gtk::gdk::RGBA>,
                None::<&gtk::gio::Cancellable>,
                move |result| {
                    if let Ok(rgba) = result {
                        let to_u8 = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                        let rgb = Rgb {
                            r: to_u8(rgba.red()),
                            g: to_u8(rgba.green()),
                            b: to_u8(rgba.blue()),
                        };
                        state.borrow_mut().contrast = rgb;
                        contrast_entry.set_text(&rgb.hex());
                        refresh();
                    }
                },
            );
        });
    }

    // Palettes wiring. `updating` stops the model swap from feeding back into
    // the selection handler, which would reload the palettes in a loop.
    let updating_palettes = Rc::new(Cell::new(false));
    let reload_palettes: Rc<dyn Fn()> = {
        let store = store.clone();
        let palette_names = palette_names.clone();
        let palette_drop = palette_drop.clone();
        let palette_list = palette_list.clone();
        let palette_drop_reload = palette_drop.clone();
        let updating = updating_palettes.clone();
        Rc::new(move || {
            let Some(store) = &store else {
                return;
            };
            let lists = store.palettes().unwrap_or_default();
            *palette_names.borrow_mut() = lists.clone();
            let labels: Vec<String> = if lists.is_empty() {
                vec![tr("No palettes yet")]
            } else {
                lists.iter().map(|(_, name)| name.clone()).collect()
            };
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let model = gtk::StringList::new(&refs);
            updating.set(true);
            palette_drop_reload.set_model(Some(&model));
            palette_drop_reload.set_selected(0);
            updating.set(false);
            rebuild_palette_list(
                &palette_list,
                store,
                palette_id_at(&palette_names, palette_drop_reload.selected()),
            );
        })
    };
    {
        let store = store.clone();
        let palette_names = palette_names.clone();
        let palette_name = palette_name.clone();
        let palette_drop = palette_drop.clone();
        let reload = reload_palettes.clone();
        let status = status.clone();
        create_button.connect_clicked(move |_| {
            let Some(store) = &store else {
                return;
            };
            match store.create_palette(palette_name.text().as_ref(), now_unix()) {
                Ok(id) => {
                    palette_name.set_text("");
                    reload();
                    if let Some(index) = palette_names
                        .borrow()
                        .iter()
                        .position(|(entry_id, _)| *entry_id == id)
                    {
                        palette_drop.set_selected(index as u32);
                    }
                    status.set_text(&tr("Palette created"));
                }
                Err(error) => status.set_text(&error),
            }
        });
    }
    {
        let store = store.clone();
        let state = state.clone();
        let palette_names = palette_names.clone();
        let palette_drop = palette_drop.clone();
        let status = status.clone();
        let reload = reload_palettes.clone();
        add_button.connect_clicked(move |_| {
            let Some(store) = &store else {
                return;
            };
            let Some(id) = palette_id_at(&palette_names, palette_drop.selected()) else {
                status.set_text(&tr("Create or choose a palette first"));
                return;
            };
            let hex = state.borrow().current.hex();
            match store.add_palette_color(id, &hex, "") {
                Ok(()) => {
                    let text = format!("{}: {hex}", tr("Added to palette"));
                    status.set_text(&text);
                    reload();
                }
                Err(error) => status.set_text(&error),
            }
        });
    }
    {
        let store = store.clone();
        let palette_names = palette_names.clone();
        let palette_drop = palette_drop.clone();
        let status = status.clone();
        let window_for = window.clone();
        export_gpl_button.connect_clicked(move |_| {
            let Some(store) = &store else {
                return;
            };
            let Some(id) = palette_id_at(&palette_names, palette_drop.selected()) else {
                status.set_text(&tr("Choose a palette first"));
                return;
            };
            match store.palette_export_data(id) {
                Ok((name, entries)) => match palette_to_gpl(&name, &entries) {
                    Ok(text) => {
                        let status_saved = status.clone();
                        let status_error = status.clone();
                        let saved = tr("Saved palette");
                        common::save_bytes_dialog(
                            &window_for,
                            &tr("Export GPL palette"),
                            &format!("{name}.gpl"),
                            text.into_bytes(),
                            move |path| status_saved.set_text(&format!("{saved}: {path}")),
                            move |error| status_error.set_text(&error),
                        );
                    }
                    Err(error) => status.set_text(&error),
                },
                Err(error) => status.set_text(&error),
            }
        });
    }
    {
        let store = store.clone();
        let palette_names = palette_names.clone();
        let palette_drop = palette_drop.clone();
        let status = status.clone();
        let window_for = window.clone();
        export_plain_button.connect_clicked(move |_| {
            let Some(store) = &store else {
                return;
            };
            let Some(id) = palette_id_at(&palette_names, palette_drop.selected()) else {
                status.set_text(&tr("Choose a palette first"));
                return;
            };
            match store.palette_export_data(id) {
                Ok((name, entries)) => match palette_to_plain(&entries) {
                    Ok(text) => {
                        let status_saved = status.clone();
                        let status_error = status.clone();
                        let saved = tr("Saved palette");
                        common::save_bytes_dialog(
                            &window_for,
                            &tr("Export plain text palette"),
                            &format!("{name}.txt"),
                            text.into_bytes(),
                            move |path| status_saved.set_text(&format!("{saved}: {path}")),
                            move |error| status_error.set_text(&error),
                        );
                    }
                    Err(error) => status.set_text(&error),
                },
                Err(error) => status.set_text(&error),
            }
        });
    }
    {
        let store = store.clone();
        let palette_names = palette_names.clone();
        let palette_list = palette_list.clone();
        let palette_drop = palette_drop.clone();
        let handler_drop = palette_drop.clone();
        let updating = updating_palettes.clone();
        palette_drop.connect_selected_notify(move |_| {
            if updating.get() {
                return;
            }
            let Some(store) = &store else {
                return;
            };
            rebuild_palette_list(
                &palette_list,
                store,
                palette_id_at(&palette_names, handler_drop.selected()),
            );
        });
    }

    hex_entry.set_text(DEFAULT_CURRENT_HEX);
    refresh_for_store(true);
    if let Some(store) = &store {
        rebuild_recent(&recent_box, store, &state, &refresh);
    }
    reload_palettes();
    window
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn palette_id_at(names: &Rc<RefCell<Vec<(i64, String)>>>, selected: u32) -> Option<i64> {
    names.borrow().get(selected as usize).map(|(id, _)| *id)
}

fn rebuild_recent(
    box_: &gtk::FlowBox,
    store: &Rc<ColorStore>,
    state: &Rc<RefCell<State>>,
    refresh: &Rc<dyn Fn()>,
) {
    while let Some(child) = box_.first_child() {
        box_.remove(&child);
    }
    let Ok(recent) = store.recent() else {
        return;
    };
    for hex in recent {
        let button = gtk::Button::with_label(&hex);
        let rgb = Rgb::parse_hex(&hex).ok();
        let state_selected = state.clone();
        let refresh_selected = refresh.clone();
        let store_selected = store.clone();
        button.connect_clicked(move |_| {
            if let Some(rgb) = rgb {
                state_selected.borrow_mut().current = rgb;
                refresh_selected();
                let _ = store_selected.add_recent(&rgb.hex(), now_unix());
            }
        });
        box_.append(&button);
    }
}

fn rebuild_palette_list(list: &gtk::ListBox, store: &Rc<ColorStore>, palette_id: Option<i64>) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
    let Some(id) = palette_id else {
        return;
    };
    let entries: Vec<PaletteEntry> = store.palette_colors(id).unwrap_or_default();
    if entries.is_empty() {
        let label = gtk::Label::new(Some(&tr("No colors in this palette yet")));
        label.set_xalign(0.0);
        list.append(&label);
        return;
    }
    for entry in entries {
        let label = gtk::Label::new(Some(&format!(
            "{}  {}",
            entry.hex,
            if entry.name.is_empty() {
                tr("Unnamed")
            } else {
                entry.name
            }
        )));
        label.set_xalign(0.0);
        label.set_selectable(false);
        list.append(&label);
    }
}
