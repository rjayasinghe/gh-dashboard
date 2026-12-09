use std::collections::BTreeMap;
use std::path::Path;
use std::str::FromStr;

use ratatui::style::{Color, Modifier, Style};
use toml::{Table, Value};

use crate::config::{TuiSettings, expand_tilde};

macro_rules! theme_roles {
    ($($role:ident),+ $(,)?) => {
        /// Semantic colour roles. Every colour used by the UI comes from here.
        #[derive(Debug, Clone, PartialEq)]
        pub struct Theme {
            pub name: String,
            $(pub $role: Color,)+
        }

        impl Theme {
            pub const ROLE_NAMES: &'static [&'static str] = &[$(stringify!($role)),+];

            /// Sets a role by name. Returns `false` for unknown role names.
            pub fn set(&mut self, role: &str, color: Color) -> bool {
                match role {
                    $(stringify!($role) => { self.$role = color; true })+
                    _ => false,
                }
            }

            fn map_colors(&mut self, f: impl Fn(Color) -> Color) {
                $(self.$role = f(self.$role);)+
            }
        }
    };
}

theme_roles!(
    fg,
    bg,
    muted,
    subtle,
    accent,
    border,
    border_focused,
    selection_bg,
    success,
    warning,
    error,
    draft,
    state_open,
    state_closed,
    state_merged,
    review_approved,
    review_changes,
    review_pending,
    comment_author,
    label_fg,
    label_bg,
    link,
    code,
    heading,
    flag,
);

pub const BUILTIN_NAMES: &[&str] = &[
    "default",
    "dark",
    "light",
    "solarized",
    "gruvbox",
    "nord",
    "catppuccin",
    "mono",
];

fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

struct Palette {
    bg: u32,
    fg: u32,
    muted: u32,
    subtle: u32,
    border: u32,
    surface: u32,
    accent: u32,
    green: u32,
    yellow: u32,
    red: u32,
    orange: u32,
    purple: u32,
    cyan: u32,
}

impl Palette {
    fn into_theme(self, name: &str) -> Theme {
        Theme {
            name: name.to_string(),
            fg: rgb(self.fg),
            bg: rgb(self.bg),
            muted: rgb(self.muted),
            subtle: rgb(self.subtle),
            accent: rgb(self.accent),
            border: rgb(self.border),
            border_focused: rgb(self.accent),
            selection_bg: rgb(self.surface),
            success: rgb(self.green),
            warning: rgb(self.yellow),
            error: rgb(self.red),
            draft: rgb(self.orange),
            state_open: rgb(self.green),
            state_closed: rgb(self.red),
            state_merged: rgb(self.purple),
            review_approved: rgb(self.green),
            review_changes: rgb(self.red),
            review_pending: rgb(self.yellow),
            comment_author: rgb(self.purple),
            label_fg: rgb(self.fg),
            label_bg: rgb(self.surface),
            link: rgb(self.accent),
            code: rgb(self.cyan),
            heading: rgb(self.yellow),
            flag: rgb(self.yellow),
        }
    }
}

impl Theme {
    /// ANSI-only theme: follows the terminal's own palette and background.
    pub fn default_ansi() -> Theme {
        Theme {
            name: "default".to_string(),
            fg: Color::Reset,
            bg: Color::Reset,
            muted: Color::Gray,
            subtle: Color::DarkGray,
            accent: Color::Cyan,
            border: Color::DarkGray,
            border_focused: Color::Cyan,
            selection_bg: Color::DarkGray,
            success: Color::Green,
            warning: Color::Yellow,
            error: Color::Red,
            draft: Color::Yellow,
            state_open: Color::Green,
            state_closed: Color::Red,
            state_merged: Color::Magenta,
            review_approved: Color::Green,
            review_changes: Color::Red,
            review_pending: Color::Yellow,
            comment_author: Color::Magenta,
            label_fg: Color::Reset,
            label_bg: Color::DarkGray,
            link: Color::Blue,
            code: Color::Cyan,
            heading: Color::Yellow,
            flag: Color::Yellow,
        }
    }

    /// No colours at all (used for `NO_COLOR`); selection falls back to reverse video.
    pub fn mono() -> Theme {
        let mut t = Theme::default_ansi();
        t.name = "mono".to_string();
        t.map_colors(|_| Color::Reset);
        t
    }

    pub fn builtin(name: &str) -> Option<Theme> {
        let t = match name.to_ascii_lowercase().as_str() {
            "default" => Theme::default_ansi(),
            "mono" => Theme::mono(),
            "dark" => Palette {
                bg: 0x1b1d23,
                fg: 0xd7dae0,
                muted: 0x9aa0aa,
                subtle: 0x6b7280,
                border: 0x3b4048,
                surface: 0x2c313a,
                accent: 0x61afef,
                green: 0x98c379,
                yellow: 0xe5c07b,
                red: 0xe06c75,
                orange: 0xd19a66,
                purple: 0xc678dd,
                cyan: 0x56b6c2,
            }
            .into_theme("dark"),
            "light" => Palette {
                bg: 0xfafafa,
                fg: 0x383a42,
                muted: 0x696c77,
                subtle: 0xa0a1a7,
                border: 0xd0d0d0,
                surface: 0xe5e5e6,
                accent: 0x4078f2,
                green: 0x50a14f,
                yellow: 0xc18401,
                red: 0xe45649,
                orange: 0x986801,
                purple: 0xa626a4,
                cyan: 0x0184bc,
            }
            .into_theme("light"),
            "solarized" => Palette {
                bg: 0x002b36,
                fg: 0x839496,
                muted: 0x93a1a1,
                subtle: 0x586e75,
                border: 0x073642,
                surface: 0x073642,
                accent: 0x268bd2,
                green: 0x859900,
                yellow: 0xb58900,
                red: 0xdc322f,
                orange: 0xcb4b16,
                purple: 0x6c71c4,
                cyan: 0x2aa198,
            }
            .into_theme("solarized"),
            "gruvbox" => Palette {
                bg: 0x282828,
                fg: 0xebdbb2,
                muted: 0xa89984,
                subtle: 0x7c6f64,
                border: 0x504945,
                surface: 0x3c3836,
                accent: 0x83a598,
                green: 0xb8bb26,
                yellow: 0xfabd2f,
                red: 0xfb4934,
                orange: 0xfe8019,
                purple: 0xd3869b,
                cyan: 0x8ec07c,
            }
            .into_theme("gruvbox"),
            "nord" => Palette {
                bg: 0x2e3440,
                fg: 0xd8dee9,
                muted: 0x9aa5b8,
                subtle: 0x616e88,
                border: 0x434c5e,
                surface: 0x3b4252,
                accent: 0x88c0d0,
                green: 0xa3be8c,
                yellow: 0xebcb8b,
                red: 0xbf616a,
                orange: 0xd08770,
                purple: 0xb48ead,
                cyan: 0x8fbcbb,
            }
            .into_theme("nord"),
            "catppuccin" => Palette {
                bg: 0x1e1e2e,
                fg: 0xcdd6f4,
                muted: 0xa6adc8,
                subtle: 0x6c7086,
                border: 0x45475a,
                surface: 0x313244,
                accent: 0x89b4fa,
                green: 0xa6e3a1,
                yellow: 0xf9e2af,
                red: 0xf38ba8,
                orange: 0xfab387,
                purple: 0xcba6f7,
                cyan: 0x94e2d5,
            }
            .into_theme("catppuccin"),
            _ => return None,
        };
        Some(t)
    }

    /// Applies `role -> colour` overrides. Returns warnings for unknown roles / bad colours.
    pub fn apply_overrides(&mut self, colors: &BTreeMap<String, String>) -> Vec<String> {
        let mut warnings = Vec::new();
        for (role, raw) in colors {
            match parse_color(raw) {
                None => warnings.push(format!("theme: invalid colour {raw:?} for `{role}`")),
                Some(c) => {
                    if !self.set(role, c) {
                        warnings.push(format!(
                            "theme: unknown colour role `{role}` (see --list-themes)"
                        ));
                    }
                }
            }
        }
        warnings
    }

    /// Loads a theme file: optional `name`, optional `base` (built-in to start from), and a
    /// `[colors]` table of role overrides.
    pub fn from_file(path: &Path) -> Result<(Theme, Vec<String>), String> {
        let contents = std::fs::read_to_string(path)
            .map_err(|e| format!("theme file {}: {e}", path.display()))?;
        Theme::from_toml(&contents).map_err(|e| format!("theme file {}: {e}", path.display()))
    }

    pub fn from_toml(contents: &str) -> Result<(Theme, Vec<String>), String> {
        let table: Table = contents
            .parse()
            .map_err(|e: toml::de::Error| e.to_string())?;
        let mut warnings = Vec::new();
        let base = table
            .get("base")
            .and_then(Value::as_str)
            .unwrap_or("default");
        let mut theme = Theme::builtin(base).unwrap_or_else(|| {
            warnings.push(format!("theme: unknown base theme {base:?}, using default"));
            Theme::default_ansi()
        });
        if let Some(name) = table.get("name").and_then(Value::as_str) {
            theme.name = name.to_string();
        }
        let colors: BTreeMap<String, String> = table
            .get("colors")
            .and_then(Value::as_table)
            .map(|c| {
                c.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        warnings.extend(theme.apply_overrides(&colors));
        Ok((theme, warnings))
    }

    /// Resolves the active theme: CLI flag > `[tui] theme` > default, then `theme_file`, then
    /// `[tui.colors]` overrides. `NO_COLOR` forces the mono theme, and RGB colours are mapped to the
    /// 256-colour palette when the terminal lacks truecolor support.
    pub fn resolve(tui: &TuiSettings, cli_theme: Option<&str>) -> (Theme, Vec<String>) {
        let mut warnings = Vec::new();
        let wanted = cli_theme.or(tui.theme.as_deref()).unwrap_or("default");
        let mut theme = match Theme::builtin(wanted) {
            Some(t) => t,
            None => {
                warnings.push(format!(
                    "unknown theme {wanted:?} (built-in: {})",
                    BUILTIN_NAMES.join(", ")
                ));
                Theme::default_ansi()
            }
        };

        // An explicit CLI theme wins over a theme file from the config.
        if cli_theme.is_none()
            && let Some(file) = &tui.theme_file
        {
            match Theme::from_file(&expand_tilde(file)) {
                Ok((t, w)) => {
                    theme = t;
                    warnings.extend(w);
                }
                Err(e) => warnings.push(e),
            }
        }
        warnings.extend(theme.apply_overrides(&tui.colors));
        (theme.finalize(), warnings)
    }

    /// Environment-dependent adjustments (NO_COLOR, truecolor support).
    pub fn finalize(mut self) -> Theme {
        if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
            return Theme::mono();
        }
        if !supports_truecolor() {
            self.map_colors(downgrade_color);
        }
        self
    }

    /// Next built-in theme after `self.name` (wraps). Custom/unknown names start at the first.
    pub fn next_builtin_name(&self) -> &'static str {
        let idx = BUILTIN_NAMES.iter().position(|n| *n == self.name);
        match idx {
            Some(i) => BUILTIN_NAMES[(i + 1) % BUILTIN_NAMES.len()],
            None => BUILTIN_NAMES[0],
        }
    }

    // ----- style helpers -----

    pub fn base(&self) -> Style {
        Style::default().fg(self.fg).bg(self.bg)
    }

    pub fn muted_style(&self) -> Style {
        Style::default().fg(self.muted)
    }

    pub fn subtle_style(&self) -> Style {
        Style::default().fg(self.subtle)
    }

    pub fn selection(&self) -> Style {
        if self.selection_bg == Color::Reset {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default().bg(self.selection_bg)
        }
    }

    pub fn border_style(&self, focused: bool) -> Style {
        Style::default().fg(if focused {
            self.border_focused
        } else {
            self.border
        })
    }
}

pub fn parse_color(raw: &str) -> Option<Color> {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("default") || s.eq_ignore_ascii_case("reset") || s.is_empty() {
        return Some(Color::Reset);
    }
    Color::from_str(s).ok()
}

pub fn supports_truecolor() -> bool {
    let colorterm = std::env::var("COLORTERM")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if colorterm.contains("truecolor") || colorterm.contains("24bit") {
        return true;
    }
    // Windows Terminal does not set COLORTERM but always supports truecolor.
    if std::env::var_os("WT_SESSION").is_some() {
        return true;
    }
    matches!(
        std::env::var("TERM_PROGRAM").unwrap_or_default().as_str(),
        "iTerm.app" | "WezTerm" | "ghostty" | "vscode" | "Hyper" | "kitty" | "alacritty"
    )
}

fn downgrade_color(c: Color) -> Color {
    match c {
        Color::Rgb(r, g, b) => Color::Indexed(rgb_to_256(r, g, b)),
        other => other,
    }
}

/// Nearest xterm-256 colour (6x6x6 cube or the grayscale ramp).
pub fn rgb_to_256(r: u8, g: u8, b: u8) -> u8 {
    fn cube_level(v: u8) -> u8 {
        if v < 48 {
            0
        } else if v < 115 {
            1
        } else {
            (v - 35) / 40
        }
    }
    fn cube_value(l: u8) -> i32 {
        if l == 0 { 0 } else { 55 + 40 * l as i32 }
    }
    let (ri, gi, bi) = (cube_level(r), cube_level(g), cube_level(b));
    let cube_idx = 16 + 36 * ri + 6 * gi + bi;
    let dist = |a: (i32, i32, i32), b: (i32, i32, i32)| {
        (a.0 - b.0).pow(2) + (a.1 - b.1).pow(2) + (a.2 - b.2).pow(2)
    };
    let target = (r as i32, g as i32, b as i32);
    let cube_d = dist(target, (cube_value(ri), cube_value(gi), cube_value(bi)));

    let avg = (r as i32 + g as i32 + b as i32) / 3;
    let gray_i = ((avg - 8).max(0) / 10).min(23);
    let gray_v = 8 + 10 * gray_i;
    let gray_d = dist(target, (gray_v, gray_v, gray_v));
    if gray_d < cube_d {
        (232 + gray_i) as u8
    } else {
        cube_idx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_builtins_resolve() {
        for name in BUILTIN_NAMES {
            let t = Theme::builtin(name).unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(&t.name, name);
        }
        assert!(Theme::builtin("NORD").is_some());
        assert!(Theme::builtin("nope").is_none());
    }

    #[test]
    fn parses_color_forms() {
        assert_eq!(parse_color("#88c0d0"), Some(Color::Rgb(0x88, 0xc0, 0xd0)));
        assert_eq!(parse_color("red"), Some(Color::Red));
        assert_eq!(parse_color("lightblue"), Some(Color::LightBlue));
        assert_eq!(parse_color("123"), Some(Color::Indexed(123)));
        assert_eq!(parse_color("default"), Some(Color::Reset));
        assert_eq!(parse_color("not-a-colour"), None);
    }

    #[test]
    fn overrides_apply_and_warn() {
        let mut t = Theme::default_ansi();
        let mut o = BTreeMap::new();
        o.insert("accent".to_string(), "#112233".to_string());
        o.insert("bogus_role".to_string(), "red".to_string());
        o.insert("error".to_string(), "chartreuse-ish".to_string());
        let warnings = t.apply_overrides(&o);
        assert_eq!(t.accent, Color::Rgb(0x11, 0x22, 0x33));
        assert_eq!(warnings.len(), 2);
        assert!(warnings.iter().any(|w| w.contains("bogus_role")));
        assert!(warnings.iter().any(|w| w.contains("chartreuse-ish")));
    }

    #[test]
    fn theme_file_with_base_and_colors() {
        let (t, w) =
            Theme::from_toml("name = \"mine\"\nbase = \"nord\"\n[colors]\naccent = \"#ff0000\"\n")
                .unwrap();
        assert!(w.is_empty());
        assert_eq!(t.name, "mine");
        assert_eq!(t.accent, Color::Rgb(255, 0, 0));
        assert_eq!(t.bg, Theme::builtin("nord").unwrap().bg);
    }

    #[test]
    fn resolve_prefers_cli_over_config_and_applies_colors() {
        let mut tui = TuiSettings {
            theme: Some("nord".into()),
            ..Default::default()
        };
        tui.colors.insert("accent".into(), "red".into());
        // Compare via the pre-finalize path to stay independent of the environment.
        let mut by_cfg = Theme::builtin("nord").unwrap();
        by_cfg.apply_overrides(&tui.colors);
        assert_eq!(by_cfg.accent, Color::Red);

        let (t, w) = Theme::resolve(&tui, Some("gruvbox"));
        assert!(w.is_empty(), "{w:?}");
        if std::env::var_os("NO_COLOR").is_none() {
            assert_eq!(t.name, "gruvbox");
        }
        let (_, w) = Theme::resolve(
            &TuiSettings {
                theme: Some("missing".into()),
                ..Default::default()
            },
            None,
        );
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn cycling_wraps_and_handles_custom_names() {
        let mut t = Theme::default_ansi();
        t.name = "mono".into();
        assert_eq!(t.next_builtin_name(), "default");
        t.name = "custom".into();
        assert_eq!(t.next_builtin_name(), "default");
        t.name = "dark".into();
        assert_eq!(t.next_builtin_name(), "light");
    }

    #[test]
    fn rgb_downgrade_maps_to_expected_indices() {
        assert_eq!(rgb_to_256(0, 0, 0), 16);
        assert_eq!(rgb_to_256(255, 255, 255), 231);
        assert_eq!(rgb_to_256(255, 0, 0), 196);
        // mid gray prefers the grayscale ramp
        let g = rgb_to_256(128, 128, 128);
        assert!((232..=255).contains(&g), "{g}");
    }

    #[test]
    fn mono_selection_uses_reverse_video() {
        assert_eq!(
            Theme::mono().selection(),
            Style::default().add_modifier(Modifier::REVERSED)
        );
    }
}
