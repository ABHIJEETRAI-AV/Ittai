//! Emoji and Symbol Picker window: search over name and keywords, categories,
//! skin tone preference, recents and favorites, copy on selection and honest
//! auto-paste detection (X11 with xdotool only).

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;

use gtk4 as gtk;
use ittai_plugin_sdk::{ToolWindow, tr};
use libadwaita as adw;

use adw::prelude::*;

use ittai_quick_logic::emoji::{
    DATASET_BYTES, EmojiStore, apply_skin_tone, categories, dataset, detect_autopaste, search_with,
    store_path,
};

use crate::common;

/// Open the window.
pub fn run(_flags: &[String], dump_widgets: bool) -> ExitCode {
    common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Quick.EmojiPicker",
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

fn timestamp() -> String {
    gtk::glib::DateTime::now_local()
        .ok()
        .and_then(|time| time.format("%H:%M:%S").ok())
        .map(|text| text.to_string())
        .unwrap_or_default()
}

fn build_window(app: &adw::Application) -> adw::ApplicationWindow {
    let store = match EmojiStore::open(&store_path()) {
        Ok(store) => Some(Rc::new(store)),
        Err(error) => {
            eprintln!("emoji store: {error}");
            None
        }
    };
    let session_type = std::env::var("XDG_SESSION_TYPE").ok().or_else(|| {
        if std::env::var("WAYLAND_DISPLAY").is_ok() {
            Some("wayland".to_string())
        } else {
            None
        }
    });
    let display_set = std::env::var("DISPLAY").is_ok_and(|value| !value.is_empty());
    let support = detect_autopaste(
        session_type.as_deref(),
        display_set,
        common::find_in_path("xdotool"),
    );

    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);

    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(&tr("Search emoji by name or keyword")));
    search.set_hexpand(true);
    root.append(&search);

    let all_categories = categories();
    let mut category_labels = vec![tr("All categories")];
    category_labels.extend(all_categories.iter().map(|name| (*name).to_string()));
    let category_refs: Vec<&str> = category_labels.iter().map(String::as_str).collect();
    let category_drop = gtk::DropDown::from_strings(&category_refs);
    let tone_labels = [
        tr("Default skin tone"),
        tr("Light"),
        tr("Medium-Light"),
        tr("Medium"),
        tr("Medium-Dark"),
        tr("Dark"),
    ];
    let tone_refs: Vec<&str> = tone_labels.iter().map(String::as_str).collect();
    let tone_drop = gtk::DropDown::from_strings(&tone_refs);
    let scope_drop = gtk::DropDown::from_strings(&[&tr("All"), &tr("Favorites"), &tr("Recents")]);

    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    controls.append(&category_drop);
    controls.append(&tone_drop);
    controls.append(&scope_drop);
    root.append(&controls);

    let autopaste_check = gtk::CheckButton::with_label(&tr("Auto-paste after copy"));
    autopaste_check.set_sensitive(support.available);
    let support_label = gtk::Label::new(Some(&tr(&support.detail)));
    support_label.set_xalign(0.0);
    support_label.set_wrap(true);
    support_label.add_css_class("ittai-status");
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.append(&autopaste_check);
    actions.append(&support_label);
    root.append(&actions);

    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(list_item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_selectable(false);
        label.set_margin_top(6);
        label.set_margin_bottom(6);
        label.set_margin_start(8);
        label.set_margin_end(8);
        list_item.set_child(Some(&label));
    });
    factory.connect_bind(|_, item| {
        let Some(list_item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let Some(string) = list_item
            .item()
            .and_then(|object| object.downcast::<gtk::StringObject>().ok())
        else {
            return;
        };
        let Some(label) = list_item
            .child()
            .and_then(|child| child.downcast::<gtk::Label>().ok())
        else {
            return;
        };
        label.set_text(&string.string());
    });
    let list = gtk::ListView::new(
        Some(gtk::SingleSelection::new(Some(gtk::StringList::new(&[])))),
        Some(factory),
    );
    list.add_css_class("boxed-list");
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_vexpand(true);
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.set_child(Some(&list));
    root.append(&scroll);

    let status = gtk::Label::new(None);
    status.set_xalign(0.0);
    status.set_wrap(true);
    status.add_css_class("ittai-status");
    root.append(&status);

    let favorite_button = gtk::Button::with_label(&tr("Toggle favorite"));
    root.append(&favorite_button);

    let results: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let suppress = Rc::new(Cell::new(false));

    // Refresh results from the current controls. Search and the first dataset
    // parse run on a worker thread so the GTK main loop never stalls. The first
    // layout shows 30 rows (emoji glyph loading is costly in cairo); typing
    // searches up to 80.
    let generation = Rc::new(Cell::new(0u64));
    let refresh: Rc<dyn Fn()> = {
        let search = search.clone();
        let category_drop = category_drop.clone();
        let tone_drop = tone_drop.clone();
        let scope_drop = scope_drop.clone();
        let list = list.clone();
        let results = results.clone();
        let suppress = suppress.clone();
        let status = status.clone();
        let categories_for = all_categories.clone();
        let generation = generation.clone();
        Rc::new(move || {
            let query = search.text().to_string();
            let tone = tone_drop.selected() as usize;
            let category = match category_drop.selected() as usize {
                0 => None,
                index => categories_for.get(index - 1).copied(),
            };
            let scope = scope_drop.selected();
            let next_generation = generation.get() + 1;
            generation.set(next_generation);
            let done_list = list.clone();
            let done_results = results.clone();
            let done_suppress = suppress.clone();
            let done_status = status.clone();
            let done_generation = generation.clone();
            common::run_in_background(
                move || -> Vec<(String, String)> {
                    let mut found: Vec<(String, String)> = Vec::new();
                    let limit = if query.trim().is_empty() { 30 } else { 80 };
                    if scope == 0 {
                        for emoji in search_with(&query, category, limit) {
                            found.push((
                                apply_skin_tone(emoji.character, tone),
                                emoji.name.to_string(),
                            ));
                        }
                    } else {
                        let stored = EmojiStore::open(&store_path())
                            .ok()
                            .map(|store| {
                                if scope == 1 {
                                    store.favorites().unwrap_or_default()
                                } else {
                                    store.recents().unwrap_or_default()
                                }
                            })
                            .unwrap_or_default();
                        let needle = query.trim().to_lowercase();
                        for character in stored {
                            let Some(entry) =
                                dataset().iter().find(|entry| entry.character == character)
                            else {
                                continue;
                            };
                            if let Some(category) = category
                                && entry.category != category
                            {
                                continue;
                            }
                            if !needle.is_empty()
                                && !entry.name.to_lowercase().contains(&needle)
                                && !entry.keywords.to_lowercase().contains(&needle)
                                && entry.character != needle
                            {
                                continue;
                            }
                            found.push((
                                apply_skin_tone(entry.character, tone),
                                entry.name.to_string(),
                            ));
                        }
                    }
                    found.truncate(limit);
                    found
                },
                move |found| {
                    if done_generation.get() != next_generation {
                        return;
                    }
                    let labels: Vec<String> = found
                        .iter()
                        .map(|(character, name)| format!("{character}   {name}"))
                        .collect();
                    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                    done_suppress.set(true);
                    let selection = gtk::SingleSelection::new(Some(gtk::StringList::new(&refs)));
                    selection.set_autoselect(false);
                    selection.set_can_unselect(true);
                    done_list.set_model(Some(&selection));
                    done_suppress.set(false);
                    *done_results.borrow_mut() = found;
                    let text = format!(
                        "{} {} {} {} {} {}",
                        done_results.borrow().len(),
                        tr("results from"),
                        dataset().len(),
                        tr("characters; bundled dataset"),
                        DATASET_BYTES / 1024,
                        tr("KiB loaded on first use")
                    );
                    done_status.set_text(&text);
                },
            );
        })
    };

    // Selection copies the character.
    {
        let list = list.clone();
        let results = results.clone();
        let suppress = suppress.clone();
        let store = store.clone();
        let status = status.clone();
        let autopaste_check = autopaste_check.clone();
        let support = support.clone();
        list.connect_activate(move |list, position| {
            let selection = list
                .model()
                .and_then(|model| model.downcast::<gtk::SingleSelection>().ok());
            if let Some(selection) = selection {
                selection.set_selected(position);
            }
        });
        list.connect_notify_local(Some("model"), move |list, _| {
            let Some(selection) = list
                .model()
                .and_then(|model| model.downcast::<gtk::SingleSelection>().ok())
            else {
                return;
            };
            let list = list.clone();
            let results = results.clone();
            let suppress = suppress.clone();
            let store = store.clone();
            let status = status.clone();
            let autopaste_check = autopaste_check.clone();
            let support = support.clone();
            selection.connect_selected_notify(move |selection| {
                if suppress.get() {
                    return;
                }
                let index = selection.selected() as usize;
                let Some((character, name)) = results.borrow().get(index).cloned() else {
                    return;
                };
                let _ = &list;
                common::copy_text(&character);
                if let Some(store) = &store {
                    let _ = store.add_recent(&character, now_unix());
                }
                if autopaste_check.is_active() && support.available {
                    let _ = std::process::Command::new("xdotool")
                        .args(["key", "ctrl+v"])
                        .spawn();
                    status.set_text(&format!(
                        "{character} {name} — {} ({})",
                        tr("copied and pasted"),
                        timestamp()
                    ));
                } else {
                    status.set_text(&format!(
                        "{character} {name} — {} ({})",
                        tr("copied to the clipboard"),
                        timestamp()
                    ));
                }
            });
        });
    }

    // Toggle favorite on the selected character.
    {
        let list = list.clone();
        let results = results.clone();
        let store = store.clone();
        let status = status.clone();
        let refresh = refresh.clone();
        favorite_button.connect_clicked(move |_| {
            let Some(store) = &store else {
                return;
            };
            let Some(selection) = list
                .model()
                .and_then(|model| model.downcast::<gtk::SingleSelection>().ok())
            else {
                return;
            };
            let index = selection.selected() as usize;
            let Some((character, _)) = results.borrow().get(index).cloned() else {
                status.set_text(&tr("Select a character first"));
                return;
            };
            match store.toggle_favorite(&character, now_unix()) {
                Ok(is_favorite) => {
                    let message = if is_favorite {
                        tr("Added to favorites")
                    } else {
                        tr("Removed from favorites")
                    };
                    status.set_text(&message);
                    refresh();
                }
                Err(error) => status.set_text(&error),
            }
        });
    }

    {
        let refresh = refresh.clone();
        search.connect_search_changed(move |_| refresh());
    }
    {
        let refresh = refresh.clone();
        category_drop.connect_selected_notify(move |_| refresh());
    }
    {
        let refresh = refresh.clone();
        tone_drop.connect_selected_notify(move |_| refresh());
    }
    {
        let refresh = refresh.clone();
        scope_drop.connect_selected_notify(move |_| refresh());
    }

    let title = tr("Emoji Picker");
    let tool_window = ToolWindow::new(app, &title, &root);
    let window = tool_window.window().clone();
    tool_window.set_compact(720, 700);
    refresh();
    window
}
