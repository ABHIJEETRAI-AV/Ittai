//! Shared widgets from the design system. All strings passed here come from
//! `ittai_core::i18n::tr` in the caller (or are brand names).

use gtk4 as gtk;

use gtk::prelude::*;
use gtk::{Align, Orientation};
use ittai_core::i18n::tr;
use ittai_core::tool::ToolSpec;

/// Glass card container with 24 px padding. Append children to the returned box.
pub fn card() -> gtk::Box {
    let container = gtk::Box::new(Orientation::Vertical, 16);
    container.add_css_class("ittai-card");
    container.update_property(&[gtk::accessible::Property::Label(&tr("Card panel"))]);
    container
}

/// Glass card with 16 px padding.
pub fn card_tight() -> gtk::Box {
    let container = gtk::Box::new(Orientation::Vertical, 12);
    container.add_css_class("ittai-card");
    container.add_css_class("tight");
    container.update_property(&[gtk::accessible::Property::Label(&tr("Card panel"))]);
    container
}

/// Glass card with 8 px padding, used for lists.
pub fn card_list() -> gtk::Box {
    let container = gtk::Box::new(Orientation::Vertical, 8);
    container.add_css_class("ittai-card");
    container.add_css_class("list");
    container.update_property(&[gtk::accessible::Property::Label(&tr("Card panel"))]);
    container
}

/// Section header: title, optional subtitle and optional trailing widget.
pub fn section_header(
    title: &str,
    subtitle: Option<&str>,
    trailing: Option<&gtk::Widget>,
) -> gtk::Box {
    let row = gtk::Box::new(Orientation::Horizontal, 16);
    row.add_css_class("ittai-section-header");
    let accessible = match subtitle {
        Some(subtitle) => format!("{title}: {subtitle}"),
        None => title.to_string(),
    };
    row.update_property(&[gtk::accessible::Property::Label(&accessible)]);
    let text = gtk::Box::new(Orientation::Vertical, 2);
    text.set_hexpand(true);

    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("ittai-section-title");
    title_label.set_xalign(0.0);
    text.append(&title_label);

    if let Some(subtitle) = subtitle {
        let subtitle_label = gtk::Label::new(Some(subtitle));
        subtitle_label.add_css_class("ittai-section-subtitle");
        subtitle_label.set_xalign(0.0);
        subtitle_label.set_wrap(true);
        text.append(&subtitle_label);
    }

    row.append(&text);
    if let Some(trailing) = trailing {
        trailing.set_valign(Align::Center);
        row.append(trailing);
    }
    row
}

/// Gradient hairline separator.
pub fn hairline() -> gtk::Box {
    let line = gtk::Box::new(Orientation::Horizontal, 0);
    line.add_css_class("ittai-hairline");
    line.set_halign(Align::Start);
    line.set_size_request(28, 2);
    line
}

/// Oversized lowercase `ittai` wordmark in the display typeface.
pub fn brand_mark() -> gtk::Box {
    let mark = gtk::Box::new(Orientation::Vertical, 0);
    mark.add_css_class("ittai-brand-mark");
    let word = gtk::Label::new(Some("ittai"));
    word.add_css_class("ittai-brand-word");
    word.set_xalign(0.0);
    mark.append(&word);
    mark
}

/// Bold Phosphor glyph with a 2 px yellow offset copy behind it.
pub fn icon_tile(icon: &str, large: bool) -> gtk::Box {
    let size = if large { 56 } else { 40 };
    let glyph_size = if large { 40 } else { 25 };
    let tile = gtk::Box::new(Orientation::Vertical, 0);
    tile.add_css_class("ittai-icon-tile");
    if large {
        tile.add_css_class("large");
    }
    tile.set_size_request(size, size);
    tile.set_halign(Align::Center);
    tile.set_valign(Align::Center);

    let glyph_name = if icon.is_empty() { "star" } else { icon };
    let glyph = crate::theme::riso_glyph(glyph_name, glyph_size, large);
    glyph.set_halign(Align::Center);
    glyph.set_valign(Align::Center);
    tile.append(&glyph);
    tile
}

/// Round icon button with a riso glyph instead of a thin outline icon.
pub fn glyph_button(glyph: &str, pixel_size: i32) -> gtk::Button {
    let button = gtk::Button::new();
    button.add_css_class("ittai-icon-button");
    button.set_valign(Align::Center);
    let glyph = crate::theme::riso_glyph(glyph, pixel_size, false);
    glyph.set_halign(Align::Center);
    glyph.set_valign(Align::Center);
    button.set_child(Some(&glyph));
    button
}

/// Replace a button's child with a layered riso glyph.
pub fn set_glyph_icon<B: IsA<gtk::Button>>(button: &B, glyph: &str, pixel_size: i32) {
    let icon = crate::theme::riso_glyph(glyph, pixel_size, false);
    icon.set_halign(Align::Center);
    icon.set_valign(Align::Center);
    button.set_child(Some(&icon));
}

/// Badge tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    /// Accent-tinted badge.
    Accent,
    /// Amber warning badge.
    Amber,
    /// Muted neutral badge.
    Muted,
}

/// Pill badge.
pub fn badge(text: &str, tone: BadgeTone) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class("ittai-badge");
    match tone {
        BadgeTone::Accent => {}
        BadgeTone::Amber => label.add_css_class("ittai-badge-amber"),
        BadgeTone::Muted => label.add_css_class("ittai-badge-muted"),
    }
    label.set_valign(Align::Center);
    label
}

/// Clickable tool row card.
pub struct ToolCard {
    widget: gtk::Button,
}

impl ToolCard {
    /// Build a tool card: bold glyph, category tag, display title and a
    /// category motif in the corner. No tinted icon square.
    pub fn new<F: Fn() + 'static>(spec: &ToolSpec, on_activate: F) -> Self {
        let button = gtk::Button::new();
        button.add_css_class("ittai-tool-card");
        match spec.category {
            ittai_core::tool::ToolCategory::Documents => button.add_css_class("ittai-shape-b"),
            ittai_core::tool::ToolCategory::Images => button.add_css_class("ittai-shape-c"),
            ittai_core::tool::ToolCategory::Media => button.add_css_class("ittai-shape-d"),
            ittai_core::tool::ToolCategory::Text => button.add_css_class("ittai-shape-b"),
            ittai_core::tool::ToolCategory::Files => button.add_css_class("ittai-shape-a"),
            ittai_core::tool::ToolCategory::System => button.add_css_class("ittai-shape-c"),
        }
        button.set_halign(Align::Fill);

        let content = gtk::Box::new(Orientation::Vertical, 6);
        let top = gtk::Box::new(Orientation::Horizontal, 8);
        top.append(&icon_tile(&spec.icon, false));
        let grow = gtk::Box::new(Orientation::Horizontal, 0);
        grow.set_hexpand(true);
        top.append(&grow);
        let tag = gtk::Label::new(Some(&tr(spec.category.label())));
        tag.add_css_class("ittai-card-tag");
        tag.set_valign(Align::Center);
        top.append(&tag);
        content.append(&top);

        let name = gtk::Label::new(Some(&spec.name));
        name.add_css_class("ittai-card-name");
        name.set_xalign(0.0);
        content.append(&name);

        let description = gtk::Label::new(Some(&spec.short_description));
        description.add_css_class("ittai-card-desc");
        description.set_xalign(0.0);
        description.set_wrap(true);
        description.set_lines(2);
        description.set_ellipsize(gtk::pango::EllipsizeMode::End);
        content.append(&description);

        let motif =
            crate::motifs::Motif::new(crate::motifs::MotifKind::for_category(spec.category), 48);
        motif.widget().set_halign(Align::End);
        motif.widget().set_valign(Align::End);
        content.append(motif.widget());

        button.set_child(Some(&content));

        let accessible = format!("{}: {}", spec.name, spec.short_description);
        button.update_property(&[gtk::accessible::Property::Label(&accessible)]);
        button.connect_clicked(move |_| on_activate());

        Self { widget: button }
    }

    /// The underlying button for packing into containers.
    pub fn widget(&self) -> &gtk::Button {
        &self.widget
    }
}

/// Rounded search entry.
#[derive(Clone)]
pub struct SearchEntry {
    widget: gtk::SearchEntry,
}

impl SearchEntry {
    /// Build a search entry. `placeholder` and `accessible_label` must be
    /// translated by the caller. `on_change` receives the current text.
    pub fn new<F: Fn(String) + 'static>(
        placeholder: &str,
        accessible_label: &str,
        on_change: F,
    ) -> Self {
        let entry = gtk::SearchEntry::new();
        entry.add_css_class("ittai-search-entry");
        entry.set_placeholder_text(Some(placeholder));
        entry.set_hexpand(true);
        entry.update_property(&[gtk::accessible::Property::Label(accessible_label)]);
        entry.connect_search_changed(move |entry| {
            on_change(entry.text().to_string());
        });
        Self { widget: entry }
    }

    /// Current text.
    pub fn text(&self) -> String {
        self.widget.text().to_string()
    }

    /// The underlying entry.
    pub fn widget(&self) -> &gtk::SearchEntry {
        &self.widget
    }

    /// Replace text and move the cursor to the end.
    pub fn set_text(&self, text: &str) {
        self.widget.set_text(text);
    }
}

/// Empty state with a yellow pill icon, short copy and a motif sticker on the
/// right. The layout is left-aligned so it does not read as a centered hero.
pub fn empty_state(
    icon_name: &str,
    title: &str,
    description: &str,
    action: Option<&gtk::Button>,
) -> gtk::Box {
    let container = gtk::Box::new(Orientation::Horizontal, 18);
    container.add_css_class("ittai-empty-state");
    container.set_halign(Align::Fill);
    container.set_valign(Align::Center);
    container.set_vexpand(true);
    container.set_margin_start(24);
    container.set_margin_end(24);

    let text = gtk::Box::new(Orientation::Vertical, 6);
    text.set_hexpand(true);
    text.set_valign(Align::Center);

    let top = gtk::Box::new(Orientation::Horizontal, 10);
    let icon_box = gtk::Box::new(Orientation::Vertical, 0);
    icon_box.add_css_class("ittai-empty-icon");
    icon_box.set_size_request(48, 48);
    icon_box.set_halign(Align::Start);
    icon_box.set_valign(Align::Center);
    let glyph = crate::theme::riso_glyph_from_name(icon_name, 26);
    glyph.set_halign(Align::Center);
    glyph.set_valign(Align::Center);
    icon_box.append(&glyph);
    top.append(&icon_box);
    text.append(&top);

    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("ittai-empty-title");
    title_label.set_xalign(0.0);
    title_label.set_wrap(true);
    text.append(&title_label);

    let description_label = gtk::Label::new(Some(description));
    description_label.add_css_class("ittai-empty-description");
    description_label.set_xalign(0.0);
    description_label.set_wrap(true);
    description_label.set_max_width_chars(44);
    text.append(&description_label);

    if let Some(action) = action {
        action.set_halign(Align::Start);
        text.append(action);
    }
    container.append(&text);

    let art = gtk::Box::new(Orientation::Vertical, 4);
    art.add_css_class("ittai-empty-art");
    art.set_valign(Align::Center);
    art.set_halign(Align::Center);
    let motif = crate::motifs::Motif::new(crate::motifs::MotifKind::HalfCircle, 104);
    art.append(motif.widget());
    container.append(&art);

    container.update_property(&[gtk::accessible::Property::Label(&format!(
        "{title}: {description}"
    ))]);
    container
}

/// Amber-tinted notice for missing dependencies or desktop limits.
pub fn capability_notice<F: Fn() + 'static>(
    title: &str,
    detail: &str,
    action: Option<(&str, F)>,
) -> gtk::Box {
    let container = gtk::Box::new(Orientation::Horizontal, 16);
    container.add_css_class("ittai-capability-notice");

    let image = crate::theme::riso_glyph("warning-circle", 22, false);
    image.add_css_class("ittai-capability-icon");
    image.set_valign(Align::Start);
    container.append(&image);

    let text = gtk::Box::new(Orientation::Vertical, 4);
    text.set_hexpand(true);
    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("ittai-capability-title");
    title_label.set_xalign(0.0);
    title_label.set_wrap(true);
    text.append(&title_label);

    let detail_label = gtk::Label::new(Some(detail));
    detail_label.add_css_class("ittai-capability-detail");
    detail_label.set_xalign(0.0);
    detail_label.set_wrap(true);
    text.append(&detail_label);
    container.append(&text);

    if let Some((label, on_click)) = action {
        let button = gtk::Button::with_label(label);
        button.add_css_class("ittai-button");
        button.set_valign(Align::Center);
        button.update_property(&[gtk::accessible::Property::Label(label)]);
        button.connect_clicked(move |_| on_click());
        container.append(&button);
    }

    container.update_property(&[gtk::accessible::Property::Label(&format!(
        "{title}: {detail}"
    ))]);
    container
}

/// Error state with a title, the real error details and a Copy details button.
pub fn error_state(title: &str, details: &str) -> gtk::Overlay {
    let overlay = gtk::Overlay::new();
    let container = gtk::Box::new(Orientation::Vertical, 16);
    container.add_css_class("ittai-empty-state");
    container.set_halign(Align::Center);
    container.set_valign(Align::Center);
    container.set_vexpand(true);
    container.set_margin_top(24);
    container.set_margin_bottom(24);
    container.set_margin_start(24);
    container.set_margin_end(24);

    let icon_box = gtk::Box::new(Orientation::Vertical, 0);
    icon_box.add_css_class("ittai-empty-icon");
    icon_box.set_size_request(64, 64);
    icon_box.set_halign(Align::Center);
    let image = crate::theme::riso_glyph("x-circle", 28, false);
    image.set_halign(Align::Center);
    image.set_valign(Align::Center);
    icon_box.append(&image);
    container.append(&icon_box);

    let title_label = gtk::Label::new(Some(title));
    title_label.add_css_class("ittai-empty-title");
    title_label.set_justify(gtk::Justification::Center);
    title_label.set_wrap(true);
    container.append(&title_label);

    let detail_label = gtk::Label::new(Some(details));
    detail_label.add_css_class("ittai-error-details");
    detail_label.set_xalign(0.0);
    detail_label.set_wrap(true);
    detail_label.set_selectable(true);
    detail_label.set_max_width_chars(80);
    detail_label.update_property(&[gtk::accessible::Property::Label(details)]);
    container.append(&detail_label);

    let copy_label = tr("Copy details");
    let copy_button = gtk::Button::with_label(&copy_label);
    copy_button.add_css_class("ittai-button");
    copy_button.update_property(&[gtk::accessible::Property::Label(&copy_label)]);
    let overlay_for_copy = overlay.clone();
    let details_for_copy = details.to_string();
    copy_button.connect_clicked(move |_| {
        crate::tool_support::copy_to_clipboard(&overlay_for_copy, &details_for_copy);
    });
    container.append(&copy_button);

    container.update_property(&[gtk::accessible::Property::Label(&format!(
        "{title}: {details}"
    ))]);
    overlay.set_child(Some(&container));
    overlay
}

/// Gradient primary button.
pub fn primary_button<F: Fn() + 'static>(label: &str, on_click: F) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    button.add_css_class("ittai-primary");
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    button.connect_clicked(move |_| on_click());
    button
}

/// Subtle secondary button.
pub fn button<F: Fn() + 'static>(label: &str, on_click: F) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    button.add_css_class("ittai-button");
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    button.connect_clicked(move |_| on_click());
    button
}

/// Title, description and switch in one row.
pub struct ToggleRow {
    widget: gtk::Box,
    switch: gtk::Switch,
}

impl ToggleRow {
    /// Build a toggle row. The switch carries the accessible label of the title.
    pub fn new<F: Fn(bool) + 'static>(
        title: &str,
        description: &str,
        active: bool,
        on_toggle: F,
    ) -> Self {
        let row = gtk::Box::new(Orientation::Horizontal, 16);
        row.add_css_class("ittai-toggle-row");
        row.update_property(&[gtk::accessible::Property::Label(&format!(
            "{title}: {description}"
        ))]);

        let text = gtk::Box::new(Orientation::Vertical, 2);
        text.set_hexpand(true);
        let title_label = gtk::Label::new(Some(title));
        title_label.add_css_class("ittai-toggle-title");
        title_label.set_xalign(0.0);
        text.append(&title_label);

        let description_label = gtk::Label::new(Some(description));
        description_label.add_css_class("ittai-toggle-description");
        description_label.set_xalign(0.0);
        description_label.set_wrap(true);
        text.append(&description_label);
        row.append(&text);

        let switch = gtk::Switch::new();
        switch.set_active(active);
        switch.set_valign(Align::Center);
        switch.update_property(&[gtk::accessible::Property::Label(title)]);
        switch.connect_state_set(move |_, state| {
            on_toggle(state);
            gtk::glib::Propagation::Proceed
        });
        row.append(&switch);

        Self {
            widget: row,
            switch,
        }
    }

    /// The row container.
    pub fn widget(&self) -> &gtk::Box {
        &self.widget
    }

    /// Set the switch state without firing the user callback.
    pub fn set_active(&self, active: bool) {
        self.switch.set_active(active);
    }
}

/// Floating toast messages.
pub struct Toast;

impl Toast {
    /// Show `message` at the bottom of `overlay` for a few seconds.
    pub fn show(overlay: &gtk::Overlay, message: &str) {
        let label = gtk::Label::new(Some(message));
        label.add_css_class("ittai-toast");
        label.add_css_class("ittai-toast-message");
        label.set_halign(Align::Center);
        label.set_valign(Align::End);
        label.set_margin_bottom(24);
        label.set_margin_start(24);
        label.set_margin_end(24);
        label.update_property(&[gtk::accessible::Property::Label(message)]);
        overlay.add_overlay(&label);

        let overlay = overlay.clone();
        let label = label.clone();
        gtk::glib::timeout_add_seconds_local_once(3, move || {
            overlay.remove_overlay(&label);
        });
    }
}
