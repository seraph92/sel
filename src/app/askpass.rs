//! SSH 대화형 인증 질문 대화상자(암호·패스프레이즈 마스킹 입력, 호스트 키 예/아니오).
//! 입력한 글자는 화면·히스토리·로그에 남기지 않는다(히스토리는 명령줄에서만 기록되며 이 대화상자는 거치지 않는다).
use super::{AppState, Dialog};
use crate::{
    input::chord::{Key, KeyChord},
    sftp::askpass::{AskAnswer, AskKind, AskReq, wipe},
};
use std::sync::{Arc, atomic::AtomicBool, atomic::Ordering, mpsc::Sender};

/// 접속 중 패널 표시에 붙이는 문구.
pub const WAITING: &str = " (인증 대기)";

pub struct AskState {
    pub prompt: String,
    pub kind: AskKind,
    /// 입력한 암호의 UTF-8 바이트(마스킹 대상). 쓴 뒤 0으로 덮어쓴다.
    secret: Vec<u8>,
    /// 입력한 글자 수(마스크 길이).
    pub chars: usize,
    /// 예/아니오에서 '예'가 선택되었는지(기본 아니오).
    pub yes: bool,
    reply: Sender<AskAnswer>,
    alive: Arc<AtomicBool>,
}
impl AskState {
    fn new(req: AskReq) -> Self {
        Self {
            prompt: req.prompt,
            kind: req.kind,
            secret: vec![],
            chars: 0,
            yes: false,
            reply: req.reply,
            alive: req.alive,
        }
    }
    pub fn stale(&self) -> bool {
        !self.alive.load(Ordering::Acquire)
    }
    fn push(&mut self, c: char) {
        let mut b = [0u8; 4];
        self.secret
            .extend_from_slice(c.encode_utf8(&mut b).as_bytes());
        self.chars += 1;
    }
    fn pop(&mut self) {
        if let Some(mut last) = self.secret.pop() {
            while last & 0xC0 == 0x80 {
                match self.secret.pop() {
                    Some(b) => last = b,
                    None => break,
                }
            }
            self.chars = self.chars.saturating_sub(1);
        }
    }
    fn answer(&mut self, a: AskAnswer) {
        let _ = self.reply.send(a);
    }
}
impl Drop for AskState {
    fn drop(&mut self) {
        wipe(&mut self.secret);
    }
}

impl AppState {
    pub(super) fn ask_event(&mut self, req: AskReq) {
        self.dirty = true;
        self.ask_pending.push_back(req);
        self.show_ask();
    }
    /// 다른 대화상자가 없을 때 다음 질문을 띄운다. 이미 끝난 접속의 질문은 버린다.
    pub(super) fn show_ask(&mut self) {
        if let Some(Dialog::AskPass(a)) = &self.dialog
            && a.stale()
        {
            self.dialog = None;
            self.dirty = true;
        }
        while self.dialog.is_none()
            && let Some(req) = self.ask_pending.pop_front()
        {
            if !req.alive.load(Ordering::Acquire) {
                continue;
            }
            for p in &mut self.panels {
                if let Some(c) = &mut p.connecting
                    && !c.ends_with(crate::i18n::message(WAITING))
                {
                    c.push_str(crate::i18n::message(WAITING))
                }
            }
            self.dialog = Some(Dialog::AskPass(AskState::new(req)));
            self.dirty = true;
        }
        if !matches!(self.dialog, Some(Dialog::AskPass(_))) {
            for p in &mut self.panels {
                if let Some(c) = &mut p.connecting
                    && let Some(base) = c.strip_suffix(crate::i18n::message(WAITING))
                {
                    *c = base.to_owned()
                }
            }
        }
    }
    pub(super) fn ask_key(&mut self, k: KeyChord) -> Option<super::Effect> {
        let Some(Dialog::AskPass(a)) = &mut self.dialog else {
            return None;
        };
        let key = if k.ctrl && k.key == Key::Char('c') {
            Key::Esc
        } else {
            k.key
        };
        let done = match (a.kind, key) {
            (_, Key::Esc) if a.kind != AskKind::YesNo => Some(AskAnswer::Abort),
            (AskKind::Secret, Key::Enter) => Some(AskAnswer::Text(std::mem::take(&mut a.secret))),
            (AskKind::Secret, Key::Backspace) => {
                a.pop();
                None
            }
            (AskKind::Secret, Key::Char('u')) if k.ctrl => {
                wipe(&mut a.secret);
                a.chars = 0;
                None
            }
            (AskKind::Secret, Key::Char(c)) if !k.ctrl && !k.alt && !c.is_control() => {
                a.push(c);
                None
            }
            (AskKind::YesNo, Key::Left | Key::Right | Key::Tab) => {
                a.yes = !a.yes;
                None
            }
            // 명시적으로 '예'를 고른 때만 yes를 전달한다. Esc는 아니오.
            (AskKind::YesNo, Key::Char('y')) if !k.ctrl && !k.alt => Some(AskAnswer::Yes),
            (AskKind::YesNo, Key::Char('n')) if !k.ctrl && !k.alt => Some(AskAnswer::No),
            (AskKind::YesNo, Key::Enter) => {
                Some(if a.yes { AskAnswer::Yes } else { AskAnswer::No })
            }
            (AskKind::YesNo, Key::Esc) => Some(AskAnswer::No),
            (AskKind::Info, Key::Enter) => Some(AskAnswer::Yes),
            _ => None,
        };
        if let Some(ans) = done {
            a.answer(ans);
            self.dialog = None;
            self.show_ask();
        }
        None
    }
}
