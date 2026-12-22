//! `sel --keytest --check <프로파일>`: 프로파일의 고유 키가 호스트(OS·브라우저·IDE)를 거쳐 도달하는지 하나씩 확인한다.
//! 진단 전용이며 어떤 동작도 실행하지 않는다. 상태 기계(`Check`)는 터미널과 무관하게 테스트할 수 있다.
use crate::{
    action::Action,
    input::{
        chord::{Key, KeyChord},
        keymap::{self, Keymap},
    },
    text::*,
    ui::{put, theme::Theme},
};
use crossterm::event::*;
use ratatui::{Terminal, backend::Backend};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Key(KeyChord),
    /// `Esc` 다음 숫자 키(0~9)
    Esc(u8),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub target: Target,
    pub action: Action,
    pub empty_only: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Reached,
    Blocked,
}
/// 키 한 번을 처리한 결과(화면 안내용).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feedback {
    Reached,
    Blocked,
    /// `Esc`를 받았고 숫자를 기다린다.
    Armed,
    /// 목표가 아닌 다른 키
    Other(String),
    /// 모든 항목을 마쳤다.
    Done,
}
pub struct Check {
    pub name: String,
    pub items: Vec<Item>,
    pub results: Vec<Status>,
    armed: Option<Duration>,
}
impl Check {
    pub fn new(map: &Keymap) -> Self {
        let mut items: Vec<_> = map
            .declared()
            .iter()
            .map(|d| Item {
                target: Target::Key(d.chord),
                action: d.action,
                empty_only: d.empty_only,
            })
            .collect();
        items.extend((1..=10u8).filter_map(|n| {
            keymap::function(n).map(|action| Item {
                target: Target::Esc(n % 10),
                action,
                empty_only: false,
            })
        }));
        Self {
            name: map.name.clone(),
            items,
            results: vec![],
            armed: None,
        }
    }
    pub fn current(&self) -> Option<&Item> {
        self.items.get(self.results.len())
    }
    pub fn done(&self) -> bool {
        self.results.len() >= self.items.len()
    }
    pub fn armed(&self) -> bool {
        self.armed.is_some()
    }
    pub fn prompt(item: &Item) -> String {
        let key = match item.target {
            Target::Key(c) => c.to_string(),
            Target::Esc(d) => crate::localized!(format, "Esc 다음 {d}", "Esc then {d}"),
        };
        let note = if item.empty_only {
            crate::i18n::pick(" [명령줄이 빌 때]", " [empty command line]")
        } else {
            ""
        };
        format!("{key} ({}){note}", item.action.label())
    }
    fn finish(&mut self, status: Status) -> Feedback {
        self.armed = None;
        self.results.push(status);
        match status {
            Status::Reached => Feedback::Reached,
            Status::Blocked => Feedback::Blocked,
        }
    }
    /// 키 하나를 처리한다. `now`는 `Esc` 접두 만료(800ms) 판단용 경과 시간.
    pub fn on_key(&mut self, chord: Option<KeyChord>, now: Duration) -> Feedback {
        let Some(item) = self.current().copied() else {
            return Feedback::Done;
        };
        let Some(c) = chord else {
            self.armed = None;
            return Feedback::Other(crate::i18n::pick("미지원", "Unsupported").into());
        };
        let plain = !c.ctrl && !c.alt && !c.shift;
        // 막힘 표시 키: 프로파일은 Enter/Tab 을 바인딩하지 않는다(고정 키).
        if plain && matches!(c.key, Key::Enter | Key::Tab) {
            return self.finish(Status::Blocked);
        }
        match item.target {
            Target::Key(t) if t == c => self.finish(Status::Reached),
            Target::Key(_) => Feedback::Other(c.to_string()),
            Target::Esc(d) => {
                let armed = self.armed.take().is_some_and(|t| now < t);
                if plain && c.key == Key::Esc {
                    self.armed = Some(now + keymap::TIMEOUT);
                    return Feedback::Armed;
                }
                let digit = matches!(c.key, Key::Char(ch) if ch.to_digit(10) == Some(d.into()));
                if digit && !c.ctrl && !c.shift && (c.alt || armed) {
                    self.finish(Status::Reached)
                } else {
                    Feedback::Other(c.to_string())
                }
            }
        }
    }
    fn counts(&self) -> (usize, usize, usize) {
        let reached = self
            .results
            .iter()
            .filter(|s| **s == Status::Reached)
            .count();
        let blocked = self.results.len() - reached;
        (reached, blocked, self.items.len() - self.results.len())
    }
    fn blocked(&self) -> impl Iterator<Item = &Item> {
        self.items
            .iter()
            .zip(&self.results)
            .filter(|(_, s)| **s == Status::Blocked)
            .map(|(i, _)| i)
    }
    /// 한 줄 요약. 예: `도달 36개 / 막힘 2개: ctrl+y(복사), Esc 다음 5(복사)`
    pub fn summary(&self) -> String {
        let (reached, blocked, left) = self.counts();
        let mut s = crate::localized!(
            format,
            "도달 {reached}개 / 막힘 {blocked}개",
            "{reached} received / {blocked} blocked"
        );
        if left > 0 {
            s.push_str(&crate::localized!(
                format,
                " / 미확인 {left}개",
                " / {left} untested"
            ));
        }
        if blocked > 0 {
            let list: Vec<_> = self
                .blocked()
                .map(|i| {
                    let key = match i.target {
                        Target::Key(c) => c.to_string(),
                        Target::Esc(d) => crate::localized!(format, "Esc 다음 {d}", "Esc then {d}"),
                    };
                    format!("{key}({})", i.action.label())
                })
                .collect();
            s.push_str(&format!(": {}", list.join(", ")));
        }
        s
    }
    /// 막힌 키를 `[keys]`로 바꾸는 설정 예시(복사해서 쓰는 화면 출력용).
    pub fn override_example(&self) -> Vec<String> {
        let mut lines = vec![];
        for (section, empty) in [("keys", false), ("keys_when_cmdline_empty", true)] {
            let rows: Vec<_> = self
                .blocked()
                .filter_map(|i| match i.target {
                    Target::Key(c) if i.empty_only == empty => Some((c, i.action)),
                    _ => None,
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            lines.push(format!("[{section}]"));
            for (c, a) in rows {
                lines.push(crate::localized!(format, "\"{}\" = \"none\"  # {}: 막힘 — 이 줄을 지우거나 \"{}\" 로 다른 키를 지정하세요", "\"{}\" = \"none\"  # {}: blocked — remove this line or bind another key to \"{}\"",
                    c.to_string().replace('\\', "\\\\"),
                    a.label(),
                    a.name()
                ));
            }
        }
        if self.blocked().any(|i| matches!(i.target, Target::Esc(_))) {
            lines.push(crate::i18n::pick("# Esc+숫자가 막혔다면 Esc 를 누른 뒤 800ms 안에 숫자를 누르거나 Alt+숫자를 시도하세요.", "# If Esc+digit is blocked, press the digit within 800ms of Esc or try Alt+digit.").into());
        }
        lines
    }
    /// 종료 후 표준 출력에 남기는 전체 보고.
    pub fn report(&self) -> String {
        let mut out = crate::localized!(
            format,
            "키 점검 결과 [{}]\n{}\n",
            "Key check [{}]\n{}\n",
            self.name,
            self.summary()
        );
        let ex = self.override_example();
        if !ex.is_empty() {
            out.push_str(crate::i18n::pick(
                "\n설정 파일에 붙여 넣을 예시(키를 바꾸려면 값 부분을 고치세요):\n",
                "\nConfig example (edit values to change bindings):\n",
            ));
            for l in ex {
                out.push_str(&l);
                out.push('\n');
            }
        }
        out
    }
}

pub fn run<B: Backend<Error = std::io::Error>>(
    terminal: &mut Terminal<B>,
    check: &mut Check,
    theme: &Theme,
) -> anyhow::Result<()> {
    let start = Instant::now();
    let mut note = String::from(crate::i18n::pick(
        "진단 전용: 어떤 동작도 실행하지 않습니다",
        "Diagnostics only. No actions will run.",
    ));
    let mut previous_ctrl_c = false;
    let mut dirty = true;
    loop {
        if dirty {
            terminal.draw(|f| {
                let r = f.area();
                let (w, h) = (r.width, r.height);
                if h < 6 || w == 0 {
                    return;
                }
                let line = |f: &mut ratatui::Frame, y: u16, s: &str, st| {
                    put(f, 0, y, w, &truncate_end(s, w.into(), ellipsis()), st)
                };
                line(
                    f,
                    0,
                    &crate::localized!(format, "키 도달 점검 [{}] {}/{}", "Key check [{}] {}/{}",
                        check.name,
                        check.results.len().min(check.items.len()),
                        check.items.len()
                    ),
                    theme.dialog_title,
                );
                match check.current() {
                    Some(item) => {
                        line(
                            f,
                            2,
                            &crate::localized!(format, "이 키를 누르세요: {}", "Press this key: {}", Check::prompt(item)),
                            theme.dialog,
                        );
                        line(
                            f,
                            3,
                            if check.armed() {
                                crate::i18n::pick("Esc 입력됨 - 이어서 숫자를 누르세요", "Esc received - press a digit")
                            } else {
                                crate::i18n::pick("호스트가 가로채 도달하지 않으면 Enter 또는 Tab 으로 '막힘' 표시", "If intercepted, press Enter or Tab to mark as blocked")
                            },
                            theme.panel,
                        );
                    }
                    None => {
                        line(f, 2, &check.summary(), theme.dialog);
                        line(
                            f,
                            3,
                            crate::i18n::pick("아무 키나 누르면 종료하고 설정 예시를 출력합니다", "Press any key to exit and print config suggestions"),
                            theme.panel,
                        );
                    }
                }
                line(f, 4, &note, theme.panel);
                let rows = usize::from(h) - 6;
                for (i, (item, st)) in check
                    .items
                    .iter()
                    .zip(&check.results)
                    .rev()
                    .take(rows)
                    .enumerate()
                {
                    let mark = if *st == Status::Reached {
                        crate::i18n::pick("도달", "Received")
                    } else {
                        crate::i18n::pick("막힘", "Blocked")
                    };
                    line(
                        f,
                        6 + i as u16,
                        &format!("{mark}  {}", Check::prompt(item)),
                        theme.panel,
                    );
                }
                line(
                    f,
                    h - 1,
                    crate::i18n::pick("종료: Ctrl+C 두 번 (중간 종료 시 미확인 항목은 요약에 표시)", "Press Ctrl+C twice to quit. Untested keys appear in the summary."),
                    theme.dialog_title,
                );
            })?;
            dirty = false
        }
        if !poll(Duration::from_millis(50))? {
            continue;
        }
        let Event::Key(k) = read()? else {
            dirty = true;
            continue;
        };
        if k.kind == KeyEventKind::Release {
            continue;
        }
        dirty = true;
        let chord = KeyChord::normalize(k);
        let ctrl_c = chord.is_some_and(|c| c.ctrl && !c.alt && c.key == Key::Char('c'));
        if ctrl_c && previous_ctrl_c {
            break;
        }
        previous_ctrl_c = ctrl_c;
        if check.done() {
            break;
        }
        let shown = chord.map_or_else(
            || crate::i18n::pick("미지원", "Unsupported").into(),
            |c| c.to_string(),
        );
        let feedback = check.on_key(chord, start.elapsed());
        note = match feedback {
            Feedback::Reached => crate::localized!(format, "도달: {shown}", "Received: {shown}"),
            Feedback::Blocked => {
                crate::i18n::pick("막힘으로 표시했습니다", "Marked as blocked").into()
            }
            Feedback::Armed => crate::i18n::pick("Esc 입력됨", "Esc received").into(),
            Feedback::Other(s) => crate::localized!(
                format,
                "다른 키가 도착했습니다: {}",
                "Received a different key: {}",
                sanitize_display(&s)
            ),
            Feedback::Done => String::new(),
        };
    }
    Ok(())
}
