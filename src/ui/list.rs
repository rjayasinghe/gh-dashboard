use chrono::{DateTime, Utc};
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, List, ListItem, Paragraph, Wrap};

use super::util::{relative_time, split_line};
use crate::app::{App, Pane};
use crate::model::{DashboardItem, IssueState, ReviewStatus};
use crate::theme::Theme;

pub const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn block<'a>(theme: &Theme, title: Line<'a>, focused: bool) -> Block<'a> {
    Block::bordered()
        .border_type(if focused {
            BorderType::Thick
        } else {
            BorderType::Rounded
        })
        .border_style(theme.border_style(focused))
        .title(title)
        .style(theme.base())
}

pub fn title_line<'a>(theme: &Theme, text: String, focused: bool) -> Line<'a> {
    let style = if focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        theme.muted_style()
    };
    Line::from(Span::styled(format!(" {text} "), style))
}

pub fn review_color(theme: &Theme, s: ReviewStatus) -> ratatui::style::Color {
    match s {
        ReviewStatus::Approved => theme.review_approved,
        ReviewStatus::ChangesRequested => theme.review_changes,
        ReviewStatus::Pending => theme.review_pending,
    }
}

pub fn state_color(theme: &Theme, s: IssueState) -> ratatui::style::Color {
    match s {
        IssueState::Open => theme.state_open,
        IssueState::Closed => theme.state_closed,
        IssueState::Merged => theme.state_merged,
    }
}

fn row_lines(
    item: &DashboardItem,
    flagged: bool,
    theme: &Theme,
    width: usize,
    now: DateTime<Utc>,
) -> Vec<Line<'static>> {
    let mut left = vec![
        if flagged {
            Span::styled("● ", Style::default().fg(theme.flag))
        } else {
            Span::raw("  ")
        },
        Span::styled(format!("#{} ", item.number), theme.muted_style()),
    ];
    if item.is_draft {
        left.push(Span::styled(
            "[draft] ",
            Style::default()
                .fg(theme.draft)
                .add_modifier(Modifier::BOLD),
        ));
    }
    let title_style = if flagged {
        Style::default().fg(theme.fg).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.fg)
    };
    left.push(Span::styled(item.title.clone(), title_style));

    let mut right = Vec::new();
    if let Some(r) = item.review_status {
        right.push(Span::styled(
            r.badge().to_string(),
            Style::default().fg(review_color(theme, r)),
        ));
    }
    if item.state != IssueState::Open {
        if !right.is_empty() {
            right.push(Span::raw(" "));
        }
        right.push(Span::styled(
            item.state.label().to_string(),
            Style::default().fg(state_color(theme, item.state)),
        ));
    }

    let mut left2 = vec![
        Span::raw("  "),
        Span::styled(item.repo.clone(), theme.muted_style()),
    ];
    if !item.labels.is_empty() {
        left2.push(Span::styled(
            format!("  {}", item.labels.join(", ")),
            theme.subtle_style(),
        ));
    }
    let right2 = vec![Span::styled(
        relative_time(item.updated_at, now),
        theme.subtle_style(),
    )];

    vec![
        split_line(left, right, width),
        split_line(left2, right2, width),
    ]
}

fn message(frame: &mut Frame, area: Rect, theme: &Theme, lines: Vec<Line<'static>>) {
    let height = lines.len() as u16;
    let [_, mid, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(height.max(1)),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true })
            .style(theme.base()),
        mid,
    );
}

pub fn render(frame: &mut Frame, area: Rect, app: &mut App, now: DateTime<Utc>) {
    let focused = app.focus == Pane::List;
    let count = app.flat_visible_items().len();
    let title = title_line(
        &app.theme,
        format!("{} ({count})", app.section.label()),
        focused,
    );
    let block = block(&app.theme, title, focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let theme = app.theme.clone();

    if let Some(err) = app.config_error.clone() {
        let mut lines = vec![Line::styled(
            "Configuration Error",
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        )];
        lines.push(Line::default());
        lines.extend(
            err.lines()
                .map(|l| Line::styled(l.to_string(), theme.muted_style())),
        );
        message(frame, inner, &theme, lines);
        return;
    }

    let groups = app.grouped_by_host();
    if groups.is_empty() {
        let lines = if app.is_loading && app.items.is_empty() {
            vec![Line::styled(
                format!("{} Loading…", SPINNER[app.tick % SPINNER.len()]),
                theme.muted_style(),
            )]
        } else {
            vec![
                Line::styled("No items", Style::default().fg(theme.fg)),
                Line::styled(
                    format!("No {} found.", app.section.label().to_lowercase()),
                    theme.muted_style(),
                ),
            ]
        };
        message(frame, inner, &theme, lines);
        return;
    }

    let width = inner.width as usize;
    let mut rows: Vec<ListItem<'static>> = Vec::new();
    let mut selected_row = None;
    for (host, items) in &groups {
        rows.push(ListItem::new(Line::from(vec![
            Span::styled(
                format!("▾ {host}"),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("  {}", items.len()), theme.subtle_style()),
        ])));
        for item in items {
            if app.selected_id.as_deref() == Some(item.id.as_str()) {
                selected_row = Some(rows.len());
            }
            let flagged = app.flagged.contains(&item.id);
            rows.push(ListItem::new(Text::from(row_lines(
                item, flagged, &theme, width, now,
            ))));
        }
    }
    drop(groups);

    app.list_state.select(selected_row);
    let list = List::new(rows).highlight_style(theme.selection());
    frame.render_stateful_widget(list, inner, &mut app.list_state);
}
