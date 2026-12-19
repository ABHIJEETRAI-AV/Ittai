//! Markdown styling spans shared by Quick Notes and Text Toolbox. Uses
//! `pulldown-cmark` and returns byte ranges with styles; the UI layer applies
//! native GtkTextTag styles, so no webview is needed.

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag};

/// Style applied to a Markdown range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownStyle {
    /// Heading level 1 to 6.
    Heading(u8),
    /// Strong emphasis.
    Bold,
    /// Emphasis.
    Italic,
    /// Inline code.
    Code,
    /// Fenced or indented code block.
    CodeBlock,
    /// Link text.
    Link,
    /// Block quote.
    Quote,
}

/// A byte range in the source with one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownSpan {
    /// Start byte offset in the source.
    pub start: usize,
    /// End byte offset in the source.
    pub end: usize,
    /// Style for this range.
    pub style: MarkdownStyle,
}

fn heading_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// Parse Markdown and return styled byte ranges, in document order.
pub fn styled_spans(source: &str) -> Vec<MarkdownSpan> {
    let mut spans = Vec::new();
    let mut stack: Vec<(Option<MarkdownStyle>, usize)> = Vec::new();
    let mut options = Options::empty();
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_TASKLISTS);

    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                let style = match tag {
                    Tag::Heading { level, .. } => {
                        Some(MarkdownStyle::Heading(heading_number(level)))
                    }
                    Tag::Strong => Some(MarkdownStyle::Bold),
                    Tag::Emphasis => Some(MarkdownStyle::Italic),
                    Tag::CodeBlock(..) => Some(MarkdownStyle::CodeBlock),
                    Tag::BlockQuote(..) => Some(MarkdownStyle::Quote),
                    Tag::Link { .. } => Some(MarkdownStyle::Link),
                    _ => None,
                };
                stack.push((style, range.start));
            }
            Event::End(_) => {
                if let Some((Some(style), start)) = stack.pop() {
                    let end = range.end.max(start);
                    if end > start && end <= source.len() {
                        spans.push(MarkdownSpan { start, end, style });
                    }
                }
            }
            Event::Code(_) if range.end > range.start && range.end <= source.len() => {
                spans.push(MarkdownSpan {
                    start: range.start,
                    end: range.end,
                    style: MarkdownStyle::Code,
                });
            }
            _ => {}
        }
    }
    spans.sort_by_key(|span| (span.start, span.end));
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles_at(source: &str, needle: &str) -> Vec<MarkdownStyle> {
        let position = source.find(needle).unwrap();
        styled_spans(source)
            .into_iter()
            .filter(|span| span.start <= position && position < span.end)
            .map(|span| span.style)
            .collect()
    }

    #[test]
    fn extracts_heading_bold_italic_and_code_spans() {
        let source = "# Title\n\nSome **bold** and *italic* and `code`.\n";
        assert!(styles_at(source, "Title").contains(&MarkdownStyle::Heading(1)));
        assert!(styles_at(source, "bold").contains(&MarkdownStyle::Bold));
        assert!(styles_at(source, "italic").contains(&MarkdownStyle::Italic));
        assert!(styles_at(source, "code").contains(&MarkdownStyle::Code));
    }

    #[test]
    fn handles_links_quotes_and_plain_text_without_panics() {
        let source = "> quote\n\n[link](https://example.com)\n\nplain";
        assert!(styles_at(source, "quote").contains(&MarkdownStyle::Quote));
        assert!(styles_at(source, "link").contains(&MarkdownStyle::Link));
        assert!(styles_at(source, "plain").is_empty());
        assert!(styled_spans("").is_empty());
        assert!(styled_spans("***").is_empty());
        // Every span is inside the source and ordered.
        let spans = styled_spans(source);
        for span in &spans {
            assert!(span.start <= span.end && span.end <= source.len());
        }
        assert!(spans.windows(2).all(|pair| pair[0].start <= pair[1].start));
    }
}
