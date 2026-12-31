//! 실행 중 키 프로파일 변경 대화상자와 적용·저장.
use super::*;
use crate::input::profile;
use crate::ui::theme::{BUILTINS, Theme};

pub struct ThemePicker {
    pub items: Vec<(String, Theme)>,
    pub selected: usize,
    pub disabled: bool,
}
impl ThemePicker {
    pub fn rows(height: usize) -> usize {
        height.clamp(12, 18) - 5
    }
    pub fn first(&self, rows: usize) -> usize {
        self.selected
            .saturating_sub(rows / 2)
            .min(self.items.len().saturating_sub(rows))
    }
}
/// 선택 가능한 프로파일(고정 5개).
pub const NAMES: [&str; 5] = profile::NAMES;
pub struct EditorPicker {
    pub items: Vec<String>,
    pub selected: usize,
}
pub struct ProfileMenu {
    pub selected: usize,
    pub language: Option<crate::i18n::Language>,
    pub themes: Option<ThemePicker>,
    pub editors: Option<EditorPicker>,
    /// 대화상자를 열 때의 현재 프로파일 이름(● 표시)
    pub current: String,
    /// (이름, 설명)
    pub items: Vec<(String, String)>,
}
impl AppState {
    pub fn active_theme(&self) -> &Theme {
        if let Some(Dialog::Profile(menu)) = &self.dialog
            && let Some(picker) = &menu.themes
            && !picker.disabled
        {
            return &picker.items[picker.selected].1;
        }
        &self.theme
    }
    pub(super) fn open_editors(&mut self) {
        let Some(Dialog::Profile(menu)) = &mut self.dialog else {
            return;
        };
        let items = crate::exec::interactive::available_editors();
        if items.is_empty() {
            self.message(
                crate::i18n::pick("실행 가능한 편집기를 찾지 못했습니다", "No editor found").into(),
            );
            return;
        }
        let selected = self
            .config
            .editor
            .as_deref()
            .and_then(|cur| items.iter().position(|x| x == cur))
            .unwrap_or(0);
        menu.editors = Some(EditorPicker { items, selected });
    }
    fn save_selected_editor(&mut self, name: String) {
        use crate::i18n::pick;
        let saved = self
            .config_path
            .as_deref()
            .ok_or_else(|| {
                pick(
                    "설정 파일 경로를 확인할 수 없습니다",
                    "Cannot determine config path",
                )
                .to_owned()
            })
            .and_then(|p| crate::config::save_editor(p, &name));
        if let Err(e) = saved {
            self.error_dialog(vec![e]);
            return;
        }
        self.dialog = None;
        self.config.editor = Some(name.clone());
        let label = text::sanitize_display(&name);
        self.message(crate::localized!(
            format,
            "편집기 저장 완료 · {label}",
            "Editor saved · {label}"
        ));
    }
    pub(super) fn open_themes(&mut self) {
        let Some(Dialog::Profile(menu)) = &mut self.dialog else {
            return;
        };
        let mut catalog = Theme::catalog(&self.config, &mut vec![]);
        let mut items: Vec<_> = BUILTINS
            .iter()
            .filter_map(|&n| catalog.remove(n).map(|t| (n.to_owned(), t)))
            .collect();
        items.extend(catalog.into_iter().map(|(n, t)| (n.to_owned(), t)));
        let selected = items
            .iter()
            .position(|(name, _)| name == &self.theme_name)
            .unwrap_or(0);
        menu.themes = Some(ThemePicker {
            items,
            selected,
            disabled: Theme::color_disabled(),
        });
    }
    fn save_selected_theme(&mut self, name: String, theme: Theme) {
        use crate::i18n::pick;
        let saved = self
            .config_path
            .as_deref()
            .ok_or_else(|| {
                pick(
                    "설정 파일 경로를 확인할 수 없습니다",
                    "Cannot determine config path",
                )
                .to_owned()
            })
            .and_then(|p| crate::config::save_theme(p, &name));
        if let Err(e) = saved {
            self.error_dialog(vec![e]);
            return;
        }
        self.dialog = None;
        self.theme_name = name.clone();
        self.config.theme = Some(name.clone());
        let label = text::sanitize_display(&name);
        if Theme::color_disabled() {
            self.message(
                pick(
                    "테마 저장 완료 · 터미널에서 색상이 꺼져 있습니다",
                    "Theme saved. Terminal colors are disabled.",
                )
                .into(),
            )
        } else {
            self.theme = theme;
            self.message(if self.theme_forced {
                pick(
                    "테마 저장 완료 · 재시작 시 --theme 또는 SEL_THEME 우선",
                    "Theme saved. --theme or SEL_THEME takes precedence on restart.",
                )
                .into()
            } else {
                crate::localized!(format, "테마 저장 완료 · {label}", "Theme saved · {label}")
            })
        }
    }
    pub(super) fn open_profile(&mut self) {
        let items: Vec<_> = NAMES
            .iter()
            .map(|n| {
                let d = profile::load(Some((*n).into()))
                    .map(|k| k.description)
                    .unwrap_or_default();
                ((*n).to_owned(), d)
            })
            .collect();
        let current = self.keymap.name.clone();
        let selected = items.iter().position(|(n, _)| *n == current).unwrap_or(0);
        self.dialog = Some(Dialog::Profile(ProfileMenu {
            selected,
            language: None,
            themes: None,
            editors: None,
            current,
            items,
        }))
    }
    /// 이름의 프로파일로 키맵을 교체한다(사용자 `[keys]` 덮어쓰기 유지). 실패하면 기존 키맵을 유지한다.
    pub fn apply_profile(&mut self, name: &str) -> Result<Vec<crate::config::ConfigIssue>, String> {
        let base = profile::load(Some(name.into())).map_err(|e| e.to_string())?;
        let (keymap, issues) = base.with_user(&self.config.user_keys, &self.config.user_keys_empty);
        self.keymap = keymap;
        Ok(issues)
    }
    pub(super) fn profile_key(&mut self, k: KeyChord) -> Option<Effect> {
        if k.ctrl || k.alt {
            return None;
        }
        let Some(Dialog::Profile(menu)) = &mut self.dialog else {
            return None;
        };
        use crate::i18n::{Language, current, pick};
        if let Some(picker) = &mut menu.editors {
            let last = picker.items.len() - 1;
            match k.key {
                Key::Esc => menu.editors = None,
                Key::Up => picker.selected = picker.selected.saturating_sub(1),
                Key::Down => picker.selected = (picker.selected + 1).min(last),
                Key::Home => picker.selected = 0,
                Key::End => picker.selected = last,
                Key::Enter | Key::Char('s' | 'S') => {
                    let name = picker.items[picker.selected].clone();
                    self.save_selected_editor(name);
                }
                _ => (),
            }
            return None;
        }
        if let Some(picker) = &mut menu.themes {
            let rows = ThemePicker::rows(self.rows + 6);
            let last = picker.items.len() - 1;
            match k.key {
                Key::Esc => menu.themes = None,
                Key::Up => picker.selected = picker.selected.saturating_sub(1),
                Key::Down => picker.selected = (picker.selected + 1).min(last),
                Key::PageUp => picker.selected = picker.selected.saturating_sub(rows),
                Key::PageDown => picker.selected = (picker.selected + rows).min(last),
                Key::Home => picker.selected = 0,
                Key::End => picker.selected = last,
                Key::Enter | Key::Char('s' | 'S') => {
                    let (name, theme) = picker.items[picker.selected].clone();
                    self.save_selected_theme(name, theme)
                }
                _ => (),
            }
            return None;
        }
        if let Some(lang) = &mut menu.language {
            match k.key {
                Key::Esc => menu.language = None,
                Key::Up | Key::Down | Key::Left | Key::Right => {
                    *lang = if *lang == Language::English {
                        Language::Korean
                    } else {
                        Language::English
                    }
                }
                Key::Char('1') => *lang = Language::English,
                Key::Char('2') => *lang = Language::Korean,
                Key::Enter | Key::Char('s' | 'S') => {
                    let language = *lang;
                    let result = self
                        .config_path
                        .as_deref()
                        .ok_or_else(|| {
                            pick(
                                "설정 파일 경로를 확인할 수 없습니다",
                                "Cannot determine config path",
                            )
                            .to_owned()
                        })
                        .and_then(|p| crate::config::save_language(p, language));
                    if let Err(e) = result {
                        self.error_dialog(vec![e]);
                        return None;
                    }
                    language.activate();
                    self.config.language = Some(language);
                    self.keymap.relabel();
                    self.dialog = None;
                    self.message(pick("언어 설정을 저장했습니다", "Language saved").into());
                }
                _ => (),
            }
            return None;
        }
        let last = menu.items.len() - 1;
        match k.key {
            Key::Esc => self.dialog = None,
            Key::Char('t' | 'T') => self.open_themes(),
            Key::Char('e' | 'E') => self.open_editors(),
            Key::Char('l' | 'L') => menu.language = Some(current()),
            Key::Up => menu.selected = menu.selected.saturating_sub(1),
            Key::Down => menu.selected = (menu.selected + 1).min(last),
            Key::Char(c @ '1'..='9') => {
                let i = c as usize - '1' as usize;
                if i <= last {
                    menu.selected = i
                }
            }
            Key::Enter | Key::Char('s' | 'S') => {
                let name = menu.items[menu.selected].0.clone();
                let save = k.key != Key::Enter;
                self.dialog = None;
                self.switch_profile(&name, save)
            }
            _ => (),
        }
        None
    }
    fn switch_profile(&mut self, name: &str, save: bool) {
        let issues = match self.apply_profile(name) {
            Ok(i) => i,
            Err(e) => {
                self.error_dialog(vec![
                    crate::i18n::pick(
                        "키 프로파일을 바꾸지 못했습니다",
                        "Could not change key profile",
                    )
                    .into(),
                    e,
                ]);
                return;
            }
        };
        self.profile_override = Some(name.to_owned());
        let mut note = crate::localized!(
            format,
            "키 프로파일을 {name}로 바꿨습니다",
            "Switched to {name}"
        );
        let mut lines = vec![];
        if save {
            match self.save_profile(name) {
                Ok(()) => {
                    self.profile_override = None;
                    self.config.keys_profile = Some(name.to_owned());
                    note = if self.keys_forced {
                        crate::localized!(
                            format,
                            "키 프로파일을 {name}로 바꾸고 저장했습니다(--keys/SEL_KEYS가 지정되면 그쪽이 우선합니다)",
                            "Saved {name}. --keys or SEL_KEYS takes precedence."
                        )
                    } else {
                        crate::localized!(
                            format,
                            "키 프로파일을 {name}로 바꾸고 설정 파일에 저장했습니다",
                            "Switched to {name} and saved settings"
                        )
                    };
                }
                Err(e) => {
                    lines = vec![
                        crate::localized!(
                            format,
                            "키 프로파일은 {name}로 바꿨지만 설정 파일에 저장하지 못했습니다",
                            "Using {name}, but could not save settings"
                        ),
                        e,
                    ];
                }
            }
        }
        if !issues.is_empty() {
            if lines.is_empty() {
                lines.push(crate::localized!(
                    format,
                    "키 설정 문제 {}개",
                    "Key binding issues: {}",
                    issues.len()
                ));
            }
            lines.extend(issues.iter().take(4).map(crate::config::ConfigIssue::line));
        }
        if lines.is_empty() {
            self.message(note)
        } else {
            self.error_dialog(lines)
        }
    }
    fn error_dialog(&mut self, lines: Vec<String>) {
        self.dialog = Some(Dialog::Error {
            lines,
            selected: 0,
            waiting: false,
        })
    }
    fn save_profile(&self, name: &str) -> Result<(), String> {
        let Some(path) = &self.config_path else {
            return Err(crate::i18n::pick(
                "설정 파일 경로를 확인할 수 없습니다",
                "Cannot determine the config file path",
            )
            .into());
        };
        crate::config::save_keys_profile(path, name)
    }
}
