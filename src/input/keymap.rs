use super::chord::{Key, KeyChord};
use crate::action::Action::{self, *};
use crate::config::ConfigIssue;
use anyhow::{Result, ensure};
use std::{collections::HashMap, time::Duration};
#[derive(serde::Deserialize)]
struct Profile {
    name: String,
    #[serde(default)]
    description: String,
    keys: HashMap<String, Action>,
    #[serde(default)]
    keys_when_cmdline_empty: HashMap<String, Action>,
    hints: Option<Hints>,
}
#[derive(serde::Deserialize)]
struct Hints {
    slots: [String; 10],
}
type Bindings = HashMap<KeyChord, Action>;
#[derive(Clone)]
pub struct Keymap {
    pub name: String,
    pub description: String,
    keys: Bindings,
    empty: Bindings,
    slots: [String; 10],
    preferred: Vec<KeyChord>,
    declared: Vec<Declared>,
    pub hints: [String; 10],
    deadline: Option<Duration>,
}
/// 프로파일 TOML 이 선언한 바인딩(사용자 덮어쓰기·고정 키 제외). 키 도달 점검과 예약 키 검사에 쓴다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declared {
    pub chord: KeyChord,
    pub action: Action,
    /// `[keys_when_cmdline_empty]` 에서 온 키(명령줄이 비었을 때만 동작)
    pub empty_only: bool,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    Action(Action),
    PaletteHotkeys,
    Escape,
    Text(char),
    Backspace,
    Unmapped,
}
pub const TIMEOUT: Duration = Duration::from_millis(800);
/// `Esc`+숫자(1~10) 에뮬레이션이 부르는 동작(classic 기능키 배치).
pub fn function(n: u8) -> Option<Action> {
    Some(match n {
        1 => Help,
        2 => Find,
        3 => View,
        4 => Edit,
        5 => Copy,
        6 => Move,
        7 => MkDir,
        8 => Delete,
        9 => OpenPalette,
        10 => Quit,
        _ => return None,
    })
}
fn parse(map: HashMap<String, Action>) -> Result<Bindings> {
    let mut result = Bindings::new();
    for (s, a) in map {
        let chord: KeyChord = s.parse()?;
        ensure!(
            !(chord.ctrl && matches!(chord.key, Key::Char('i' | 'm' | 'h' | 'j' | '['))),
            crate::localized!(format, "금지된 키: {s}", "Reserved key: {s}")
        );
        ensure!(
            result.insert(chord, a).is_none(),
            crate::localized!(format, "중복 키: {s}", "Duplicate key: {s}")
        );
    }
    Ok(result)
}
impl Keymap {
    pub fn from_toml(raw: &str) -> Result<Self> {
        let p: Profile = toml::from_str(raw)?;
        let mut keys = Bindings::new();
        for (s, a) in [
            ("up", CursorUp),
            ("down", CursorDown),
            ("pageup", PageUp),
            ("pagedown", PageDown),
            ("home", CursorHome),
            ("end", CursorEnd),
            ("enter", Enter),
            ("tab", SwitchPanel),
            ("ctrl+pageup", GoParent),
            ("ctrl+o", ToggleOutput),
            ("insert", ToggleMark),
        ] {
            keys.insert(s.parse()?, a);
        }
        let declared_keys = parse(p.keys)?;
        let declared_empty = parse(p.keys_when_cmdline_empty)?;
        let mut declared: Vec<_> = declared_keys
            .iter()
            .map(|(&chord, &action)| Declared {
                chord,
                action,
                empty_only: false,
            })
            .chain(declared_empty.iter().map(|(&chord, &action)| Declared {
                chord,
                action,
                empty_only: true,
            }))
            .collect();
        declared.sort_by_key(|d| {
            let order = Action::ALL.iter().position(|a| *a == d.action);
            (order, d.empty_only, d.chord.to_string())
        });
        keys.extend(declared_keys);
        let mut map = Self {
            name: p.name,
            description: p.description,
            keys,
            empty: declared_empty,
            declared,
            slots: p
                .hints
                .map(|h| h.slots)
                .unwrap_or_else(|| std::array::from_fn(|i| function(i as u8 + 1).unwrap().name())),
            preferred: vec![],
            hints: Default::default(),
            deadline: None,
        };
        map.refresh_hints(&[]);
        Ok(map)
    }
    /// 프로파일이 선언한 고유 바인딩(동작 순서). 사용자 덮어쓰기는 반영하지 않는다.
    pub fn declared(&self) -> &[Declared] {
        &self.declared
    }
    pub fn hint_action(&self, index: usize) -> Option<Action> {
        let slot = self.slots.get(index)?;
        Action::named(slot)
    }
    pub fn labels(&self, a: Action) -> String {
        let mut keys: Vec<_> = self
            .keys
            .iter()
            .chain(&self.empty)
            .filter(|(_, v)| **v == a)
            .map(|(k, _)| k.to_string())
            .collect();
        keys.sort();
        for n in 1..=10 {
            if function(n) == Some(a) {
                keys.push(format!("Esc {}", n % 10))
            }
        }
        keys.join(", ")
    }
    pub fn pending(&self) -> bool {
        self.deadline.is_some()
    }
    pub fn expire(&mut self, now: Duration) -> bool {
        if self.deadline.is_some_and(|d| now >= d) {
            self.deadline = None;
            true
        } else {
            false
        }
    }
    pub fn feed(&mut self, k: KeyChord, now: Duration, empty: bool) -> Vec<Input> {
        let mut out = vec![];
        let pending = self.deadline.take();
        let prefix = pending.is_some_and(|d| now < d);
        if (k.alt || prefix)
            && !k.ctrl
            && !k.shift
            && let Key::Char(c) = k.key
            && let Some(d) = c.to_digit(10)
        {
            let n = if d == 0 { 10 } else { d as u8 };
            let action = function(n);
            if pending.is_some() && !prefix {
                out.push(Input::Escape)
            }
            out.push(action.map_or(Input::Unmapped, Input::Action));
            return out;
        }
        if prefix && !k.ctrl && !k.shift && !k.alt && matches!(k.key, Key::Char('m' | 'M')) {
            out.push(Input::PaletteHotkeys);
            return out;
        }
        if pending.is_some() {
            out.push(Input::Escape)
        }
        if k.key == Key::Esc {
            self.deadline = Some(now + TIMEOUT);
            return out;
        }
        let action = {
            if empty || pending.is_some() {
                self.empty.get(&k)
            } else {
                None
            }
        }
        .or_else(|| self.keys.get(&k));
        out.push(match (action, k.key) {
            (Some(&a), _) => Input::Action(a),
            (None, Key::Backspace) if !k.alt && !k.ctrl => Input::Backspace,
            (None, Key::Char(c)) if !k.alt && !k.ctrl && !c.is_control() => Input::Text(c),
            _ => Input::Unmapped,
        });
        out
    }
}

fn distance(a: &str, b: &str) -> usize {
    let mut costs: Vec<_> = (0..=b.chars().count()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut prev = costs[0];
        costs[0] = i + 1;
        for (j, y) in b.chars().enumerate() {
            let old = costs[j + 1];
            costs[j + 1] = (old + 1).min(costs[j] + 1).min(prev + usize::from(x != y));
            prev = old;
        }
    }
    costs.last().copied().unwrap_or_default()
}
pub(crate) fn binding(raw: &str, value: &str) -> Result<(KeyChord, Option<Action>), String> {
    let key: KeyChord = raw
        .parse()
        .map_err(|_| crate::i18n::pick("잘못된 키", "Invalid key"))?;
    if key.ctrl && matches!(key.key, Key::Char('i' | 'm' | 'h' | 'j' | '[')) {
        return Err(crate::i18n::pick(
            "터미널에서 다른 키와 구분되지 않아 사용할 수 없습니다",
            "Indistinguishable from another terminal key",
        )
        .into());
    }
    if !key.alt
        && !key.shift
        && matches!(
            (key.ctrl, key.key),
            (true, Key::Char('o' | 'c') | Key::PageUp)
                | (
                    false,
                    Key::Esc
                        | Key::Enter
                        | Key::Tab
                        | Key::Up
                        | Key::Down
                        | Key::Left
                        | Key::Right
                        | Key::PageUp
                        | Key::PageDown
                        | Key::Home
                        | Key::End
                        | Key::Backspace
                )
        )
    {
        return Err(crate::i18n::pick(
            "고정 키는 변경할 수 없습니다",
            "Fixed keys cannot be changed",
        )
        .into());
    }
    if matches!(key.key, Key::F(0))
        || matches!(key.key,Key::Char(c) if c.is_control()||key.alt&&c.is_ascii_digit())
    {
        return Err(crate::i18n::pick("사용할 수 없는 키입니다", "Key unavailable").into());
    }
    if value == "none" {
        return Ok((key, None));
    }
    if let Some(action) = Action::named(value) {
        return Ok((key, Some(action)));
    }
    let mut message = crate::localized!(
        format,
        "알 수 없는 액션 '{value}'",
        "Unknown action '{value}'"
    );
    if let Some((_, name)) = Action::ALL
        .iter()
        .map(|a| a.name())
        .map(|name| (distance(value, &name), name))
        .min()
        .filter(|(n, _)| *n <= 2)
    {
        message.push_str(&crate::localized!(
            format,
            " ({name}를 의미하나요?)",
            " (did you mean {name}?)"
        ));
    }
    Err(message)
}
impl Keymap {
    pub fn with_user(
        mut self,
        user: &[(String, String)],
        empty: &[(String, String)],
    ) -> (Self, Vec<ConfigIssue>) {
        let mut warnings = vec![];
        let mut preferred = vec![];
        let had = |m: &Self, a: Action| m.keys.values().chain(m.empty.values()).any(|&v| v == a);
        // 프로파일이 처음부터 Esc+숫자로만 부르는 동작(remote-win 의 종료·팔레트)은 경고하지 않는다.
        let had_quit = had(&self, Quit);
        let had_palette = had(&self, OpenPalette);
        for (section, items, map) in [
            ("keys", user, &mut self.keys),
            ("keys_when_cmdline_empty", empty, &mut self.empty),
        ] {
            let mut seen = std::collections::HashSet::new();
            for (raw, value) in items {
                let path = format!("{section}.{raw:?}");
                match binding(raw, value) {
                    Err(message) => warnings.push(ConfigIssue::warning(path, message)),
                    Ok((key, action)) => {
                        if !seen.insert(key) {
                            warnings.push(ConfigIssue::warning(
                                path,
                                crate::i18n::pick("중복 키입니다", "Duplicate key"),
                            ));
                            continue;
                        }
                        if let Some(action) = action {
                            map.insert(key, action);
                            preferred.push(key)
                        } else {
                            map.remove(&key);
                        }
                    }
                }
            }
        }
        for (a, msg, had) in [
            (
                Quit,
                crate::i18n::pick(
                    "종료 키가 없습니다. Esc 0 또는 팔레트를 사용하세요",
                    "No quit key. Use Esc 0 or the palette.",
                ),
                had_quit,
            ),
            (
                OpenPalette,
                crate::i18n::pick(
                    "팔레트 키가 없습니다. Esc 9를 사용하세요",
                    "No palette key. Use Esc 9.",
                ),
                had_palette,
            ),
        ] {
            if had
                && !self
                    .keys
                    .values()
                    .chain(self.empty.values())
                    .any(|&v| v == a)
            {
                warnings.push(ConfigIssue::warning("keys", msg))
            }
        }
        self.refresh_hints(&preferred);
        self.preferred = preferred;
        (self, warnings)
    }

    pub fn relabel(&mut self) {
        let preferred = std::mem::take(&mut self.preferred);
        self.refresh_hints(&preferred);
        self.preferred = preferred;
    }
    fn refresh_hints(&mut self, preferred: &[KeyChord]) {
        self.hints = self.slots.each_ref().map(|slot| {
            let Some(a) = Action::named(slot) else {
                return slot.clone();
            };
            let first = self
                .keys
                .iter()
                .chain(&self.empty)
                .filter(|(_, v)| **v == a)
                .map(|(k, _)| *k)
                .min_by_key(|k| {
                    (
                        !preferred.contains(k),
                        !matches!(k.key, Key::F(_)),
                        k.to_string(),
                    )
                });
            let label = match first {
                Some(k) if !k.alt && !k.shift && !k.ctrl => match k.key {
                    Key::F(n) if self.name == "classic" || a == Find && n == 2 => n.to_string(),
                    Key::F(n) => format!("F{n}"),
                    _ => k.to_string(),
                },
                Some(k) if k.ctrl && !k.alt && !k.shift => format!(
                    "^{}",
                    k.to_string()
                        .trim_start_matches("ctrl+")
                        .to_ascii_uppercase()
                ),
                Some(k) => k.to_string(),
                None if a == Help && self.name == "remote" => "Esc1".into(),
                // remote-win/remote-mac: 직접 키가 없는 동작은 Esc+숫자를 보여 준다.
                None if self.name.starts_with("remote-") => {
                    let Some(n) = (1..=10).find(|&n| function(n) == Some(a)) else {
                        return "-".into();
                    };
                    format!("Esc{}", n % 10)
                }
                None => return "-".into(),
            };
            format!("{label}{}", a.label())
        })
    }
}
