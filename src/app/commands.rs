use super::*;
use crate::exec::{Classifier, Mode, builtin_cd, output_log::CmdState};
#[derive(Default, PartialEq, Eq, Debug)]
pub enum ViewMode {
    #[default]
    Panels,
    Output,
}
pub struct RunningCmd {
    pub id: u64,
    pub quitting: bool,
}
#[cfg(windows)]
pub(super) fn shell_quote(s: &str) -> String {
    if s.contains([' ', '&', '|', '(', ')', '^', '<', '>']) {
        format!("\"{s}\"")
    } else {
        s.to_owned()
    }
}
#[cfg(unix)]
pub(super) fn shell_quote(s: &str) -> String {
    let safe = !s.is_empty()
        && s.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '+' | ',' | ':' | '@' | '=')
        });
    if safe {
        s.to_owned()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}
impl AppState {
    pub(super) fn toggle_output(&mut self) {
        if self.view == ViewMode::Panels {
            self.view = ViewMode::Output
        } else {
            self.view = ViewMode::Panels;
            self.refresh = true
        }
    }
    pub(super) fn escape(&mut self) {
        if self.cmdline.text.is_empty() && self.view == ViewMode::Output {
            self.toggle_output()
        } else {
            self.cmdline = Default::default()
        }
    }
    /// 선택한(마크된) 항목 또는 커서 항목의 이름을 셸 안전 형식으로 명령줄에 넣는다.
    pub(super) fn insert_name(&mut self) {
        let p = &self.panels[self.active];
        let names: Vec<String> = if !p.marked.is_empty() {
            p.source
                .iter()
                .filter(|e| p.marked.contains(&e.name))
                .map(|e| e.name.to_string_lossy().into_owned())
                .filter(|n| n != "..")
                .collect()
        } else {
            p.get_entry(p.cursor)
                .map(|e| e.name.to_string_lossy().into_owned())
                .filter(|n| n != "..")
                .into_iter()
                .collect()
        };
        if names.is_empty() {
            return;
        }
        #[cfg(windows)]
        if names
            .iter()
            .any(|n| n.contains(['%', '"']) || n.chars().any(char::is_control))
        {
            self.message(
                crate::i18n::pick(
                    "cmd.exe가 다르게 해석할 수 있는 이름은 삽입할 수 없습니다",
                    "Cannot insert names that cmd.exe may reinterpret",
                )
                .into(),
            );
            return;
        }
        let quoted: Vec<String> = names.iter().map(|n| shell_quote(n)).collect();
        let insert = quoted.join(" ");
        let need_leading_space =
            !self.cmdline.text.is_empty() && !self.cmdline.text.ends_with(char::is_whitespace);
        if need_leading_space {
            self.cmdline.text.push(' ');
        }
        self.cmdline.text.push_str(&insert);
        self.cmdline.text.push(' ');
        self.cmdline.cursor = text::clusters(&self.cmdline.text).count();
    }
    pub(super) fn scroll_output(&mut self, a: Action) {
        let height = self.rows + 2;
        let end = self.output.visual_len(self.width).saturating_sub(height);
        let pos = if self.output.follow {
            end
        } else {
            self.output.scroll
        };
        self.output.scroll = match a {
            CursorHome => 0,
            CursorEnd => end,
            CursorUp => pos.saturating_sub(1),
            CursorDown => pos + 1,
            PageUp => pos.saturating_sub(height - 1),
            PageDown => pos + height - 1,
            _ => pos,
        }
        .min(end);
        self.output.follow = self.output.scroll == end;
    }
    /// 진행 중인 압축 열기를 모두 취소한다.
    pub(super) fn cancel_open(&mut self) -> bool {
        let mut any = false;
        for p in &mut self.panels {
            any |= p.cancel_open()
        }
        any
    }
    /// 확장자와 무관하게 내용(매직 바이트)으로 커서의 파일을 압축으로 연다.
    pub(super) fn open_as_archive(&mut self) -> Option<Effect> {
        let index = self.active;
        let p = &mut self.panels[index];
        let Some(dir) = p.local_path() else {
            self.message(
                crate::i18n::pick(
                    "압축 파일 안의 파일은 압축으로 열 수 없습니다",
                    "Nested archives are not supported",
                )
                .into(),
            );
            return None;
        };
        let target = p
            .get_entry(p.cursor)
            .filter(|e| !e.directory())
            .map(|e| dir.join(&e.name));
        let Some(path) = target else {
            self.message(
                crate::i18n::pick("압축으로 열 파일을 선택하세요", "Select an archive to open")
                    .into(),
            );
            return None;
        };
        Some(p.open_archive(index, path, false))
    }
    pub(super) fn busy(&mut self) -> bool {
        if self.running.is_some() {
            self.message(
                crate::i18n::pick(
                    "명령이 실행 중입니다 (Ctrl+C로 중단)",
                    "Command running (Ctrl+C to stop)",
                )
                .into(),
            );
            true
        } else {
            false
        }
    }
    pub(super) fn command(&mut self) -> Option<Effect> {
        if self.busy() {
            return None;
        }
        if !self.cmdline.text.trim().is_empty()
            && builtin_cd(&self.cmdline.text).is_none()
            && self.panels[self.active].local_path().is_none()
        {
            // 명령줄은 그대로 두고 이유만 알린다.
            self.message(crate::i18n::message(vfs::msg::SHELL).into());
            return None;
        }
        let text = std::mem::take(&mut self.cmdline).text;
        let line = text.trim();
        if line.is_empty() {
            return None;
        }
        if let Some(warning) = self.history.record(&text) {
            self.message(warning)
        }
        let p = &mut self.panels[self.active];
        if let Some(arg) = builtin_cd(&text) {
            if arg.starts_with("sftp://") || arg.starts_with("ssh://") {
                return self.connect_to(arg);
            }
            let local = p.vfs.is_local();
            let loc = match arg {
                "-" => p.previous.clone().map(|path| Location {
                    vfs: p.previous_vfs.clone().unwrap_or_default(),
                    path,
                }),
                "" | "~" if local => self.home.clone().map(|path| Location {
                    vfs: p.vfs.clone(),
                    path,
                }),
                "" | "~" => Some(Location {
                    vfs: p.vfs.clone(),
                    path: p.vfs.home(),
                }),
                #[cfg(windows)]
                s if local
                    && s.len() == 2
                    && s.ends_with(':')
                    && s.as_bytes()[0].is_ascii_alphabetic() =>
                {
                    Some(Location {
                        vfs: p.vfs.clone(),
                        path: format!("{s}\\").into(),
                    })
                }
                s if s.starts_with("~/") || cfg!(windows) && s.starts_with("~\\") => {
                    let home = if local {
                        self.home.clone()
                    } else {
                        Some(p.vfs.home())
                    };
                    home.map(|home| Location {
                        vfs: p.vfs.clone(),
                        path: home.join(&s[2..]),
                    })
                }
                s => Some(Location {
                    vfs: p.vfs.clone(),
                    path: p.cwd.join(s),
                }),
            };
            let Some(loc) = loc else {
                self.message(
                    crate::i18n::pick("이동할 디렉터리가 없습니다", "No directory to switch to")
                        .into(),
                );
                return None;
            };
            if local && loc.path.is_file() {
                match crate::archive::classify(&loc.path) {
                    crate::archive::Classified::Supported(_) => {
                        return Some(p.open_archive(self.active, loc.path, true));
                    }
                    crate::archive::Classified::Unsupported(ext) => {
                        self.message(crate::archive::unsupported_message(ext));
                        return None;
                    }
                    crate::archive::Classified::Other => {}
                }
            }
            let effect = p.load_at(self.active, loc);
            p.resolve = true;
            return Some(effect);
        }
        let (cmd, interactive) = Classifier::new(&self.config.commands).classify(line);
        let cwd = p.local_path()?.to_owned();
        if let Mode::Interactive { pause_after } = interactive {
            return Some(Effect::RunInteractive {
                cmdline: cmd.into(),
                cwd,
                pause_after,
            });
        }
        self.sequence += 1;
        let id = self.sequence;
        self.output.begin_command(cmd);
        self.view = ViewMode::Output;
        self.last_interactive = false;
        self.running = Some(RunningCmd {
            id,
            quitting: false,
        });
        Some(Effect::RunCapture {
            id,
            cmdline: cmd.into(),
            cwd,
        })
    }
    pub(super) fn cmd_done(
        &mut self,
        id: u64,
        status: Option<i32>,
        signal: Option<i32>,
        background: bool,
    ) -> Option<Effect> {
        if !self.current(id) {
            return None;
        }
        let running = self.running.take()?;
        self.output.finish();
        self.output.state = if let Some(n) = status {
            CmdState::Exited(n)
        } else if let Some(n) = signal {
            CmdState::Signaled(n)
        } else {
            CmdState::None
        };
        self.dirty = true;
        if background {
            self.background += 1;
            self.bg_ids.push(id);
            self.output.note(crate::i18n::pick(
                "[백그라운드 계속]",
                "[Continuing in background]",
            ));
        }
        if running.quitting {
            self.should_quit = true;
            return Some(Effect::Quit);
        }
        if matches!(
            self.dialog,
            Some(Dialog::Confirm {
                decision: Decision::Quit,
                ..
            })
        ) {
            self.dialog = None
        }
        None
    }
    pub(super) fn current(&self, id: u64) -> bool {
        self.running.as_ref().is_some_and(|r| r.id == id)
    }
}
