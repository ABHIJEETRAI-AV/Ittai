//! Eight reusable geometric motifs (circle, half circle, quarter circle,
//! triangle, stripes, dots, checker, zigzag) drawn in code with Cairo, plus a
//! cached-tile pattern background for the sidebar texture.

use std::f64::consts::PI;
use std::rc::Rc;

use gtk::cairo;
use gtk::prelude::*;
use gtk4 as gtk;
use ittai_core::tool::ToolCategory;

pub const YELLOW_500: (f64, f64, f64) = (1.0, 208.0 / 255.0, 0.0);
pub const YELLOW_300: (f64, f64, f64) = (1.0, 224.0 / 255.0, 102.0 / 255.0);
pub const YELLOW_100: (f64, f64, f64) = (1.0, 243.0 / 255.0, 184.0 / 255.0);

/// Reusable geometric motifs. Each tool category maps to one motif.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotifKind {
    Circle,
    HalfCircle,
    QuarterCircle,
    Triangle,
    Stripes,
    Dots,
    Checker,
    Zigzag,
}

impl MotifKind {
    /// All eight motifs in a stable order.
    pub const ALL: [Self; 8] = [
        Self::Circle,
        Self::HalfCircle,
        Self::QuarterCircle,
        Self::Triangle,
        Self::Stripes,
        Self::Dots,
        Self::Checker,
        Self::Zigzag,
    ];

    /// Pick the motif for a tool category.
    pub fn for_category(category: ToolCategory) -> Self {
        match category {
            ToolCategory::Documents => Self::HalfCircle,
            ToolCategory::Images => Self::QuarterCircle,
            ToolCategory::Media => Self::Triangle,
            ToolCategory::Text => Self::Stripes,
            ToolCategory::Files => Self::Dots,
            ToolCategory::System => Self::Circle,
        }
    }

    /// Short label for boards and tests.
    pub fn label(self) -> &'static str {
        match self {
            Self::Circle => "Circle",
            Self::HalfCircle => "Half circle",
            Self::QuarterCircle => "Quarter circle",
            Self::Triangle => "Triangle",
            Self::Stripes => "Stripes",
            Self::Dots => "Dots",
            Self::Checker => "Checker",
            Self::Zigzag => "Zigzag",
        }
    }
}

/// A square motif widget. Size is fixed by the caller.
pub struct Motif {
    widget: gtk::DrawingArea,
}

impl Motif {
    /// Build a motif of `size` pixels.
    pub fn new(kind: MotifKind, size: i32) -> Self {
        let area = gtk::DrawingArea::new();
        area.add_css_class("ittai-motif");
        area.set_content_width(size);
        area.set_content_height(size);
        area.set_hexpand(false);
        area.set_vexpand(false);
        area.set_draw_func(move |area, cr, width, height| {
            let ink = area.color();
            let width = f64::from(width);
            let height = f64::from(height);
            draw_motif(
                kind,
                cr,
                width,
                height,
                (
                    f64::from(ink.red()),
                    f64::from(ink.green()),
                    f64::from(ink.blue()),
                ),
                f64::from(ink.alpha()),
            );
        });
        Self { widget: area }
    }

    /// The underlying widget.
    pub fn widget(&self) -> &gtk::DrawingArea {
        &self.widget
    }
}

fn set_ink(cr: &cairo::Context, ink: (f64, f64, f64), alpha: f64) {
    cr.set_source_rgba(ink.0, ink.1, ink.2, alpha);
}

fn set_yellow(cr: &cairo::Context, yellow: (f64, f64, f64)) {
    cr.set_source_rgb(yellow.0, yellow.1, yellow.2);
}

fn draw_motif(
    kind: MotifKind,
    cr: &cairo::Context,
    width: f64,
    height: f64,
    ink: (f64, f64, f64),
    alpha: f64,
) {
    let s = width.min(height);
    let w = f64::from(s as f32);
    let h = f64::from(s as f32);
    let stroke = (s / 22.0).max(2.0);
    let _ = cr.save();
    match kind {
        MotifKind::Circle => {
            let radius = w * 0.38;
            set_yellow(cr, YELLOW_500);
            cr.arc(w / 2.0, h / 2.0, radius, 0.0, 2.0 * PI);
            cr.fill().ok();
            set_ink(cr, ink, alpha);
            cr.set_line_width(stroke);
            cr.arc(w / 2.0, h / 2.0, radius, 0.0, 2.0 * PI);
            cr.stroke().ok();
            cr.arc(w * 0.62, h * 0.38, radius * 0.18, 0.0, 2.0 * PI);
            cr.fill().ok();
        }
        MotifKind::HalfCircle => {
            set_yellow(cr, YELLOW_500);
            cr.arc(w * 0.5, h * 0.62, w * 0.4, PI, 2.0 * PI);
            cr.close_path();
            cr.fill().ok();
            set_ink(cr, ink, alpha);
            cr.set_line_width(stroke);
            cr.move_to(w * 0.1, h * 0.62);
            cr.line_to(w * 0.9, h * 0.62);
            cr.stroke().ok();
            cr.arc(w * 0.5, h * 0.62, w * 0.4, PI, 2.0 * PI);
            cr.stroke().ok();
        }
        MotifKind::QuarterCircle => {
            set_yellow(cr, YELLOW_500);
            cr.move_to(w * 0.12, h * 0.88);
            cr.line_to(w * 0.12, h * 0.12);
            cr.arc(w * 0.12, h * 0.88, w * 0.76, -PI / 2.0, 0.0);
            cr.close_path();
            cr.fill().ok();
            set_ink(cr, ink, alpha);
            cr.set_line_width(stroke);
            cr.move_to(w * 0.12, h * 0.88);
            cr.line_to(w * 0.12, h * 0.12);
            cr.arc(w * 0.12, h * 0.88, w * 0.76, -PI / 2.0, 0.0);
            cr.line_to(w * 0.12, h * 0.88);
            cr.stroke().ok();
        }
        MotifKind::Triangle => {
            set_yellow(cr, YELLOW_300);
            cr.move_to(w * 0.5, h * 0.12);
            cr.line_to(w * 0.9, h * 0.84);
            cr.line_to(w * 0.1, h * 0.84);
            cr.close_path();
            cr.fill().ok();
            set_ink(cr, ink, alpha);
            cr.set_line_width(stroke);
            cr.move_to(w * 0.5, h * 0.12);
            cr.line_to(w * 0.9, h * 0.84);
            cr.line_to(w * 0.1, h * 0.84);
            cr.close_path();
            cr.stroke().ok();
            cr.arc(w * 0.5, h * 0.62, w * 0.09, 0.0, 2.0 * PI);
            cr.fill().ok();
        }
        MotifKind::Stripes => {
            cr.rectangle(w * 0.08, h * 0.08, w * 0.84, h * 0.84);
            set_yellow(cr, YELLOW_300);
            cr.fill().ok();
            let _ = cr.save();
            cr.rectangle(w * 0.08, h * 0.08, w * 0.84, h * 0.84);
            cr.clip();
            cr.translate(w * 0.5, h * 0.5);
            cr.rotate(-PI / 4.0);
            let step = w * 0.18;
            let mut x = -w;
            while x < w {
                set_ink(cr, ink, alpha);
                cr.rectangle(x, -h, step * 0.48, h * 2.0);
                cr.fill().ok();
                x += step;
            }
            let _ = cr.restore();
            set_ink(cr, ink, alpha);
            cr.set_line_width(stroke);
            cr.rectangle(w * 0.08, h * 0.08, w * 0.84, h * 0.84);
            cr.stroke().ok();
        }
        MotifKind::Dots => {
            let cols = 4;
            for row in 0..cols {
                for col in 0..cols {
                    let cx = w * (0.18 + col as f64 * 0.64 / 3.0);
                    let cy = h * (0.18 + row as f64 * 0.64 / 3.0);
                    let radius = w * (0.035 + 0.028 * ((row + col) % 3) as f64);
                    if (row + col) % 2 == 0 {
                        set_yellow(cr, YELLOW_500);
                    } else {
                        set_ink(cr, ink, alpha);
                    }
                    cr.arc(cx, cy, radius, 0.0, 2.0 * PI);
                    cr.fill().ok();
                }
            }
        }
        MotifKind::Checker => {
            let cells = 4;
            let cell = w * 0.78 / cells as f64;
            let origin = w * 0.11;
            for row in 0..cells {
                for col in 0..cells {
                    if (row + col) % 2 == 0 {
                        set_yellow(cr, YELLOW_500);
                        cr.rectangle(
                            origin + col as f64 * cell,
                            origin + row as f64 * cell,
                            cell + 0.5,
                            cell + 0.5,
                        );
                        cr.fill().ok();
                    } else {
                        set_ink(cr, ink, alpha);
                        cr.rectangle(
                            origin + col as f64 * cell,
                            origin + row as f64 * cell,
                            cell + 0.5,
                            cell + 0.5,
                        );
                        cr.fill().ok();
                    }
                }
            }
            set_ink(cr, ink, alpha);
            cr.set_line_width(stroke);
            cr.rectangle(origin, origin, cell * cells as f64, cell * cells as f64);
            cr.stroke().ok();
        }
        MotifKind::Zigzag => {
            let points = 5;
            let amp = h * 0.16;
            let top = h * 0.32;
            let bottom = h * 0.68;
            cr.set_line_join(cairo::LineJoin::Miter);
            for (color, offset, line_width) in [(YELLOW_500, 0.0, stroke * 2.3), (ink, 0.0, stroke)]
            {
                if color == ink {
                    set_ink(cr, ink, alpha);
                } else {
                    set_yellow(cr, color);
                }
                cr.set_line_width(line_width);
                cr.move_to(w * 0.1 + offset, h * 0.5);
                for index in 0..points {
                    let x = w * 0.1 + (w * 0.8) * (index as f64 + 0.5) / points as f64 + offset;
                    let y = if index % 2 == 0 {
                        top + amp * 0.2
                    } else {
                        bottom - amp * 0.2
                    };
                    cr.line_to(x, y);
                }
                cr.stroke().ok();
            }
        }
    }
    let _ = cr.restore();
}

/// Cached tile pattern for sidebar and empty-state backgrounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternKind {
    Dots,
    Stripes,
    Checker,
}

/// A widget that paints a cached static texture tile. The tile is rendered
/// once to a tiny Cairo surface; paint only repeats that surface.
pub struct PatternBackground {
    widget: gtk::DrawingArea,
}

impl PatternBackground {
    /// Build a pattern background. `dark` selects ink/yellow colors.
    pub fn new(kind: PatternKind, dark: bool) -> Self {
        let area = gtk::DrawingArea::new();
        let tile = Rc::new(build_tile(kind, dark));
        area.set_draw_func(move |_, cr, width, height| {
            let pattern = cairo::SurfacePattern::create(tile.as_ref());
            pattern.set_extend(cairo::Extend::Repeat);
            let _ = cr.set_source(&pattern);
            cr.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
            cr.fill().ok();
        });
        Self { widget: area }
    }

    /// The underlying widget.
    pub fn widget(&self) -> &gtk::DrawingArea {
        &self.widget
    }
}

fn build_tile(kind: PatternKind, dark: bool) -> cairo::ImageSurface {
    let size = 16i32;
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size)
        .expect("create pattern tile");
    let cr = cairo::Context::new(&surface).expect("pattern tile context");
    cr.set_operator(cairo::Operator::Source);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
    cr.paint().ok();
    cr.set_operator(cairo::Operator::Over);
    let ink = if dark {
        (0.96, 0.96, 0.96)
    } else {
        (10.0 / 255.0, 10.0 / 255.0, 10.0 / 255.0)
    };
    match kind {
        PatternKind::Dots => {
            let radius = if dark { 1.2 } else { 1.0 };
            for (x, y) in [(4.0, 4.0), (12.0, 12.0)] {
                cr.set_source_rgba(ink.0, ink.1, ink.2, 0.22);
                cr.arc(x, y, radius, 0.0, 2.0 * PI);
                cr.fill().ok();
            }
            for (x, y) in [(12.0, 4.0), (4.0, 12.0)] {
                cr.set_source_rgba(YELLOW_500.0, YELLOW_500.1, YELLOW_500.2, 0.7);
                cr.arc(x, y, radius * 0.8, 0.0, 2.0 * PI);
                cr.fill().ok();
            }
        }
        PatternKind::Stripes => {
            cr.set_line_width(2.0);
            for offset in [-16.0, 0.0, 16.0] {
                cr.set_source_rgba(ink.0, ink.1, ink.2, 0.16);
                cr.move_to(offset, 16.0);
                cr.line_to(offset + 16.0, 0.0);
                cr.stroke().ok();
                cr.set_source_rgba(YELLOW_500.0, YELLOW_500.1, YELLOW_500.2, 0.55);
                cr.move_to(offset + 4.0, 16.0);
                cr.line_to(offset + 20.0, 0.0);
                cr.stroke().ok();
            }
        }
        PatternKind::Checker => {
            let (ink_alpha, yellow_alpha) = if dark { (0.08, 0.20) } else { (0.12, 0.45) };
            cr.set_source_rgba(ink.0, ink.1, ink.2, ink_alpha);
            cr.rectangle(0.0, 0.0, 8.0, 8.0);
            cr.rectangle(8.0, 8.0, 8.0, 8.0);
            cr.fill().ok();
            cr.set_source_rgba(YELLOW_500.0, YELLOW_500.1, YELLOW_500.2, yellow_alpha);
            cr.rectangle(8.0, 0.0, 8.0, 8.0);
            cr.rectangle(0.0, 8.0, 8.0, 8.0);
            cr.fill().ok();
        }
    }
    surface.flush();
    surface
}

/// Convenience: list motif kinds with labels for docs and boards.
pub fn motif_names() -> Vec<&'static str> {
    MotifKind::ALL.iter().map(|kind| kind.label()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motif_set_has_eight_unique_kinds() {
        let names = motif_names();
        assert_eq!(names.len(), 8);
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 8);
    }

    #[test]
    fn categories_map_to_motifs() {
        for category in ToolCategory::all() {
            let _ = MotifKind::for_category(*category);
        }
    }
}
