use crossterm::event::{KeyCode, KeyEvent, KeyModifiers as M};
use std::{fmt, str::FromStr};
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct KeyChord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: Key,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    Char(char),
    F(u8),
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Insert,
    Delete,
    Backspace,
    Enter,
    Tab,
    BackTab,
    Esc,
}
impl KeyChord {
    /// 터미널이 같은 바이트로 보내는 `ctrl+5`(0x1D)를 `ctrl+]`로, `ctrl+4`(0x1C)를 `ctrl+\`로 통일한다.
    fn canonicalize(&mut self) {
        if self.ctrl && !self.alt && !self.shift {
            match self.key {
                Key::Char('5') => self.key = Key::Char(']'),
                Key::Char('4') => self.key = Key::Char('\\'),
                _ => (),
            }
        }
    }
    pub fn normalize(event: KeyEvent) -> Option<Self> {
        let m = event.modifiers;
        if !(m - (M::CONTROL | M::ALT | M::SHIFT)).is_empty() {
            return None;
        }
        let key = match event.code {
            KeyCode::Char(c) => Key::Char(c),
            KeyCode::F(n) => Key::F(n),
            KeyCode::Up => Key::Up,
            KeyCode::Down => Key::Down,
            KeyCode::Left => Key::Left,
            KeyCode::Right => Key::Right,
            KeyCode::PageUp => Key::PageUp,
            KeyCode::PageDown => Key::PageDown,
            KeyCode::Home => Key::Home,
            KeyCode::End => Key::End,
            KeyCode::Insert => Key::Insert,
            KeyCode::Delete => Key::Delete,
            KeyCode::Backspace => Key::Backspace,
            KeyCode::Enter => Key::Enter,
            KeyCode::Tab => Key::Tab,
            KeyCode::BackTab => Key::BackTab,
            KeyCode::Esc => Key::Esc,
            _ => return None,
        };
        let mut chord = Self {
            ctrl: m.contains(M::CONTROL),
            alt: m.contains(M::ALT),
            shift: m.contains(M::SHIFT) && !matches!(key, Key::Char(_) | Key::BackTab),
            key,
        };
        chord.canonicalize();
        Some(chord)
    }
}
impl FromStr for KeyChord {
    type Err = anyhow::Error;
    fn from_str(raw: &str) -> anyhow::Result<Self> {
        let lower = raw.to_ascii_lowercase();
        let mut s = lower.as_str();
        let mut out = Self {
            ctrl: false,
            alt: false,
            shift: false,
            key: Key::Esc,
        };
        while s != "+"
            && let Some((prefix, tail)) = s.split_once('+')
        {
            let flag = match prefix {
                "ctrl" => &mut out.ctrl,
                "alt" => &mut out.alt,
                "shift" => &mut out.shift,
                _ => crate::localized!(anyhow::bail, "잘못된 키: {raw}", "Invalid key: {raw}"),
            };
            anyhow::ensure!(
                !*flag,
                crate::localized!(format, "중복 수정자: {raw}", "Duplicate modifier: {raw}")
            );
            *flag = true;
            s = tail;
        }
        out.key = match s {
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "home" => Key::Home,
            "end" => Key::End,
            "insert" => Key::Insert,
            "delete" => Key::Delete,
            "backspace" => Key::Backspace,
            "enter" => Key::Enter,
            "tab" => Key::Tab,
            "backtab" => Key::BackTab,
            "esc" => Key::Esc,
            v if v.parse::<char>().is_ok() => Key::Char(v.parse()?),
            v if v.starts_with('f') => Key::F(v[1..].parse()?),
            _ => crate::localized!(anyhow::bail, "잘못된 키: {raw}", "Invalid key: {raw}"),
        };
        out.canonicalize();
        Ok(out)
    }
}
impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (enabled, label) in [
            (self.ctrl, "ctrl+"),
            (self.alt, "alt+"),
            (self.shift, "shift+"),
        ] {
            if enabled {
                write!(f, "{label}")?
            }
        }
        match self.key {
            Key::Char(c) => write!(f, "{c}"),
            Key::F(n) => write!(f, "f{n}"),
            k => write!(f, "{}", format!("{k:?}").to_lowercase()),
        }
    }
}
