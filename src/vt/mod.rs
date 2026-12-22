//! 서브셸 출력 스트림을 먹는 자체 최소 VT 에뮬레이터(읽기 전용 화면 격자).
//!
//! 전체 VT 호환이 목적이 아니다. 인쇄 문자·기본 제어 문자·CSI 일부·SGR·대체 화면·OSC 제목만 해석하고
//! 나머지는 무시한다. 입력은 임의 바이트이므로 어떤 입력에서도 패닉하지 않아야 한다.
use crate::text;

pub const MAX_ROWS: usize = 500;
pub const MAX_COLS: usize = 1000;
const MAX_PARAMS: usize = 16;
const MAX_PARAM_VALUE: u32 = 65_535;
pub const OSC_LIMIT: usize = 4096;
const TITLE_LIMIT: usize = 256;

pub const BOLD: u8 = 1;
pub const DIM: u8 = 2;
pub const ITALIC: u8 = 4;
pub const UNDERLINE: u8 = 8;
pub const REVERSE: u8 = 16;
pub const STRIKE: u8 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Color {
    #[default]
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

/// 격자 한 칸. `width`가 0이면 앞 칸(2칸 문자)의 뒤쪽 연속 칸이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub width: u8,
    pub fg: Color,
    pub bg: Color,
    pub mods: u8,
}
impl Cell {
    const BLANK: Cell = Cell {
        ch: ' ',
        width: 1,
        fg: Color::Default,
        bg: Color::Default,
        mods: 0,
    };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Pen {
    fg: Color,
    bg: Color,
    mods: u8,
}
const PEN0: Pen = Pen {
    fg: Color::Default,
    bg: Color::Default,
    mods: 0,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct SavedCursor {
    x: usize,
    y: usize,
    pen: Pen,
    pending: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Ground,
    Esc,
    /// `ESC ( ) * + - . / #` 뒤의 한 바이트를 소비한다.
    EscInterm(u8),
    Csi,
    Osc,
    OscEsc,
    /// DCS/APC/PM/SOS: 끝(ST)까지 무시한다.
    Ignore,
    IgnoreEsc,
}

/// 일반 화면으로 돌아갈 때 복원할 내용.
struct Primary {
    grid: Vec<Vec<Cell>>,
    x: usize,
    y: usize,
    pending: bool,
    saved: Option<SavedCursor>,
    top: usize,
    bottom: usize,
}

/// 화면 읽기용 복제본.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
    pub cursor: (usize, usize),
    pub cursor_visible: bool,
    pub title: String,
}
impl Snapshot {
    pub fn cell(&self, x: usize, y: usize) -> &Cell {
        &self.cells[y * self.cols + x]
    }
    /// 한 줄의 글자(연속 칸은 건너뛰고 뒤 공백은 자른다).
    pub fn row_text(&self, y: usize) -> String {
        let mut s = String::new();
        for x in 0..self.cols {
            let c = self.cell(x, y);
            if c.width > 0 {
                s.push(c.ch)
            }
        }
        s.trim_end().to_string()
    }
    pub fn text(&self) -> String {
        (0..self.rows)
            .map(|y| self.row_text(y))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub struct Screen {
    cols: usize,
    rows: usize,
    grid: Vec<Vec<Cell>>,
    x: usize,
    y: usize,
    /// 마지막 칸에 썼고 다음 인쇄에서 줄바꿈해야 한다.
    pending: bool,
    pen: Pen,
    saved: Option<SavedCursor>,
    top: usize,
    bottom: usize,
    alt: Option<Primary>,
    title: String,
    cursor_visible: bool,
    autowrap: bool,
    line_drawing: bool,
    state: State,
    params: [u32; MAX_PARAMS],
    nparams: usize,
    /// 현재 매개변수에 숫자가 한 글자라도 있었다.
    in_param: bool,
    private: u8,
    interm: bool,
    utf8: [u8; 4],
    utf8_len: usize,
    utf8_need: usize,
    osc: Vec<u8>,
}

fn blank_row(cols: usize, bg: Color) -> Vec<Cell> {
    vec![Cell { bg, ..Cell::BLANK }; cols]
}
fn clamp_dims(cols: usize, rows: usize) -> (usize, usize) {
    (cols.clamp(1, MAX_COLS), rows.clamp(1, MAX_ROWS))
}
fn resize_grid(grid: &mut Vec<Vec<Cell>>, cols: usize, rows: usize) {
    grid.truncate(rows);
    while grid.len() < rows {
        grid.push(blank_row(cols, Color::Default));
    }
    for row in grid.iter_mut() {
        row.truncate(cols);
        row.resize(cols, Cell::BLANK);
        fix_row(row);
    }
}
/// 짝이 없는 2칸 문자 조각을 공백으로 되돌린다.
fn fix_row(row: &mut [Cell]) {
    let n = row.len();
    for i in 0..n {
        let c = row[i];
        let broken = match c.width {
            2 => i + 1 >= n || row[i + 1].width != 0,
            0 => i == 0 || row[i - 1].width != 2,
            _ => false,
        };
        if broken {
            row[i] = Cell {
                fg: c.fg,
                bg: c.bg,
                mods: 0,
                ..Cell::BLANK
            };
        }
    }
}

impl Screen {
    pub fn new(cols: usize, rows: usize) -> Self {
        let (cols, rows) = clamp_dims(cols, rows);
        Self {
            cols,
            rows,
            grid: (0..rows).map(|_| blank_row(cols, Color::Default)).collect(),
            x: 0,
            y: 0,
            pending: false,
            pen: PEN0,
            saved: None,
            top: 0,
            bottom: rows - 1,
            alt: None,
            title: String::new(),
            cursor_visible: true,
            autowrap: true,
            line_drawing: false,
            state: State::Ground,
            params: [0; MAX_PARAMS],
            nparams: 0,
            in_param: false,
            private: 0,
            interm: false,
            utf8: [0; 4],
            utf8_len: 0,
            utf8_need: 0,
            osc: Vec::new(),
        }
    }
    pub fn cols(&self) -> usize {
        self.cols
    }
    pub fn rows(&self) -> usize {
        self.rows
    }
    pub fn cursor(&self) -> (usize, usize) {
        (self.x, self.y)
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn in_alt_screen(&self) -> bool {
        self.alt.is_some()
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut cells = Vec::with_capacity(self.cols * self.rows);
        for row in &self.grid {
            cells.extend_from_slice(row)
        }
        Snapshot {
            cols: self.cols,
            rows: self.rows,
            cells,
            cursor: (self.x, self.y),
            cursor_visible: self.cursor_visible,
            title: self.title.clone(),
        }
    }

    /// 내용은 왼쪽 위 기준으로 보존하고(재배치 없음) 커서만 클램프한다.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        let (cols, rows) = clamp_dims(cols, rows);
        if cols == self.cols && rows == self.rows {
            return;
        }
        resize_grid(&mut self.grid, cols, rows);
        if let Some(p) = &mut self.alt {
            resize_grid(&mut p.grid, cols, rows);
            p.x = p.x.min(cols - 1);
            p.y = p.y.min(rows - 1);
            p.top = 0;
            p.bottom = rows - 1;
            p.saved = None;
        }
        self.cols = cols;
        self.rows = rows;
        self.top = 0;
        self.bottom = rows - 1;
        self.x = self.x.min(cols - 1);
        self.y = self.y.min(rows - 1);
        self.pending = false;
        if let Some(s) = &mut self.saved {
            s.x = s.x.min(cols - 1);
            s.y = s.y.min(rows - 1);
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            if self.state == State::Ground && self.utf8_need == 0 {
                // 빠른 경로: 인쇄 가능한 ASCII.
                let b = bytes[i];
                if (0x20..0x7f).contains(&b) {
                    self.print_ascii(b);
                    i += 1;
                    continue;
                }
            }
            self.byte(bytes[i]);
            i += 1;
        }
    }

    fn print_ascii(&mut self, b: u8) {
        let ch = if self.line_drawing {
            draw_char(b)
        } else {
            b as char
        };
        if self.pending {
            self.wrap_line();
        }
        let pen = self.pen;
        let cell = &mut self.grid[self.y][self.x];
        // 2칸 문자의 한쪽을 덮어쓰면 짝을 지운다.
        let old = cell.width;
        *cell = Cell {
            ch,
            width: 1,
            fg: pen.fg,
            bg: pen.bg,
            mods: pen.mods,
        };
        if old != 1 {
            fix_row(&mut self.grid[self.y]);
        }
        if self.x + 1 >= self.cols {
            self.pending = self.autowrap;
        } else {
            self.x += 1;
        }
    }

    fn wrap_line(&mut self) {
        self.pending = false;
        self.x = 0;
        self.index();
    }

    fn print(&mut self, ch: char) {
        let mut buf = [0u8; 4];
        let w = text::display_width(ch.encode_utf8(&mut buf));
        if w == 0 {
            return;
        }
        if w > self.cols {
            return;
        }
        if self.pending {
            self.wrap_line();
        }
        if self.x + w > self.cols {
            if self.autowrap {
                // 2칸 문자가 줄 끝에 걸리면 남은 칸을 비우고 다음 줄로 넘긴다.
                let bg = self.pen.bg;
                self.grid[self.y][self.x] = Cell { bg, ..Cell::BLANK };
                self.wrap_line();
            } else {
                self.x = self.cols - w;
            }
        }
        let pen = self.pen;
        let row = &mut self.grid[self.y];
        row[self.x] = Cell {
            ch,
            width: w as u8,
            fg: pen.fg,
            bg: pen.bg,
            mods: pen.mods,
        };
        if w == 2 {
            row[self.x + 1] = Cell {
                ch: ' ',
                width: 0,
                fg: pen.fg,
                bg: pen.bg,
                mods: pen.mods,
            };
        }
        fix_row(row);
        if self.x + w >= self.cols {
            self.x = self.cols - 1;
            self.pending = self.autowrap;
        } else {
            self.x += w;
        }
    }

    /// 한 줄 아래로(스크롤 영역 끝이면 스크롤).
    fn index(&mut self) {
        if self.y == self.bottom {
            self.scroll_up(1)
        } else if self.y + 1 < self.rows {
            self.y += 1
        }
    }
    fn reverse_index(&mut self) {
        if self.y == self.top {
            self.scroll_down(1)
        } else if self.y > 0 {
            self.y -= 1
        }
    }
    fn scroll_up(&mut self, n: usize) {
        self.scroll_up_in(self.top, self.bottom, n)
    }
    fn scroll_down(&mut self, n: usize) {
        self.scroll_down_in(self.top, self.bottom, n)
    }
    fn scroll_up_in(&mut self, top: usize, bottom: usize, n: usize) {
        let n = n.min(bottom + 1 - top);
        if n == 0 {
            return;
        }
        let bg = self.pen.bg;
        let cols = self.cols;
        let region = &mut self.grid[top..=bottom];
        region.rotate_left(n);
        let len = region.len();
        for row in &mut region[len - n..] {
            row.clear();
            row.resize(cols, Cell { bg, ..Cell::BLANK });
        }
    }
    fn scroll_down_in(&mut self, top: usize, bottom: usize, n: usize) {
        let n = n.min(bottom + 1 - top);
        if n == 0 {
            return;
        }
        let bg = self.pen.bg;
        let cols = self.cols;
        let region = &mut self.grid[top..=bottom];
        region.rotate_right(n);
        for row in &mut region[..n] {
            row.clear();
            row.resize(cols, Cell { bg, ..Cell::BLANK });
        }
    }

    fn blank(&self) -> Cell {
        Cell {
            bg: self.pen.bg,
            ..Cell::BLANK
        }
    }
    fn erase(&mut self, y: usize, from: usize, to: usize) {
        let to = to.min(self.cols);
        if from >= to {
            return;
        }
        let blank = self.blank();
        let row = &mut self.grid[y];
        for c in &mut row[from..to] {
            *c = blank
        }
        fix_row(row);
    }

    fn byte(&mut self, b: u8) {
        // CAN/SUB 는 진행 중인 시퀀스를 취소한다.
        if matches!(b, 0x18 | 0x1a) && self.state != State::Ground {
            self.state = State::Ground;
            return;
        }
        match self.state {
            State::Ground => self.ground(b),
            State::Esc => self.esc(b),
            State::EscInterm(kind) => {
                if kind == b'(' {
                    self.line_drawing = b == b'0';
                }
                self.state = State::Ground;
            }
            State::Csi => self.csi_byte(b),
            State::Osc => match b {
                0x07 => self.finish_osc(),
                0x1b => self.state = State::OscEsc,
                _ => {
                    if self.osc.len() < OSC_LIMIT {
                        self.osc.push(b)
                    }
                }
            },
            State::OscEsc => {
                if b == b'\\' {
                    self.finish_osc()
                } else {
                    // ST 가 아니면 OSC 를 버리고 새 이스케이프로 처리한다.
                    self.osc.clear();
                    self.state = State::Esc;
                    self.esc(b)
                }
            }
            State::Ignore => {
                if b == 0x1b {
                    self.state = State::IgnoreEsc
                }
            }
            State::IgnoreEsc => {
                if b == b'\\' {
                    self.state = State::Ground
                } else {
                    self.state = State::Esc;
                    self.esc(b)
                }
            }
        }
    }

    fn ground(&mut self, b: u8) {
        if self.utf8_need > 0 {
            if (0x80..0xc0).contains(&b) {
                self.utf8[self.utf8_len] = b;
                self.utf8_len += 1;
                if self.utf8_len == self.utf8_need {
                    let (len, buf) = (self.utf8_len, self.utf8);
                    self.utf8_need = 0;
                    self.utf8_len = 0;
                    match std::str::from_utf8(&buf[..len]) {
                        Ok(s) => {
                            if let Some(c) = s.chars().next() {
                                self.print(c)
                            }
                        }
                        Err(_) => self.print('\u{fffd}'),
                    }
                }
                return;
            }
            // 중간에 끊긴 문자: 대체 문자를 찍고 이 바이트를 새로 처리한다.
            self.utf8_need = 0;
            self.utf8_len = 0;
            self.print('\u{fffd}');
        }
        match b {
            0x00..=0x1f => self.control(b),
            0x20..=0x7e => self.print_ascii(b),
            0x7f => {}
            0xc2..=0xdf => self.start_utf8(b, 2),
            0xe0..=0xef => self.start_utf8(b, 3),
            0xf0..=0xf4 => self.start_utf8(b, 4),
            _ => self.print('\u{fffd}'),
        }
    }
    fn start_utf8(&mut self, b: u8, need: usize) {
        self.utf8[0] = b;
        self.utf8_len = 1;
        self.utf8_need = need;
    }

    fn control(&mut self, b: u8) {
        match b {
            0x08 => {
                self.pending = false;
                self.x = self.x.saturating_sub(1)
            }
            0x09 => {
                self.pending = false;
                let next = (self.x / 8 + 1) * 8;
                self.x = next.min(self.cols - 1)
            }
            0x0a..=0x0c => self.index(),
            0x0d => {
                self.pending = false;
                self.x = 0
            }
            0x0e | 0x0f => {}
            0x1b => self.state = State::Esc,
            _ => {}
        }
    }

    fn esc(&mut self, b: u8) {
        self.state = State::Ground;
        match b {
            b'[' => {
                self.state = State::Csi;
                self.nparams = 0;
                self.in_param = false;
                self.params = [0; MAX_PARAMS];
                self.private = 0;
                self.interm = false;
            }
            b']' => {
                self.state = State::Osc;
                self.osc.clear();
            }
            b'P' | b'_' | b'^' | b'X' => self.state = State::Ignore,
            b'(' | b')' | b'*' | b'+' | b'-' | b'.' | b'/' | b'#' | b' ' | b'%' => {
                self.state = State::EscInterm(b)
            }
            b'7' => self.save_cursor(),
            b'8' => self.restore_cursor(),
            b'D' => self.index(),
            b'E' => {
                self.pending = false;
                self.x = 0;
                self.index()
            }
            b'M' => self.reverse_index(),
            b'c' => self.reset(),
            0x1b => self.state = State::Esc,
            0x00..=0x1f => self.control(b),
            _ => {}
        }
    }

    fn reset(&mut self) {
        let (cols, rows) = (self.cols, self.rows);
        let title = std::mem::take(&mut self.title);
        *self = Screen::new(cols, rows);
        self.title = title;
    }

    fn save_cursor(&mut self) {
        self.saved = Some(SavedCursor {
            x: self.x,
            y: self.y,
            pen: self.pen,
            pending: self.pending,
        })
    }
    fn restore_cursor(&mut self) {
        match self.saved {
            Some(s) => {
                self.x = s.x.min(self.cols - 1);
                self.y = s.y.min(self.rows - 1);
                self.pen = s.pen;
                self.pending = s.pending;
            }
            None => {
                self.x = 0;
                self.y = 0;
                self.pending = false;
                self.pen = PEN0;
            }
        }
    }

    fn csi_byte(&mut self, b: u8) {
        match b {
            b'0'..=b'9' => {
                if self.nparams == 0 {
                    self.nparams = 1
                }
                if self.nparams <= MAX_PARAMS {
                    let p = &mut self.params[self.nparams - 1];
                    *p = (*p * 10 + u32::from(b - b'0')).min(MAX_PARAM_VALUE);
                }
                self.in_param = true;
            }
            b';' | b':' => {
                if self.nparams == 0 {
                    self.nparams = 1
                }
                if self.nparams < MAX_PARAMS + 1 {
                    self.nparams += 1
                }
                self.in_param = false;
            }
            b'<'..=b'?' => {
                if self.nparams == 0 && !self.in_param && self.private == 0 {
                    self.private = b
                } else {
                    self.interm = true
                }
            }
            0x20..=0x2f => self.interm = true,
            0x40..=0x7e => {
                self.state = State::Ground;
                if !self.interm {
                    self.csi_dispatch(b)
                }
            }
            0x1b => self.state = State::Esc,
            0x00..=0x1f => self.control(b),
            _ => {}
        }
    }

    /// i 번째 매개변수(없거나 0이면 기본값).
    fn arg(&self, i: usize, default: usize) -> usize {
        match self.params.get(i) {
            Some(&v) if i < self.nparams && v != 0 => v as usize,
            _ => default,
        }
    }
    fn raw_arg(&self, i: usize) -> usize {
        if i < self.nparams && i < MAX_PARAMS {
            self.params[i] as usize
        } else {
            0
        }
    }

    fn csi_dispatch(&mut self, fin: u8) {
        if self.private != 0 {
            if self.private == b'?' && (fin == b'h' || fin == b'l') {
                let on = fin == b'h';
                let count = self.nparams.min(MAX_PARAMS);
                for i in 0..count {
                    self.private_mode(self.params[i], on)
                }
            }
            return;
        }
        let n = self.arg(0, 1);
        match fin {
            b'A' => {
                self.pending = false;
                let floor = if self.y >= self.top { self.top } else { 0 };
                self.y = self.y.saturating_sub(n).max(floor)
            }
            b'B' | b'e' => {
                self.pending = false;
                let ceil = if self.y <= self.bottom {
                    self.bottom
                } else {
                    self.rows - 1
                };
                self.y = (self.y + n).min(ceil)
            }
            b'C' | b'a' => {
                self.pending = false;
                self.x = (self.x + n).min(self.cols - 1)
            }
            b'D' => {
                self.pending = false;
                self.x = self.x.saturating_sub(n)
            }
            b'E' => {
                self.pending = false;
                self.x = 0;
                self.y = (self.y + n).min(self.rows - 1)
            }
            b'F' => {
                self.pending = false;
                self.x = 0;
                self.y = self.y.saturating_sub(n)
            }
            b'G' | b'`' => {
                self.pending = false;
                self.x = (n - 1).min(self.cols - 1)
            }
            b'd' => {
                self.pending = false;
                self.y = (n - 1).min(self.rows - 1)
            }
            b'H' | b'f' => {
                self.pending = false;
                self.y = (self.arg(0, 1) - 1).min(self.rows - 1);
                self.x = (self.arg(1, 1) - 1).min(self.cols - 1);
            }
            b'J' => {
                let (y, x) = (self.y, self.x);
                match self.raw_arg(0) {
                    0 => {
                        self.erase(y, x, self.cols);
                        for r in y + 1..self.rows {
                            self.erase(r, 0, self.cols)
                        }
                    }
                    1 => {
                        for r in 0..y {
                            self.erase(r, 0, self.cols)
                        }
                        self.erase(y, 0, x + 1);
                    }
                    2 | 3 => {
                        for r in 0..self.rows {
                            self.erase(r, 0, self.cols)
                        }
                    }
                    _ => {}
                }
            }
            b'K' => {
                let (y, x) = (self.y, self.x);
                match self.raw_arg(0) {
                    0 => self.erase(y, x, self.cols),
                    1 => self.erase(y, 0, x + 1),
                    2 => self.erase(y, 0, self.cols),
                    _ => {}
                }
            }
            b'L' if (self.top..=self.bottom).contains(&self.y) => {
                self.pending = false;
                self.x = 0;
                self.scroll_down_in(self.y, self.bottom, n)
            }
            b'M' if (self.top..=self.bottom).contains(&self.y) => {
                self.pending = false;
                self.x = 0;
                self.scroll_up_in(self.y, self.bottom, n)
            }
            b'@' => {
                self.pending = false;
                let (y, x, cols) = (self.y, self.x, self.cols);
                let n = n.min(cols - x);
                let blank = self.blank();
                let row = &mut self.grid[y];
                row[x..].rotate_right(n);
                for c in &mut row[x..x + n] {
                    *c = blank
                }
                fix_row(row);
            }
            b'P' => {
                self.pending = false;
                let (y, x, cols) = (self.y, self.x, self.cols);
                let n = n.min(cols - x);
                let blank = self.blank();
                let row = &mut self.grid[y];
                row[x..].rotate_left(n);
                for c in &mut row[cols - n..] {
                    *c = blank
                }
                fix_row(row);
            }
            b'X' => {
                let (y, x) = (self.y, self.x);
                self.erase(y, x, x + n)
            }
            b'S' => self.scroll_up(n),
            b'T' => self.scroll_down(n),
            b'm' => self.sgr(),
            b'r' => {
                let top = self.arg(0, 1) - 1;
                let bottom = self.arg(1, self.rows).min(self.rows) - 1;
                if top < bottom {
                    self.top = top;
                    self.bottom = bottom;
                    self.pending = false;
                    self.x = 0;
                    self.y = 0;
                }
            }
            b's' => self.save_cursor(),
            b'u' => self.restore_cursor(),
            _ => {}
        }
    }

    fn private_mode(&mut self, mode: u32, on: bool) {
        match mode {
            25 => self.cursor_visible = on,
            7 => {
                self.autowrap = on;
                if !on {
                    self.pending = false
                }
            }
            47 | 1047 => self.set_alt(on, false),
            1049 => self.set_alt(on, true),
            _ => {}
        }
    }

    fn set_alt(&mut self, on: bool, save: bool) {
        if on {
            if self.alt.is_some() {
                return;
            }
            if save {
                self.save_cursor();
            }
            let fresh: Vec<Vec<Cell>> = (0..self.rows)
                .map(|_| blank_row(self.cols, Color::Default))
                .collect();
            let primary = Primary {
                grid: std::mem::replace(&mut self.grid, fresh),
                x: self.x,
                y: self.y,
                pending: self.pending,
                saved: self.saved,
                top: self.top,
                bottom: self.bottom,
            };
            self.alt = Some(primary);
            self.top = 0;
            self.bottom = self.rows - 1;
            self.x = 0;
            self.y = 0;
            self.pending = false;
        } else if let Some(p) = self.alt.take() {
            self.grid = p.grid;
            self.top = p.top.min(self.rows - 1);
            self.bottom = p.bottom.min(self.rows - 1);
            self.x = p.x.min(self.cols - 1);
            self.y = p.y.min(self.rows - 1);
            self.pending = p.pending;
            self.saved = p.saved;
            if save {
                self.restore_cursor();
            }
        }
    }

    fn sgr(&mut self) {
        let count = self.nparams.min(MAX_PARAMS);
        if count == 0 {
            self.pen = PEN0;
            return;
        }
        let mut i = 0;
        while i < count {
            let p = self.params[i];
            match p {
                0 => self.pen = PEN0,
                1 => self.pen.mods |= BOLD,
                2 => self.pen.mods |= DIM,
                3 => self.pen.mods |= ITALIC,
                4 => self.pen.mods |= UNDERLINE,
                7 => self.pen.mods |= REVERSE,
                9 => self.pen.mods |= STRIKE,
                22 => self.pen.mods &= !(BOLD | DIM),
                23 => self.pen.mods &= !ITALIC,
                24 => self.pen.mods &= !UNDERLINE,
                27 => self.pen.mods &= !REVERSE,
                29 => self.pen.mods &= !STRIKE,
                30..=37 => self.pen.fg = Color::Indexed((p - 30) as u8),
                40..=47 => self.pen.bg = Color::Indexed((p - 40) as u8),
                90..=97 => self.pen.fg = Color::Indexed((p - 90 + 8) as u8),
                100..=107 => self.pen.bg = Color::Indexed((p - 100 + 8) as u8),
                39 => self.pen.fg = Color::Default,
                49 => self.pen.bg = Color::Default,
                38 | 48 => {
                    let color = match self.params.get(i + 1).copied() {
                        Some(5) if i + 2 < count => {
                            i += 2;
                            Some(Color::Indexed(self.params[i].min(255) as u8))
                        }
                        Some(2) if i + 4 < count => {
                            let c = Color::Rgb(
                                self.params[i + 2].min(255) as u8,
                                self.params[i + 3].min(255) as u8,
                                self.params[i + 4].min(255) as u8,
                            );
                            i += 4;
                            Some(c)
                        }
                        _ => {
                            // 해석할 수 없는 확장 색: 남은 매개변수를 버린다.
                            i = count;
                            None
                        }
                    };
                    if let Some(c) = color {
                        if p == 38 {
                            self.pen.fg = c
                        } else {
                            self.pen.bg = c
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    fn finish_osc(&mut self) {
        self.state = State::Ground;
        let data = std::mem::take(&mut self.osc);
        let (head, rest) = match data.iter().position(|&b| b == b';') {
            Some(at) => (&data[..at], &data[at + 1..]),
            None => (&data[..], &[][..]),
        };
        if matches!(head, b"0" | b"1" | b"2") {
            let s = String::from_utf8_lossy(rest);
            self.title = s
                .chars()
                .filter(|c| !c.is_control())
                .take(TITLE_LIMIT)
                .collect();
        }
        self.osc = data;
        self.osc.clear();
    }
}

/// DEC 선 그리기 문자를 ASCII 로 근사한다.
fn draw_char(b: u8) -> char {
    match b {
        b'j' | b'k' | b'l' | b'm' | b'n' | b't' | b'u' | b'v' | b'w' => '+',
        b'q' => '-',
        b'x' => '|',
        b'a' => '#',
        b'`' => '+',
        b'~' => '.',
        _ => b as char,
    }
}
