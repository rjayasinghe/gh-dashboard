use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Utc};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::ListState;

use crate::change::{self, DashboardChange};
use crate::config::{AppConfig, NotificationSettings};
use crate::model::{DashboardItem, Section};
use crate::snapshot::{self, Snapshot};
use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Sidebar,
    List,
    Detail,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    pub query: String,
    pub highlighted: Option<usize>,
}

/// Side effects the event loop must perform after a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Quit,
    Refresh,
    OpenUrl(String),
}

pub type HostResult = (String, Result<Vec<DashboardItem>, String>);

#[derive(Debug)]
pub struct RefreshOutcome {
    /// Changes to notify about (respects `[notifications]`).
    pub notify: Vec<DashboardChange>,
    /// Items to persist, or `None` when no host refreshed successfully.
    pub snapshot: Option<Snapshot>,
}

pub struct App {
    pub section: Section,
    pub items: Vec<DashboardItem>,
    pub selected_id: Option<String>,
    pub errors_by_host: BTreeMap<String, String>,
    pub is_loading: bool,
    pub last_fetch: Option<DateTime<Utc>>,
    pub config_error: Option<String>,
    pub warnings: Vec<String>,
    pub focus: Pane,
    pub search: Option<Search>,
    pub show_help: bool,
    pub detail_scroll: u16,
    pub detail_max_scroll: u16,
    pub detail_page: u16,
    pub theme: Theme,
    pub config: Option<AppConfig>,
    pub flagged: HashSet<String>,
    pub list_state: ListState,
    pub search_state: ListState,
    pub tick: usize,
    pub quit: bool,
    has_baseline: bool,
}

impl App {
    pub fn new(config: Result<AppConfig, String>, theme: Theme, warnings: Vec<String>) -> Self {
        let (config, config_error) = match config {
            Ok(c) => (Some(c), None),
            Err(e) => (None, Some(e)),
        };
        Self {
            section: Section::MyPrs,
            items: Vec::new(),
            selected_id: None,
            errors_by_host: BTreeMap::new(),
            is_loading: false,
            last_fetch: None,
            config_error,
            warnings,
            focus: Pane::List,
            search: None,
            show_help: false,
            detail_scroll: 0,
            detail_max_scroll: 0,
            detail_page: 10,
            theme,
            config,
            flagged: HashSet::new(),
            list_state: ListState::default(),
            search_state: ListState::default(),
            tick: 0,
            quit: false,
            has_baseline: false,
        }
    }

    fn my_issues_enabled(&self) -> bool {
        self.config.as_ref().is_some_and(|c| c.my_issues.is_some())
    }

    fn issue_queue_enabled(&self) -> bool {
        self.config
            .as_ref()
            .is_some_and(|c| c.issue_queue.is_some())
    }

    pub fn notification_settings(&self) -> NotificationSettings {
        self.config
            .as_ref()
            .map(|c| c.notifications)
            .unwrap_or_default()
    }

    pub fn visible_sections(&self) -> Vec<Section> {
        Section::ALL
            .iter()
            .copied()
            .filter(|s| match s {
                Section::MyDoDIssues => self.my_issues_enabled(),
                Section::IssueQueue => self.issue_queue_enabled(),
                _ => true,
            })
            .collect()
    }

    pub fn section_count(&self, section: Section) -> usize {
        self.items.iter().filter(|i| i.section == section).count()
    }

    pub fn selected_item(&self) -> Option<&DashboardItem> {
        let id = self.selected_id.as_deref()?;
        self.items.iter().find(|i| i.id == id)
    }

    pub fn grouped_by_host(&self) -> Vec<(&str, Vec<&DashboardItem>)> {
        let mut groups: Vec<(&str, Vec<&DashboardItem>)> = Vec::new();
        for item in self.items.iter().filter(|i| i.section == self.section) {
            match groups.iter_mut().find(|(h, _)| *h == item.host) {
                Some((_, v)) => v.push(item),
                None => groups.push((&item.host, vec![item])),
            }
        }
        groups
    }

    pub fn flat_visible_items(&self) -> Vec<&DashboardItem> {
        self.grouped_by_host()
            .into_iter()
            .flat_map(|(_, v)| v)
            .collect()
    }

    // ----- selection -----

    pub fn select_id(&mut self, id: Option<String>) {
        if self.selected_id != id {
            self.detail_scroll = 0;
        }
        if let Some(id) = &id {
            self.flagged.remove(id);
        }
        self.selected_id = id;
    }

    fn move_selection(&mut self, delta: isize) {
        let ids: Vec<String> = self
            .flat_visible_items()
            .iter()
            .map(|i| i.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let n = ids.len() as isize;
        let next = match self
            .selected_id
            .as_ref()
            .and_then(|id| ids.iter().position(|i| i == id))
        {
            Some(idx) => (idx as isize + delta).rem_euclid(n) as usize,
            None if delta >= 0 => 0,
            None => ids.len() - 1,
        };
        self.select_id(Some(ids[next].clone()));
    }

    fn select_edge(&mut self, last: bool) {
        let ids: Vec<String> = self
            .flat_visible_items()
            .iter()
            .map(|i| i.id.clone())
            .collect();
        let pick = if last { ids.last() } else { ids.first() };
        if let Some(id) = pick {
            self.select_id(Some(id.clone()));
        }
    }

    /// Keeps the section valid for the configuration and selects the first visible item when the
    /// current selection is not part of the current section.
    pub fn normalize(&mut self) {
        if !self.visible_sections().contains(&self.section) {
            self.section = Section::MyPrs;
        }
        let visible_ids: Vec<&str> = self
            .flat_visible_items()
            .iter()
            .map(|i| i.id.as_str())
            .collect();
        let keep = self
            .selected_id
            .as_deref()
            .is_some_and(|id| visible_ids.contains(&id));
        if !keep {
            let first = visible_ids.first().map(|s| s.to_string());
            self.select_id(first);
        }
    }

    pub fn set_section(&mut self, section: Section) {
        if self.section != section {
            self.section = section;
            self.selected_id = None;
            self.detail_scroll = 0;
        }
        self.normalize();
    }

    fn step_section(&mut self, delta: isize) {
        let sections = self.visible_sections();
        let idx = sections
            .iter()
            .position(|s| *s == self.section)
            .unwrap_or(0) as isize;
        let next = (idx + delta).rem_euclid(sections.len() as isize) as usize;
        self.set_section(sections[next]);
    }

    // ----- search -----

    pub fn search_results(&self) -> Vec<&DashboardItem> {
        let Some(search) = &self.search else {
            return vec![];
        };
        let q = search.query.trim().to_lowercase();
        if q.is_empty() {
            return vec![];
        }
        self.items
            .iter()
            .filter(|i| {
                i.title.to_lowercase().contains(&q)
                    || i.repo.to_lowercase().contains(&q)
                    || i.author.to_lowercase().contains(&q)
                    || i.number.to_string().contains(&q)
                    || i.labels.iter().any(|l| l.to_lowercase().contains(&q))
            })
            .collect()
    }

    fn after_query_change(&mut self) {
        let has = !self.search_results().is_empty();
        if let Some(s) = &mut self.search {
            s.highlighted = has.then_some(0);
        }
    }

    fn move_highlight(&mut self, delta: isize) {
        let count = self.search_results().len() as isize;
        if count == 0 {
            return;
        }
        if let Some(s) = &mut self.search {
            let current =
                s.highlighted
                    .map(|h| h as isize)
                    .unwrap_or(if delta > 0 { -1 } else { count });
            s.highlighted = Some((current + delta).rem_euclid(count) as usize);
        }
    }

    fn select_search_result(&mut self) {
        let target = {
            let results = self.search_results();
            self.search
                .as_ref()
                .and_then(|s| s.highlighted)
                .and_then(|i| results.get(i))
                .map(|i| (i.section, i.id.clone()))
        };
        if let Some((section, id)) = target {
            self.search = None;
            self.section = section;
            self.select_id(Some(id));
            self.focus = Pane::List;
        }
    }

    // ----- data -----

    /// Loads the cached snapshot (instant first paint). Items for sections that are no longer
    /// configured are dropped.
    pub fn load_cache(&mut self, snap: Snapshot) {
        let my = self.my_issues_enabled();
        let queue = self.issue_queue_enabled();
        self.items = snap
            .items
            .into_iter()
            .filter(|i| match i.section {
                Section::MyDoDIssues => my,
                Section::IssueQueue => queue,
                _ => true,
            })
            .collect();
        self.last_fetch = Some(snap.saved_at);
        self.has_baseline = true;
        self.normalize();
    }

    pub fn apply_refresh(
        &mut self,
        results: Vec<HostResult>,
        now: DateTime<Utc>,
    ) -> RefreshOutcome {
        self.is_loading = false;
        let previous = std::mem::take(&mut self.items);

        let mut ok_hosts = HashSet::new();
        let mut fetched = Vec::new();
        let mut errors = BTreeMap::new();
        for (host, result) in results {
            match result {
                Ok(items) => {
                    ok_hosts.insert(host);
                    fetched.extend(items);
                }
                Err(e) => {
                    errors.insert(host, e);
                }
            }
        }

        let merged = snapshot::merge_by_host(
            &previous,
            fetched,
            &ok_hosts,
            self.my_issues_enabled(),
            self.issue_queue_enabled(),
        );

        let mut notify = Vec::new();
        if self.has_baseline {
            let all_on = NotificationSettings::default();
            for c in change::detect(&previous, &merged, &all_on) {
                let id = &c.item().id;
                if self.selected_id.as_deref() != Some(id.as_str()) {
                    self.flagged.insert(id.clone());
                }
            }
            notify = change::detect(&previous, &merged, &self.notification_settings());
        }
        if !ok_hosts.is_empty() {
            self.has_baseline = true;
        }

        self.items = merged;
        self.errors_by_host = errors;
        self.last_fetch = Some(now);
        self.normalize();

        let snapshot = (!ok_hosts.is_empty()).then(|| {
            let mut s = Snapshot::new(self.items.clone());
            s.saved_at = now;
            s
        });
        RefreshOutcome { notify, snapshot }
    }

    pub fn cycle_theme(&mut self) {
        let next = self.theme.next_builtin_name();
        if let Some(t) = Theme::builtin(next) {
            self.theme = t.finalize();
        }
    }

    // ----- input -----

    pub fn handle_key(&mut self, key: KeyEvent) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);

        if self.search.is_some() {
            return self.handle_search_key(key);
        }
        if self.show_help {
            self.show_help = false;
            return Action::None;
        }

        match key.code {
            KeyCode::Char('c') if ctrl => return Action::Quit,
            KeyCode::Char('q') => return Action::Quit,
            KeyCode::Char('r') | KeyCode::F(5) => return Action::Refresh,
            KeyCode::Char('f') if ctrl => self.open_search(),
            KeyCode::Char('/') => self.open_search(),
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Char('T') => self.cycle_theme(),
            KeyCode::Char('o') => return self.open_selected(),
            KeyCode::Enter => {
                if self.focus == Pane::Sidebar {
                    self.focus = Pane::List;
                } else {
                    return self.open_selected();
                }
            }
            KeyCode::Esc => self.focus = Pane::List,
            KeyCode::Tab => self.step_section(1),
            KeyCode::BackTab => self.step_section(-1),
            KeyCode::Char(c @ '1'..='9') => {
                let idx = c as usize - '1' as usize;
                if let Some(s) = self.visible_sections().get(idx).copied() {
                    self.set_section(s);
                }
            }
            KeyCode::Char('h') | KeyCode::Left => {
                self.focus = match self.focus {
                    Pane::Detail => Pane::List,
                    _ => Pane::Sidebar,
                }
            }
            KeyCode::Char('l') | KeyCode::Right => {
                self.focus = match self.focus {
                    Pane::Sidebar => Pane::List,
                    _ => Pane::Detail,
                }
            }
            KeyCode::Char('j') | KeyCode::Down => self.move_focused(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_focused(-1),
            KeyCode::Char('g') | KeyCode::Home => self.edge_focused(false),
            KeyCode::Char('G') | KeyCode::End => self.edge_focused(true),
            KeyCode::PageDown => self.scroll_detail(self.detail_page as i32),
            KeyCode::PageUp => self.scroll_detail(-(self.detail_page as i32)),
            KeyCode::Char('d') if ctrl => self.scroll_detail((self.detail_page / 2).max(1) as i32),
            KeyCode::Char('u') if ctrl => {
                self.scroll_detail(-((self.detail_page / 2).max(1) as i32))
            }
            KeyCode::Char(' ') => self.scroll_detail(self.detail_page as i32),
            _ => {}
        }
        Action::None
    }

    fn open_selected(&self) -> Action {
        self.selected_item()
            .map(|i| Action::OpenUrl(i.url.clone()))
            .unwrap_or(Action::None)
    }

    fn move_focused(&mut self, delta: isize) {
        match self.focus {
            Pane::Sidebar => self.step_section(delta),
            Pane::List => self.move_selection(delta),
            Pane::Detail => self.scroll_detail(delta as i32),
        }
    }

    fn edge_focused(&mut self, last: bool) {
        match self.focus {
            Pane::Sidebar => {
                let sections = self.visible_sections();
                let pick = if last {
                    sections.last()
                } else {
                    sections.first()
                };
                if let Some(s) = pick.copied() {
                    self.set_section(s);
                }
            }
            Pane::List => self.select_edge(last),
            Pane::Detail => {
                self.detail_scroll = if last { self.detail_max_scroll } else { 0 };
            }
        }
    }

    pub fn scroll_detail(&mut self, delta: i32) {
        let next = (self.detail_scroll as i32 + delta).clamp(0, self.detail_max_scroll as i32);
        self.detail_scroll = next as u16;
    }

    fn open_search(&mut self) {
        self.search = Some(Search::default());
        self.search_state.select(None);
    }

    fn handle_search_key(&mut self, key: KeyEvent) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => self.search = None,
            KeyCode::Enter => self.select_search_result(),
            KeyCode::Up => self.move_highlight(-1),
            KeyCode::Down => self.move_highlight(1),
            KeyCode::Char('p') if ctrl => self.move_highlight(-1),
            KeyCode::Char('n') if ctrl => self.move_highlight(1),
            KeyCode::Char('c') if ctrl => self.search = None,
            KeyCode::Char('u') if ctrl => {
                if let Some(s) = &mut self.search {
                    s.query.clear();
                }
                self.after_query_change();
            }
            KeyCode::Char('w') if ctrl => {
                if let Some(s) = &mut self.search {
                    let trimmed = s.query.trim_end().len();
                    let cut = s.query[..trimmed].rfind(' ').map(|i| i + 1).unwrap_or(0);
                    s.query.truncate(cut);
                }
                self.after_query_change();
            }
            KeyCode::Backspace => {
                if let Some(s) = &mut self.search {
                    s.query.pop();
                }
                self.after_query_change();
            }
            KeyCode::Char(c) if !ctrl => {
                if let Some(s) = &mut self.search {
                    s.query.push(c);
                }
                self.after_query_change();
            }
            _ => {}
        }
        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;
    use crate::model::testing::item;
    use chrono::Duration;

    fn cfg(extra: &str) -> AppConfig {
        config::parse(&format!("[github]\nhosts=[\"github.com\"]\n{extra}"), "t").unwrap()
    }

    fn app_with(items: Vec<DashboardItem>) -> App {
        let mut app = App::new(Ok(cfg("")), Theme::default_ansi(), vec![]);
        app.items = items;
        app.normalize();
        app
    }

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn optional_sections_are_hidden_without_config() {
        let app = app_with(vec![]);
        assert_eq!(
            app.visible_sections(),
            vec![Section::MyPrs, Section::ReviewNeeded, Section::MyIssues]
        );
        let full = App::new(
            Ok(cfg(
                "[my_issues]\nhost=\"github.com\"\nrepo=\"a/b\"\n[issue_queue]\nhost=\"github.com\"\nrepo=\"a/b\"\ninclude_labels=\"x\"\n",
            )),
            Theme::default_ansi(),
            vec![],
        );
        assert_eq!(full.visible_sections().len(), 5);
    }

    #[test]
    fn selection_wraps_and_first_item_is_auto_selected() {
        let mut app = app_with(vec![
            item("a", Section::MyPrs),
            item("b", Section::MyPrs),
            item("c", Section::MyIssues),
        ]);
        assert_eq!(app.selected_id.as_deref(), Some("a"));
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(app.selected_id.as_deref(), Some("b"));
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(app.selected_id.as_deref(), Some("a"));
        app.handle_key(key(KeyCode::Char('k')));
        assert_eq!(app.selected_id.as_deref(), Some("b"));
        app.handle_key(key(KeyCode::Char('g')));
        assert_eq!(app.selected_id.as_deref(), Some("a"));
        app.handle_key(key(KeyCode::Char('G')));
        assert_eq!(app.selected_id.as_deref(), Some("b"));
    }

    #[test]
    fn tab_and_number_keys_switch_sections() {
        let mut app = app_with(vec![
            item("a", Section::MyPrs),
            item("c", Section::MyIssues),
        ]);
        app.handle_key(key(KeyCode::Char('3')));
        assert_eq!(app.section, Section::MyIssues);
        assert_eq!(app.selected_id.as_deref(), Some("c"));
        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.section, Section::MyPrs);
        app.handle_key(key(KeyCode::BackTab));
        assert_eq!(app.section, Section::MyIssues);
        app.handle_key(key(KeyCode::Char('5')));
        assert_eq!(app.section, Section::MyIssues);
    }

    #[test]
    fn sidebar_focus_moves_sections_with_jk() {
        let mut app = app_with(vec![]);
        app.handle_key(key(KeyCode::Char('h')));
        assert_eq!(app.focus, Pane::Sidebar);
        app.handle_key(key(KeyCode::Char('j')));
        assert_eq!(app.section, Section::ReviewNeeded);
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(app.focus, Pane::List);
    }

    #[test]
    fn detail_scroll_is_clamped() {
        let mut app = app_with(vec![]);
        app.detail_max_scroll = 5;
        app.handle_key(key(KeyCode::Char('l')));
        assert_eq!(app.focus, Pane::Detail);
        for _ in 0..10 {
            app.handle_key(key(KeyCode::Char('j')));
        }
        assert_eq!(app.detail_scroll, 5);
        app.handle_key(key(KeyCode::Char('g')));
        assert_eq!(app.detail_scroll, 0);
    }

    #[test]
    fn open_and_quit_actions() {
        let mut app = app_with(vec![item("a", Section::MyPrs)]);
        assert_eq!(
            app.handle_key(key(KeyCode::Char('o'))),
            Action::OpenUrl("https://example.org/a".into())
        );
        assert_eq!(app.handle_key(key(KeyCode::Char('r'))), Action::Refresh);
        assert_eq!(app.handle_key(key(KeyCode::Char('q'))), Action::Quit);
        assert_eq!(
            app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Action::Quit
        );
    }

    #[test]
    fn search_matches_fields_and_jumps_to_section() {
        let mut a = item("a", Section::MyPrs);
        a.title = "Fix login".into();
        let mut b = item("b", Section::MyIssues);
        b.labels = vec!["Flaky".into()];
        b.number = 4242;
        let mut app = app_with(vec![a, b]);

        app.handle_key(key(KeyCode::Char('/')));
        for c in "flaky".chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
        assert_eq!(app.search_results().len(), 1);
        assert_eq!(app.search.as_ref().unwrap().highlighted, Some(0));
        app.handle_key(key(KeyCode::Enter));
        assert!(app.search.is_none());
        assert_eq!(app.section, Section::MyIssues);
        assert_eq!(app.selected_id.as_deref(), Some("b"));

        app.handle_key(key(KeyCode::Char('/')));
        for c in "4242".chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
        assert_eq!(app.search_results().len(), 1);
        app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert!(app.search_results().is_empty());
        assert_eq!(app.search.as_ref().unwrap().highlighted, None);
        app.handle_key(key(KeyCode::Esc));
        assert!(app.search.is_none());
    }

    #[test]
    fn keys_in_search_do_not_trigger_shortcuts() {
        let mut app = app_with(vec![item("a", Section::MyPrs)]);
        app.handle_key(key(KeyCode::Char('/')));
        assert_eq!(app.handle_key(key(KeyCode::Char('q'))), Action::None);
        assert_eq!(app.search.as_ref().unwrap().query, "q");
    }

    fn host_ok(items: Vec<DashboardItem>) -> Vec<HostResult> {
        vec![("github.com".to_string(), Ok(items))]
    }

    #[test]
    fn first_refresh_without_cache_does_not_notify() {
        let mut app = app_with(vec![]);
        app.is_loading = true;
        let out = app.apply_refresh(host_ok(vec![item("a", Section::MyPrs)]), Utc::now());
        assert!(out.notify.is_empty());
        assert!(app.flagged.is_empty());
        assert!(out.snapshot.is_some());
        assert!(!app.is_loading);

        let mut newer = item("b", Section::MyPrs);
        newer.number = 2;
        let out = app.apply_refresh(host_ok(vec![item("a", Section::MyPrs), newer]), Utc::now());
        assert_eq!(out.notify.len(), 1);
        assert!(app.flagged.contains("b"));
    }

    #[test]
    fn refresh_against_cache_flags_and_selecting_clears_flag() {
        let mut app = app_with(vec![]);
        app.load_cache(Snapshot::new(vec![item("a", Section::MyPrs)]));
        let mut updated = item("a", Section::MyPrs);
        updated.updated_at += Duration::minutes(3);
        let other = {
            let mut o = item("z", Section::MyPrs);
            o.number = 9;
            o
        };
        app.select_id(Some("z".into()));
        let out = app.apply_refresh(host_ok(vec![updated, other]), Utc::now());
        assert_eq!(out.notify.len(), 2);
        assert!(app.flagged.contains("a"));
        app.select_id(Some("a".into()));
        assert!(!app.flagged.contains("a"));
    }

    #[test]
    fn failed_host_keeps_cache_and_reports_error() {
        let mut app = app_with(vec![]);
        app.load_cache(Snapshot::new(vec![item("a", Section::MyPrs)]));
        let out = app.apply_refresh(vec![("github.com".into(), Err("boom".into()))], Utc::now());
        assert_eq!(app.items.len(), 1);
        assert_eq!(
            app.errors_by_host.get("github.com").map(String::as_str),
            Some("boom")
        );
        assert!(out.snapshot.is_none());
        assert!(out.notify.is_empty());
    }

    #[test]
    fn notification_settings_filter_notifications_but_not_flags() {
        let mut app = App::new(
            Ok(cfg("[notifications]\nenabled = false\n")),
            Theme::default_ansi(),
            vec![],
        );
        app.load_cache(Snapshot::new(vec![]));
        let out = app.apply_refresh(host_ok(vec![item("a", Section::MyPrs)]), Utc::now());
        assert!(out.notify.is_empty());
        assert!(app.flagged.contains("a") || app.selected_id.as_deref() == Some("a"));
    }

    #[test]
    fn config_error_is_kept() {
        let app = App::new(Err("nope".into()), Theme::default_ansi(), vec![]);
        assert_eq!(app.config_error.as_deref(), Some("nope"));
        assert!(app.config.is_none());
    }
}
