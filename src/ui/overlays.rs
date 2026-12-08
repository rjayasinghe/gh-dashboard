use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Clear, List, ListItem, Paragraph};

use super::list::block;
use super::util::{centered_rect, truncate};
use crate::app::App;
use crate::theme::Theme;

pub fn render_search(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    let Some(search) = app.search.clone() else {
        return;
    };
    let results: Vec<(String, String, String)> = app
        .search_results()
        .iter()
        .map(|i| {
            (
                format!("{} #{}  {}", i.section.icon(), i.number, i.title),
                i.repo.clone(),
                i.section.label().to_string(),
            )
        })
        .collect();

    let width = area.width.saturating_sub(8).clamp(20, 90);
    let visible_rows = (results.len() * 2).min(16) as u16;
    let body_rows = if results.is_empty() { 1 } else { visible_rows };
    let height = (1 + 1 + body_rows + 2).min(area.height);
    let rect = centered_rect(width, height, area);

    frame.render_widget(Clear, rect);
    let title = Line::from(Span::styled(
        " Search ",
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    ));
    let b = block(&theme, title, true);
    let inner = b.inner(rect);
    frame.render_widget(b, rect);

    let [input_area, sep_area, list_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(inner);

    let prompt = "› ";
    let input = if search.query.is_empty() {
        Line::from(vec![
            Span::styled(prompt, Style::default().fg(theme.accent)),
            Span::styled("Search items…", theme.subtle_style()),
        ])
    } else {
        Line::from(vec![
            Span::styled(prompt, Style::default().fg(theme.accent)),
            Span::styled(search.query.clone(), Style::default().fg(theme.fg)),
        ])
    };
    frame.render_widget(Paragraph::new(input).style(theme.base()), input_area);
    let cursor_x = input_area.x
        + (prompt.chars().count() + search.query.chars().count()).min(input_area.width as usize - 1)
            as u16;
    frame.set_cursor_position((cursor_x, input_area.y));

    frame.render_widget(
        Paragraph::new(Line::styled(
            "─".repeat(sep_area.width as usize),
            theme.subtle_style(),
        ))
        .style(theme.base()),
        sep_area,
    );

    if results.is_empty() {
        let msg = if search.query.trim().is_empty() {
            "Type to search title, repo, author, number or label"
        } else {
            "No results"
        };
        frame.render_widget(
            Paragraph::new(Line::styled(msg, theme.subtle_style())).style(theme.base()),
            list_area,
        );
        return;
    }

    let w = list_area.width as usize;
    let rows: Vec<ListItem<'static>> = results
        .into_iter()
        .map(|(title, repo, section)| {
            ListItem::new(Text::from(vec![
                Line::styled(truncate(&title, w), Style::default().fg(theme.fg)),
                Line::from(vec![
                    Span::raw("  "),
                    Span::styled(truncate(&repo, w.saturating_sub(4)), theme.muted_style()),
                    Span::styled(format!("  {section}"), theme.subtle_style()),
                ]),
            ]))
        })
        .collect();
    app.search_state.select(search.highlighted);
    frame.render_stateful_widget(
        List::new(rows).highlight_style(theme.selection()),
        list_area,
        &mut app.search_state,
    );
}

const HELP: &[(&str, &str)] = &[
    (
        "j / k, ↓ / ↑",
        "Move selection (or scroll / change section by focus)",
    ),
    ("g / G", "Jump to first / last"),
    ("h / l, ← / →", "Focus previous / next pane"),
    ("Tab / Shift-Tab", "Next / previous section"),
    ("1 – 5", "Jump to section"),
    ("PgUp / PgDn", "Scroll detail"),
    ("Ctrl-u / Ctrl-d", "Scroll detail half a page"),
    ("o / Enter", "Open item in browser"),
    ("/ or Ctrl-f", "Search all items"),
    ("r / F5", "Refresh all hosts"),
    ("T", "Cycle built-in theme"),
    ("?", "Toggle this help"),
    ("q / Ctrl-c", "Quit"),
];

pub fn render_help(frame: &mut Frame, area: Rect, theme: &Theme) {
    let height = HELP.len() as u16 + 6;
    let rect = centered_rect(72, height, area);
    frame.render_widget(Clear, rect);
    let title = Line::from(Span::styled(
        " Help ",
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    ));
    let b = block(theme, title, true);
    let inner = b.inner(rect);
    frame.render_widget(b, rect);

    let mut lines: Vec<Line<'static>> = HELP
        .iter()
        .map(|(k, d)| {
            Line::from(vec![
                Span::styled(
                    format!("{k:<18}"),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(d.to_string(), Style::default().fg(theme.fg)),
            ])
        })
        .collect();
    lines.push(Line::default());
    lines.push(Line::styled(
        format!("Theme: {}  (set [tui] theme in config.toml)", theme.name),
        theme.muted_style(),
    ));
    lines.push(Line::styled("Press any key to close", theme.subtle_style()));
    frame.render_widget(Paragraph::new(Text::from(lines)).style(theme.base()), inner);
}
