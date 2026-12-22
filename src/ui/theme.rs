use ratatui::style::{Color::*, Modifier, Style};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Role(pub Style);

/// 렌더러는 색 값 대신 화면에서 맡는 역할로 스타일을 선택한다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub panel: Style,
    pub panel_title_active: Style,
    pub cursor_active: Style,
    pub cursor_inactive: Style,
    pub dir: Style,
    pub link: Style,
    pub broken: Style,
    pub exec: Style,
    pub mark: Style,
    pub dialog: Style,
    pub dialog_title: Style,
    pub dialog_selected: Style,
    pub info: Style,
    pub cmdline: Style,
    pub hint_odd: Style,
    pub hint_even: Style,
    pub output: Style,
    pub output_title: Style,
    pub error: Style,
    pub filter_bar: Style,
    pub match_highlight: Style,
    /// false이면 출력 뷰의 ANSI 색을 버리고 굵게·밑줄·반전만 반영한다.
    pub color: bool,
    mark_cursor: Modifier,
}
impl Default for Theme {
    fn default() -> Self {
        let panel = Style::new().fg(White).bg(Blue);
        let active = Style::new().fg(Black).bg(Cyan);
        let broken = panel.fg(Red);
        let mark = panel.fg(Yellow).add_modifier(Modifier::BOLD);
        Self {
            panel,
            panel_title_active: active,
            cursor_active: active,
            cursor_inactive: panel.add_modifier(Modifier::UNDERLINED),
            dir: panel.add_modifier(Modifier::BOLD),
            link: panel.fg(Cyan),
            broken,
            exec: panel.fg(Green),
            mark,
            dialog: Style::new().fg(Black).bg(Gray),
            dialog_title: active,
            dialog_selected: active,
            info: Style::new(),
            cmdline: Style::new(),
            hint_odd: active,
            hint_even: panel,
            output: panel,
            output_title: active,
            error: broken,
            filter_bar: active,
            match_highlight: mark,
            color: true,
            mark_cursor: Modifier::UNDERLINED,
        }
    }
}

impl Theme {
    pub fn builtin(name: &str) -> Option<Self> {
        match name {
            "default" => Some(Self::default()),
            "mono" => Some(Self::mono()),
            "light" => Some(Self::light()),
            _ => presets::preset(name, Depth::current()),
        }
    }
    pub fn color_disabled() -> bool {
        std::env::var_os("NO_COLOR").is_some()
            || std::env::var("TERM").is_ok_and(|term| term == "dumb")
    }
    pub fn for_terminal() -> Self {
        if Self::color_disabled() {
            Self::mono()
        } else {
            Self::default()
        }
    }
    pub fn mono() -> Self {
        let plain = Style::new();
        let active = plain.add_modifier(Modifier::REVERSED);
        let bold = plain.add_modifier(Modifier::BOLD);
        Self {
            panel: plain,
            panel_title_active: active,
            cursor_active: active,
            cursor_inactive: bold,
            dir: bold,
            link: bold,
            broken: bold,
            exec: bold,
            mark: bold,
            dialog: plain,
            dialog_title: active,
            dialog_selected: active,
            info: plain,
            cmdline: plain,
            hint_odd: active,
            hint_even: plain,
            output: plain,
            output_title: active,
            error: bold,
            filter_bar: active,
            match_highlight: bold,
            color: false,
            mark_cursor: Modifier::REVERSED,
        }
    }
    pub fn marked_cursor(&self) -> Style {
        self.mark.add_modifier(self.mark_cursor)
    }
}

pub mod color;
mod presets;
use crate::config::{Config, ConfigIssue, ThemeSpec};
use color::Depth;
pub use presets::BUILTINS;
use std::collections::BTreeMap;

impl Theme {
    fn light() -> Self {
        let panel = Style::new().fg(Black).bg(White);
        let active = Style::new().fg(White).bg(Blue);
        let broken = panel.fg(Red);
        let mark = panel.fg(Magenta).add_modifier(Modifier::BOLD);
        Self {
            panel,
            panel_title_active: active,
            cursor_active: active,
            cursor_inactive: panel.add_modifier(Modifier::UNDERLINED),
            dir: panel.fg(Blue).add_modifier(Modifier::BOLD),
            link: panel.fg(Cyan),
            broken,
            exec: panel.fg(Green),
            mark,
            dialog: panel.bg(Gray),
            dialog_title: active,
            dialog_selected: active,
            info: panel,
            cmdline: panel,
            hint_odd: active,
            hint_even: panel.bg(Gray),
            output: panel,
            output_title: active,
            error: broken,
            filter_bar: active,
            match_highlight: mark,
            color: true,
            mark_cursor: Modifier::UNDERLINED,
        }
    }
    fn role(&mut self, name: &str) -> Option<&mut Style> {
        match name {
            "panel" => Some(&mut self.panel),
            "panel_title_active" => Some(&mut self.panel_title_active),
            "cursor_active" => Some(&mut self.cursor_active),
            "cursor_inactive" => Some(&mut self.cursor_inactive),
            "dir" => Some(&mut self.dir),
            "link" => Some(&mut self.link),
            "broken" => Some(&mut self.broken),
            "exec" => Some(&mut self.exec),
            "mark" => Some(&mut self.mark),
            "dialog" => Some(&mut self.dialog),
            "dialog_title" => Some(&mut self.dialog_title),
            "dialog_selected" => Some(&mut self.dialog_selected),
            "info" => Some(&mut self.info),
            "cmdline" => Some(&mut self.cmdline),
            "hint_odd" => Some(&mut self.hint_odd),
            "hint_even" => Some(&mut self.hint_even),
            "output" => Some(&mut self.output),
            "output_title" => Some(&mut self.output_title),
            "error" => Some(&mut self.error),
            "filter_bar" => Some(&mut self.filter_bar),
            "match_highlight" => Some(&mut self.match_highlight),
            _ => None,
        }
    }
    pub fn from_spec(spec: &ThemeSpec, base: &Theme) -> (Self, Vec<ConfigIssue>) {
        let mut theme = base.clone();
        let mut issues = vec![];
        let depth = Depth::current();
        for (name, value) in &spec.values {
            if name == "base" {
                continue;
            }
            let path = format!("theme.{}.{name}", spec.name);
            let Some(style) = theme.role(name) else {
                issues.push(ConfigIssue::warning(
                    path,
                    crate::i18n::pick("알 수 없는 역할입니다", "Unknown role"),
                ));
                continue;
            };
            let Some(attrs) = value.as_table() else {
                issues.push(ConfigIssue::warning(
                    path,
                    crate::i18n::pick("표 형식이 필요합니다", "Expected a table"),
                ));
                continue;
            };
            let original = *style;
            for (key, v) in attrs {
                let flag = match key.as_str() {
                    "fg" | "bg" => {
                        if let Some(c) = depth.parse(v) {
                            if key == "fg" {
                                style.fg = Some(c)
                            } else {
                                style.bg = Some(c)
                            }
                        } else {
                            issues.push(ConfigIssue::warning(
                                format!("{path}.{key}"),
                                crate::i18n::pick("잘못된 색입니다", "Invalid color"),
                            ))
                        }
                        continue;
                    }
                    "bold" => Modifier::BOLD,
                    "underline" => Modifier::UNDERLINED,
                    "dim" => Modifier::DIM,
                    "reverse" => Modifier::REVERSED,
                    _ => {
                        issues.push(ConfigIssue::warning(
                            format!("{path}.{key}"),
                            crate::i18n::pick("알 수 없는 속성입니다", "Unknown attribute"),
                        ));
                        continue;
                    }
                };
                match v.as_bool() {
                    Some(true) => *style = style.add_modifier(flag),
                    Some(false) => *style = style.remove_modifier(flag),
                    None => issues.push(ConfigIssue::warning(
                        format!("{path}.{key}"),
                        crate::i18n::pick("불리언이 필요합니다", "Expected a boolean"),
                    )),
                }
            }
            if matches!(name.as_str(), "panel" | "cursor_active" | "dialog")
                && style
                    .fg
                    .zip(style.bg)
                    .is_some_and(|(a, b)| color::equivalent(a, b))
            {
                *style = original;
                issues.push(ConfigIssue::warning(
                    path,
                    crate::i18n::pick(
                        "글자색과 배경색이 같아 원래 역할로 복원했습니다",
                        "Identical text and background colors. Restored inherited style.",
                    ),
                ))
            }
        }
        (theme, issues)
    }
    pub(crate) fn catalog<'a>(
        config: &'a Config,
        issues: &mut Vec<ConfigIssue>,
    ) -> BTreeMap<&'a str, Self> {
        let mut themes: BTreeMap<_, _> = BUILTINS
            .iter()
            .copied()
            .map(|n| (n, Self::builtin(n).unwrap()))
            .collect();
        let mut pending: BTreeMap<_, _> =
            config.themes.iter().map(|s| (s.name.as_str(), s)).collect();
        // 상속 체인을 반복문으로 풀어 깊은 설정에서도 호출 스택을 보호한다.
        while let Some(&first) = pending.keys().next() {
            let mut chain = vec![];
            let mut name = first;
            while let Some(spec) = pending.remove(name) {
                chain.push(spec);
                name = spec
                    .values
                    .get("base")
                    .map_or("default", |v| v.as_str().unwrap_or(""));
                if themes.contains_key(name) {
                    break;
                }
            }
            let mut base = themes.get(name).cloned().unwrap_or_else(|| {
                issues.push(ConfigIssue::warning(
                    format!("theme.{}.base", chain.last().unwrap().name),
                    crate::i18n::pick(
                        "기본 테마가 없거나 순환 상속입니다",
                        "Unknown base theme or inheritance loop",
                    ),
                ));
                Self::default()
            });
            for spec in chain.into_iter().rev() {
                let (theme, warnings) = Self::from_spec(spec, &base);
                issues.extend(warnings);
                base = theme;
                themes.insert(&spec.name, base.clone());
            }
        }
        themes
    }
    pub fn resolve(config: &Config, cli: Option<&str>, issues: &mut Vec<ConfigIssue>) -> Self {
        Self::selection(config, cli, issues).1
    }
    pub(crate) fn selection(
        config: &Config,
        cli: Option<&str>,
        issues: &mut Vec<ConfigIssue>,
    ) -> (String, Self, bool) {
        let themes = Self::catalog(config, issues);
        let mut selected_name = "default";
        let mut forced = false;
        let env = std::env::var("SEL_THEME").ok();
        let mut selected = Self::default();
        for (key, name) in [
            ("general.theme", config.theme.as_deref()),
            ("SEL_THEME", env.as_deref()),
            ("--theme", cli),
        ] {
            if let Some(n) = name {
                if let Some(theme) = themes.get(n) {
                    selected_name = n;
                    forced = key != "general.theme";
                    selected = theme.clone()
                } else {
                    issues.push(ConfigIssue::warning(
                        key,
                        crate::localized!(
                            format,
                            "알 수 없는 테마입니다 ({n})",
                            "Unknown theme ({n})"
                        ),
                    ))
                }
            }
        }
        if Self::color_disabled() {
            selected = Self::mono()
        }
        (selected_name.to_owned(), selected, forced)
    }
}
