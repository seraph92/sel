use crate::{text, ui::theme::color::Depth};
use ratatui::style::Color;
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{HashMap, VecDeque},
    ops::Range,
};
const MAX_LINES: usize = 10000;
const MAX_BYTES: usize = 8 * 1024 * 1024;
/// 구간 하나가 메모리에서 차지하는 크기의 근사값.
const RUN_COST: usize = 16;
#[derive(Default, Debug, PartialEq)]
pub enum CmdState {
    Running,
    Exited(i32),
    Signaled(i32),
    #[default]
    None,
}
pub const BOLD: u8 = 1;
pub const DIM: u8 = 2;
pub const UNDERLINE: u8 = 4;
pub const REVERSE: u8 = 8;
/// 출력 뷰에 적용할 SGR 상태. `None`은 `theme.output`의 색을 그대로 쓴다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnsiStyle {
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub attrs: u8,
}
/// `start`부터 다음 `Run`의 `start`까지(마지막은 줄 끝까지) `style`을 적용한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub start: u32,
    pub style: AnsiStyle,
}
/// 텍스트와 바이트 구간별 스타일. `runs`는 정렬되어 있고 비어 있으면 기본 스타일이다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StyledLine {
    pub text: String,
    pub runs: Vec<Run>,
}
impl StyledLine {
    fn cost(&self) -> usize {
        self.text.len() + self.runs.len() * RUN_COST
    }
    fn style_at(&self, at: usize) -> AnsiStyle {
        let n = self.runs.partition_point(|r| r.start as usize <= at);
        n.checked_sub(1)
            .map_or_else(Default::default, |i| self.runs[i].style)
    }
    /// 앞쪽 `cut` 바이트를 버린다. `cut`은 문자 경계여야 한다.
    fn drain_front(&mut self, cut: usize) {
        let base = self.style_at(cut);
        self.text.drain(..cut);
        let keep = self.runs.partition_point(|r| r.start as usize <= cut);
        self.runs.drain(..keep);
        for run in &mut self.runs {
            run.start -= cut as u32
        }
        if base != AnsiStyle::default() {
            self.runs.insert(
                0,
                Run {
                    start: 0,
                    style: base,
                },
            )
        }
    }
    /// 구간을 잘라 낸다. 새 스타일은 문자소 경계에서만 시작하도록 맞춘다.
    pub fn slice(&self, range: Range<usize>) -> StyledLine {
        let text = self.text[range.clone()].to_owned();
        if self.runs.is_empty() {
            return StyledLine { text, runs: vec![] };
        }
        let mut runs: Vec<Run> = vec![];
        let mut push = |start: usize, style: AnsiStyle| match runs.last_mut() {
            Some(last) if last.style == style => (),
            Some(last) if last.start as usize == start => last.style = style,
            None if style == AnsiStyle::default() => (),
            _ => runs.push(Run {
                start: start as u32,
                style,
            }),
        };
        push(0, self.style_at(range.start));
        let first = self
            .runs
            .partition_point(|r| r.start as usize <= range.start);
        let mut boundaries = (!text.is_ascii()).then(|| {
            let mut at = 0;
            text::clusters(&text).map(move |(g, _)| {
                let start = at;
                at += g.len();
                start
            })
        });
        let mut next = 0;
        for run in &self.runs[first..] {
            let rel = run.start as usize - range.start;
            if rel >= text.len() {
                break;
            }
            let start = match &mut boundaries {
                Some(it) => {
                    // 문자소 중간에서 시작하는 구간은 다음 경계로 미룬다.
                    while next < rel {
                        match it.next() {
                            Some(b) => next = b,
                            None => break,
                        }
                    }
                    if next < rel { text.len() } else { next }
                }
                None => rel,
            };
            if start < text.len() {
                push(start, run.style)
            }
        }
        drop(boundaries);
        StyledLine { text, runs }
    }
}
/// 한 줄을 `text::wrap` 규칙(반쪽 문자 금지)으로 나누고 스타일 구간을 보존한다.
pub fn wrap_styled(line: &StyledLine, cells: usize) -> Vec<StyledLine> {
    text::wrap_ranges(&line.text, cells)
        .into_iter()
        .map(|r| line.slice(r))
        .collect()
}
#[derive(Default)]
enum Escape {
    #[default]
    Plain,
    Esc,
    /// `ESC (` 처럼 중간 바이트가 붙은 시퀀스의 마지막 문자 하나를 소비한다.
    EscIntermediate,
    Csi,
    Osc,
    OscEsc,
}
/// 줄바꿈 계산 결과 캐시. 폭이 바뀔 때만 버리고 새 청크는 끝부분만 다시 계산한다.
#[derive(Default)]
struct Layout {
    width: usize,
    /// 확정 줄별 시각 행 수. `counted`일 때만 `lines`와 같은 길이다.
    counts: VecDeque<u32>,
    counted: bool,
    total: usize,
    partial_rows: Vec<Range<usize>>,
    partial_consumed: usize,
    /// 가장 최근에 확정한 줄(`lines.back()`)의 행 구간.
    last: Option<Vec<Range<usize>>>,
}
impl Layout {
    fn reset_partial(&mut self) {
        self.partial_rows.clear();
        self.partial_consumed = 0
    }
}
pub struct OutputLog {
    lines: VecDeque<StyledLine>,
    partial: StyledLine,
    layout: RefCell<Layout>,
    pending: Vec<u8>,
    bytes: usize,
    escape: Escape,
    csi: Vec<u8>,
    csi_overflow: bool,
    style: AnsiStyle,
    depth: Depth,
    /// 백그라운드 명령별 파서. 완성된 줄만 접두를 붙여 본문에 넣는다.
    background: HashMap<u64, OutputLog>,
    cr: bool,
    tab_start: usize,
    pub last_cmd: Option<String>,
    pub state: CmdState,
    pub scroll: usize,
    pub follow: bool,
}
impl Default for OutputLog {
    fn default() -> Self {
        Self {
            lines: Default::default(),
            partial: Default::default(),
            layout: Default::default(),
            pending: vec![],
            bytes: 0,
            escape: Escape::Plain,
            csi: vec![],
            csi_overflow: false,
            style: AnsiStyle::default(),
            depth: Depth::current(),
            background: HashMap::new(),
            cr: false,
            tab_start: 0,
            last_cmd: None,
            state: CmdState::None,
            scroll: 0,
            follow: false,
        }
    }
}
fn extended(depth: Depth, params: &[Option<u32>]) -> (Option<Color>, usize) {
    // 38/48 뒤의 모드와 값을 소비한 개수와 함께 돌려준다. 잘못된 값은 색 없이 소비만 한다.
    let byte = |i: usize| {
        params
            .get(i)
            .copied()
            .flatten()
            .and_then(|n| u8::try_from(n).ok())
    };
    match params.first().copied().flatten() {
        Some(5) => (byte(1).map(|n| depth.indexed(n)), 2.min(params.len())),
        Some(2) => {
            let color = byte(1)
                .zip(byte(2))
                .zip(byte(3))
                .map(|((r, g), b)| depth.rgb(r, g, b));
            (color, 4.min(params.len()))
        }
        _ => (None, 0),
    }
}
impl OutputLog {
    /// 테스트와 능력 판정을 위해 색 강등 기준을 바꾼다.
    pub fn set_depth(&mut self, depth: Depth) {
        self.depth = depth
    }
    pub fn begin_command(&mut self, cmd: &str) {
        self.finish();
        self.last_cmd = Some(cmd.into());
        self.state = CmdState::Running;
        self.follow = true;
        self.scroll = 0;
        self.note(&format!("$ {cmd}"))
    }
    pub fn note(&mut self, line: &str) {
        self.finish();
        self.partial = StyledLine {
            text: text::sanitize_display(line),
            runs: vec![],
        };
        self.layout.get_mut().reset_partial();
        self.commit();
        self.follow = true
    }
    /// 미완성 줄을 확정하고 파서 상태와 현재 스타일을 초기화한다.
    pub fn finish(&mut self) {
        if !self.pending.is_empty() {
            self.put_str("�");
            self.pending.clear()
        }
        if !self.partial.text.is_empty() {
            self.commit()
        }
        self.cr = false;
        self.escape = Escape::Plain;
        self.style = AnsiStyle::default()
    }
    fn commit(&mut self) {
        self.tab_start = 0;
        self.trim();
        let line = std::mem::take(&mut self.partial);
        let layout = self.layout.get_mut();
        let rows = (layout.partial_consumed == line.text.len() && !line.text.is_empty())
            .then(|| std::mem::take(&mut layout.partial_rows))
            .or_else(|| line.text.is_empty().then(|| text::wrap_ranges("", 1)));
        layout.reset_partial();
        self.append(line, rows)
    }
    /// 확정한 줄을 덧붙인다. `rows`는 같은 폭에서 이미 계산해 둔 행 구간이다.
    fn append(&mut self, line: StyledLine, rows: Option<Vec<Range<usize>>>) {
        self.bytes += line.cost();
        let layout = self.layout.get_mut();
        if layout.width != 0 {
            if layout.counted {
                let n = rows
                    .as_ref()
                    .map_or_else(|| row_count(&line.text, layout.width), Vec::len);
                layout.counts.push_back(n as u32);
                layout.total += n
            }
            layout.last = rows;
        }
        self.lines.push_back(line);
        self.trim()
    }
    /// 백그라운드 출력을 `[백그라운드]` 접두를 붙인 줄로 기록한다. 진행 중인 포그라운드 줄은 건드리지 않는다.
    pub fn push_background(&mut self, id: u64, chunk: &[u8]) {
        let depth = self.depth;
        let sub = self.background.entry(id).or_insert_with(|| OutputLog {
            depth,
            ..Default::default()
        });
        sub.push_bytes(chunk);
        let lines = sub.take_lines();
        self.append_background(lines)
    }
    /// 백그라운드 출력이 끝났을 때 개행 없는 마지막 줄까지 기록한다.
    pub fn finish_background(&mut self, id: u64) {
        if let Some(mut sub) = self.background.remove(&id) {
            sub.finish();
            let lines = sub.take_lines();
            self.append_background(lines)
        }
    }
    fn take_lines(&mut self) -> Vec<StyledLine> {
        self.bytes = 0;
        *self.layout.get_mut() = Layout::default();
        self.lines.drain(..).collect()
    }
    fn append_background(&mut self, lines: Vec<StyledLine>) {
        let prefix = crate::i18n::pick("[백그라운드] ", "[Background] ");
        for line in lines {
            let runs = line
                .runs
                .into_iter()
                .map(|r| Run {
                    start: r.start + prefix.len() as u32,
                    style: r.style,
                })
                .collect();
            self.append(
                StyledLine {
                    text: format!("{prefix}{}", line.text),
                    runs,
                },
                None,
            )
        }
    }
    pub fn byte_count(&self) -> usize {
        self.bytes + self.partial.cost()
    }
    fn trim(&mut self) {
        while self.lines.len() + usize::from(!self.partial.text.is_empty()) > MAX_LINES
            || self.byte_count() > MAX_BYTES
        {
            if let Some(row) = self.lines.pop_front() {
                self.bytes -= row.cost();
                self.scroll = self.scroll.saturating_sub(1);
                let layout = self.layout.get_mut();
                if layout.counted
                    && let Some(n) = layout.counts.pop_front()
                {
                    layout.total -= n as usize
                }
                if self.lines.is_empty() {
                    layout.last = None
                }
            } else {
                let excess = self.byte_count() - MAX_BYTES;
                let cut = self.partial.text.ceil_char_boundary(excess);
                self.layout.get_mut().reset_partial();
                self.partial.drain_front(cut);
                self.tab_start = self.tab_start.saturating_sub(cut);
                break;
            }
        }
    }
    /// UTF-8 미완성 바이트와 ANSI 파서 상태는 다음 청크까지 보존한다.
    pub fn push_bytes(&mut self, chunk: &[u8]) {
        let mut bytes = std::mem::take(&mut self.pending);
        bytes.extend_from_slice(chunk);
        let mut rest = &bytes[..];
        loop {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    self.parse(s);
                    break;
                }
                Err(e) => {
                    let (valid, tail) = rest.split_at(e.valid_up_to());
                    self.parse(std::str::from_utf8(valid).unwrap());
                    if let Some(n) = e.error_len() {
                        self.parse("�");
                        rest = &tail[n..]
                    } else {
                        self.pending.extend_from_slice(tail);
                        break;
                    }
                }
            }
        }
        self.trim()
    }
    /// 현재 스타일로 문자열을 현재 줄에 붙인다. 스타일이 바뀐 곳에서만 구간을 만든다.
    fn put_str(&mut self, s: &str) {
        let last = self
            .partial
            .runs
            .last()
            .map_or_else(Default::default, |r| r.style);
        if last != self.style {
            self.partial.runs.push(Run {
                start: self.partial.text.len() as u32,
                style: self.style,
            })
        }
        self.partial.text.push_str(s)
    }
    fn sgr(&mut self) {
        let raw = std::mem::take(&mut self.csi);
        let params: Vec<Option<u32>> = raw
            .split(|&b| b == b';')
            .map(|p| match p {
                [] => Some(0),
                // 콜론 하위 매개변수는 지원하지 않으므로 그 값만 무시한다.
                p if p.contains(&b':') => None,
                p => std::str::from_utf8(p).ok().and_then(|s| s.parse().ok()),
            })
            .collect();
        let mut i = 0;
        let style = &mut self.style;
        while i < params.len() {
            let value = params[i];
            i += 1;
            match value {
                Some(0) => *style = AnsiStyle::default(),
                Some(1) => style.attrs |= BOLD,
                Some(2) => style.attrs |= DIM,
                Some(4) => style.attrs |= UNDERLINE,
                Some(7) => style.attrs |= REVERSE,
                Some(22) => style.attrs &= !(BOLD | DIM),
                Some(24) => style.attrs &= !UNDERLINE,
                Some(27) => style.attrs &= !REVERSE,
                Some(n @ 30..=37) => style.fg = Some(Depth::basic((n - 30) as u8)),
                Some(n @ 90..=97) => style.fg = Some(Depth::basic((n - 90 + 8) as u8)),
                Some(n @ 40..=47) => style.bg = Some(Depth::basic((n - 40) as u8)),
                Some(n @ 100..=107) => style.bg = Some(Depth::basic((n - 100 + 8) as u8)),
                Some(39) => style.fg = None,
                Some(49) => style.bg = None,
                Some(n @ (38 | 48)) => {
                    let (color, used) = extended(self.depth, &params[i..]);
                    i += used;
                    if let Some(c) = color {
                        if n == 38 {
                            style.fg = Some(c)
                        } else {
                            style.bg = Some(c)
                        }
                    }
                }
                _ => (),
            }
        }
    }
    fn parse(&mut self, s: &str) {
        for c in s.chars() {
            match self.escape {
                Escape::Esc => {
                    self.escape = match c {
                        '[' => {
                            self.csi.clear();
                            self.csi_overflow = false;
                            Escape::Csi
                        }
                        ']' => Escape::Osc,
                        ' '..='/' => Escape::EscIntermediate,
                        _ => Escape::Plain,
                    };
                    continue;
                }
                Escape::EscIntermediate => {
                    if !(' '..='/').contains(&c) {
                        self.escape = Escape::Plain
                    }
                    continue;
                }
                Escape::Csi => {
                    if ('@'..='~').contains(&c) {
                        self.escape = Escape::Plain;
                        // `?`나 `>` 같은 접두가 붙은 시퀀스는 SGR이 아니다.
                        if c == 'm'
                            && !self.csi_overflow
                            && self
                                .csi
                                .iter()
                                .all(|b| b.is_ascii_digit() || b" ;:".contains(b))
                        {
                            self.sgr()
                        }
                    } else if self.csi.len() < 128 && c.is_ascii() {
                        self.csi.push(c as u8)
                    } else {
                        self.csi_overflow = true
                    }
                    continue;
                }
                Escape::Osc | Escape::OscEsc => {
                    self.escape = match c {
                        '\x07' => Escape::Plain,
                        '\\' if matches!(self.escape, Escape::OscEsc) => Escape::Plain,
                        '\x1b' => Escape::OscEsc,
                        _ => Escape::Osc,
                    };
                    continue;
                }
                Escape::Plain => (),
            }
            if c == '\x1b' {
                self.escape = Escape::Esc;
                continue;
            }
            if self.cr && c != '\n' {
                self.tab_start = 0;
                self.partial = StyledLine::default();
                self.layout.get_mut().reset_partial();
            }
            self.cr = false;
            match c {
                '\r' => self.cr = true,
                '\n' => self.commit(),
                '\t' => {
                    let n = 8 - text::display_width(&self.partial.text[self.tab_start..]) % 8;
                    self.put_str(&" ".repeat(n));
                    self.tab_start = self.partial.text.len()
                }
                _ if c.is_control() => self.put_str("·"),
                _ => self.put_str(c.encode_utf8(&mut [0; 4])),
            }
        }
    }
    fn sync(&self, width: usize) -> std::cell::RefMut<'_, Layout> {
        let mut layout = self.layout.borrow_mut();
        if layout.width != width {
            *layout = Layout {
                width,
                ..Default::default()
            }
        }
        layout
    }
    /// 미완성 줄의 행 구간을 새로 붙은 끝부분만 다시 계산해 갱신한다.
    fn update_partial(&self, layout: &mut Layout) {
        let text = &self.partial.text;
        if layout.partial_consumed > text.len() {
            layout.reset_partial()
        }
        if layout.partial_consumed == text.len() && !layout.partial_rows.is_empty() {
            return;
        }
        // 마지막 문자소가 새 바이트와 결합할 수 있어 끝 두 행부터 다시 계산한다.
        let keep = layout.partial_rows.len().saturating_sub(2);
        let restart = if keep == 0 {
            0
        } else {
            layout.partial_rows[keep].start
        };
        layout.partial_rows.truncate(keep);
        let width = layout.width;
        layout.partial_rows.extend(
            text::wrap_ranges(&text[restart..], width)
                .into_iter()
                .map(|r| r.start + restart..r.end + restart),
        );
        layout.partial_consumed = text.len()
    }
    fn count_lines(&self, layout: &mut Layout) {
        if !layout.counted {
            let width = layout.width;
            layout.counts = self
                .lines
                .iter()
                .map(|l| row_count(&l.text, width) as u32)
                .collect();
            layout.total = layout.counts.iter().map(|&n| n as usize).sum();
            layout.counted = true
        }
    }
    /// 폭에 맞춘 전체 시각 행 수.
    pub fn visual_len(&self, width: usize) -> usize {
        let mut layout = self.sync(width);
        self.count_lines(&mut layout);
        let mut total = layout.total;
        if !self.partial.text.is_empty() {
            self.update_partial(&mut layout);
            total += layout.partial_rows.len()
        }
        total
    }
    fn line_rows<'a>(
        &self,
        layout: &'a Layout,
        index: usize,
        width: usize,
    ) -> Cow<'a, [Range<usize>]> {
        match &layout.last {
            Some(rows) if index + 1 == self.lines.len() => Cow::Borrowed(rows),
            _ => Cow::Owned(rows_for(&self.lines[index].text, width)),
        }
    }
    /// 화면 맨 아래에서 `height`행을 스타일과 함께 돌려준다.
    fn tail(&self, width: usize, height: usize) -> Vec<StyledLine> {
        let mut layout = self.sync(width);
        let mut rows = vec![];
        if !self.partial.text.is_empty() {
            self.update_partial(&mut layout);
            rows.extend(
                layout
                    .partial_rows
                    .iter()
                    .rev()
                    .take(height)
                    .map(|r| self.partial.slice(r.clone())),
            )
        }
        for index in (0..self.lines.len()).rev() {
            if rows.len() >= height {
                break;
            }
            let need = height - rows.len();
            let ranges = self.line_rows(&layout, index, width);
            rows.extend(
                ranges
                    .iter()
                    .rev()
                    .take(need)
                    .map(|r| self.lines[index].slice(r.clone())),
            )
        }
        rows.reverse();
        rows
    }
    /// `scroll`번째 시각 행부터 `height`행을 스타일과 함께 돌려준다.
    fn rows_from(&self, width: usize, scroll: usize, height: usize) -> Vec<StyledLine> {
        let mut layout = self.sync(width);
        self.count_lines(&mut layout);
        let mut skip = scroll;
        let mut index = 0;
        while let Some(&n) = layout.counts.get(index)
            && skip >= n as usize
        {
            skip -= n as usize;
            index += 1
        }
        let mut rows = vec![];
        while index < self.lines.len() && rows.len() < height {
            let ranges = self.line_rows(&layout, index, width);
            rows.extend(
                ranges
                    .iter()
                    .skip(skip)
                    .take(height - rows.len())
                    .map(|r| self.lines[index].slice(r.clone())),
            );
            skip = 0;
            index += 1
        }
        if rows.len() < height && !self.partial.text.is_empty() {
            self.update_partial(&mut layout);
            let skip = if index == self.lines.len() {
                skip.min(layout.partial_rows.len())
            } else {
                0
            };
            rows.extend(
                layout.partial_rows[skip..]
                    .iter()
                    .take(height - rows.len())
                    .map(|r| self.partial.slice(r.clone())),
            )
        }
        rows
    }
    /// 출력 뷰에 그릴 행. 추적 중이면 맨 끝, 아니면 `scroll` 위치부터.
    pub fn styled_window(&self, width: usize, height: usize) -> Vec<StyledLine> {
        if self.follow {
            self.tail(width, height)
        } else {
            self.rows_from(width, self.scroll, height)
        }
    }
    pub fn window(&self, width: usize, height: usize) -> Vec<String> {
        self.styled_window(width, height)
            .into_iter()
            .map(|l| text::nfc(&l.text))
            .collect()
    }
    pub fn visual_lines(&self, width: usize) -> Vec<String> {
        self.rows_from(width, 0, usize::MAX)
            .into_iter()
            .map(|l| text::nfc(&l.text))
            .collect()
    }
}
fn rows_for(text: &str, width: usize) -> Vec<Range<usize>> {
    text::wrap_ranges(text, width)
}
/// 행 구간을 만들지 않고 행 수만 센다.
fn row_count(text: &str, width: usize) -> usize {
    if width > 0 && text.is_ascii() && !text.bytes().any(|b| b.is_ascii_control()) {
        text.len().div_ceil(width).max(1)
    } else {
        text::wrap_ranges(text, width).len()
    }
}
