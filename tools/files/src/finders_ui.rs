//! Minimal GTK window for Large File Finder and Old File Finder.

use std::path::PathBuf;
use std::process::ExitCode;

use gtk::prelude::*;
use gtk4 as gtk;
use ittai_files_logic::finders::{FinderKind, run_finder};
use ittai_files_logic::{flag_value, format_size};
use ittai_plugin_sdk::tr;
use libadwaita as adw;

use crate::common;

/// Open the finder window. `--folder=<path>` prefills the folder.
pub fn run(tool: &str, flags: &[String], dump_widgets: bool) -> ExitCode {
    let prefill = flag_value(flags, "folder").map(PathBuf::from);
    let tool = tool.to_string();
    let app_id = if tool == "old-file-finder" {
        "io.github.abhijeet-rai.Ittai.Tools.Files.OldFileFinder"
    } else {
        "io.github.abhijeet-rai.Ittai.Tools.Files.LargeFileFinder"
    };
    common::run_application(app_id, dump_widgets, move |app| {
        build_window(app, tool, prefill)
    })
}

fn build_window(
    app: &adw::Application,
    tool: String,
    prefill: Option<PathBuf>,
) -> adw::ApplicationWindow {
    let window_title = if tool == "old-file-finder" {
        tr("Old File Finder")
    } else {
        tr("Large File Finder")
    };
    let tool_window = ittai_plugin_sdk::ToolWindow::new(
        app,
        &window_title,
        &gtk::Box::new(gtk::Orientation::Vertical, 0),
    );
    // We rebuild content below; ToolWindow stores the toolbar view, so replace content.
    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(12);
    root.set_margin_end(12);
    let folder = gtk::Entry::new();
    folder.set_placeholder_text(Some(&tr("Folder to search")));
    folder.set_hexpand(true);
    if let Some(path) = &prefill {
        folder.set_text(&path.display().to_string());
    }
    let scan = gtk::Button::with_label(&tr("Find"));
    scan.add_css_class("suggested-action");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.append(&folder);
    row.append(&scan);
    root.append(&row);
    let summary = gtk::Label::new(Some(&tr("Choose a folder and press Find")));
    summary.set_xalign(0.0);
    summary.set_wrap(true);
    root.append(&summary);
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_vexpand(true);
    scroller.set_child(Some(&list));
    root.append(&scroller);

    let (tx, rx) = std::sync::mpsc::channel::<
        Result<
            (
                Vec<ittai_files_logic::finders::FoundFile>,
                bool,
                Vec<String>,
            ),
            String,
        >,
    >();
    let summary_label = summary.clone();
    let list_handle = list.clone();
    let tool_loop = tool.clone();
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
        match rx.try_recv() {
            Ok(Ok((found, indexed, warnings))) => {
                while let Some(child) = list_handle.first_child() {
                    list_handle.remove(&child);
                }
                let source = if indexed {
                    tr("Indexed results, fresh stat checked")
                } else {
                    tr("Folder walk results (index missing or stale)")
                };
                summary_label.set_text(&format!("{} · {} {}", source, found.len(), tr("files")));
                for file in found {
                    let text = if tool_loop == "old-file-finder" {
                        format!(
                            "{}  {}",
                            ittai_files_logic::finders::format_modified(file.modified),
                            file.path.display()
                        )
                    } else {
                        format!("{}  {}", format_size(file.size), file.path.display())
                    };
                    let label = gtk::Label::new(Some(&text));
                    label.set_xalign(0.0);
                    label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                    list_handle.append(&label);
                }
                let _ = warnings;
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                summary_label.set_text(&error);
                gtk::glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
        }
    });

    let tool_click = tool.clone();
    scan.connect_clicked(move |_| {
        let folder_text = folder.text().to_string();
        let folder_path = std::path::PathBuf::from(folder_text.trim());
        let tx = tx.clone();
        let tool_name = tool_click.clone();
        summary.set_text(&tr("Searching…"));
        std::thread::spawn(move || {
            let kind = if tool_name == "old-file-finder" {
                FinderKind::Old
            } else {
                FinderKind::Large
            };
            let threshold = if kind == FinderKind::Old {
                (ittai_files_logic::now_unix() - 365 * 86_400) as u64
            } else {
                10 * 1024 * 1024
            };
            let _ = tx.send(run_finder(&tool_name, &folder_path, kind, threshold, 200));
        });
    });

    tool_window.set_content(&root);
    tool_window.window().clone()
}
