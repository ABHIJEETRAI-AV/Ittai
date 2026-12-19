//! Style board gallery: three real GTK windows that show the proposed visual
//! direction for Home, tool cards, the launcher, Pomodoro, Calculator and an
//! empty state in light and dark.
//!
//! Usage: cargo run -p ittai-ui --example style_board -- \
//!   --board memphis|bauhaus|riso --theme light|dark --out <file.png>

use std::process::ExitCode;
use std::time::Instant;

use gtk::gsk::prelude::*;
use gtk::prelude::*;
use gtk4 as gtk;
use ittai_core::theme::{ThemeMode, ThemeState};
use ittai_ui::motifs::YELLOW_500;
use ittai_ui::{
    Motif, MotifKind, PatternBackground, PatternKind, ThemeManager, ensure_display_font,
};
use libadwaita as adw;
use libadwaita::prelude::AdwApplicationWindowExt;

const COMMON_CSS: &str = include_str!("../../../assets/styles/boards/common.css");
const MEMPHIS_CSS: &str = include_str!("../../../assets/styles/boards/memphis.css");
const BAUHAUS_CSS: &str = include_str!("../../../assets/styles/boards/bauhaus.css");
const RISO_CSS: &str = include_str!("../../../assets/styles/boards/riso.css");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoardStyle {
    Memphis,
    Bauhaus,
    Riso,
}

impl BoardStyle {
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "memphis" => Some(Self::Memphis),
            "bauhaus" => Some(Self::Bauhaus),
            "riso" => Some(Self::Riso),
            _ => None,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Memphis => "memphis",
            Self::Bauhaus => "bauhaus",
            Self::Riso => "riso",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Memphis => "memphis",
            Self::Bauhaus => "bauhaus",
            Self::Riso => "riso",
        }
    }

    fn kicker(self) -> &'static str {
        match self {
            Self::Memphis => "STYLE BOARD 01 / PLAYFUL GEOMETRY",
            Self::Bauhaus => "STYLE BOARD 02 / POSTER GRID",
            Self::Riso => "STYLE BOARD 03 / TWO-INK PRINT",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Memphis => "Pills, stickers, zigzags and mixed corners with hard shadows.",
            Self::Bauhaus => "Sharp grids, circles and bars with chunky poster type.",
            Self::Riso => "Paper, ink and yellow overprint with slight misregistration.",
        }
    }

    fn css(self) -> &'static str {
        match self {
            Self::Memphis => MEMPHIS_CSS,
            Self::Bauhaus => BAUHAUS_CSS,
            Self::Riso => RISO_CSS,
        }
    }

    fn pattern(self) -> PatternKind {
        match self {
            Self::Memphis => PatternKind::Dots,
            Self::Bauhaus => PatternKind::Stripes,
            Self::Riso => PatternKind::Checker,
        }
    }

    fn empty_motif(self) -> MotifKind {
        match self {
            Self::Memphis => MotifKind::HalfCircle,
            Self::Bauhaus => MotifKind::Circle,
            Self::Riso => MotifKind::Dots,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Weight {
    Bold,
    Duotone,
}

fn parse_arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label
}

fn spacer() -> gtk::Box {
    let box_ = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    box_.set_hexpand(true);
    box_
}

/// Layered Phosphor glyph: yellow copy offset 2 px behind the ink glyph.
fn riso_icon(glyph: &str, size: i32, weight: Weight) -> gtk::Overlay {
    let prefix = match weight {
        Weight::Bold => "ph",
        Weight::Duotone => "duo",
    };
    let icon_name = format!("ittai-{prefix}-{glyph}-symbolic");
    let overlay = gtk::Overlay::new();
    overlay.set_size_request(size + 2, size + 2);
    overlay.set_halign(gtk::Align::Start);
    overlay.set_valign(gtk::Align::Start);

    let shadow = gtk::Image::from_icon_name(&icon_name);
    shadow.set_pixel_size(size);
    shadow.add_css_class("ittai-riso-shadow");
    shadow.set_halign(gtk::Align::Start);
    shadow.set_valign(gtk::Align::Start);
    shadow.set_margin_start(2);
    shadow.set_margin_top(2);
    overlay.set_child(Some(&shadow));

    let main = gtk::Image::from_icon_name(&icon_name);
    main.set_pixel_size(size);
    main.add_css_class("ittai-riso-main");
    if weight == Weight::Duotone {
        main.add_css_class("ittai-riso-duo");
    }
    main.set_halign(gtk::Align::Start);
    main.set_valign(gtk::Align::Start);
    overlay.add_overlay(&main);
    overlay
}

fn close_icon(size: i32) -> gtk::Image {
    let image = gtk::Image::from_icon_name("ittai-ph-close-symbolic");
    image.set_pixel_size(size);
    image.add_css_class("ittai-riso-main");
    image
}

fn panel_head(title: &str, note: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let title_label = label(title, "panel-label");
    row.append(&title_label);
    row.append(&spacer());
    let note_label = label(note, "panel-note");
    note_label.set_xalign(1.0);
    row.append(&note_label);
    row
}

fn card_tag(text: &str) -> gtk::Label {
    let tag = label(text, "card-tag");
    tag.set_halign(gtk::Align::End);
    tag.set_valign(gtk::Align::Center);
    tag.set_xalign(0.5);
    tag
}

#[allow(clippy::too_many_arguments)]
fn card(
    class_name: &str,
    width: i32,
    height: i32,
    glyph: &str,
    weight: Weight,
    icon_size: i32,
    tag: &str,
    title: &str,
    desc: &str,
    big: Option<&str>,
    motif: MotifKind,
    motif_size: i32,
    star: bool,
) -> gtk::Button {
    let button = gtk::Button::new();
    button.add_css_class("card");
    button.add_css_class(class_name);
    button.set_size_request(width, height);
    button.set_halign(gtk::Align::Start);
    button.set_valign(gtk::Align::Start);
    button.set_hexpand(false);
    button.set_vexpand(false);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 5);
    content.set_hexpand(true);
    content.set_vexpand(true);

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    top.append(&riso_icon(glyph, icon_size, weight));
    top.append(&spacer());
    if star {
        top.append(&riso_icon("star", 16, Weight::Bold));
    }
    top.append(&card_tag(tag));
    content.append(&top);

    if let Some(big) = big {
        let big_label = label(big, "card-big");
        content.append(&big_label);
    }
    let title_label = label(title, "card-title");
    title_label.set_wrap(true);
    content.append(&title_label);

    let desc_label = label(desc, "card-desc");
    desc_label.set_wrap(true);
    desc_label.set_lines(2);
    desc_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    content.append(&desc_label);

    let grow = gtk::Box::new(gtk::Orientation::Vertical, 0);
    grow.set_vexpand(true);
    content.append(&grow);

    let art = Motif::new(motif, motif_size);
    art.widget().set_halign(gtk::Align::End);
    art.widget().set_valign(gtk::Align::End);
    content.append(art.widget());

    button.set_child(Some(&content));
    button.update_property(&[gtk::accessible::Property::Label(&format!(
        "{title}: {desc}"
    ))]);
    button
}

fn build_home_panel(style: BoardStyle, dark: bool) -> gtk::Box {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 8);
    panel.add_css_class("board-panel");
    panel.add_css_class("home-panel");
    panel.set_size_request(900, 880);
    panel.append(&panel_head("HOME", "bento / oversized wordmark"));

    let shell = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    shell.add_css_class("home-shell");
    shell.set_hexpand(true);
    shell.set_vexpand(true);

    // Sidebar with a cached pattern texture behind the content.
    let sidebar = gtk::Overlay::new();
    sidebar.add_css_class("home-sidebar");
    sidebar.set_size_request(224, -1);
    let pattern_start = Instant::now();
    let pattern = PatternBackground::new(style.pattern(), dark);
    if std::env::var_os("ITTAI_BOARD_PERF").is_some() {
        eprintln!("perf: pattern tile build {:?}", pattern_start.elapsed());
    }
    pattern.widget().set_halign(gtk::Align::Fill);
    pattern.widget().set_valign(gtk::Align::Fill);
    sidebar.set_child(Some(pattern.widget()));

    let sidebar_content = gtk::Box::new(gtk::Orientation::Vertical, 10);
    sidebar_content.add_css_class("home-sidebar-content");
    sidebar_content.set_size_request(224, -1);
    let wordmark = label("ittai", "home-wordmark");
    sidebar_content.append(&wordmark);
    let under = label("PRIVATE TOOLBOX", "home-sidebar-note");
    sidebar_content.append(&under);
    let gap = gtk::Box::new(gtk::Orientation::Vertical, 0);
    gap.set_size_request(-1, 12);
    sidebar_content.append(&gap);
    for (index, name) in ["Tools", "Plugin Store", "Settings"].iter().enumerate() {
        let item = gtk::Button::with_label(name);
        item.add_css_class("home-nav-item");
        item.set_halign(gtk::Align::Fill);
        if index == 0 {
            item.add_css_class("home-nav-item-active");
        }
        sidebar_content.append(&item);
    }
    let grow = gtk::Box::new(gtk::Orientation::Vertical, 0);
    grow.set_vexpand(true);
    sidebar_content.append(&grow);
    let bottom = label("NO ACCOUNT. NO CLOUD.", "home-sidebar-note");
    sidebar_content.append(&bottom);
    sidebar.add_overlay(&sidebar_content);
    shell.append(&sidebar);

    let main = gtk::Box::new(gtk::Orientation::Vertical, 8);
    main.add_css_class("home-main");
    main.set_hexpand(true);
    let topline = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    topline.append(&label("15 TOOLS / OFFLINE FIRST", "home-topline"));
    topline.append(&spacer());
    topline.append(&label("TODAY", "home-topline"));
    main.append(&topline);

    // Large search field with thick border and hard shadow.
    let search_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    search_box.add_css_class("home-search-box");
    search_box.set_size_request(-1, 68);
    search_box.set_valign(gtk::Align::Center);
    search_box.append(&riso_icon("search", 26, Weight::Bold));
    let search = gtk::Entry::new();
    search.add_css_class("home-search-entry");
    search.set_placeholder_text(Some("find a tool"));
    search.set_hexpand(true);
    search.set_valign(gtk::Align::Center);
    search.update_property(&[gtk::accessible::Property::Label("Find a tool")]);
    search_box.append(&search);
    let key_hint = label("CTRL K", "home-search-hint");
    key_hint.set_valign(gtk::Align::Center);
    search_box.append(&key_hint);
    main.append(&search_box);

    let chips = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    for (index, name) in ["All", "Text", "Files", "Quick", "System"]
        .iter()
        .enumerate()
    {
        let chip = gtk::Button::with_label(name);
        chip.add_css_class("home-chip");
        if index == 0 {
            chip.add_css_class("home-chip-active");
        }
        chips.append(&chip);
    }
    main.append(&chips);

    // Bento grid: 392 x 360 featured, two 224 x 174 side cards, then
    // 392 x 260 wide and 224 x 260 square cards.
    let bento_top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let featured = card(
        "card-featured",
        392,
        360,
        "timer",
        Weight::Duotone,
        54,
        "FOCUS",
        "Pomodoro",
        "Start a focus block. Breathe later.",
        Some("25:00"),
        MotifKind::Zigzag,
        92,
        true,
    );
    bento_top.append(&featured);
    let side = gtk::Box::new(gtk::Orientation::Vertical, 12);
    side.append(&card(
        "card-mini-a",
        224,
        174,
        "calculator",
        Weight::Bold,
        34,
        "MATH",
        "Calculator",
        "Type it. Get it.",
        None,
        MotifKind::HalfCircle,
        42,
        false,
    ));
    side.append(&card(
        "card-mini-b",
        224,
        174,
        "notes",
        Weight::Bold,
        34,
        "TEXT",
        "Quick Notes",
        "Words that stay local.",
        None,
        MotifKind::Stripes,
        42,
        false,
    ));
    bento_top.append(&side);
    main.append(&bento_top);

    let bento_bottom = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    bento_bottom.append(&card(
        "card-wide",
        392,
        260,
        "rename",
        Weight::Bold,
        40,
        "FILES",
        "Bulk Renamer",
        "Preview every name first.",
        None,
        MotifKind::Checker,
        74,
        false,
    ));
    bento_bottom.append(&card(
        "card-square",
        224,
        260,
        "qr-studio",
        Weight::Bold,
        40,
        "QUICK",
        "QR Studio",
        "Make a code. No upload.",
        None,
        MotifKind::QuarterCircle,
        64,
        true,
    ));
    main.append(&bento_bottom);

    shell.append(&main);
    panel.append(&shell);
    panel
}

fn build_tool_cards_panel() -> gtk::Box {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 8);
    panel.add_css_class("board-panel");
    panel.add_css_class("toolcards-panel");
    panel.set_size_request(900, 536);
    panel.append(&panel_head("TOOL CARDS", "mixed shapes / one part set"));

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.set_size_request(-1, 478);
    row.append(&card(
        "card-set-1",
        208,
        478,
        "color-picker",
        Weight::Duotone,
        48,
        "QUICK",
        "Color Picker",
        "Pick a color. Copy the code.",
        None,
        MotifKind::Circle,
        86,
        true,
    ));
    row.append(&card(
        "card-set-2",
        208,
        478,
        "folder-size",
        Weight::Bold,
        48,
        "FILES",
        "Folder Size",
        "See what takes the space.",
        None,
        MotifKind::Dots,
        86,
        false,
    ));
    row.append(&card(
        "card-set-3",
        208,
        478,
        "text-tools",
        Weight::Bold,
        48,
        "TEXT",
        "Text Toolbox",
        "Clean, sort, count, JSON.",
        None,
        MotifKind::Stripes,
        86,
        false,
    ));
    row.append(&card(
        "card-set-4",
        208,
        478,
        "timer",
        Weight::Duotone,
        48,
        "FOCUS",
        "Pomodoro",
        "A timer that keeps going.",
        None,
        MotifKind::Zigzag,
        86,
        false,
    ));
    panel.append(&row);
    panel
}

fn launcher_row(
    glyph: &str,
    title: &str,
    subtitle: &str,
    badge_text: &str,
    selected: bool,
) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.add_css_class("launcher-row");
    if selected {
        row.add_css_class("launcher-row-selected");
    }
    row.set_size_request(-1, 40);
    row.append(&riso_icon(glyph, 24, Weight::Bold));
    let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
    text.set_hexpand(true);
    text.append(&label(title, "launcher-title"));
    text.append(&label(subtitle, "launcher-sub"));
    row.append(&text);
    let badge = label(badge_text, "launcher-badge");
    badge.set_valign(gtk::Align::Center);
    badge.set_xalign(0.5);
    row.append(&badge);
    row
}

fn build_launcher_panel() -> gtk::Box {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 6);
    panel.add_css_class("board-panel");
    panel.add_css_class("launcher-panel");
    panel.set_size_request(552, 240);
    panel.append(&panel_head("LAUNCHER", "search-first / compact"));
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 5);
    frame.add_css_class("launcher-frame");
    frame.set_hexpand(true);
    frame.set_vexpand(true);

    let search = gtk::Entry::new();
    search.add_css_class("launcher-search-entry");
    search.set_placeholder_text(Some("Search tools"));
    search.set_size_request(-1, 36);
    search.update_property(&[gtk::accessible::Property::Label("Search tools")]);
    frame.append(&search);
    frame.append(&launcher_row(
        "timer",
        "Pomodoro",
        "Focus timer with breaks",
        "BUILTIN",
        true,
    ));
    frame.append(&launcher_row(
        "calculator",
        "Calculator",
        "Scientific calculator with history",
        "BUILTIN",
        false,
    ));
    let hint = label(
        "ENTER LAUNCH   ESC DISMISS   CTRL 1..9 PICK",
        "launcher-hint",
    );
    frame.append(&hint);
    panel.append(&frame);
    panel
}

fn set_ink(cr: &gtk::cairo::Context, ink: &gtk::gdk::RGBA) {
    cr.set_source_rgba(
        f64::from(ink.red()),
        f64::from(ink.green()),
        f64::from(ink.blue()),
        f64::from(ink.alpha()),
    );
}

fn timer_progress() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.add_css_class("timer-progress");
    area.set_content_height(16);
    area.set_hexpand(true);
    area.set_draw_func(move |area, cr, width, height| {
        let ink = area.color();
        let w = f64::from(width);
        let h = f64::from(height);
        cr.set_line_width(2.0);
        set_ink(cr, &ink);
        cr.rectangle(1.0, 1.0, w - 2.0, h - 2.0);
        cr.stroke().ok();
        cr.set_source_rgb(YELLOW_500.0, YELLOW_500.1, YELLOW_500.2);
        cr.rectangle(4.0, 4.0, (w - 8.0) * 0.42, h - 8.0);
        cr.fill().ok();
        set_ink(cr, &ink);
        for index in 1..4 {
            let x = w * index as f64 / 4.0;
            cr.rectangle(x, 1.0, 2.0, h - 2.0);
            cr.fill().ok();
        }
    });
    area
}

fn focus_bars() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.add_css_class("focus-bars");
    area.set_content_height(58);
    area.set_hexpand(true);
    area.set_draw_func(move |area, cr, width, height| {
        let ink = area.color();
        let w = f64::from(width);
        let h = f64::from(height);
        let values = [0.25, 0.55, 0.2, 0.8, 0.4, 0.15, 0.65];
        let slot = w / values.len() as f64;
        for (index, value) in values.iter().enumerate() {
            let bar_h = (h - 8.0) * value;
            let x = slot * index as f64 + slot * 0.18;
            let bar_w = slot * 0.62;
            cr.set_source_rgba(
                f64::from(ink.red()),
                f64::from(ink.green()),
                f64::from(ink.blue()),
                0.14,
            );
            cr.rectangle(x, 2.0, bar_w, h - 4.0);
            cr.fill().ok();
            cr.set_source_rgb(YELLOW_500.0, YELLOW_500.1, YELLOW_500.2);
            cr.rectangle(x, h - 2.0 - bar_h, bar_w, bar_h);
            cr.fill().ok();
            set_ink(cr, &ink);
            cr.set_line_width(2.0);
            cr.rectangle(x, 2.0, bar_w, h - 4.0);
            cr.stroke().ok();
        }
    });
    area
}

fn tool_bar(title: &str) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    bar.add_css_class("tool-bar");
    let dot = gtk::Box::new(gtk::Orientation::Vertical, 0);
    dot.add_css_class("tool-bar-dot");
    bar.append(&dot);
    let dot2 = gtk::Box::new(gtk::Orientation::Vertical, 0);
    dot2.add_css_class("tool-bar-dot");
    dot2.add_css_class("tool-bar-dot-ink");
    bar.append(&dot2);
    bar.append(&spacer());
    let title_label = label(title, "tool-bar-title");
    title_label.set_xalign(0.5);
    bar.append(&title_label);
    bar.append(&spacer());
    bar.append(&close_icon(14));
    bar
}

fn build_pomodoro_panel() -> gtk::Box {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 8);
    panel.add_css_class("board-panel");
    panel.add_css_class("timer-panel");
    panel.set_size_request(552, 460);
    panel.append(&panel_head("POMODORO", "big chunky numerals"));
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("tool-frame");
    frame.set_hexpand(true);
    frame.set_vexpand(true);
    frame.append(&tool_bar("Pomodoro"));

    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    body.set_margin_top(10);
    body.set_margin_bottom(10);
    body.set_margin_start(12);
    body.set_margin_end(12);
    body.set_hexpand(true);
    body.set_vexpand(true);
    body.append(&label("FOCUS SESSION 1 / 4", "timer-phase"));
    let timer_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    timer_row.append(&label("25:00", "timer-big"));
    timer_row.append(&spacer());
    timer_row.append(&Motif::new(MotifKind::Zigzag, 54).widget().clone());
    body.append(&timer_row);
    body.append(&timer_progress());

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let start = gtk::Button::with_label("Start focus");
    start.add_css_class("tool-btn");
    start.add_css_class("tool-primary");
    buttons.append(&start);
    let stop = gtk::Button::with_label("Stop");
    stop.add_css_class("tool-btn");
    buttons.append(&stop);
    body.append(&buttons);
    body.append(&label("Ready to focus. 25 min.", "tool-status"));
    body.append(&label("DAILY FOCUS / LAST 7 DAYS", "tool-meta"));
    body.append(&focus_bars());
    frame.append(&body);
    panel.append(&frame);
    panel
}

fn build_calculator_panel() -> gtk::Box {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 8);
    panel.add_css_class("board-panel");
    panel.add_css_class("calc-panel");
    panel.set_size_request(552, 380);
    panel.append(&panel_head("CALCULATOR", "big result / compact keys"));
    let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
    frame.add_css_class("tool-frame");
    frame.set_hexpand(true);
    frame.set_vexpand(true);
    frame.append(&tool_bar("Calculator"));

    let body = gtk::Box::new(gtk::Orientation::Vertical, 5);
    body.set_margin_top(8);
    body.set_margin_bottom(8);
    body.set_margin_start(12);
    body.set_margin_end(12);
    body.set_hexpand(true);
    body.set_vexpand(true);
    let entry = gtk::Entry::new();
    entry.add_css_class("calc-entry");
    entry.set_text("200 + 10%");
    entry.set_size_request(-1, 38);
    entry.update_property(&[gtk::accessible::Property::Label("Expression")]);
    body.append(&entry);
    let result = label("220", "calc-result");
    result.set_xalign(1.0);
    result.set_hexpand(true);
    body.append(&result);
    body.append(&label("200 + 10% = 220", "calc-history"));
    for keys in [["7", "8", "9", "/"], ["C", "0", "%", "="]] {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        row.set_homogeneous(true);
        for key in keys {
            let button = gtk::Button::with_label(key);
            button.add_css_class("calc-key");
            button.set_hexpand(true);
            row.append(&button);
        }
        body.append(&row);
    }
    frame.append(&body);
    panel.append(&frame);
    panel
}

fn build_empty_panel(style: BoardStyle) -> gtk::Box {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 8);
    panel.add_css_class("board-panel");
    panel.add_css_class("empty-panel");
    panel.set_size_request(552, 296);
    panel.append(&panel_head("EMPTY STATE", "quiet, not blank"));

    let shell = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    shell.add_css_class("ittai-empty-state");
    shell.add_css_class("empty-shell");
    shell.set_hexpand(true);
    shell.set_vexpand(true);
    shell.set_valign(gtk::Align::Center);

    let text = gtk::Box::new(gtk::Orientation::Vertical, 5);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let kicker = label("FAVORITES", "card-tag");
    kicker.set_halign(gtk::Align::Start);
    kicker.set_xalign(0.0);
    text.append(&kicker);
    text.append(&label("Nothing here yet.", "empty-title"));
    let desc = label("Pin a tool. It will sit here.", "empty-desc");
    desc.set_wrap(true);
    desc.set_max_width_chars(28);
    text.append(&desc);
    let button = gtk::Button::with_label("Browse tools");
    button.add_css_class("empty-btn");
    button.set_halign(gtk::Align::Start);
    text.append(&button);
    shell.append(&text);

    let art = gtk::Box::new(gtk::Orientation::Vertical, 6);
    art.set_valign(gtk::Align::Center);
    art.set_halign(gtk::Align::Center);
    art.append(&Motif::new(style.empty_motif(), 118).widget().clone());
    art.append(&riso_icon("star", 28, Weight::Duotone));
    shell.append(&art);

    panel.append(&shell);
    panel
}

fn build_header(style: BoardStyle) -> gtk::Box {
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 24);
    header.add_css_class("board-top");
    header.set_size_request(-1, 118);

    let heading = gtk::Box::new(gtk::Orientation::Vertical, 2);
    heading.set_hexpand(true);
    heading.set_valign(gtk::Align::Center);
    heading.append(&label(style.kicker(), "board-kicker"));
    heading.append(&label(style.title(), "board-title"));
    heading.append(&label(style.subtitle(), "board-sub"));
    header.append(&heading);

    let specimen = gtk::Box::new(gtk::Orientation::Vertical, 8);
    specimen.set_valign(gtk::Align::Center);
    let motifs = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    for kind in MotifKind::ALL {
        let item = gtk::Box::new(gtk::Orientation::Vertical, 3);
        let tile = gtk::Box::new(gtk::Orientation::Vertical, 0);
        tile.add_css_class("board-motif-tile");
        tile.set_halign(gtk::Align::Center);
        tile.append(&Motif::new(kind, 28).widget().clone());
        item.append(&tile);
        let caption = label(kind.label(), "board-motif-label");
        caption.set_xalign(0.5);
        item.append(&caption);
        motifs.append(&item);
    }
    specimen.append(&motifs);

    let palette = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    palette.set_halign(gtk::Align::Start);
    let palette_label = label("INK / PAPER / YELLOW 500 / 300 / 100", "board-kicker");
    palette_label.set_valign(gtk::Align::Center);
    palette.append(&palette_label);
    for swatch in [
        "board-swatch-ink",
        "board-swatch-paper",
        "board-swatch-yellow",
        "board-swatch-soft",
        "board-swatch-pale",
    ] {
        let chip = gtk::Box::new(gtk::Orientation::Vertical, 0);
        chip.add_css_class("board-swatch");
        chip.add_css_class(swatch);
        palette.append(&chip);
    }
    specimen.append(&palette);
    header.append(&specimen);
    header
}

fn build_board(style: BoardStyle, dark: bool) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 16);
    root.add_css_class("board-root");
    root.set_margin_top(24);
    root.set_margin_bottom(24);
    root.set_margin_start(24);
    root.set_margin_end(24);
    root.append(&build_header(style));

    let columns = gtk::Box::new(gtk::Orientation::Horizontal, 20);
    let left = gtk::Box::new(gtk::Orientation::Vertical, 20);
    left.set_size_request(900, -1);
    left.append(&build_home_panel(style, dark));
    left.append(&build_tool_cards_panel());
    columns.append(&left);

    let right = gtk::Box::new(gtk::Orientation::Vertical, 20);
    right.set_size_request(552, -1);
    right.append(&build_launcher_panel());
    right.append(&build_pomodoro_panel());
    right.append(&build_calculator_panel());
    right.append(&build_empty_panel(style));
    columns.append(&right);
    root.append(&columns);
    root
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(style) = parse_arg(&args, "--board")
        .as_deref()
        .and_then(BoardStyle::from_name)
    else {
        eprintln!(
            "usage: style_board --board memphis|bauhaus|riso --theme light|dark --out <file.png>"
        );
        return ExitCode::from(2);
    };
    let dark = parse_arg(&args, "--theme").as_deref() == Some("dark");
    let theme = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    let Some(out) = parse_arg(&args, "--out") else {
        eprintln!(
            "usage: style_board --board memphis|bauhaus|riso --theme light|dark --out <file.png>"
        );
        return ExitCode::from(2);
    };

    let app = adw::Application::builder()
        .application_id("io.github.abhijeet-rai.Ittai.StyleBoard")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let manager = ThemeManager::new();
        manager.apply(ThemeState {
            theme,
            reduce_motion: true,
        });
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title(format!("ittai style board / {}", style.id()))
            .default_width(1524)
            .default_height(1664)
            .resizable(false)
            .build();
        window.add_css_class("board-window");
        window.add_css_class(&format!("board-{}", style.id()));
        let font_start = Instant::now();
        if let Err(error) = ensure_display_font(&window) {
            eprintln!("style_board: display font: {error}");
        }
        if std::env::var_os("ITTAI_BOARD_PERF").is_some() {
            eprintln!("perf: display font ensure {:?}", font_start.elapsed());
        }
        manager.attach_window(window.upcast_ref::<gtk::Window>());

        let display = gtk::prelude::WidgetExt::display(&window);
        let common = gtk::CssProvider::new();
        common.load_from_string(COMMON_CSS);
        common.set_prefers_reduced_motion(gtk::ReducedMotion::Reduce);
        gtk::style_context_add_provider_for_display(&display, &common, 700);
        let variant = gtk::CssProvider::new();
        variant.load_from_string(style.css());
        variant.set_prefers_reduced_motion(gtk::ReducedMotion::Reduce);
        gtk::style_context_add_provider_for_display(&display, &variant, 710);

        let root = build_board(style, dark);
        window.set_content(Some(&root));
        window.present();

        let app = app.clone();
        let out = out.clone();
        let window = window.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || {
            let width = window.width().max(1);
            let height = window.height().max(1);
            let paintable = gtk::WidgetPaintable::new(Some(&window));
            let snapshot = gtk::Snapshot::new();
            gtk::gdk::prelude::PaintableExt::snapshot(
                &paintable,
                &snapshot,
                f64::from(width),
                f64::from(height),
            );
            let Some(node) = snapshot.to_node() else {
                eprintln!("style_board: empty render node");
                app.quit();
                return;
            };
            let renderer = gtk::gsk::CairoRenderer::new();
            let display = gtk::prelude::WidgetExt::display(&window);
            let _ = renderer.realize_for_display(&display);
            let texture = renderer.render_texture(&node, None);
            renderer.unrealize();
            match texture.save_to_png(&out) {
                Ok(()) => println!("wrote {out} ({width}x{height})"),
                Err(error) => eprintln!("style_board: cannot write {out}: {error}"),
            }
            app.quit();
        });
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}
