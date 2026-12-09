pub mod detail;
pub mod list;
pub mod overlays;
pub mod util;

use chrono::{DateTime, Utc};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, List, ListItem, Paragraph, Wrap};

use crate::app::{App, Pane};
use list::{SPINNER, block, title_line};
use util::{relative_time, split_line};

const NARROW_WIDTH: u16 = 90;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let now = Utc::now();
    let area = frame.area();
    frame.render_widget(Block::default().style(app.theme.base()), area);

    let [main, footer] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(area);

    if area.width < NARROW_WIDTH {
        let [side, content] =
            Layout::horizontal([Constraint::Length(20), Constraint::Fill(1)]).areas(main);
        render_sidebar(frame, side, app, now);
        if app.focus == Pane::Detail {
            detail::render(frame, content, app, now);
        } else {
            list::render(frame, content, app, now);
        }
    } else {
        let [side, items, det] = Layout::horizontal([
            Constraint::Length(26),
            Constraint::Fill(5),
            Constraint::Fill(6),
        ])
        .areas(main);
        render_sidebar(frame, side, app, now);
        list::render(frame, items, app, now);
        detail::render(frame, det, app, now);
    }

    render_footer(frame, footer, app);

    if app.search.is_some() {
        overlays::render_search(frame, area, app);
    } else if app.show_help {
        overlays::render_help(frame, area, &app.theme);
    }
}

fn render_sidebar(frame: &mut Frame, area: Rect, app: &mut App, now: DateTime<Utc>) {
    let focused = app.focus == Pane::Sidebar;
    let theme = app.theme.clone();
    let block = block(
        &theme,
        title_line(&theme, "Dashboard".to_string(), focused),
        focused,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut status: Vec<Line<'static>> = Vec::new();
    if let Some(e) = &app.config_error {
        let first = e.lines().next().unwrap_or(e).to_string();
        status.push(Line::styled(
            format!("⚠ {first}"),
            Style::default().fg(theme.error),
        ));
    }
    for (host, err) in &app.errors_by_host {
        status.push(Line::styled(
            format!("✖ {host}: {err}"),
            Style::default().fg(theme.error),
        ));
    }
    for w in &app.warnings {
        status.push(Line::styled(
            format!("! {w}"),
            Style::default().fg(theme.warning),
        ));
    }
    if let Some(t) = app.last_fetch {
        status.push(Line::styled(
            format!("Updated {}", relative_time(t, now)),
            theme.subtle_style(),
        ));
    }
    let paragraph = Paragraph::new(Text::from(status))
        .wrap(Wrap { trim: true })
        .style(theme.base());
    let wanted = paragraph.line_count(inner.width) as u16;
    let status_h = wanted.min(inner.height / 2);

    let [list_area, status_area] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(status_h)]).areas(inner);

    let width = list_area.width as usize;
    let rows: Vec<ListItem<'static>> = app
        .visible_sections()
        .into_iter()
        .map(|s| {
            let active = s == app.section;
            let label_style = if active {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.fg)
            };
            let left = vec![
                Span::styled(
                    if active { "▸ " } else { "  " },
                    Style::default().fg(theme.accent),
                ),
                Span::styled(format!("{} ", s.icon()), theme.muted_style()),
                Span::styled(s.label().to_string(), label_style),
            ];
            let right = vec![Span::styled(
                app.section_count(s).to_string(),
                theme.subtle_style(),
            )];
            ListItem::new(split_line(left, right, width))
        })
        .collect();
    let list = List::new(rows);
    let sections = app.visible_sections();
    let mut state = ratatui::widgets::ListState::default();
    state.select(sections.iter().position(|s| *s == app.section));
    let list = if focused {
        list.highlight_style(theme.selection())
    } else {
        list
    };
    frame.render_stateful_widget(list, list_area, &mut state);

    if status_h > 0 {
        frame.render_widget(paragraph.scroll((0, 0)), status_area);
    }
}

fn render_footer(frame: &mut Frame, area: Rect, app: &App) {
    let theme = &app.theme;
    let key = |k: &str| Span::styled(k.to_string(), Style::default().fg(theme.accent));
    let desc = |d: &str| Span::styled(d.to_string(), theme.muted_style());
    let sep = || Span::styled("  ", theme.subtle_style());

    let left = vec![
        Span::raw(" "),
        key("j/k"),
        desc(" move"),
        sep(),
        key("h/l"),
        desc(" pane"),
        sep(),
        key("tab"),
        desc(" section"),
        sep(),
        key("o"),
        desc(" open"),
        sep(),
        key("/"),
        desc(" search"),
        sep(),
        key("r"),
        desc(" refresh"),
        sep(),
        key("T"),
        desc(" theme"),
        sep(),
        key("?"),
        desc(" help"),
        sep(),
        key("q"),
        desc(" quit"),
    ];
    let right = if app.is_loading {
        vec![Span::styled(
            format!("{} Refreshing ", SPINNER[app.tick % SPINNER.len()]),
            Style::default().fg(theme.accent),
        )]
    } else {
        vec![Span::styled(
            format!("{} ", theme.name),
            theme.subtle_style(),
        )]
    };
    frame.render_widget(
        Paragraph::new(split_line(left, right, area.width as usize)).style(theme.base()),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;
    use crate::model::{ItemComment, ReviewStatus, Section, testing::item};
    use crate::theme::Theme;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;

    fn app(items: Vec<crate::model::DashboardItem>) -> App {
        let cfg = config::parse("[github]\nhosts=[\"github.com\"]\n", "t").unwrap();
        let mut app = App::new(Ok(cfg), Theme::default_ansi(), vec![]);
        app.items = items;
        app.normalize();
        app
    }

    fn render(app: &mut App, w: u16, h: u16) -> Terminal<TestBackend> {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        t
    }

    fn screen(t: &Terminal<TestBackend>) -> String {
        let buf = t.backend().buffer();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn pr() -> crate::model::DashboardItem {
        let mut i = item("a", Section::MyPrs);
        i.number = 123;
        i.title = "Fix the frobnicator".into();
        i.is_draft = true;
        i.review_status = Some(ReviewStatus::Approved);
        i.labels = vec!["bug".into(), "ui".into()];
        i.body = "Some **bold** body\n\n- one\n- two".into();
        i.comments = vec![ItemComment {
            id: "c1".into(),
            author: "bob".into(),
            body: "looks good".into(),
            created_at: i.created_at,
        }];
        i
    }

    #[test]
    fn renders_three_panes() {
        let mut a = app(vec![pr()]);
        let t = render(&mut a, 140, 32);
        let s = screen(&t);
        for needle in [
            "Dashboard",
            "My PRs",
            "Review Needed",
            "Issues",
            "▾ github.com",
            "#123",
            "[draft]",
            "Fix the frobnicator",
            "acme/app",
            "bug, ui",
            "✔",
            "Detail",
            "[DRAFT]",
            "Reviews",
            "Approved",
            "Some bold body",
            "• one",
            "Comments (1)",
            "bob",
            "looks good",
        ] {
            assert!(s.contains(needle), "missing {needle:?} in:\n{s}");
        }
        assert!(
            !s.contains("Issue queue"),
            "optional section must be hidden"
        );
    }

    #[test]
    fn empty_and_loading_states() {
        let mut a = app(vec![]);
        let s = screen(&render(&mut a, 120, 24));
        assert!(s.contains("No items"), "{s}");
        assert!(s.contains("No Selection"), "{s}");
        a.is_loading = true;
        let s = screen(&render(&mut a, 120, 24));
        assert!(s.contains("Loading…") && s.contains("Refreshing"), "{s}");
    }

    #[test]
    fn config_error_is_shown() {
        let mut a = App::new(
            Err("Config file not found at /x".into()),
            Theme::default_ansi(),
            vec![],
        );
        let s = screen(&render(&mut a, 120, 24));
        assert!(s.contains("Configuration Error"), "{s}");
        assert!(s.contains("Config file not found at /x"), "{s}");
    }

    #[test]
    fn host_errors_and_flags_are_visible() {
        let mut a = app(vec![pr()]);
        a.errors_by_host
            .insert("ghe.example".into(), "HTTP 401".into());
        a.flagged.insert("a".into());
        a.selected_id = None;
        let s = screen(&render(&mut a, 140, 32));
        assert!(s.contains("ghe.example: HTTP 401"), "{s}");
        assert!(s.contains("● "), "{s}");
    }

    #[test]
    fn search_overlay_lists_matches() {
        let mut a = app(vec![pr()]);
        a.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
        for c in "frob".chars() {
            a.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        let s = screen(&render(&mut a, 120, 30));
        assert!(s.contains("Search"), "{s}");
        assert!(s.contains("› frob"), "{s}");
        assert!(s.contains("#123  Fix the frobnicator"), "{s}");
    }

    #[test]
    fn help_overlay_shows_theme_name() {
        let mut a = app(vec![]);
        a.handle_key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE));
        let s = screen(&render(&mut a, 120, 30));
        assert!(s.contains("Help") && s.contains("Theme: default"), "{s}");
    }

    #[test]
    fn narrow_terminal_shows_one_content_pane() {
        let mut a = app(vec![pr()]);
        let s = screen(&render(&mut a, 70, 24));
        assert!(
            s.contains("Fix the frobnicator") && !s.contains("Comments (1)"),
            "{s}"
        );
        a.focus = Pane::Detail;
        let s = screen(&render(&mut a, 70, 24));
        assert!(s.contains("Detail") && s.contains("[DRAFT]"), "{s}");
        assert!(!s.contains("▾ github.com"), "{s}");
    }

    #[test]
    fn tiny_terminal_does_not_panic() {
        let mut a = app(vec![pr()]);
        for (w, h) in [(1, 1), (10, 3), (30, 5), (80, 4)] {
            render(&mut a, w, h);
        }
    }

    #[test]
    fn theme_colours_reach_the_buffer() {
        let mut a = app(vec![pr()]);
        a.theme = Theme::builtin("default").unwrap();
        a.theme
            .apply_overrides(&[("accent".to_string(), "#ff0000".to_string())].into());
        let t = render(&mut a, 140, 32);
        let buf = t.backend().buffer();
        // "▸ " marker of the active section uses the accent colour.
        let found = (0..buf.area.height).any(|y| {
            (0..buf.area.width).any(|x| {
                let c = &buf[(x, y)];
                c.symbol() == "▸" && c.fg == Color::Rgb(255, 0, 0)
            })
        });
        assert!(found, "accent override not applied");
    }

    #[test]
    fn theme_background_fills_the_screen() {
        let mut a = app(vec![]);
        a.theme = Theme::builtin("nord").unwrap();
        let t = render(&mut a, 100, 20);
        let buf = t.backend().buffer();
        assert_eq!(buf[(50, 10)].bg, Theme::builtin("nord").unwrap().bg);
    }

    #[test]
    fn detail_scrolls_and_is_clamped_after_render() {
        let mut item = pr();
        item.body = (0..80).map(|i| format!("line {i}\n\n")).collect();
        let mut a = app(vec![item]);
        render(&mut a, 140, 24);
        assert!(a.detail_max_scroll > 0);
        a.focus = Pane::Detail;
        a.handle_key(KeyEvent::new(KeyCode::Char('G'), KeyModifiers::NONE));
        assert_eq!(a.detail_scroll, a.detail_max_scroll);
        let s = screen(&render(&mut a, 140, 24));
        assert!(s.contains("Comments (1)"), "{s}");
    }

    #[test]
    fn cycling_theme_changes_name() {
        let mut a = app(vec![]);
        a.handle_key(KeyEvent::new(KeyCode::Char('T'), KeyModifiers::NONE));
        assert_ne!(a.theme.name, "default");
    }
}
