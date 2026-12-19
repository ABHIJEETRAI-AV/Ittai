//! Shared plan preview: before and after table, highlighted conflicts, counts
//! and Apply / Cancel buttons. Apply stays disabled while blocking conflicts
//! exist.

use std::cell::RefCell;

use gtk::{gio, glib};
use gtk4 as gtk;
use ittai_core::i18n::tr;
use ittai_fileops::{Issue, Plan};

use gtk::prelude::*;
use gtk::subclass::prelude::*;

/// One preview row. Pure data so it can be tested without a display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRow {
    /// Action label such as Rename, Move or Move to Trash.
    pub action: String,
    /// Path before the operation.
    pub before: String,
    /// Path after the operation, or a Trash note.
    pub after: String,
    /// Conflict text, empty when the row is clean.
    pub conflict: String,
}

/// Maximum rows shown in the preview table. Larger plans keep the full count
/// in the summary and the apply step still uses the full plan.
pub const MAX_PREVIEW_ROWS: usize = 5000;

/// Build preview rows plus blocking and warning counts from a plan and its
/// validation issues.
pub fn preview_rows(plan: &Plan, issues: &[Issue]) -> (Vec<PreviewRow>, usize, usize) {
    let blocking = issues.iter().filter(|issue| issue.blocking).count();
    let warnings = issues.iter().filter(|issue| !issue.blocking).count();
    let mut rows = Vec::with_capacity(plan.operations.len().min(MAX_PREVIEW_ROWS));
    for (index, operation) in plan.operations.iter().take(MAX_PREVIEW_ROWS).enumerate() {
        let mut conflicts: Vec<String> = issues
            .iter()
            .filter(|issue| issue.index == Some(index))
            .map(|issue| {
                if issue.blocking {
                    issue.message.clone()
                } else {
                    format!("{}: {}", tr("Note"), issue.message)
                }
            })
            .collect();
        if index >= MAX_PREVIEW_ROWS {
            break;
        }
        let (before, after) = match operation {
            ittai_fileops::Operation::CreateDir { path } => {
                (String::new(), path.display().to_string())
            }
            _ => (
                operation.source().display().to_string(),
                operation
                    .destination()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| tr("Trash")),
            ),
        };
        if conflicts.is_empty() {
            conflicts.push(String::new());
        }
        rows.push(PreviewRow {
            action: tr(operation.label()),
            before,
            after,
            conflict: conflicts.join("; "),
        });
    }
    // Plan-wide issues (no operation index) are attached to the first row so
    // they are visible, or returned only through counts when the plan is empty.
    if let Some(row) = rows.first_mut() {
        let mut extra: Vec<String> = issues
            .iter()
            .filter(|issue| issue.index.is_none())
            .map(|issue| issue.message.clone())
            .collect();
        if !extra.is_empty() {
            if !row.conflict.is_empty() {
                extra.insert(0, row.conflict.clone());
            }
            row.conflict = extra.join("; ");
        }
    }
    (rows, blocking, warnings)
}

gtk::glib::wrapper! {
    pub struct PreviewItem(ObjectSubclass<imp::PreviewItem>);
}

mod imp {
    use super::*;
    use gtk::glib;

    #[derive(Default)]
    pub struct PreviewItem {
        pub row: RefCell<Option<PreviewRow>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PreviewItem {
        const NAME: &'static str = "IttaiPreviewItem";
        type Type = super::PreviewItem;
        type ParentType = glib::Object;
    }

    impl ObjectImpl for PreviewItem {}
}

impl PreviewItem {
    fn new(row: PreviewRow) -> Self {
        let item: Self = glib::Object::new();
        *item.imp().row.borrow_mut() = Some(row);
        item
    }

    fn row(&self) -> Option<PreviewRow> {
        self.imp().row.borrow().clone()
    }
}

/// Shared plan preview widget. The caller wires Apply and Cancel callbacks
/// and must show a confirmation before calling fileops apply.
pub struct PlanPreview {
    root: gtk::Box,
    list: gtk::ListView,
    store: gio::ListStore,
    summary: gtk::Label,
    issues_label: gtk::Label,
    apply_button: gtk::Button,
    cancel_button: gtk::Button,
    rows: RefCell<(Vec<PreviewRow>, usize, usize)>,
}

impl PlanPreview {
    /// Build the preview widget with Apply and Cancel callbacks.
    pub fn new<F: Fn() + 'static, G: Fn() + 'static>(on_apply: F, on_cancel: G) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.add_css_class("ittai-plan-preview");

        let summary = gtk::Label::new(Some(&tr("No operations yet")));
        summary.add_css_class("ittai-plan-summary");
        summary.set_xalign(0.0);
        summary.set_wrap(true);
        root.append(&summary);

        let issues_label = gtk::Label::new(Some(""));
        issues_label.add_css_class("ittai-plan-issues");
        issues_label.set_xalign(0.0);
        issues_label.set_wrap(true);
        issues_label.set_visible(false);
        root.append(&issues_label);

        let header = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        header.add_css_class("ittai-plan-header");
        let action_header = gtk::Label::new(Some(&tr("Action")));
        action_header.set_width_chars(14);
        action_header.set_xalign(0.0);
        header.append(&action_header);
        let before_header = gtk::Label::new(Some(&tr("Before")));
        before_header.set_hexpand(true);
        before_header.set_xalign(0.0);
        header.append(&before_header);
        let after_header = gtk::Label::new(Some(&tr("After")));
        after_header.set_hexpand(true);
        after_header.set_xalign(0.0);
        header.append(&after_header);
        let conflict_header = gtk::Label::new(Some(&tr("Conflict")));
        conflict_header.set_hexpand(true);
        conflict_header.set_xalign(0.0);
        header.append(&conflict_header);
        root.append(&header);

        let store = gio::ListStore::new::<PreviewItem>();
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            row.add_css_class("ittai-plan-row");
            let action = gtk::Label::new(None);
            action.set_width_chars(14);
            action.set_xalign(0.0);
            row.append(&action);
            let before = gtk::Label::new(None);
            before.set_hexpand(true);
            before.set_xalign(0.0);
            before.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            row.append(&before);
            let arrow = gtk::Label::new(Some(&tr("to")));
            arrow.add_css_class("ittai-status");
            row.append(&arrow);
            let after = gtk::Label::new(None);
            after.set_hexpand(true);
            after.set_xalign(0.0);
            after.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            row.append(&after);
            let conflict = gtk::Label::new(None);
            conflict.set_hexpand(true);
            conflict.set_xalign(0.0);
            conflict.set_wrap(true);
            row.append(&conflict);
            item.set_child(Some(&row));
        });
        factory.connect_bind(|_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let Some(source) = item.item().and_downcast::<PreviewItem>() else {
                return;
            };
            let Some(row) = source.row() else {
                return;
            };
            let Some(child) = item.child().and_downcast::<gtk::Box>() else {
                return;
            };
            let mut labels: Vec<gtk::Label> = Vec::new();
            let mut next = child.first_child();
            while let Some(widget) = next {
                next = widget.next_sibling();
                if let Ok(label) = widget.downcast::<gtk::Label>() {
                    labels.push(label);
                }
            }
            if labels.len() >= 5 {
                labels[0].set_text(&row.action);
                labels[1].set_text(&row.before);
                labels[1].set_tooltip_text(Some(&row.before));
                labels[3].set_text(&row.after);
                labels[3].set_tooltip_text(Some(&row.after));
                labels[4].set_text(&row.conflict);
            }
            if row.conflict.is_empty() {
                child.remove_css_class("ittai-conflict-row");
                if let Some(conflict_label) = labels.get(4) {
                    conflict_label.set_visible(false);
                }
            } else {
                child.add_css_class("ittai-conflict-row");
                if let Some(conflict_label) = labels.get(4) {
                    conflict_label.set_visible(true);
                }
            }
        });
        factory.connect_unbind(|_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>()
                && let Some(child) = item.child().and_downcast::<gtk::Box>()
            {
                child.remove_css_class("ittai-conflict-row");
            }
        });

        let list = gtk::ListView::new(
            Some(gtk::SingleSelection::new(Some(store.clone()))),
            Some(factory),
        );
        list.add_css_class("ittai-plan-list");
        list.set_vexpand(true);
        list.update_property(&[gtk::accessible::Property::Label(&tr(
            "Planned file operations",
        ))]);
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.set_vexpand(true);
        scroller.set_min_content_height(180);
        scroller.set_child(Some(&list));
        root.append(&scroller);

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_halign(gtk::Align::End);
        buttons.set_margin_top(4);
        let cancel_button = gtk::Button::with_label(&tr("Cancel"));
        cancel_button.add_css_class("ittai-button");
        cancel_button.connect_clicked(move |_| on_cancel());
        buttons.append(&cancel_button);
        let apply_button = gtk::Button::with_label(&tr("Apply"));
        apply_button.add_css_class("suggested-action");
        apply_button.set_sensitive(false);
        apply_button.connect_clicked(move |_| on_apply());
        buttons.append(&apply_button);
        root.append(&buttons);

        Self {
            root,
            list,
            store,
            summary,
            issues_label,
            apply_button,
            cancel_button,
            rows: RefCell::new((Vec::new(), 0, 0)),
        }
    }

    /// Root widget.
    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    /// The Apply button, disabled while blocking conflicts exist.
    pub fn apply_button(&self) -> &gtk::Button {
        &self.apply_button
    }

    /// The Cancel button.
    pub fn cancel_button(&self) -> &gtk::Button {
        &self.cancel_button
    }

    /// True when Apply is enabled.
    pub fn can_apply(&self) -> bool {
        self.apply_button.is_sensitive()
    }

    /// Show a plan and its validation issues.
    pub fn set_plan(&self, plan: &Plan, issues: &[Issue]) {
        let (rows, blocking, warnings) = preview_rows(plan, issues);
        self.store.remove_all();
        for row in &rows {
            self.store.append(&PreviewItem::new(row.clone()));
        }
        let mut text = format!(
            "{}: {}   {}: {}   {}: {}",
            tr("Operations"),
            plan.len(),
            tr("Conflicts"),
            blocking,
            tr("Notes"),
            warnings
        );
        if plan.len() > MAX_PREVIEW_ROWS {
            text.push_str(&format!(
                "   ({} {})",
                tr("showing first"),
                MAX_PREVIEW_ROWS
            ));
        }
        self.summary.set_text(&text);
        let blocking_messages: Vec<String> = issues
            .iter()
            .filter(|issue| issue.blocking)
            .map(|issue| issue.message.clone())
            .collect();
        if blocking_messages.is_empty() {
            self.issues_label.set_visible(false);
            self.issues_label.set_text("");
        } else {
            self.issues_label.set_visible(true);
            self.issues_label.set_text(&blocking_messages.join("\n"));
        }
        self.apply_button
            .set_sensitive(blocking == 0 && !plan.is_empty());
        self.list.set_visible(!plan.is_empty());
        *self.rows.borrow_mut() = (rows, blocking, warnings);
    }

    /// Clear the preview and disable Apply.
    pub fn clear(&self) {
        self.store.remove_all();
        self.summary.set_text(&tr("No operations yet"));
        self.issues_label.set_visible(false);
        self.issues_label.set_text("");
        self.apply_button.set_sensitive(false);
        *self.rows.borrow_mut() = (Vec::new(), 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ittai_fileops::{IssueKind, Operation};
    use std::path::PathBuf;

    #[test]
    fn rows_carry_conflicts_and_counts() {
        let plan = Plan {
            operations: vec![
                Operation::Rename {
                    from: PathBuf::from("/a"),
                    to: PathBuf::from("/b"),
                },
                Operation::Trash {
                    path: PathBuf::from("/c"),
                },
            ],
        };
        let issues = vec![
            Issue {
                index: Some(0),
                blocking: true,
                kind: IssueKind::DestinationExists,
                message: "destination already exists: /b".into(),
            },
            Issue {
                index: Some(1),
                blocking: false,
                kind: IssueKind::CaseOnlyRename,
                message: "note".into(),
            },
            Issue {
                index: None,
                blocking: true,
                kind: IssueKind::Collision,
                message: "plan-wide conflict".into(),
            },
        ];
        let (rows, blocking, warnings) = preview_rows(&plan, &issues);
        assert_eq!(rows.len(), 2);
        assert_eq!((blocking, warnings), (2, 1));
        assert!(rows[0].conflict.contains("destination already exists"));
        assert!(rows[0].conflict.contains("plan-wide conflict"));
        assert!(rows[1].conflict.contains("note"));
        assert_eq!(rows[1].before, "/c");
        assert_eq!(rows[1].after, "Trash");
    }
}
