//! Small Quick Look preview window for the launcher file action
//! (`ittai quick-look <path>`).

use std::path::PathBuf;
use std::process::ExitCode;

use gtk::prelude::*;
use gtk4 as gtk;
use ittai_core::i18n::tr;

const MAX_TEXT_BYTES: u64 = 128 * 1024;

/// Open a preview window. Images use `GtkPicture`; text files show the first
/// 128 KiB; other files show their metadata and default-app hint.
pub fn run(args: &[String]) -> ExitCode {
    let Some(path) = args.first().map(PathBuf::from) else {
        eprintln!("ittai quick-look: missing file path");
        return ExitCode::from(2);
    };
    if !path.exists() {
        eprintln!("ittai quick-look: no such file: {}", path.display());
        return ExitCode::FAILURE;
    }
    let app = gtk::Application::builder()
        .application_id("io.github.abhijeet-rai.Ittai.QuickLook")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let path_clone = path.clone();
    app.connect_activate(move |app| {
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title(path_clone.display().to_string())
            .default_width(760)
            .default_height(560)
            .build();
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        let extension = path_clone
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_image = matches!(
            extension.as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg"
        );
        if is_image {
            let picture = gtk::Picture::for_filename(&path_clone);
            picture.set_can_shrink(true);
            picture.set_content_fit(gtk::ContentFit::Contain);
            picture.update_property(&[gtk::accessible::Property::Label(&tr("File preview"))]);
            scroller.set_child(Some(&picture));
        } else {
            let text_view = gtk::TextView::new();
            text_view.set_editable(false);
            text_view.set_wrap_mode(gtk::WrapMode::WordChar);
            text_view.set_monospace(true);
            let meta = std::fs::metadata(&path_clone).ok();
            let size = meta.as_ref().map(|meta| meta.len()).unwrap_or(0);
            let is_text = path_clone
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "txt"
                            | "md"
                            | "log"
                            | "json"
                            | "toml"
                            | "yaml"
                            | "yml"
                            | "rs"
                            | "py"
                            | "c"
                            | "h"
                            | "sh"
                            | "css"
                            | "js"
                            | "html"
                            | "csv"
                    )
                })
                .unwrap_or(false);
            let content = if is_text && size <= MAX_TEXT_BYTES * 4 {
                std::fs::read(&path_clone)
                    .ok()
                    .map(|bytes| {
                        let limit = bytes.len().min(MAX_TEXT_BYTES as usize);
                        String::from_utf8_lossy(&bytes[..limit]).into_owned()
                    })
                    .unwrap_or_default()
            } else {
                format!(
                    "{}\n\n{}\n{} bytes\n\n{}",
                    path_clone.display(),
                    tr("No inline preview for this file type."),
                    size,
                    tr("Press Enter on the launcher row to open it in the default app.")
                )
            };
            text_view.buffer().set_text(&content);
            scroller.set_child(Some(&text_view));
        }
        window.set_child(Some(&scroller));
        window.present();
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}
