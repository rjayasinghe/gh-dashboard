use chrono::{DateTime, Utc};
use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState, Wrap};

use super::list::{block, review_color, state_color, title_line};
use super::util::relative_time;
use crate::app::{App, Pane};
use crate::markdown::{self, MdStyles};
use crate::model::DashboardItem;
use crate::theme::Theme;

const LABEL_WIDTH: usize = 9;

fn meta_row(theme: &Theme, label: &str, value: Vec<Span<'static>>) -> Line<'static> {
    let mut spans = vec![Span::styled(
        format!("{label:>LABEL_WIDTH$}  "),
        theme.muted_style(),
    )];
    spans.extend(value);
    Line::from(spans)
}

fn plain(theme: &Theme, v: impl Into<String>) -> Vec<Span<'static>> {
    vec![Span::styled(v.into(), Style::default().fg(theme.fg))]
}

pub fn detail_lines(
    item: &DashboardItem,
    theme: &Theme,
    width: usize,
    now: DateTime<Utc>,
) -> Vec<Line<'static>> {
    let bold = Modifier::BOLD;
    let mut out: Vec<Line<'static>> = Vec::new();

    let mut head = vec![Span::styled(
        format!("#{}", item.number),
        Style::default().fg(theme.muted).add_modifier(bold),
    )];
    if item.is_draft {
        head.push(Span::styled(
            "  [DRAFT]",
            Style::default().fg(theme.draft).add_modifier(bold),
        ));
    }
    head.push(Span::styled(
        format!("  [{}]", item.state.label()),
        Style::default()
            .fg(state_color(theme, item.state))
            .add_modifier(bold),
    ));
    out.push(Line::from(head));
    out.push(Line::styled(
        item.title.clone(),
        Style::default().fg(theme.fg).add_modifier(bold),
    ));
    out.push(Line::styled(
        item.url.clone(),
        Style::default()
            .fg(theme.link)
            .add_modifier(Modifier::UNDERLINED),
    ));
    out.push(Line::default());

    out.push(meta_row(theme, "Repo", plain(theme, item.repo.clone())));
    out.push(meta_row(theme, "Host", plain(theme, item.display_host())));
    out.push(meta_row(theme, "Author", plain(theme, item.author.clone())));
    out.push(meta_row(
        theme,
        "Opened",
        plain(
            theme,
            format!(
                "{} ({})",
                relative_time(item.created_at, now),
                item.created_at.format("%Y-%m-%d")
            ),
        ),
    ));
    out.push(meta_row(
        theme,
        "Updated",
        plain(theme, relative_time(item.updated_at, now)),
    ));
    if item.section.is_pr_section() {
        out.push(meta_row(
            theme,
            "Draft",
            plain(theme, if item.is_draft { "Yes" } else { "No" }),
        ));
        if let Some(r) = item.review_status {
            out.push(meta_row(
                theme,
                "Reviews",
                vec![
                    Span::styled(
                        format!("{} ", r.badge()),
                        Style::default().fg(review_color(theme, r)),
                    ),
                    Span::styled(r.label().to_string(), Style::default().fg(theme.fg)),
                ],
            ));
        }
    }

    if !item.labels.is_empty() {
        out.push(Line::default());
        let mut spans = vec![Span::styled(
            format!("{:>LABEL_WIDTH$}  ", "Labels"),
            theme.muted_style(),
        )];
        for (i, label) in item.labels.iter().enumerate() {
            if i > 0 {
                spans.push(Span::raw(" "));
            }
            spans.push(Span::styled(
                format!(" {label} "),
                Style::default().fg(theme.label_fg).bg(theme.label_bg),
            ));
        }
        out.push(Line::from(spans));
    }

    let md = MdStyles::from_theme(theme);
    let rule = || Line::styled("─".repeat(width.max(1)), theme.subtle_style());

    if !item.body.trim().is_empty() {
        out.push(Line::default());
        out.push(rule());
        out.push(Line::default());
        out.extend(markdown::render(&item.body, md));
    }

    if !item.comments.is_empty() {
        out.push(Line::default());
        out.push(rule());
        out.push(Line::styled(
            format!("Comments ({})", item.comments.len()),
            Style::default().fg(theme.fg).add_modifier(bold),
        ));
        for c in &item.comments {
            out.push(Line::default());
            out.push(Line::from(vec![
                Span::styled(
                    format!(
                        "▌ {}",
                        if c.author.is_empty() {
                            "ghost"
                        } else {
                            &c.author
                        }
                    ),
                    Style::default().fg(theme.comment_author).add_modifier(bold),
                ),
                Span::styled(
                    format!("  {}", relative_time(c.created_at, now)),
                    theme.subtle_style(),
                ),
            ]));
            for mut line in markdown::render(&c.body, md) {
                line.spans
                    .insert(0, Span::styled("│ ", theme.subtle_style()));
                out.push(line);
            }
        }
    }
    out
}

pub fn render(frame: &mut Frame, area: Rect, app: &mut App, now: DateTime<Utc>) {
    let focused = app.focus == Pane::Detail;
    let theme = app.theme.clone();
    let block = block(
        &theme,
        title_line(&theme, "Detail".to_string(), focused),
        focused,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let Some(item) = app.selected_item() else {
        app.detail_max_scroll = 0;
        app.detail_scroll = 0;
        let text = Text::from(vec![
            Line::styled("No Selection", Style::default().fg(theme.fg)),
            Line::styled("Select an item to view details.", theme.muted_style()),
        ]);
        let h = 2.min(inner.height);
        let y = inner.y + inner.height.saturating_sub(h) / 2;
        frame.render_widget(
            Paragraph::new(text)
                .alignment(Alignment::Center)
                .style(theme.base()),
            Rect::new(inner.x, y, inner.width, h),
        );
        return;
    };

    // Leave a column for the scrollbar.
    let text_area = Rect {
        width: inner.width.saturating_sub(1),
        ..inner
    };
    let lines = detail_lines(item, &theme, text_area.width as usize, now);
    let paragraph = Paragraph::new(Text::from(lines))
        .wrap(Wrap { trim: false })
        .style(theme.base());
    let total = paragraph.line_count(text_area.width);

    app.detail_page = inner.height.saturating_sub(1).max(1);
    app.detail_max_scroll = total
        .saturating_sub(inner.height as usize)
        .min(u16::MAX as usize) as u16;
    app.detail_scroll = app.detail_scroll.min(app.detail_max_scroll);

    frame.render_widget(paragraph.scroll((app.detail_scroll, 0)), text_area);

    if total > inner.height as usize {
        let mut state = ScrollbarState::new(app.detail_max_scroll as usize + 1)
            .position(app.detail_scroll as usize);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .style(theme.subtle_style()),
            inner,
            &mut state,
        );
    }
}
