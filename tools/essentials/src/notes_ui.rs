//! Quick Notes window: SQLite + FTS5 notes with live Markdown styling, debounced
//! autosave, in-app trash, export/import and drag and drop.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use gtk4 as gtk;
use ittai_essentials_logic::notes::{
    self as logic, AUTOSAVE_INTERVAL_MS, MAX_IMPORT_BYTES, NotesStore, unix_now,
};
use ittai_plugin_sdk::{
    RunRequest, Toast, ToolSettings, ToolWindow, accept_file_drop, accept_text_drop,
    install_standard_shortcuts, open_preferences_window, remember_window_size, tr,
};
use libadwaita as adw;

use libadwaita::prelude::*;

const TOOL_ID: &str = "quick-notes";

const HELP_TITLE: &str = "Quick Notes help";
const HELP_BODY: &str = "Notes are stored on this device in SQLite with full-text search. Markdown is styled live in the editor.\n\nAutosave runs at most every 700 ms while you type and saves when the window closes. Deleted notes go to the in-app trash and stay there for 30 days.\n\nToolbar: New note, Trash, Export to folder, Import from folder, Preferences. Drop text or .md files onto the window to make a note.\n\nShortcuts: Ctrl+N new note, Ctrl+F focus search, Ctrl+W close, F1 help, Ctrl+, preferences.";

struct Ui {
    window: adw::ApplicationWindow,
    overlay: gtk::Overlay,
    store: Rc<NotesStore>,
    list_model: gtk::StringList,
    selection: gtk::SingleSelection,
    list_scroller: gtk::ScrolledWindow,
    ids: RefCell<Vec<i64>>,
    current_id: Cell<Option<i64>>,
    title_entry: gtk::Entry,
    body_view: gtk::TextView,
    search: gtk::SearchEntry,
    status: gtk::Label,
    pin_button: gtk::Button,
    trash_button: gtk::Button,
    restore_button: gtk::Button,
    delete_button: gtk::Button,
    view_trash_button: gtk::ToggleButton,
    trash_mode: Cell<bool>,
    dirty: Cell<bool>,
    save_scheduled: Cell<bool>,
    suppress_selection: Cell<bool>,
    applying: Cell<bool>,
    settings: RefCell<ToolSettings>,
    empty_label: gtk::Label,
}

impl Ui {
    fn body_text(&self) -> String {
        let buffer = self.body_view.buffer();
        buffer
            .text(&buffer.start_iter(), &buffer.end_iter(), false)
            .to_string()
    }

    fn apply_markdown(&self) {
        let buffer = self.body_view.buffer();
        self.applying.set(true);
        if self.settings.borrow().get_bool("markdown_styling", true) {
            let text = self.body_text();
            crate::common::apply_markdown_tags(&buffer, &text);
        }
        self.applying.set(false);
    }

    fn set_status(&self, text: &str) {
        self.status.set_text(text);
    }

    fn mark_dirty(&self) {
        if self.applying.get() {
            return;
        }
        if self.trash_mode.get() || self.current_id.get().is_none() {
            return;
        }
        self.dirty.set(true);
        self.set_status(&tr("Unsaved changes"));
        if !self.save_scheduled.get() {
            self.save_scheduled.set(true);
            let ui = UI_HANDLE.with(|handle| handle.borrow().clone());
            if let Some(ui) = ui {
                gtk::glib::timeout_add_local_once(
                    Duration::from_millis(AUTOSAVE_INTERVAL_MS),
                    move || {
                        ui.save_now();
                    },
                );
            }
        }
    }

    fn save_now(&self) {
        self.save_scheduled.set(false);
        if self.trash_mode.get() {
            return;
        }
        let Some(id) = self.current_id.get() else {
            return;
        };
        if !self.dirty.get() {
            return;
        }
        let title = self.title_entry.text().to_string();
        let body = self.body_text();
        match self.store.save_note(id, &title, &body, unix_now()) {
            Ok(()) => {
                self.dirty.set(false);
                self.set_status(&tr("Saved"));
                self.update_current_row();
            }
            Err(error) => {
                self.set_status(&tr("Save failed"));
                Toast::show(&self.overlay, &error);
            }
        }
    }

    fn list_line(&self, note: &logic::Note) -> String {
        let prefix = if note.pinned {
            format!("[{}] ", tr("Pinned"))
        } else {
            String::new()
        };
        let title = note.display_title();
        let preview = note.preview();
        if preview.is_empty() {
            format!("{prefix}{title}")
        } else {
            format!("{prefix}{title} - {preview}")
        }
    }

    fn refresh_list(&self, select_id: Option<i64>) {
        let query = self.search.text().to_string();
        let now = unix_now();
        let notes = if self.trash_mode.get() {
            self.store.list_trash(now).unwrap_or_default()
        } else {
            self.store.list_notes(&query).unwrap_or_default()
        };
        let ids: Vec<i64> = notes.iter().map(|note| note.id).collect();
        let lines: Vec<String> = notes.iter().map(|note| self.list_line(note)).collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        self.suppress_selection.set(true);
        self.ids.replace(ids.clone());
        self.list_model.splice(0, self.list_model.n_items(), &refs);
        let target = select_id.and_then(|id| ids.iter().position(|item| *item == id));
        match target {
            Some(index) => self.selection.set_selected(index as u32),
            None => self.selection.set_selected(gtk::INVALID_LIST_POSITION),
        }
        self.suppress_selection.set(false);
        if let Some(index) = target {
            self.load_id(ids[index]);
        } else {
            self.clear_editor();
        }
    }

    fn update_current_row(&self) {
        let Some(id) = self.current_id.get() else {
            return;
        };
        let ids = self.ids.borrow().clone();
        let Some(index) = ids.iter().position(|item| *item == id) else {
            return;
        };
        let Ok(Some(note)) = self.store.get_note(id) else {
            return;
        };
        let line = self.list_line(&note);
        self.suppress_selection.set(true);
        self.list_model.splice(index as u32, 1, &[line.as_str()]);
        self.selection.set_selected(index as u32);
        self.suppress_selection.set(false);
    }

    fn clear_editor(&self) {
        self.current_id.set(None);
        self.dirty.set(false);
        self.applying.set(true);
        self.title_entry.set_text("");
        self.body_view.buffer().set_text("");
        self.applying.set(false);
        self.title_entry.set_editable(false);
        self.body_view.set_editable(false);
        self.pin_button.set_sensitive(false);
        self.trash_button.set_sensitive(false);
        self.restore_button.set_sensitive(false);
        self.delete_button.set_sensitive(false);
        self.restore_button.set_visible(self.trash_mode.get());
        self.delete_button.set_visible(self.trash_mode.get());
        self.pin_button.set_visible(!self.trash_mode.get());
        self.trash_button.set_visible(!self.trash_mode.get());
        self.empty_label.set_visible(true);
        self.set_status(&tr("No note selected"));
    }

    fn load_id(&self, id: i64) {
        let Ok(Some(note)) = self.store.get_note(id) else {
            self.clear_editor();
            return;
        };
        self.current_id.set(Some(id));
        self.dirty.set(false);
        self.applying.set(true);
        self.title_entry.set_text(&note.title);
        self.body_view.buffer().set_text(&note.body);
        self.applying.set(false);
        let trash = self.trash_mode.get();
        self.title_entry.set_editable(!trash);
        self.body_view.set_editable(!trash);
        self.empty_label.set_visible(false);
        self.pin_button.set_sensitive(!trash);
        self.trash_button.set_sensitive(!trash);
        self.restore_button.set_sensitive(trash);
        self.delete_button.set_sensitive(trash);
        self.pin_button.set_visible(!trash);
        self.trash_button.set_visible(!trash);
        self.restore_button.set_visible(trash);
        self.delete_button.set_visible(trash);
        self.pin_button
            .set_label(&if note.pinned { tr("Unpin") } else { tr("Pin") });
        self.apply_markdown();
        if trash {
            self.set_status(&tr("In trash. Notes stay here for 30 days."));
        } else {
            self.set_status(&tr("Saved"));
        }
    }

    fn new_note(&self) {
        if self.trash_mode.get() {
            self.view_trash_button.set_active(false);
            self.trash_mode.set(false);
            self.search.set_text("");
        } else {
            self.save_now();
        }
        let id = match self.store.create_note(unix_now()) {
            Ok(id) => id,
            Err(error) => {
                Toast::show(&self.overlay, &error);
                return;
            }
        };
        self.suppress_selection.set(true);
        self.refresh_list(Some(id));
        self.suppress_selection.set(false);
        self.title_entry.grab_focus();
    }

    fn create_note_with_content(&self, title: &str, body: &str) {
        self.save_now();
        if self.trash_mode.get() {
            self.view_trash_button.set_active(false);
            self.trash_mode.set(false);
            self.search.set_text("");
        }
        match self.store.create_with_content(title, body, unix_now()) {
            Ok(id) => {
                self.suppress_selection.set(true);
                self.refresh_list(Some(id));
                self.suppress_selection.set(false);
                self.set_status(&tr("Saved"));
            }
            Err(error) => Toast::show(&self.overlay, &error),
        }
    }

    fn open_preferences(&self, parent: &gtk::Window) {
        let content = gtk::Box::new(gtk::Orientation::Vertical, 16);
        content.set_margin_top(16);
        content.set_margin_bottom(16);
        content.set_margin_start(16);
        content.set_margin_end(16);

        let styling = self.settings.borrow().get_bool("markdown_styling", true);
        let settings_handle = self.settings.clone();
        let apply_ui = UI_HANDLE.with(|handle| handle.borrow().clone());
        let styling_row = ittai_plugin_sdk::ToggleRow::new(
            &tr("Live Markdown styling"),
            &tr("Style headings, emphasis, code and links in the editor."),
            styling,
            move |active| {
                settings_handle.borrow_mut().set("markdown_styling", active);
                let _ = settings_handle.borrow().save();
                if let Some(ui) = &apply_ui {
                    ui.apply_markdown();
                }
            },
        );
        content.append(styling_row.widget());

        let info = gtk::Label::new(Some(&tr(
            "Autosave runs at most every 700 ms and when the window closes. Deleted notes stay in the in-app trash for 30 days.",
        )));
        info.set_wrap(true);
        info.set_xalign(0.0);
        info.add_css_class("ittai-setting-description");
        content.append(&info);

        open_preferences_window(parent, &tr("Quick Notes preferences"), &content);
    }

    fn choose_folder(&self, title: &str, export: bool) {
        let dialog = gtk::FileDialog::builder()
            .title(tr(title))
            .modal(true)
            .build();
        let ui = UI_HANDLE.with(|handle| handle.borrow().clone());
        let Some(ui) = ui else {
            return;
        };
        let parent = ui.window.clone();
        dialog.select_folder(
            Some(&parent),
            None::<&gtk::gio::Cancellable>,
            move |result| {
                let Ok(folder) = result else {
                    return;
                };
                let Some(path) = folder.path() else {
                    return;
                };
                let display_path = path.display().to_string();
                let db_path = ui.store.path().to_path_buf();
                let ui_done = ui.clone();
                if export {
                    crate::common::run_in_background(
                        move || {
                            let store = NotesStore::open(&db_path)?;
                            store.export_all(&path)
                        },
                        move |result| match result {
                            Ok(count) => {
                                let message = format!(
                                    "{} {count} {} {} {}",
                                    ui_done.tr_exported(),
                                    ui_done.tr_notes(),
                                    ui_done.tr_to(),
                                    display_path
                                );
                                Toast::show(&ui_done.overlay, &message);
                            }
                            Err(error) => Toast::show(&ui_done.overlay, &error),
                        },
                    );
                } else {
                    crate::common::run_in_background(
                        move || {
                            let store = NotesStore::open(&db_path)?;
                            store.import_dir(&path, unix_now())
                        },
                        move |result| match result {
                            Ok(count) => {
                                let message = format!(
                                    "{} {count} {}",
                                    ui_done.tr_imported(),
                                    ui_done.tr_notes()
                                );
                                Toast::show(&ui_done.overlay, &message);
                                let selected = ui_done.current_id.get();
                                ui_done.refresh_list(selected);
                            }
                            Err(error) => Toast::show(&ui_done.overlay, &error),
                        },
                    );
                }
            },
        );
    }

    fn tr_exported(&self) -> String {
        tr("Exported")
    }

    fn tr_imported(&self) -> String {
        tr("Imported")
    }

    fn tr_notes(&self) -> String {
        tr("note(s)")
    }

    fn tr_to(&self) -> String {
        tr("to")
    }
}

thread_local! {
    static UI_HANDLE: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

fn build_window(
    app: &adw::Application,
    new_note: bool,
    initial_file: Option<PathBuf>,
) -> adw::ApplicationWindow {
    let placeholder = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let tool_window = ToolWindow::new(app, &tr("Quick Notes"), &placeholder);
    let window = tool_window.window().clone();
    remember_window_size(window.upcast_ref::<gtk::Window>(), TOOL_ID, 760, 560);

    let settings = ToolSettings::load(TOOL_ID);
    let store = match NotesStore::open(logic::default_db_path()) {
        Ok(store) => Rc::new(store),
        Err(error) => {
            eprintln!("quick-notes: {error}");
            let message = gtk::Label::new(Some(&error));
            let toolbar = window
                .child()
                .and_then(|child| child.downcast::<adw::ToolbarView>().ok());
            if let Some(toolbar) = toolbar {
                toolbar.set_content(Some(&message));
            }
            return window;
        }
    };
    let _ = store.purge_trash(unix_now());

    let overlay = gtk::Overlay::new();
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);

    // Left column: search, list and trash toggle.
    let left = gtk::Box::new(gtk::Orientation::Vertical, 8);
    left.set_size_request(250, -1);
    left.set_margin_top(12);
    left.set_margin_bottom(12);
    left.set_margin_start(12);
    left.set_margin_end(8);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some(&tr("Search notes")));
    search.update_property(&[gtk::accessible::Property::Label(&tr("Search notes"))]);
    left.append(&search);
    let left_actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let new_button = gtk::Button::from_icon_name("document-new-symbolic");
    new_button.add_css_class("ittai-button");
    new_button.set_tooltip_text(Some(&tr("New note")));
    new_button.update_property(&[gtk::accessible::Property::Label(&tr("New note"))]);
    left_actions.append(&new_button);
    let view_trash_button = gtk::ToggleButton::new();
    view_trash_button.set_icon_name("user-trash-symbolic");
    view_trash_button.add_css_class("ittai-button");
    view_trash_button.set_tooltip_text(Some(&tr("Trash")));
    view_trash_button.update_property(&[gtk::accessible::Property::Label(&tr("Trash"))]);
    left_actions.append(&view_trash_button);
    let export_button = gtk::Button::from_icon_name("document-save-symbolic");
    export_button.add_css_class("ittai-button");
    export_button.set_tooltip_text(Some(&tr("Export notes to folder")));
    export_button.update_property(&[gtk::accessible::Property::Label(&tr(
        "Export notes to folder",
    ))]);
    left_actions.append(&export_button);
    let import_button = gtk::Button::from_icon_name("document-open-symbolic");
    import_button.add_css_class("ittai-button");
    import_button.set_tooltip_text(Some(&tr("Import notes from folder")));
    import_button.update_property(&[gtk::accessible::Property::Label(&tr(
        "Import notes from folder",
    ))]);
    left_actions.append(&import_button);
    left.append(&left_actions);

    let list_model = gtk::StringList::new(&[]);
    let selection = gtk::SingleSelection::new(Some(list_model.clone()));
    selection.set_autoselect(false);
    let list_view = gtk::ListView::new(
        Some(selection.clone()),
        Some({
            let factory = gtk::SignalListItemFactory::new();
            factory.connect_setup(|_, object| {
                let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
                    return;
                };
                let label = gtk::Label::new(Some(""));
                label.set_xalign(0.0);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_margin_top(8);
                label.set_margin_bottom(8);
                label.set_margin_start(10);
                label.set_margin_end(10);
                item.set_child(Some(&label));
            });
            factory.connect_bind(|_, object| {
                let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
                    return;
                };
                let Some(label) = item
                    .child()
                    .and_then(|child| child.downcast::<gtk::Label>().ok())
                else {
                    return;
                };
                if let Some(text) = item
                    .item()
                    .and_then(|item| item.downcast::<gtk::StringObject>().ok())
                {
                    label.set_text(&text.string());
                }
            });
            factory
        }),
    );
    let list_scroller = gtk::ScrolledWindow::new();
    list_scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    list_scroller.set_vexpand(true);
    list_scroller.set_child(Some(&list_view));
    left.append(&list_scroller);
    root.append(&left);

    // Right column: editor.
    let right = gtk::Box::new(gtk::Orientation::Vertical, 8);
    right.set_hexpand(true);
    right.set_margin_top(12);
    right.set_margin_bottom(12);
    right.set_margin_start(8);
    right.set_margin_end(12);

    let title_entry = gtk::Entry::new();
    title_entry.add_css_class("ittai-calc-entry");
    title_entry.set_placeholder_text(Some(&tr("Title")));
    title_entry.update_property(&[gtk::accessible::Property::Label(&tr("Note title"))]);
    right.append(&title_entry);

    let body_view = gtk::TextView::new();
    body_view.set_wrap_mode(gtk::WrapMode::WordChar);
    body_view.set_left_margin(10);
    body_view.set_right_margin(10);
    body_view.set_top_margin(10);
    body_view.set_bottom_margin(10);
    body_view.update_property(&[gtk::accessible::Property::Label(&tr("Note body"))]);
    let body_scroller = gtk::ScrolledWindow::new();
    body_scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    body_scroller.set_vexpand(true);
    body_scroller.set_child(Some(&body_view));
    right.append(&body_scroller);

    let empty_label = gtk::Label::new(Some(&tr(
        "No note selected. Press Ctrl+N or use New note to write one.",
    )));
    empty_label.add_css_class("ittai-empty-description");
    empty_label.set_vexpand(true);
    empty_label.set_wrap(true);
    right.append(&empty_label);

    let action_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let pin_button = gtk::Button::with_label(&tr("Pin"));
    pin_button.add_css_class("ittai-button");
    action_row.append(&pin_button);
    let trash_button = gtk::Button::with_label(&tr("Delete"));
    trash_button.add_css_class("ittai-button");
    action_row.append(&trash_button);
    let restore_button = gtk::Button::with_label(&tr("Restore"));
    restore_button.add_css_class("ittai-button");
    action_row.append(&restore_button);
    let delete_button = gtk::Button::with_label(&tr("Delete forever"));
    delete_button.add_css_class("ittai-button");
    action_row.append(&delete_button);
    let status = gtk::Label::new(Some(""));
    status.add_css_class("ittai-status");
    status.set_hexpand(true);
    status.set_xalign(1.0);
    action_row.append(&status);
    right.append(&action_row);
    root.append(&right);

    overlay.set_child(Some(&root));
    if let Some(toolbar) = window
        .child()
        .and_then(|child| child.downcast::<adw::ToolbarView>().ok())
    {
        toolbar.set_content(Some(&overlay));
    }

    let ui = Rc::new(Ui {
        window: window.clone(),
        overlay: overlay.clone(),
        store,
        list_model: list_model.clone(),
        selection: selection.clone(),
        list_scroller: list_scroller.clone(),
        ids: RefCell::new(Vec::new()),
        current_id: Cell::new(None),
        title_entry: title_entry.clone(),
        body_view: body_view.clone(),
        search: search.clone(),
        status: status.clone(),
        pin_button: pin_button.clone(),
        trash_button: trash_button.clone(),
        restore_button: restore_button.clone(),
        delete_button: delete_button.clone(),
        view_trash_button: view_trash_button.clone(),
        trash_mode: Cell::new(false),
        dirty: Cell::new(false),
        save_scheduled: Cell::new(false),
        suppress_selection: Cell::new(false),
        applying: Cell::new(false),
        settings: RefCell::new(settings),
        empty_label: empty_label.clone(),
    });
    UI_HANDLE.with(|handle| *handle.borrow_mut() = Some(ui.clone()));

    let _ = &ui.list_scroller;

    // Selection changes load the chosen note.
    selection.connect_selected_notify({
        let ui = ui.clone();
        move |selection| {
            if ui.suppress_selection.get() {
                return;
            }
            let position = selection.selected();
            let id = if position == gtk::INVALID_LIST_POSITION {
                None
            } else {
                ui.ids.borrow().get(position as usize).copied()
            };
            match id {
                Some(id) => {
                    if ui.current_id.get() != Some(id) {
                        ui.save_now();
                        ui.load_id(id);
                    }
                }
                None => ui.clear_editor(),
            }
        }
    });

    // Editing marks dirty and schedules autosave.
    {
        let ui = ui.clone();
        title_entry.connect_changed(move |_| ui.mark_dirty());
    }
    {
        let ui = ui.clone();
        body_view.buffer().connect_changed(move |_| {
            if ui.applying.get() {
                return;
            }
            ui.mark_dirty();
            ui.applying.set(true);
            if ui.settings.borrow().get_bool("markdown_styling", true) {
                let text = ui.body_text();
                crate::common::apply_markdown_tags(&ui.body_view.buffer(), &text);
            }
            ui.applying.set(false);
        });
    }

    search.connect_search_changed({
        let ui = ui.clone();
        move |_| {
            ui.save_now();
            let selected = ui.current_id.get();
            ui.suppress_selection.set(true);
            ui.refresh_list(selected);
            ui.suppress_selection.set(false);
        }
    });

    new_button.connect_clicked({
        let ui = ui.clone();
        move |_| {
            ui.new_note();
        }
    });

    view_trash_button.connect_toggled({
        let ui = ui.clone();
        move |button| {
            ui.save_now();
            ui.trash_mode.set(button.is_active());
            ui.suppress_selection.set(true);
            ui.refresh_list(None);
            ui.suppress_selection.set(false);
            if button.is_active() {
                ui.search.set_text("");
                ui.set_status(&tr("Trash keeps deleted notes for 30 days."));
            }
        }
    });

    export_button.connect_clicked({
        let ui = ui.clone();
        move |_| ui.choose_folder("Export notes to folder", true)
    });
    import_button.connect_clicked({
        let ui = ui.clone();
        move |_| ui.choose_folder("Import notes from folder", false)
    });

    pin_button.connect_clicked({
        let ui = ui.clone();
        move |_| {
            ui.save_now();
            let Some(id) = ui.current_id.get() else {
                return;
            };
            let Ok(Some(note)) = ui.store.get_note(id) else {
                return;
            };
            if let Err(error) = ui.store.set_pinned(id, !note.pinned, unix_now()) {
                Toast::show(&ui.overlay, &error);
                return;
            }
            ui.refresh_list(Some(id));
        }
    });

    trash_button.connect_clicked({
        let ui = ui.clone();
        move |_| {
            ui.save_now();
            let Some(id) = ui.current_id.get() else {
                return;
            };
            if let Err(error) = ui.store.trash_note(id, unix_now()) {
                Toast::show(&ui.overlay, &error);
                return;
            }
            ui.refresh_list(None);
            Toast::show(&ui.overlay, &tr("Moved to trash"));
        }
    });

    restore_button.connect_clicked({
        let ui = ui.clone();
        move |_| {
            let Some(id) = ui.current_id.get() else {
                return;
            };
            if let Err(error) = ui.store.restore_note(id, unix_now()) {
                Toast::show(&ui.overlay, &error);
                return;
            }
            ui.view_trash_button.set_active(false);
            ui.trash_mode.set(false);
            ui.suppress_selection.set(true);
            ui.refresh_list(Some(id));
            ui.suppress_selection.set(false);
            Toast::show(&ui.overlay, &tr("Note restored"));
        }
    });

    delete_button.connect_clicked({
        let ui = ui.clone();
        move |_| {
            if ui.current_id.get().is_none() {
                return;
            }
            let dialog = adw::AlertDialog::new(
                Some(&tr("Delete permanently?")),
                Some(&tr(
                    "This note will be removed from the trash and cannot be recovered.",
                )),
            );
            dialog.add_response("cancel", &tr("Cancel"));
            dialog.add_response("delete", &tr("Delete forever"));
            dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
            dialog.set_default_response(Some("cancel"));
            dialog.set_close_response("cancel");
            let ui_response = ui.clone();
            dialog.connect_response(None, move |_, response| {
                if response != "delete" {
                    return;
                }
                let Some(id) = ui_response.current_id.get() else {
                    return;
                };
                if let Err(error) = ui_response.store.delete_forever(id) {
                    Toast::show(&ui_response.overlay, &error);
                    return;
                }
                ui_response.refresh_list(None);
                Toast::show(&ui_response.overlay, &tr("Deleted forever"));
            });
            dialog.present(Some(&ui.window));
        }
    });

    // Save before the window closes.
    window.connect_close_request({
        let ui = ui.clone();
        move |_| {
            ui.save_now();
            gtk::glib::Propagation::Proceed
        }
    });

    // Keyboard shortcuts: shared ones plus Ctrl+N / Ctrl+F.
    let prefs_ui = ui.clone();
    tool_window.add_header_button("emblem-system-symbolic", &tr("Preferences"), move || {
        prefs_ui.open_preferences(prefs_ui.window.upcast_ref::<gtk::Window>());
    });
    let key_controller = gtk::EventControllerKey::new();
    key_controller.set_propagation_phase(gtk::PropagationPhase::Capture);
    let key_ui = ui.clone();
    key_controller.connect_key_pressed(move |_, keyval, _, state| {
        let control = state.contains(gtk::gdk::ModifierType::CONTROL_MASK);
        if control && keyval.to_unicode().is_some_and(|c| c == 'n' || c == 'N') {
            key_ui.new_note();
            return gtk::glib::Propagation::Stop;
        }
        if control && keyval.to_unicode().is_some_and(|c| c == 'f' || c == 'F') {
            key_ui.search.grab_focus();
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    window.add_controller(key_controller);
    install_standard_shortcuts(
        window.upcast_ref::<gtk::Window>(),
        HELP_TITLE,
        HELP_BODY,
        Some(Rc::new(move || {
            let ui = UI_HANDLE.with(|handle| handle.borrow().clone());
            if let Some(ui) = ui {
                ui.open_preferences(ui.window.upcast_ref::<gtk::Window>());
            }
        })),
    );

    // Drag and drop: text creates a new note, Markdown or text files become notes.
    let drop_ui = ui.clone();
    accept_text_drop(&overlay, move |text| {
        let title: String = text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(|line| {
                line.trim_start_matches('#')
                    .trim()
                    .chars()
                    .take(60)
                    .collect()
            })
            .unwrap_or_default();
        drop_ui.create_note_with_content(&title, &text);
    });
    let file_ui = ui.clone();
    accept_file_drop(&overlay, move |files| {
        let Some(path) = files.into_iter().next() else {
            return;
        };
        let Ok(metadata) = std::fs::metadata(&path) else {
            Toast::show(&file_ui.overlay, &tr("Cannot read dropped file"));
            return;
        };
        if metadata.len() > MAX_IMPORT_BYTES {
            Toast::show(&file_ui.overlay, &tr("Dropped file is larger than 2 MiB"));
            return;
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let title = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or("Imported note")
                    .to_string();
                let body = text
                    .strip_prefix(&format!("# {title}\n\n"))
                    .unwrap_or(&text)
                    .to_string();
                file_ui.create_note_with_content(&title, &body);
            }
            Err(_) => Toast::show(&file_ui.overlay, &tr("Cannot read dropped file")),
        }
    });

    // Initial state.
    if let Some(path) = initial_file {
        if let Ok(text) = std::fs::read_to_string(&path) {
            let title = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("Imported note")
                .to_string();
            ui.create_note_with_content(&title, &text);
        } else {
            Toast::show(&ui.overlay, &tr("Cannot read file"));
        }
    } else if new_note {
        ui.new_note();
    } else {
        // Purge old trash and load the most recent note.
        let notes = ui.store.list_notes("").unwrap_or_default();
        let first_id = notes.first().map(|note| note.id);
        if let Some(id) = first_id {
            ui.suppress_selection.set(true);
            ui.refresh_list(Some(id));
            ui.suppress_selection.set(false);
        } else {
            ui.clear_editor();
        }
    }
    window
}

/// Handle `run quick-notes` requests.
pub fn run_request(request: &RunRequest) -> ExitCode {
    if request.json {
        let mut query = String::new();
        for flag in &request.extra {
            if let Some(value) = flag.strip_prefix("--query=") {
                query = value.to_string();
            }
        }
        return match logic::run_headless(None, &query) {
            Ok(value) => match serde_json::to_string(&value) {
                Ok(text) => {
                    println!("{text}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("quick-notes: {error}");
                    ExitCode::FAILURE
                }
            },
            Err(error) => {
                eprintln!("quick-notes: {error}");
                ExitCode::from(2)
            }
        };
    }
    let new_note = request.extra.iter().any(|flag| flag == "--new");
    let initial_file = request.files.first().filter(|path| path.is_file()).cloned();
    crate::common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Essentials.QuickNotes",
        move |app| build_window(app, new_note, initial_file),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autosave_interval_constant_is_used_by_help_text() {
        assert!(HELP_BODY.contains("700 ms"));
        assert_eq!(AUTOSAVE_INTERVAL_MS, 700);
        assert_eq!(logic::TRASH_RETENTION_DAYS, 30);
    }
}
