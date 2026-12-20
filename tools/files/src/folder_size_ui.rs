//! Folder Size Analyzer window: parallel scan with progress and cancel,
//! largest folders and files lists, drawn snapshot treemap with hover details
//! and click drill-down, open in file manager and Trash through fileops.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gtk::glib;
use gtk::graphene;
use gtk::subclass::prelude::*;
use gtk4 as gtk;
use ittai_fileops::{Operation, Plan};
use ittai_files_logic::folder_size::{
    FolderSizeOptions, FolderSizeSummary, ScanProgress, TreemapChild, layout_treemap, scan,
    treemap_children,
};
use ittai_files_logic::{flag_value, format_size};
use ittai_plugin_sdk::{PlanPreview, ToolWindow, tr};
use libadwaita as adw;

use adw::prelude::*;

use crate::common::{self, ApplyUi};

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Treemap {
        pub children: RefCell<Vec<TreemapChild>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Treemap {
        const NAME: &'static str = "IttaiTreemap";
        type Type = super::Treemap;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Treemap {}

    impl WidgetImpl for Treemap {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Horizontal => (280, 640, -1, -1),
                _ => (200, 340, -1, -1),
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let width = f64::from(self.obj().width());
            let height = f64::from(self.obj().height());
            let children = self.children.borrow();
            let rects = layout_treemap(&children, width, height);
            for rect in rects {
                let Some(child) = children.get(rect.index) else {
                    continue;
                };
                let bounds = graphene::Rect::new(
                    rect.x as f32,
                    rect.y as f32,
                    rect.width as f32,
                    rect.height as f32,
                );
                let color = if child.is_dir {
                    gtk::gdk::RGBA::new(0.25, 0.47, 0.86, 0.85)
                } else {
                    gtk::gdk::RGBA::new(0.30, 0.68, 0.52, 0.80)
                };
                snapshot.append_color(&color, &bounds);
                let border = graphene::Rect::new(
                    rect.x as f32,
                    rect.y as f32,
                    rect.width as f32,
                    (1.0f32).min(rect.height as f32),
                );
                snapshot.append_color(&gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 0.55), &border);
            }
        }
    }
}

glib::wrapper! {
    pub struct Treemap(ObjectSubclass<imp::Treemap>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Treemap {
    fn new() -> Self {
        let widget: Self = glib::Object::new();
        widget.set_hexpand(true);
        widget.set_vexpand(true);
        widget.set_size_request(280, 220);
        widget
    }

    fn set_children(&self, children: Vec<TreemapChild>) {
        *self.imp().children.borrow_mut() = children;
        self.queue_draw();
    }

    fn children(&self) -> Vec<TreemapChild> {
        self.imp().children.borrow().clone()
    }
}

enum ScanMessage {
    Progress(ScanProgress),
    Done(Result<FolderSizeSummary, String>),
}

/// Open the window. `--folder=<path>` prefills the folder.
pub fn run(flags: &[String], dump_widgets: bool) -> ExitCode {
    let prefill = flag_value(flags, "folder").map(PathBuf::from);
    common::run_application(
        "io.github.abhijeet-rai.Ittai.Tools.Files.FolderSize",
        dump_widgets,
        move |app| build_window(app, prefill),
    )
}

fn list_view(store: &gtk::gio::ListStore) -> gtk::ListView {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        label.set_margin_top(3);
        label.set_margin_bottom(3);
        item.set_child(Some(&label));
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let Some(source) = item.item().and_downcast::<gtk::StringObject>() else {
            return;
        };
        let Some(label) = item.child().and_downcast::<gtk::Label>() else {
            return;
        };
        label.set_text(&source.string());
    });
    let list = gtk::ListView::new(
        Some(gtk::SingleSelection::new(Some(store.clone()))),
        Some(factory),
    );
    list.add_css_class("ittai-plan-list");
    list
}

fn build_window(app: &adw::Application, prefill: Option<PathBuf>) -> adw::ApplicationWindow {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);

    let folder = gtk::Entry::new();
    folder.set_placeholder_text(Some(&tr("Folder to analyze")));
    folder.set_hexpand(true);
    let browse = gtk::Button::with_label(&tr("Choose folder"));
    let folder_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    folder_row.append(&folder);
    folder_row.append(&browse);
    root.append(&folder_row);

    let same_fs = gtk::CheckButton::with_label(&tr("Stay on one filesystem"));
    let hidden = gtk::CheckButton::with_label(&tr("Include hidden files"));
    hidden.set_active(true);
    let threads = gtk::SpinButton::with_range(1.0, 16.0, 1.0);
    threads.set_value(4.0);
    let scan_button = gtk::Button::with_label(&tr("Scan"));
    scan_button.add_css_class("suggested-action");
    let stop_button = gtk::Button::with_label(&tr("Cancel scan"));
    stop_button.set_sensitive(false);
    let options = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    options.append(&same_fs);
    options.append(&hidden);
    options.append(&common::labelled_row(&tr("Worker threads"), &threads));
    root.append(&options);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.append(&scan_button);
    buttons.append(&stop_button);
    root.append(&buttons);

    let summary_label = gtk::Label::new(Some(&tr("Choose a folder and scan")));
    summary_label.set_xalign(0.0);
    summary_label.set_wrap(true);
    root.append(&summary_label);

    // Views: largest folders, largest files, treemap.
    let notebook = gtk::Notebook::new();
    notebook.set_vexpand(true);
    let dirs_store = gtk::gio::ListStore::new::<gtk::StringObject>();
    let files_store = gtk::gio::ListStore::new::<gtk::StringObject>();
    let dirs_list = list_view(&dirs_store);
    let files_list = list_view(&files_store);
    let dirs_scroll = gtk::ScrolledWindow::new();
    dirs_scroll.set_child(Some(&dirs_list));
    dirs_scroll.set_vexpand(true);
    let files_scroll = gtk::ScrolledWindow::new();
    files_scroll.set_child(Some(&files_list));
    files_scroll.set_vexpand(true);

    let treemap_page = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let crumbs_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let up_button = gtk::Button::with_label(&tr("Up"));
    let crumbs = gtk::Label::new(Some(""));
    crumbs.set_xalign(0.0);
    crumbs.set_hexpand(true);
    crumbs.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    crumbs_row.append(&up_button);
    crumbs_row.append(&crumbs);
    treemap_page.append(&crumbs_row);
    let treemap = Treemap::new();
    let treemap_frame = gtk::Frame::new(None);
    treemap_frame.set_child(Some(&treemap));
    treemap_frame.set_vexpand(true);
    treemap_frame.set_hexpand(true);
    treemap_page.append(&treemap_frame);
    let hover_label = gtk::Label::new(Some(&tr(
        "Hover a cell for details; click a folder to drill down",
    )));
    hover_label.set_xalign(0.0);
    hover_label.set_wrap(true);
    treemap_page.append(&hover_label);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let open_button = gtk::Button::with_label(&tr("Open in file manager"));
    let trash_button = gtk::Button::with_label(&tr("Move to Trash"));
    open_button.set_sensitive(false);
    trash_button.set_sensitive(false);
    actions.append(&open_button);
    actions.append(&trash_button);
    treemap_page.append(&actions);

    let dirs_tab = tr("Largest folders");
    let files_tab = tr("Largest files");
    let treemap_tab = tr("Treemap");
    notebook.append_page(&dirs_scroll, Some(&gtk::Label::new(Some(&dirs_tab))));
    notebook.append_page(&files_scroll, Some(&gtk::Label::new(Some(&files_tab))));
    notebook.append_page(&treemap_page, Some(&gtk::Label::new(Some(&treemap_tab))));
    root.append(&notebook);

    let preview = Rc::new(PlanPreview::new(|| {}, || {}));
    let ui = ApplyUi::attach(&preview);
    root.append(preview.widget());
    root.append(&ui.progress);
    root.append(&ui.status);

    let result_slot: Rc<RefCell<Option<FolderSizeSummary>>> = Rc::new(RefCell::new(None));
    let current_dir: Rc<RefCell<PathBuf>> = Rc::new(RefCell::new(PathBuf::new()));
    let selected: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let dir_paths: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let file_paths: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));
    let last_plan: Rc<RefCell<Plan>> = Rc::new(RefCell::new(Plan::default()));
    let scan_cancel: Rc<RefCell<Arc<AtomicBool>>> =
        Rc::new(RefCell::new(Arc::new(AtomicBool::new(false))));

    let select_actions = {
        let selected = selected.clone();
        let open_button = open_button.clone();
        let trash_button = trash_button.clone();
        Rc::new(move |path: Option<PathBuf>| {
            let has = path.is_some();
            *selected.borrow_mut() = path;
            open_button.set_sensitive(has);
            trash_button.set_sensitive(has);
        })
    };

    let draw_treemap: Rc<dyn Fn(PathBuf)> = {
        let result_slot = result_slot.clone();
        let current_dir = current_dir.clone();
        let treemap = treemap.clone();
        let crumbs = crumbs.clone();
        let hover_label = hover_label.clone();
        let select_actions = select_actions.clone();
        Rc::new(move |dir: PathBuf| {
            *current_dir.borrow_mut() = dir.clone();
            let summary = result_slot.borrow().clone();
            let children = summary
                .as_ref()
                .map(|summary| treemap_children(summary, &dir))
                .unwrap_or_default();
            crumbs.set_text(&dir.display().to_string());
            hover_label.set_text(&tr(
                "Hover a cell for details; click a folder to drill down",
            ));
            treemap.set_children(children);
            select_actions(None);
        })
    };

    let update_selected_for_list = {
        let select_actions = select_actions.clone();
        Rc::new(move |paths: Rc<RefCell<Vec<PathBuf>>>, index: u32| {
            let path = paths.borrow().get(index as usize).cloned();
            if path.is_some() {
                select_actions(path);
            }
        })
    };

    {
        let draw_treemap = draw_treemap.clone();
        let current_dir = current_dir.clone();
        up_button.connect_clicked(move |_| {
            let parent = current_dir_parent(&current_dir);
            if let Some(parent) = parent {
                draw_treemap(parent);
            }
        });
    }
    {
        let result_slot = result_slot.clone();
        let hover_label = hover_label.clone();
        let treemap_hover = treemap.clone();
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(move |_, x, y| {
            let children = treemap_hover.children();
            if result_slot.borrow().is_none() {
                return;
            }
            let width = f64::from(treemap_hover.width());
            let height = f64::from(treemap_hover.height());
            let rects = layout_treemap(&children, width, height);
            let hit = rects.iter().find(|rect| {
                x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
            });
            match hit.and_then(|rect| children.get(rect.index)) {
                Some(child) => {
                    let kind = if child.is_dir {
                        tr("Folder")
                    } else {
                        tr("File")
                    };
                    let text = format!(
                        "{}: {}   {}   {}",
                        kind,
                        child.name,
                        format_size(child.size),
                        child.path.display()
                    );
                    hover_label.set_text(&text);
                }
                None => hover_label.set_text(""),
            }
        });
        treemap.add_controller(motion);
    }
    {
        let treemap_click = treemap.clone();
        let draw_treemap = draw_treemap.clone();
        let select_actions = select_actions.clone();
        let hover_label = hover_label.clone();
        let click = gtk::GestureClick::new();
        click.connect_pressed(move |_, _, x, y| {
            let children = treemap_click.children();
            let width = f64::from(treemap_click.width());
            let height = f64::from(treemap_click.height());
            let rects = layout_treemap(&children, width, height);
            let hit = rects.iter().find(|rect| {
                x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
            });
            if let Some(child) = hit.and_then(|rect| children.get(rect.index)).cloned() {
                if child.is_dir {
                    draw_treemap(child.path);
                } else {
                    let text = format!(
                        "{}: {}   {}   {}",
                        tr("File"),
                        child.name,
                        format_size(child.size),
                        child.path.display()
                    );
                    hover_label.set_text(&text);
                    select_actions(Some(child.path));
                }
            }
        });
        treemap.add_controller(click);
    }
    {
        if let Some(model) = dirs_list.model().and_downcast::<gtk::SingleSelection>() {
            let select_actions = select_actions.clone();
            let dir_paths = dir_paths.clone();
            model.connect_selected_notify(move |model| {
                let index = model.selected();
                if index == gtk::INVALID_LIST_POSITION {
                    return;
                }
                if let Some(path) = dir_paths.borrow().get(index as usize) {
                    select_actions(Some(path.clone()));
                }
            });
        }
        if let Some(model) = files_list.model().and_downcast::<gtk::SingleSelection>() {
            let select_actions = select_actions.clone();
            let file_paths = file_paths.clone();
            model.connect_selected_notify(move |model| {
                let index = model.selected();
                if index == gtk::INVALID_LIST_POSITION {
                    return;
                }
                if let Some(path) = file_paths.borrow().get(index as usize) {
                    select_actions(Some(path.clone()));
                }
            });
        }
        let _ = update_selected_for_list;
    }
    {
        let selected = selected.clone();
        let refresh_cb = draw_treemap.clone();
        let result_slot = result_slot.clone();
        let current_dir = current_dir.clone();
        let ui = ui.clone();
        open_button.connect_clicked(move |_| {
            let Some(path) = selected.borrow().clone() else {
                return;
            };
            let target = if path.is_dir() {
                path
            } else {
                path.parent().map(PathBuf::from).unwrap_or(path)
            };
            let ui_error = ui.clone();
            common::open_in_file_manager(&target, move |error| ui_error.say(&error));
            let _ = (&refresh_cb, &result_slot, &current_dir);
        });
    }
    {
        let selected = selected.clone();
        let preview = preview.clone();
        let last_plan = last_plan.clone();
        let ui = ui.clone();
        trash_button.connect_clicked(move |_| {
            let Some(path) = selected.borrow().clone() else {
                return;
            };
            let plan = Plan {
                operations: vec![Operation::Trash { path }],
            };
            let issues = plan.validate();
            preview.set_plan(&plan, &issues);
            *last_plan.borrow_mut() = plan;
            let message = tr("Review the Trash operation and confirm with Apply");
            ui.say(&message);
        });
    }

    let window_slot: Rc<RefCell<Option<adw::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    {
        let window_slot = window_slot.clone();
        let entry = folder.clone();
        browse.connect_clicked(move |_| {
            let Some(window) = window_slot.borrow().clone() else {
                return;
            };
            let entry = entry.clone();
            common::choose_folder(&window, move |path| {
                entry.set_text(&path.display().to_string());
            });
        });
    }

    {
        let folder = folder.clone();
        let same_fs = same_fs.clone();
        let hidden = hidden.clone();
        let threads = threads.clone();
        let result_slot = result_slot.clone();
        let draw_treemap = draw_treemap.clone();
        let ui = ui.clone();
        let scan_button_handle = scan_button.clone();
        let stop_button_handle = stop_button.clone();
        let summary_label = summary_label.clone();
        let dirs_store = dirs_store.clone();
        let files_store = files_store.clone();
        let dir_paths = dir_paths.clone();
        let file_paths = file_paths.clone();
        let scan_cancel = scan_cancel.clone();
        let window_slot = window_slot.clone();
        let preview = preview.clone();
        scan_button.connect_clicked(move |_| {
            let folder_text = folder.text().to_string();
            let folder_path = PathBuf::from(folder_text.trim());
            if !folder_path.is_dir() {
                if common::is_sandboxed()
                    && let Some(window) = window_slot.borrow().clone()
                {
                    let entry = folder.clone();
                    let window_for_choose = window_slot.clone();
                    let notice = common::sandbox_notice(move || {
                        let window_slot = window_for_choose.clone();
                        let entry = entry.clone();
                        if let Some(window) = window_slot.borrow().clone() {
                            let entry = entry.clone();
                            common::choose_folder(&window, move |path| {
                                entry.set_text(&path.display().to_string());
                            });
                        }
                    });
                    let title = tr("Folder access in a sandbox");
                    let dialog = adw::AlertDialog::new(Some(&title), None);
                    dialog.set_extra_child(Some(&notice));
                    let close = tr("Close");
                    dialog.add_response("close", &close);
                    dialog.present(Some(&window));
                } else {
                    ui.say(&tr("Choose a folder first"));
                }
                return;
            }
            let options = FolderSizeOptions {
                threads: threads.value() as usize,
                same_filesystem: same_same_fs(&same_fs),
                include_hidden: hidden.is_active(),
            };
            let cancel = Arc::new(AtomicBool::new(false));
            *scan_cancel.borrow_mut() = cancel.clone();
            scan_button_handle.set_sensitive(false);
            stop_button_handle.set_sensitive(true);
            ui.cancel.store(false, Ordering::Relaxed);
            ui.progress.set_visible(true);
            ui.progress.set_fraction(0.0);
            let scanning = tr("Scanning...");
            ui.say(&scanning);
            preview.clear();
            // Paint index totals immediately when the index is fresh and hidden
            // files are not requested, so the user sees numbers before the live
            // scan finishes.
            if !options.include_hidden
                && let Some(indexed) =
                    ittai_files_logic::folder_size::index_summary(&folder_path, &options)
            {
                let text = format!(
                    "{}: {}   {}: {}   {}: {}",
                    tr("Total size"),
                    format_size(indexed.total_size),
                    tr("Files"),
                    indexed.file_count,
                    tr("Folders"),
                    indexed.dir_count
                );
                summary_label.set_text(&text);
                ui.say(&format!("{} ({})", text, tr("indexed")));
                dirs_store.remove_all();
                files_store.remove_all();
                dirs_paths_clear(&dir_paths);
                file_paths_clear(&file_paths);
                for dir in &indexed.largest_dirs {
                    let line = format!("{} — {}", format_size(dir.size), dir.path.display());
                    dirs_store.append(&gtk::StringObject::new(&line));
                    dir_paths.borrow_mut().push(dir.path.clone());
                }
                for file in &indexed.largest_files {
                    let line = format!("{} — {}", format_size(file.size), file.path.display());
                    files_store.append(&gtk::StringObject::new(&line));
                    file_paths.borrow_mut().push(file.path.clone());
                }
                let root = indexed.root.clone();
                *result_slot.borrow_mut() = Some(indexed);
                draw_treemap(root);
            }
            summary_label.set_text(&scanning);
            dirs_store.remove_all();
            files_store.remove_all();
            dirs_paths_clear(&dir_paths);
            file_paths_clear(&file_paths);
            let (sender, receiver) = std::sync::mpsc::channel::<ScanMessage>();
            let sender_work = sender.clone();
            let folder_for_work = folder_path.clone();
            std::thread::spawn(move || {
                let cancel_ref = cancel.clone();
                let mut progress = |update: ScanProgress| {
                    let _ = sender_work.send(ScanMessage::Progress(update));
                };
                let result = scan(
                    &folder_for_work,
                    &options,
                    Some(cancel_ref.as_ref()),
                    &mut progress,
                );
                let _ = sender_work.send(ScanMessage::Done(result));
            });
            let draw_treemap = draw_treemap.clone();
            let result_loop = result_slot.clone();
            let ui_loop = ui.clone();
            let dirs_store_loop = dirs_store.clone();
            let files_store_loop = files_store.clone();
            let dir_paths_loop = dir_paths.clone();
            let file_paths_loop = file_paths.clone();
            let summary_label_loop = summary_label.clone();
            let scan_button_loop = scan_button_handle.clone();
            let stop_button_loop = stop_button_handle.clone();
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
                match receiver.try_recv() {
                    Ok(ScanMessage::Progress(update)) => {
                        let text = format!(
                            "{}: {}   {}: {}   {}: {}",
                            tr("Folders"),
                            update.dirs,
                            tr("Files"),
                            update.files,
                            tr("Size"),
                            format_size(update.bytes)
                        );
                        summary_label_loop.set_text(&text);
                        ui_loop.say(&text);
                        if update.files > 0 || update.dirs > 0 {
                            ui_loop.progress.pulse();
                        }
                        gtk::glib::ControlFlow::Continue
                    }
                    Ok(ScanMessage::Done(result)) => {
                        scan_button_loop.set_sensitive(true);
                        stop_button_loop.set_sensitive(false);
                        ui_loop.progress.set_visible(false);
                        match result {
                            Ok(summary) => {
                                let text = format!(
                                    "{}: {}   {}: {}   {}: {}",
                                    tr("Total size"),
                                    format_size(summary.total_size),
                                    tr("Files"),
                                    summary.file_count,
                                    tr("Folders"),
                                    summary.dir_count
                                );
                                summary_label_loop.set_text(&text);
                                ui_loop.say(&text);
                                for dir in &summary.largest_dirs {
                                    let line = format!(
                                        "{} — {}",
                                        format_size(dir.size),
                                        dir.path.display()
                                    );
                                    dirs_store_loop.append(&gtk::StringObject::new(&line));
                                    dir_paths_loop.borrow_mut().push(dir.path.clone());
                                }
                                for file in &summary.largest_files {
                                    let line = format!(
                                        "{} — {}",
                                        format_size(file.size),
                                        file.path.display()
                                    );
                                    files_store_loop.append(&gtk::StringObject::new(&line));
                                    file_paths_loop.borrow_mut().push(file.path.clone());
                                }
                                let root = summary.root.clone();
                                let warnings = summary.warnings.len();
                                let cancelled = summary.cancelled;
                                *result_loop.borrow_mut() = Some(summary);
                                draw_treemap(root);
                                if warnings > 0 {
                                    let warning = format!(
                                        "{}: {}",
                                        tr("Some folders or files could not be read"),
                                        warnings
                                    );
                                    ui_loop.say(&warning);
                                }
                                if cancelled {
                                    let message = format!(
                                        "{}   {}",
                                        tr("Scan cancelled"),
                                        tr("Totals are partial")
                                    );
                                    ui_loop.say(&message);
                                }
                            }
                            Err(error) => {
                                let text = format!("{}: {error}", tr("Scan failed"));
                                summary_label_loop.set_text(&text);
                                ui_loop.say(&text);
                            }
                        }
                        gtk::glib::ControlFlow::Break
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        gtk::glib::ControlFlow::Break
                    }
                }
            });
        });
    }
    {
        let scan_cancel = scan_cancel.clone();
        stop_button.connect_clicked(move |_| {
            scan_cancel.borrow().store(true, Ordering::Relaxed);
        });
    }

    let title = tr("Folder Size Analyzer");
    let tool_window = ToolWindow::new(app, &title, &root);
    let window = tool_window.window().clone();
    *window_slot.borrow_mut() = Some(window.clone());
    tool_window.set_compact(940, 880);
    tool_window.add_header_button("edit-undo-symbolic", &tr("Undo last"), {
        let window = window.clone();
        let ui = ui.clone();
        let selected = selected.clone();
        let preview = preview.clone();
        move || {
            let selected = selected.clone();
            let preview = preview.clone();
            common::undo_latest_with_confirm(&window, &ui, move |ui, result| match result {
                Ok(report) => {
                    let text = format!("{}: {}", tr("Undo finished"), report.undone_steps);
                    ui.say(&text);
                    *selected.borrow_mut() = None;
                    preview.clear();
                }
                Err(error) => ui.say(&error),
            });
        }
    });

    let plan_getter = {
        let last_plan = last_plan.clone();
        move || Ok(last_plan.borrow().clone())
    };
    let confirm_cancel = ui.cancel.clone();
    let preview_for_apply = preview.clone();
    common::attach_apply(
        &preview,
        &ui,
        &window,
        plan_getter,
        move |ui, result| match result {
            Ok(report) => {
                let text = format!(
                    "{}: {} / {}   {}",
                    tr("Applied steps"),
                    report.applied.len(),
                    report.total_steps,
                    report.partial_state
                );
                ui.say(&text);
                confirm_cancel.store(false, Ordering::Relaxed);
                preview_for_apply.clear();
            }
            Err(error) => ui.say(&error),
        },
    );

    // Prefill; scanning starts only when the user clicks Scan.
    if let Some(path) = prefill {
        folder.set_text(&path.display().to_string());
    }
    window
}

fn same_same_fs(check: &gtk::CheckButton) -> bool {
    check.is_active()
}

fn dirs_paths_clear(paths: &Rc<RefCell<Vec<PathBuf>>>) {
    paths.borrow_mut().clear();
}

fn file_paths_clear(paths: &Rc<RefCell<Vec<PathBuf>>>) {
    paths.borrow_mut().clear();
}

fn current_dir_parent(current_dir: &Rc<RefCell<PathBuf>>) -> Option<PathBuf> {
    let dir = current_dir.borrow().clone();
    dir.parent().map(PathBuf::from)
}
