//! QR Studio window: live preview for URL, text, Wi-Fi, contact card and
//! email; error correction and size options; PNG/SVG export and image copy;
//! scan from an image file or the clipboard image; history with Wi-Fi password
//! opt-in; capability notice for webcam scanning.

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

use gtk4 as gtk;
use ittai_plugin_sdk::{ToolWindow, capability_notice, tr};
use libadwaita as adw;

use adw::prelude::*;

use ittai_quick_logic::qr::{
    ContactFields, QrEc, QrHistory, QrKind, WifiFields, build_contact, build_email, build_text,
    build_url, build_wifi, decode_png, decode_rgba, history_path, render_png, render_svg,
};

use crate::common;

/// Open the window.
pub fn run(_flags: &[String], dump_widgets: bool) -> ExitCode {
    common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Quick.QrStudio",
        dump_widgets,
        build_window,
    )
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

type ReloadFn = Rc<dyn Fn()>;

struct PreviewState {
    payload: String,
    kind: QrKind,
    label: String,
    texture: Option<gtk::gdk::Texture>,
}

fn entry(placeholder: &str) -> gtk::Entry {
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(placeholder));
    entry.set_hexpand(true);
    entry
}

fn build_window(app: &adw::Application) -> adw::ApplicationWindow {
    let history = match QrHistory::open(&history_path()) {
        Ok(history) => Some(Rc::new(history)),
        Err(error) => {
            eprintln!("qr history: {error}");
            None
        }
    };
    let state = Rc::new(RefCell::new(PreviewState {
        payload: String::new(),
        kind: QrKind::Text,
        label: String::new(),
        texture: None,
    }));

    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);

    let kind_drop = gtk::DropDown::from_strings(&[
        &tr("URL"),
        &tr("Text"),
        &tr("Wi-Fi"),
        &tr("Contact card"),
        &tr("Email"),
    ]);
    let ec_drop = gtk::DropDown::from_strings(&["L", "M", "Q", "H"]);
    ec_drop.set_selected(1);
    let size_spin = gtk::SpinButton::with_range(64.0, 2048.0, 32.0);
    size_spin.set_value(320.0);

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    top.append(&kind_drop);
    top.append(&ec_drop);
    top.append(&size_spin);
    root.append(&top);

    // Content stack.
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);

    let url_page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let url_entry = entry("https://example.org");
    url_page.append(&common::labelled_row(&tr("URL"), &url_entry));
    stack.add_named(&url_page, Some("url"));

    let text_page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let text_entry = entry("Text to encode");
    text_page.append(&common::labelled_row(&tr("Text"), &text_entry));
    stack.add_named(&text_page, Some("text"));

    let wifi_page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let ssid_entry = entry("Network name (SSID)");
    let password_entry = entry("Password");
    password_entry.set_visibility(false);
    let security_drop = gtk::DropDown::from_strings(&["WPA", "WEP", "nopass"]);
    let hidden_check = gtk::CheckButton::with_label(&tr("Hidden network"));
    wifi_page.append(&common::labelled_row(&tr("Network"), &ssid_entry));
    wifi_page.append(&common::labelled_row(&tr("Password"), &password_entry));
    wifi_page.append(&common::labelled_row(&tr("Security"), &security_drop));
    wifi_page.append(&hidden_check);
    stack.add_named(&wifi_page, Some("wifi"));

    let contact_page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let first_entry = entry("First name");
    let last_entry = entry("Last name");
    let org_entry = entry("Organization");
    let phone_entry = entry("Phone");
    let contact_email_entry = entry("Email");
    let website_entry = entry("Website");
    contact_page.append(&common::labelled_row(&tr("First name"), &first_entry));
    contact_page.append(&common::labelled_row(&tr("Last name"), &last_entry));
    contact_page.append(&common::labelled_row(&tr("Organization"), &org_entry));
    contact_page.append(&common::labelled_row(&tr("Phone"), &phone_entry));
    contact_page.append(&common::labelled_row(&tr("Email"), &contact_email_entry));
    contact_page.append(&common::labelled_row(&tr("Website"), &website_entry));
    stack.add_named(&contact_page, Some("contact"));

    let email_page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let email_to_entry = entry("Recipient email");
    let email_subject_entry = entry("Subject");
    let email_body_entry = entry("Body");
    email_page.append(&common::labelled_row(&tr("To"), &email_to_entry));
    email_page.append(&common::labelled_row(&tr("Subject"), &email_subject_entry));
    email_page.append(&common::labelled_row(&tr("Body"), &email_body_entry));
    stack.add_named(&email_page, Some("email"));
    root.append(&stack);

    // Preview and output actions.
    let picture = gtk::Picture::new();
    picture.set_content_fit(gtk::ContentFit::Contain);
    picture.set_size_request(260, 260);
    picture.set_halign(gtk::Align::Center);
    let preview_frame = gtk::Frame::new(None);
    preview_frame.set_child(Some(&picture));
    preview_frame.set_halign(gtk::Align::Center);
    root.append(&preview_frame);

    let payload_label = gtk::Label::new(None);
    payload_label.set_xalign(0.0);
    payload_label.set_wrap(true);
    payload_label.set_selectable(true);
    payload_label.set_max_width_chars(72);
    root.append(&payload_label);

    let export_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let copy_image_button = gtk::Button::with_label(&tr("Copy image"));
    let export_png_button = gtk::Button::with_label(&tr("Export PNG"));
    let export_svg_button = gtk::Button::with_label(&tr("Export SVG"));
    let save_history_button = gtk::Button::with_label(&tr("Save to history"));
    export_row.append(&copy_image_button);
    export_row.append(&export_png_button);
    export_row.append(&export_svg_button);
    export_row.append(&save_history_button);
    root.append(&export_row);

    let save_password_check = gtk::CheckButton::with_label(&tr("Store Wi-Fi passwords in history"));
    root.append(&save_password_check);

    let status = gtk::Label::new(Some(&tr("Ready")));
    status.set_xalign(0.0);
    status.set_wrap(true);
    status.add_css_class("ittai-status");
    root.append(&status);

    // Scanning section.
    let scan_frame = gtk::Frame::new(Some(&tr("Scan a QR code")));
    let scan_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    scan_box.set_margin_top(6);
    scan_box.set_margin_bottom(6);
    scan_box.set_margin_start(6);
    scan_box.set_margin_end(6);
    let scan_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let scan_file_button = gtk::Button::with_label(&tr("Scan image file"));
    let scan_clipboard_button = gtk::Button::with_label(&tr("Scan clipboard image"));
    let copy_scanned_button = gtk::Button::with_label(&tr("Copy scanned text"));
    scan_row.append(&scan_file_button);
    scan_row.append(&scan_clipboard_button);
    scan_row.append(&copy_scanned_button);
    scan_box.append(&scan_row);
    let scan_result = gtk::Label::new(None);
    scan_result.set_xalign(0.0);
    scan_result.set_wrap(true);
    scan_result.set_selectable(true);
    scan_box.append(&scan_result);
    let scanned_text: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let webcam_notice = capability_notice(
        &tr("Webcam scanning is not bundled"),
        &tr(
            "Camera scanning needs PipeWire or GStreamer, which is too heavy for the default install. It is planned as an optional official plugin instead of a hidden dependency. Screen-region scanning is wired after Prompt 8. Image file and clipboard scanning work now.",
        ),
        None::<(&str, fn())>,
    );
    scan_box.append(&webcam_notice);
    scan_frame.set_child(Some(&scan_box));
    root.append(&scan_frame);

    // History list.
    let history_frame = gtk::Frame::new(Some(&tr("Recent history")));
    let history_list = gtk::ListBox::new();
    history_list.set_selection_mode(gtk::SelectionMode::None);
    let history_scroll = gtk::ScrolledWindow::new();
    history_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    history_scroll.set_min_content_height(110);
    history_scroll.set_child(Some(&history_list));
    history_frame.set_child(Some(&history_scroll));
    root.append(&history_frame);

    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_child(Some(&root));
    let title = tr("QR Studio");
    let tool_window = ToolWindow::new(app, &title, &scroll);
    let window = tool_window.window().clone();
    tool_window.set_compact(860, 960);

    let selected_ec = {
        let ec_drop = ec_drop.clone();
        move || match ec_drop.selected() {
            0 => QrEc::L,
            2 => QrEc::Q,
            3 => QrEc::H,
            _ => QrEc::M,
        }
    };

    let reload_slot: Rc<RefCell<Option<ReloadFn>>> = Rc::new(RefCell::new(None));
    let reload_history: Rc<dyn Fn()> = {
        let history = history.clone();
        let history_list = history_list.clone();
        let reload_slot = reload_slot.clone();
        Rc::new(move || {
            while let Some(child) = history_list.first_child() {
                history_list.remove(&child);
            }
            let Some(history) = &history else {
                return;
            };
            let entries = history.list(20).unwrap_or_default();
            if entries.is_empty() {
                let empty = gtk::Label::new(Some(&tr("No history yet")));
                empty.set_xalign(0.0);
                history_list.append(&empty);
                return;
            }
            let history_for_copy = history.clone();
            for item in entries {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                let label = gtk::Label::new(Some(&format!(
                    "[{}] {} — {}",
                    item.kind, item.label, item.payload
                )));
                label.set_xalign(0.0);
                label.set_hexpand(true);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                let copy = gtk::Button::with_label(&tr("Copy"));
                let payload = item.payload.clone();
                copy.connect_clicked(move |_| {
                    common::copy_text(&payload);
                });
                let delete = gtk::Button::with_label(&tr("Delete"));
                let history = history_for_copy.clone();
                let id = item.id;
                let reload = reload_slot.borrow().clone();
                delete.connect_clicked(move |_| {
                    let _ = history.delete(id);
                    if let Some(reload) = &reload {
                        reload();
                    }
                });
                row.append(&label);
                row.append(&copy);
                row.append(&delete);
                history_list.append(&row);
            }
        })
    };

    *reload_slot.borrow_mut() = Some(reload_history.clone());

    let record_history: Rc<dyn Fn()> = {
        let history = history.clone();
        let state = state.clone();
        let save_password_check = save_password_check.clone();
        let status = status.clone();
        let reload = reload_history.clone();
        Rc::new(move || {
            let Some(history) = &history else {
                return;
            };
            let preview = state.borrow();
            if preview.payload.is_empty() {
                status.set_text(&tr("Nothing to save yet"));
                return;
            }
            match history.save(
                preview.kind,
                &preview.label,
                &preview.payload,
                now_unix(),
                save_password_check.is_active(),
            ) {
                Ok(_) => {
                    status.set_text(&tr("Saved to history"));
                    reload();
                }
                Err(error) => status.set_text(&error),
            }
        })
    };

    // Live preview refresh.
    let refresh: Rc<dyn Fn()> = {
        let kind_drop = kind_drop.clone();
        let stack = stack.clone();
        let url_entry = url_entry.clone();
        let text_entry = text_entry.clone();
        let ssid_entry = ssid_entry.clone();
        let password_entry = password_entry.clone();
        let security_drop = security_drop.clone();
        let hidden_check = hidden_check.clone();
        let first_entry = first_entry.clone();
        let last_entry = last_entry.clone();
        let org_entry = org_entry.clone();
        let phone_entry = phone_entry.clone();
        let contact_email_entry = contact_email_entry.clone();
        let website_entry = website_entry.clone();
        let email_to_entry = email_to_entry.clone();
        let email_subject_entry = email_subject_entry.clone();
        let email_body_entry = email_body_entry.clone();
        let size_spin = size_spin.clone();
        let picture = picture.clone();
        let payload_label = payload_label.clone();
        let status = status.clone();
        let state = state.clone();
        let selected_ec = selected_ec.clone();
        Rc::new(move || {
            let kind = match kind_drop.selected() {
                0 => QrKind::Url,
                1 => QrKind::Text,
                2 => QrKind::Wifi,
                3 => QrKind::Contact,
                _ => QrKind::Email,
            };
            stack.set_visible_child_name(match kind {
                QrKind::Url => "url",
                QrKind::Text => "text",
                QrKind::Wifi => "wifi",
                QrKind::Contact => "contact",
                QrKind::Email => "email",
            });
            let built: Result<(String, String), String> = match kind {
                QrKind::Url => {
                    let value = url_entry.text().to_string();
                    build_url(&value).map(|payload| (payload.clone(), value))
                }
                QrKind::Text => {
                    let value = text_entry.text().to_string();
                    build_text(&value)
                        .map(|payload| (payload.clone(), value.chars().take(60).collect()))
                }
                QrKind::Wifi => {
                    let fields = WifiFields {
                        ssid: ssid_entry.text().to_string(),
                        password: password_entry.text().to_string(),
                        security: match security_drop.selected() {
                            1 => "WEP".to_string(),
                            2 => "nopass".to_string(),
                            _ => "WPA".to_string(),
                        },
                        hidden: hidden_check.is_active(),
                    };
                    let label = fields.ssid.clone();
                    build_wifi(&fields).map(|payload| (payload, label))
                }
                QrKind::Contact => {
                    let fields = ContactFields {
                        first: first_entry.text().to_string(),
                        last: last_entry.text().to_string(),
                        organization: org_entry.text().to_string(),
                        phone: phone_entry.text().to_string(),
                        email: contact_email_entry.text().to_string(),
                        website: website_entry.text().to_string(),
                    };
                    let label = format!("{} {}", fields.first, fields.last)
                        .trim()
                        .to_string();
                    build_contact(&fields).map(|payload| (payload, label))
                }
                QrKind::Email => {
                    let to = email_to_entry.text().to_string();
                    build_email(
                        &to,
                        email_subject_entry.text().as_ref(),
                        email_body_entry.text().as_ref(),
                    )
                    .map(|payload| (payload, to))
                }
            };
            let mut preview = state.borrow_mut();
            preview.kind = kind;
            match built {
                Ok((payload, label)) => {
                    let size = size_spin.value().round().clamp(64.0, 2048.0) as u32;
                    let ec = selected_ec();
                    match render_png(&payload, ec, size) {
                        Ok(png) => {
                            let bytes = gtk::glib::Bytes::from(&png);
                            match gtk::gdk::Texture::from_bytes(&bytes) {
                                Ok(texture) => {
                                    picture.set_paintable(Some(&texture));
                                    preview.texture = Some(texture);
                                }
                                Err(error) => {
                                    status.set_text(&format!(
                                        "{}: {error}",
                                        tr("Cannot show preview")
                                    ));
                                }
                            }
                            preview.payload = payload;
                            preview.label = if label.is_empty() {
                                tr("Unnamed")
                            } else {
                                label
                            };
                            payload_label.set_text(&preview.payload);
                            status.set_text(&tr("Preview updated"));
                        }
                        Err(error) => {
                            preview.payload.clear();
                            preview.texture = None;
                            picture.set_paintable(None::<&gtk::gdk::Paintable>);
                            payload_label.set_text(&error);
                            status.set_text(&error);
                        }
                    }
                }
                Err(error) => {
                    preview.payload.clear();
                    preview.texture = None;
                    picture.set_paintable(None::<&gtk::gdk::Paintable>);
                    payload_label.set_text(&error);
                    status.set_text(&error);
                }
            }
        })
    };

    // Wire live inputs.
    for widget in [
        url_entry.clone().upcast::<gtk::Editable>(),
        text_entry.clone().upcast::<gtk::Editable>(),
        ssid_entry.clone().upcast::<gtk::Editable>(),
        password_entry.clone().upcast::<gtk::Editable>(),
        first_entry.clone().upcast::<gtk::Editable>(),
        last_entry.clone().upcast::<gtk::Editable>(),
        org_entry.clone().upcast::<gtk::Editable>(),
        phone_entry.clone().upcast::<gtk::Editable>(),
        contact_email_entry.clone().upcast::<gtk::Editable>(),
        website_entry.clone().upcast::<gtk::Editable>(),
        email_to_entry.clone().upcast::<gtk::Editable>(),
        email_subject_entry.clone().upcast::<gtk::Editable>(),
        email_body_entry.clone().upcast::<gtk::Editable>(),
    ] {
        let refresh = refresh.clone();
        widget.connect_changed(move |_| refresh());
    }
    for drop in [&kind_drop, &security_drop, &ec_drop] {
        let refresh = refresh.clone();
        drop.connect_selected_notify(move |_| refresh());
    }
    {
        let refresh = refresh.clone();
        hidden_check.connect_toggled(move |_| refresh());
    }
    {
        let refresh = refresh.clone();
        size_spin.connect_value_changed(move |_| refresh());
    }

    // Copy image.
    {
        let state = state.clone();
        let status = status.clone();
        let record_history = record_history.clone();
        copy_image_button.connect_clicked(move |_| {
            let texture = state.borrow().texture.clone();
            let Some(texture) = texture else {
                status.set_text(&tr("No image to copy yet"));
                return;
            };
            if let Some(display) = gtk::gdk::Display::default() {
                display.clipboard().set_texture(&texture);
                status.set_text(&tr("Image copied to the clipboard"));
                record_history();
            }
        });
    }
    // Export PNG.
    {
        let state = state.clone();
        let status = status.clone();
        let window_for = window.clone();
        let selected_ec = selected_ec.clone();
        let size_spin = size_spin.clone();
        let record_history = record_history.clone();
        export_png_button.connect_clicked(move |_| {
            let payload = state.borrow().payload.clone();
            if payload.is_empty() {
                status.set_text(&tr("No valid QR content yet"));
                return;
            }
            let size = size_spin.value().round().clamp(64.0, 2048.0) as u32;
            match render_png(&payload, selected_ec(), size) {
                Ok(bytes) => {
                    let status_saved = status.clone();
                    let saved = tr("Saved PNG");
                    let record = record_history.clone();
                    common::save_bytes_dialog(
                        &window_for,
                        &tr("Export QR code as PNG"),
                        "qr-code.png",
                        bytes,
                        move |path| {
                            status_saved.set_text(&format!("{saved}: {path}"));
                            record();
                        },
                        {
                            let status = status.clone();
                            move |error| status.set_text(&error)
                        },
                    );
                }
                Err(error) => status.set_text(&error),
            }
        });
    }
    // Export SVG.
    {
        let state = state.clone();
        let status = status.clone();
        let window_for = window.clone();
        let selected_ec = selected_ec.clone();
        let size_spin = size_spin.clone();
        let record_history = record_history.clone();
        export_svg_button.connect_clicked(move |_| {
            let payload = state.borrow().payload.clone();
            if payload.is_empty() {
                status.set_text(&tr("No valid QR content yet"));
                return;
            }
            let size = size_spin.value().round().clamp(64.0, 2048.0) as u32;
            match render_svg(&payload, selected_ec(), size) {
                Ok(svg) => {
                    let status_saved = status.clone();
                    let saved = tr("Saved SVG");
                    let record = record_history.clone();
                    common::save_bytes_dialog(
                        &window_for,
                        &tr("Export QR code as SVG"),
                        "qr-code.svg",
                        svg.into_bytes(),
                        move |path| {
                            status_saved.set_text(&format!("{saved}: {path}"));
                            record();
                        },
                        {
                            let status = status.clone();
                            move |error| status.set_text(&error)
                        },
                    );
                }
                Err(error) => status.set_text(&error),
            }
        });
    }
    {
        let record_history = record_history.clone();
        save_history_button.connect_clicked(move |_| record_history());
    }
    {
        let save_password_check = save_password_check.clone();
        let status = status.clone();
        save_password_check.connect_toggled(move |check| {
            if check.is_active() {
                status.set_text(&tr(
                    "Wi-Fi passwords will be kept in saved history entries until you turn this off",
                ));
            } else {
                status.set_text(&tr(
                    "Wi-Fi passwords are removed from saved history entries",
                ));
            }
        });
    }

    // Scan from a file.
    {
        let window_for = window.clone();
        let status = status.clone();
        let scan_result = scan_result.clone();
        let scanned_text = scanned_text.clone();
        scan_file_button.connect_clicked(move |_| {
            let status = status.clone();
            let scan_result = scan_result.clone();
            let scanned_text = scanned_text.clone();
            common::open_file_dialog(
                &window_for,
                &tr("Choose an image with a QR code"),
                move |path| {
                    let bytes = match std::fs::read(&path) {
                        Ok(bytes) if bytes.len() <= 20 * 1024 * 1024 => bytes,
                        Ok(_) => {
                            status.set_text(&tr("Image file is too large to scan"));
                            return;
                        }
                        Err(error) => {
                            status.set_text(&format!("{}: {error}", tr("Cannot read image")));
                            return;
                        }
                    };
                    let stream =
                        gtk::gio::MemoryInputStream::from_bytes(&gtk::glib::Bytes::from(&bytes));
                    match gdk_pixbuf::Pixbuf::from_stream(&stream, None::<&gtk::gio::Cancellable>) {
                        Ok(pixbuf) => {
                            let width = pixbuf.width() as usize;
                            let height = pixbuf.height() as usize;
                            if width > 4096 || height > 4096 || width * height > 16_000_000 {
                                status.set_text(&tr("Image is too large to scan"));
                                return;
                            }
                            let rgba = pixbuf_to_rgba(&pixbuf);
                            let status = status.clone();
                            let scan_result = scan_result.clone();
                            let scanned_text = scanned_text.clone();
                            common::run_in_background(
                                move || decode_rgba(width, height, &rgba),
                                move |result| match result {
                                    Ok(codes) => {
                                        show_scan(&codes, &scan_result, &scanned_text, &status)
                                    }
                                    Err(error) => {
                                        *scanned_text.borrow_mut() = None;
                                        scan_result.set_text(&error);
                                        status.set_text(&error);
                                    }
                                },
                            );
                        }
                        Err(error) => {
                            let text = format!("{}: {error}", tr("Cannot decode image"));
                            scan_result.set_text(&text);
                            status.set_text(&text);
                        }
                    }
                },
            );
        });
    }
    // Scan from the clipboard image.
    {
        let status = status.clone();
        let scan_result = scan_result.clone();
        let scanned_text = scanned_text.clone();
        scan_clipboard_button.connect_clicked(move |_| {
            let clipboard = gtk::gdk::Display::default().map(|display| display.clipboard());
            let Some(clipboard) = clipboard else {
                status.set_text(&tr("No clipboard available"));
                return;
            };
            let status = status.clone();
            let scan_result = scan_result.clone();
            let scanned_text = scanned_text.clone();
            clipboard.read_texture_async(
                None::<&gtk::gio::Cancellable>,
                move |result| match result {
                    Ok(Some(texture)) => {
                        let bytes = texture.save_to_png_bytes();
                        let status = status.clone();
                        let scan_result = scan_result.clone();
                        let scanned_text = scanned_text.clone();
                        common::run_in_background(
                            move || decode_png(&bytes),
                            move |result| match result {
                                Ok(codes) => {
                                    show_scan(&codes, &scan_result, &scanned_text, &status)
                                }
                                Err(error) => {
                                    *scanned_text.borrow_mut() = None;
                                    scan_result.set_text(&error);
                                    status.set_text(&error);
                                }
                            },
                        );
                    }
                    Ok(None) => {
                        let text = tr("The clipboard does not contain an image");
                        scan_result.set_text(&text);
                        status.set_text(&text);
                    }
                    Err(error) => {
                        let text = format!("{}: {error}", tr("Cannot read the clipboard image"));
                        scan_result.set_text(&text);
                        status.set_text(&text);
                    }
                },
            );
        });
    }
    {
        let scanned_text = scanned_text.clone();
        let status = status.clone();
        copy_scanned_button.connect_clicked(move |_| match scanned_text.borrow().clone() {
            Some(text) => {
                common::copy_text(&text);
                status.set_text(&tr("Scanned text copied"));
            }
            None => status.set_text(&tr("Nothing scanned yet")),
        });
    }

    reload_history();
    kind_drop.set_selected(1);
    text_entry.set_text("");
    refresh();
    window
}

fn show_scan(
    codes: &[String],
    scan_result: &gtk::Label,
    scanned_text: &Rc<RefCell<Option<String>>>,
    status: &gtk::Label,
) {
    let joined = codes.join("\n");
    scan_result.set_text(&joined);
    *scanned_text.borrow_mut() = codes.first().cloned();
    let message = format!("{}: {}", tr("Scanned"), codes.len());
    status.set_text(&message);
}

fn pixbuf_to_rgba(pixbuf: &gdk_pixbuf::Pixbuf) -> Vec<u8> {
    let width = pixbuf.width() as usize;
    let height = pixbuf.height() as usize;
    let channels = pixbuf.n_channels() as usize;
    let rowstride = pixbuf.rowstride() as usize;
    let Some(bytes) = pixbuf.pixel_bytes() else {
        return Vec::new();
    };
    let mut out = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let source = y * rowstride + x * channels;
            let target = (y * width + x) * 4;
            if source + channels > bytes.len() || target + 4 > out.len() {
                continue;
            }
            out[target] = bytes[source];
            out[target + 1] = bytes[source + 1];
            out[target + 2] = bytes[source + 2];
            out[target + 3] = if channels >= 4 {
                bytes[source + 3]
            } else {
                255
            };
        }
    }
    out
}
