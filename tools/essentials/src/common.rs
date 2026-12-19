//! Shared UI helpers for the essentials pack.

use std::cell::RefCell;
use std::process::ExitCode;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use gtk4 as gtk;
use ittai_essentials_logic::markdown::{MarkdownStyle, styled_spans};
use ittai_plugin_sdk::{ThemeManager, load_theme_state, watch_theme};
use libadwaita as adw;

use gtk::prelude::*;

/// Run one tool window as its own process. The window closes the process when
/// it is closed, and the theme follows dashboard changes while open.
pub fn run_application<F>(app_id: &'static str, build: F) -> ExitCode
where
    F: FnOnce(&adw::Application) -> adw::ApplicationWindow + 'static,
{
    let app = adw::Application::builder()
        .application_id(app_id)
        .flags(adw::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let build = RefCell::new(Some(build));
    app.connect_activate(move |app| {
        let manager = ThemeManager::new();
        manager.apply(load_theme_state());
        let Some(build) = build.borrow_mut().take() else {
            return;
        };
        let window = build(app);
        manager.attach_window(window.upcast_ref::<gtk::Window>());
        let watch = watch_theme({
            let manager = manager.clone();
            move |state| manager.apply(state)
        });
        if let Some(watch) = watch {
            window.connect_close_request(move |_| {
                let _held = &watch;
                gtk::glib::Propagation::Proceed
            });
        }
        window.present();
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}

/// Run blocking work on a worker thread and hand the result back on the GTK
/// main context. The window stays responsive while the work runs.
pub fn run_in_background<T, W, D>(work: W, done: D)
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
    D: FnOnce(T) + 'static,
{
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    let done = RefCell::new(Some(done));
    gtk::glib::timeout_add_local(Duration::from_millis(20), move || {
        match receiver.try_recv() {
            Ok(value) => {
                if let Some(callback) = done.borrow_mut().take() {
                    callback(value);
                }
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => gtk::glib::ControlFlow::Break,
        }
    });
}

/// Read at most `limit` bytes from stdin and convert to text.
pub fn read_stdin_limited(limit: usize) -> Result<String, String> {
    if std::io::stdin().is_terminal() {
        return Ok(String::new());
    }
    use std::io::{IsTerminal, Read};
    let mut buffer = Vec::new();
    std::io::stdin()
        .take(limit as u64 + 1)
        .read_to_end(&mut buffer)
        .map_err(|error| format!("cannot read stdin: {error}"))?;
    if buffer.len() > limit {
        return Err(format!("stdin is larger than {limit} bytes"));
    }
    String::from_utf8(buffer).map_err(|_| "stdin is not valid UTF-8".to_string())
}

/// Apply native GtkTextTag styles for Markdown spans to a text buffer. No
/// webview is used; tags do not change the text, so the cursor stays in place.
pub fn apply_markdown_tags(buffer: &gtk::TextBuffer, text: &str) {
    let table = buffer.tag_table();
    let tags = std::cell::RefCell::new(Vec::new());
    table.foreach(|tag| {
        if tag.name().is_some_and(|name| name.starts_with("ittai-md-")) {
            tags.borrow_mut().push(tag.clone());
        }
    });
    let tags = tags.into_inner();
    let start = buffer.start_iter();
    let end = buffer.end_iter();
    for tag in tags {
        buffer.remove_tag(&tag, &start, &end);
    }

    let spans = styled_spans(text);
    if spans.is_empty() {
        return;
    }
    let mut offsets: Vec<usize> = spans
        .iter()
        .flat_map(|span| [span.start.min(text.len()), span.end.min(text.len())])
        .collect();
    offsets.sort_unstable();
    offsets.dedup();
    let mut mapping: Vec<(usize, usize)> = Vec::with_capacity(offsets.len());
    let mut byte_pos = 0usize;
    let mut char_pos = 0usize;
    for offset in &offsets {
        while byte_pos < *offset {
            match text[byte_pos..].chars().next() {
                Some(ch) => {
                    byte_pos += ch.len_utf8();
                    char_pos += 1;
                }
                None => break,
            }
        }
        mapping.push((*offset, char_pos));
    }
    let char_offset = |byte: usize| -> i32 {
        mapping
            .binary_search_by_key(&byte, |(offset, _)| *offset)
            .map(|index| mapping[index].1)
            .unwrap_or(0) as i32
    };

    for span in spans {
        let name = match span.style {
            MarkdownStyle::Heading(level) => format!("ittai-md-h{}", level.min(6)),
            MarkdownStyle::Bold => "ittai-md-bold".to_string(),
            MarkdownStyle::Italic => "ittai-md-italic".to_string(),
            MarkdownStyle::Code => "ittai-md-code".to_string(),
            MarkdownStyle::CodeBlock => "ittai-md-codeblock".to_string(),
            MarkdownStyle::Link => "ittai-md-link".to_string(),
            MarkdownStyle::Quote => "ittai-md-quote".to_string(),
        };
        let tag = match table.lookup(&name) {
            Some(tag) => tag,
            None => {
                let tag = gtk::TextTag::new(Some(&name));
                match span.style {
                    MarkdownStyle::Heading(level) => {
                        let scale = match level {
                            1 => 1.6,
                            2 => 1.4,
                            3 => 1.25,
                            4 => 1.15,
                            5 => 1.05,
                            _ => 1.0,
                        };
                        tag.set_scale(scale);
                        tag.set_weight(700);
                    }
                    MarkdownStyle::Bold => tag.set_weight(700),
                    MarkdownStyle::Italic => tag.set_style(gtk::pango::Style::Italic),
                    MarkdownStyle::Code => tag.set_family(Some("monospace")),
                    MarkdownStyle::CodeBlock => {
                        tag.set_family(Some("monospace"));
                        tag.set_left_margin(16);
                    }
                    MarkdownStyle::Link => {
                        tag.set_underline(gtk::pango::Underline::Single);
                        tag.set_foreground(Some("#3b82f6"));
                    }
                    MarkdownStyle::Quote => {
                        tag.set_style(gtk::pango::Style::Italic);
                        tag.set_left_margin(16);
                    }
                }
                table.add(&tag);
                tag
            }
        };
        let start_char = char_offset(span.start.min(text.len()));
        let end_char = char_offset(span.end.min(text.len()));
        if end_char > start_char {
            buffer.apply_tag(
                &tag,
                &buffer.iter_at_offset(start_char),
                &buffer.iter_at_offset(end_char),
            );
        }
    }
}
