use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::theme::Theme;

#[derive(Debug, Clone, Copy)]
pub struct MdStyles {
    pub heading: Style,
    pub code: Style,
    pub link: Style,
    pub quote: Style,
    pub rule: Style,
}

impl MdStyles {
    pub fn from_theme(t: &Theme) -> Self {
        Self {
            heading: Style::default().fg(t.heading).add_modifier(Modifier::BOLD),
            code: Style::default().fg(t.code),
            link: Style::default()
                .fg(t.link)
                .add_modifier(Modifier::UNDERLINED),
            quote: Style::default().fg(t.subtle),
            rule: Style::default().fg(t.subtle),
        }
    }
}

struct ListCtx {
    next: Option<u64>,
}

struct Renderer {
    styles: MdStyles,
    lines: Vec<Line<'static>>,
    spans: Vec<Span<'static>>,
    style_stack: Vec<Style>,
    lists: Vec<ListCtx>,
    item_marker: Option<String>,
    quote_depth: usize,
    in_code_block: bool,
    in_html_comment: bool,
}

impl Renderer {
    fn new(styles: MdStyles) -> Self {
        Self {
            styles,
            lines: Vec::new(),
            spans: Vec::new(),
            style_stack: Vec::new(),
            lists: Vec::new(),
            item_marker: None,
            quote_depth: 0,
            in_code_block: false,
            in_html_comment: false,
        }
    }

    fn style(&self) -> Style {
        self.style_stack
            .iter()
            .fold(Style::default(), |acc, s| acc.patch(*s))
    }

    fn prefix(&mut self) -> Vec<Span<'static>> {
        let mut out = Vec::new();
        for _ in 0..self.quote_depth {
            out.push(Span::styled("▎ ", self.styles.quote));
        }
        if !self.lists.is_empty() {
            let depth = self.lists.len();
            let indent = "  ".repeat(depth.saturating_sub(1));
            match self.item_marker.take() {
                Some(m) => out.push(Span::raw(format!("{indent}{m}"))),
                None => out.push(Span::raw(format!("{indent}  "))),
            }
        }
        out
    }

    fn push_span(&mut self, span: Span<'static>) {
        if self.spans.is_empty() {
            let prefix = self.prefix();
            self.spans.extend(prefix);
        }
        self.spans.push(span);
    }

    fn text(&mut self, t: &str) {
        let style = self.style();
        self.push_span(Span::styled(t.to_string(), style));
    }

    fn flush(&mut self) {
        if !self.spans.is_empty() {
            self.lines.push(Line::from(std::mem::take(&mut self.spans)));
        }
    }

    fn blank(&mut self) {
        self.flush();
        if self.lists.is_empty()
            && !self
                .lines
                .last()
                .is_some_and(|l| l.spans.iter().all(|s| s.content.is_empty()))
        {
            self.lines.push(Line::default());
        }
    }

    fn code_text(&mut self, t: &str) {
        for raw in t.trim_end_matches('\n').split('\n') {
            self.flush();
            let mut spans = self.prefix();
            spans.push(Span::styled(format!("  {raw}"), self.styles.code));
            self.lines.push(Line::from(spans));
        }
    }

    fn html(&mut self, h: &str) {
        let t = h.trim();
        if self.in_html_comment {
            if t.contains("-->") {
                self.in_html_comment = false;
            }
            return;
        }
        if t.starts_with("<!--") {
            if !t.contains("-->") {
                self.in_html_comment = true;
            }
            return;
        }
        if t.is_empty() {
            return;
        }
        self.push_span(Span::styled(t.to_string(), self.styles.quote));
    }

    fn event(&mut self, ev: Event<'_>) {
        match ev {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(t) => {
                if self.in_code_block {
                    self.code_text(&t);
                } else {
                    self.text(&t);
                }
            }
            Event::Code(c) => {
                let style = self.styles.code;
                self.push_span(Span::styled(c.to_string(), style));
            }
            Event::SoftBreak => self.text(" "),
            Event::HardBreak => self.flush(),
            Event::Html(h) | Event::InlineHtml(h) => self.html(&h),
            Event::Rule => {
                self.flush();
                self.lines
                    .push(Line::styled("─".repeat(24), self.styles.rule));
                self.blank();
            }
            Event::TaskListMarker(done) => {
                let m = if done { "[x] " } else { "[ ] " };
                self.push_span(Span::styled(m, self.styles.code));
            }
            Event::FootnoteReference(n) => self.text(&format!("[^{n}]")),
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph => {}
            Tag::Heading { .. } => {
                self.flush();
                self.style_stack.push(self.styles.heading);
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.quote_depth += 1;
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                self.in_code_block = true;
                if let CodeBlockKind::Fenced(lang) = kind
                    && !lang.is_empty()
                {
                    let mut spans = self.prefix();
                    spans.push(Span::styled(format!("  ┌ {lang}"), self.styles.quote));
                    self.lines.push(Line::from(spans));
                }
            }
            Tag::List(start) => {
                self.flush();
                self.lists.push(ListCtx { next: start });
            }
            Tag::Item => {
                self.flush();
                let marker = match self.lists.last_mut() {
                    Some(ListCtx { next: Some(n) }) => {
                        let m = format!("{n}. ");
                        *n += 1;
                        m
                    }
                    _ => "• ".to_string(),
                };
                self.item_marker = Some(marker);
            }
            Tag::Emphasis => self
                .style_stack
                .push(Style::default().add_modifier(Modifier::ITALIC)),
            Tag::Strong => self
                .style_stack
                .push(Style::default().add_modifier(Modifier::BOLD)),
            Tag::Strikethrough => self
                .style_stack
                .push(Style::default().add_modifier(Modifier::CROSSED_OUT)),
            Tag::Link { .. } => self.style_stack.push(self.styles.link),
            Tag::Image { .. } => {
                self.push_span(Span::styled("[image: ", self.styles.quote));
                self.style_stack.push(self.styles.quote);
            }
            Tag::Table(_) | Tag::TableHead | Tag::TableRow => self.flush(),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.blank(),
            TagEnd::Heading(_) => {
                self.style_stack.pop();
                self.blank();
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote_depth = self.quote_depth.saturating_sub(1);
                self.blank();
            }
            TagEnd::CodeBlock => {
                self.in_code_block = false;
                self.blank();
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
                self.blank();
            }
            TagEnd::Item => self.flush(),
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
                self.style_stack.pop();
            }
            TagEnd::Image => {
                self.style_stack.pop();
                self.push_span(Span::styled("]", self.styles.quote));
            }
            TagEnd::TableCell => {
                self.push_span(Span::styled(" │ ", self.styles.rule));
            }
            TagEnd::TableHead | TagEnd::TableRow => self.flush(),
            TagEnd::Table => self.blank(),
            _ => {}
        }
    }

    fn finish(mut self) -> Vec<Line<'static>> {
        self.flush();
        while self
            .lines
            .last()
            .is_some_and(|l| l.spans.iter().all(|s| s.content.trim().is_empty()))
        {
            self.lines.pop();
        }
        self.lines
    }
}

/// Renders GitHub-flavoured markdown to styled terminal lines (no wrapping; the caller wraps).
pub fn render(src: &str, styles: MdStyles) -> Vec<Line<'static>> {
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    let mut r = Renderer::new(styles);
    for ev in Parser::new_ext(src, opts) {
        r.event(ev);
    }
    r.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(src: &str) -> Vec<String> {
        render(src, MdStyles::from_theme(&Theme::default_ansi()))
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn paragraphs_are_separated_by_blank_lines() {
        assert_eq!(plain("one\ntwo\n\nthree"), vec!["one two", "", "three"]);
    }

    #[test]
    fn headings_lists_and_code() {
        let out = plain("# Title\n\n- a\n- b\n\n1. x\n2. y\n\n```rust\nlet a = 1;\n```\n");
        assert_eq!(
            out,
            vec![
                "Title",
                "",
                "• a",
                "• b",
                "",
                "1. x",
                "2. y",
                "",
                "  ┌ rust",
                "  let a = 1;",
            ]
        );
    }

    #[test]
    fn nested_lists_indent() {
        assert_eq!(plain("- a\n  - b\n"), vec!["• a", "  • b"]);
    }

    #[test]
    fn html_comments_are_dropped() {
        assert_eq!(
            plain("<!-- hidden\nstill hidden -->\n\nshown"),
            vec!["shown"]
        );
        assert_eq!(plain("a <!-- x --> b"), vec!["a  b"]);
    }

    #[test]
    fn task_lists_quotes_and_links() {
        assert_eq!(
            plain("- [x] done\n- [ ] todo\n\n> quoted [l](http://x)"),
            vec!["• [x] done", "• [ ] todo", "", "▎ quoted l"]
        );
    }

    #[test]
    fn tables_render_cells_in_rows() {
        let out = plain("|a|b|\n|-|-|\n|1|2|\n");
        assert_eq!(out, vec!["a │ b │ ", "1 │ 2 │ "]);
    }

    #[test]
    fn empty_input_is_empty() {
        assert!(plain("").is_empty());
        assert!(plain("   \n\n").is_empty());
    }
}
