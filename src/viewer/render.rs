use super::*;
use crate::ui::{cmdline, put, theme::Theme};
use ratatui::Frame;
use std::fmt::Write;

impl Viewer {
    pub fn draw(&self, f: &mut Frame, t: &Theme) {
        let w = f.area().width;
        let h = f.area().height;
        let mode = if self.hex {
            "HEX"
        } else {
            self.src.encoding.name()
        };
        let ending = if self.hex {
            ""
        } else if self.crlf {
            "CRLF"
        } else {
            "LF"
        };
        let meta = format!(" {mode} {ending}  {} B ", self.src.size);
        let title = w.saturating_sub(text::display_width(&meta) as u16);
        put(
            f,
            0,
            0,
            title,
            &text::truncate_start(
                &format!(" {}  {}", pick("보기", "Viewer"), self.name),
                title.into(),
                text::ellipsis(),
            ),
            t.panel_title_active,
        );
        put(f, title, 0, w - title, &meta, t.panel_title_active);
        if self.help {
            let lines = [
                pick(
                    "뷰어 도움말 · 아무 키로 돌아가기",
                    "Viewer help · Press any key to return",
                ),
                pick(
                    "↑ ↓  PgUp PgDn  Home End   이동",
                    "↑ ↓  PgUp PgDn  Home End   Navigate",
                ),
                pick("← → 가로 이동   F2/w 줄 바꿈", "← → Pan   F2/w Wrap"),
                pick(
                    "l 줄 번호   s 구문 강조",
                    "l Line numbers   s Syntax highlighting",
                ),
                pick("F4/x 텍스트 ↔ 16진수", "F4/x Text ↔ Hex"),
                pick(
                    "F5/g 줄 이동 (16진수 모드는 16진수 주소)",
                    "F5/g Go to line or hex offset",
                ),
                pick(
                    "F7 또는 / 검색   n/N 다음/이전 일치 줄",
                    "F7 or / Search   n/N Next/previous matching line",
                ),
                pick(
                    "F8/e 인코딩 변경   Esc 검색 취소",
                    "F8/e Cycle encoding   Esc Cancel search",
                ),
                pick("F3 F10 q Esc 닫기", "F3 F10 q Esc Close"),
            ];
            for (i, line) in lines.iter().enumerate() {
                put(
                    f,
                    0,
                    i as u16 + 1,
                    w,
                    line,
                    if i == 0 { t.dialog_title } else { t.dialog },
                )
            }
            return;
        }
        if self.hex {
            self.draw_hex(f, t)
        } else {
            self.draw_text(f, t)
        }
        let y = h - 2;
        if let Some(p) = &self.prompt {
            let label = match p {
                Prompt::Find => pick(" 검색> ", " Search> "),
                Prompt::Goto if self.hex => pick(" 주소 (16진수)> ", " Offset (hex)> "),
                Prompt::Goto => pick(" 줄> ", " Line> "),
            };
            let x = text::display_width(label) as u16;
            put(f, 0, y, x, label, t.filter_bar);
            cmdline::input(f, x, y, w - x, &self.input, t.cmdline)
        } else {
            let mut status = if self.hex {
                format!(" 0x{:X} / 0x{:X}", self.byte, self.src.size)
            } else {
                let line = (self.top + 1).min(self.count);
                let mut status = format!(
                    " {} {line}/{}  {} {}",
                    pick("줄", "Line"),
                    self.count,
                    pick("열", "Col"),
                    self.left + 1
                );
                if self.done {
                    let _ = write!(
                        status,
                        "  {}%",
                        line.saturating_mul(100) / self.count.max(1)
                    );
                } else {
                    status.push_str(pick("  색인 중…", "  Indexing…"))
                }
                if self.options.word_wrap {
                    status.push_str(pick("  줄 바꿈", "  Wrap"))
                }
                status
            };
            if self.search.is_some() {
                status.push_str(pick("  검색 중… Esc 취소", "  Searching… Esc cancel"))
            }
            if !self.notice.is_empty() {
                status = self.notice.clone()
            }
            put(f, 0, y, w, &status, t.info)
        }
        let keys = if self.hex {
            pick(
                " F1 도움  F4 텍스트  F5 주소  F8 인코딩  q 닫기",
                " F1 Help  F4 Text  F5 Offset  F8 Encoding  q Close",
            )
        } else {
            pick(
                " F1 도움 F2 줄바꿈 F4 Hex F5 이동 F7 검색 F8 인코딩 q 닫기",
                " F1 Help F2 Wrap F4 Hex F5 Go F7 Search F8 Encoding q Close",
            )
        };
        put(f, 0, h - 1, w, keys, t.hint_even);
    }
    fn draw_hex(&self, f: &mut Frame, t: &Theme) {
        let w = f.area().width;
        let unit = hex_width(w.into());
        for y in 1..f.area().height - 2 {
            let pos = self.byte + u64::from(y - 1) * unit;
            let n = self.src.size.saturating_sub(pos).min(unit) as usize;
            if n == 0 {
                put(f, 0, y, w, "", t.panel);
                continue;
            }
            let mut buf = [0; 16];
            let bytes = &mut buf[..n];
            if let Err(e) = self.src.file.read_exact_at(bytes, pos) {
                put(f, 0, y, w, &crate::error::describe(&e), t.error);
                break;
            }
            let mut row = format!("{pos:016X}  ");
            for b in bytes.iter() {
                let _ = write!(row, "{b:02X} ");
            }
            row.push_str(&" ".repeat((unit as usize - n) * 3 + 1));
            row.extend(bytes.iter().map(|&b| {
                if (32..127).contains(&b) {
                    b as char
                } else {
                    '.'
                }
            }));
            put(f, 0, y, w, &row, t.panel);
        }
    }
    fn draw_text(&self, f: &mut Frame, t: &Theme) {
        let w = f.area().width;
        let width = self.width(w.into());
        let gutter = self.gutter() as u16;
        let mut y = 1;
        for n in self.top..self.count {
            let line = match self.line(n) {
                Ok(s) => s,
                Err(e) => {
                    put(f, 0, y, w, &crate::error::describe(&e), t.error);
                    break;
                }
            };
            let rows = if self.options.word_wrap {
                text::wrap_ranges(&line, width)
            } else {
                std::iter::once(text::visible_range(&line, self.left, width)).collect()
            };
            let mut spans = if self.options.syntax {
                syntax::spans(&self.name, &line, t)
            } else {
                vec![]
            }
            .into_iter()
            .peekable();
            let mut matches = self
                .matcher
                .as_ref()
                .map(|m| m.highlight(&line))
                .unwrap_or_default()
                .into_iter()
                .peekable();
            let skip = if n == self.top {
                self.sub.min(rows.len() - 1)
            } else {
                0
            };
            for (i, row) in rows.into_iter().enumerate().skip(skip) {
                if gutter > 0 {
                    let num = if i == 0 {
                        text::pad_start(&(n + 1).to_string(), gutter as usize - 1)
                    } else {
                        String::new()
                    };
                    put(f, 0, y, gutter, &num, t.link);
                }
                let mut at = row.start;
                let shown = &line[row];
                put(f, gutter, y, w - gutter, shown, t.panel);
                let mut x = gutter;
                for (g, cells) in text::clusters(shown) {
                    while spans.next_if(|(r, _)| r.end <= at).is_some() {}
                    while matches.next_if(|r| r.end <= at).is_some() {}
                    if cells > 0 {
                        if matches.peek().is_some_and(|r| r.contains(&at)) {
                            f.buffer_mut()[(x, y)].set_style(t.match_highlight);
                        } else if let Some((r, style)) = spans.peek()
                            && r.contains(&at)
                        {
                            f.buffer_mut()[(x, y)].set_style(*style);
                        }
                    }
                    at += g.len();
                    x += cells as u16
                }
                y += 1;
                if y >= f.area().height - 2 {
                    return;
                }
            }
        }
        for row in y..f.area().height - 2 {
            put(f, 0, row, w, "", t.panel)
        }
    }
}
