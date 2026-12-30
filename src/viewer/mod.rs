//! 읽기 전용 내장 뷰어. 패널과 명령줄 상태를 건드리지 않는다.
mod file;
mod image;
pub mod preview;
mod render;
mod syntax;
use crate::{
    app::CmdLine,
    i18n::pick,
    input::chord::{Key, KeyChord},
    search::matcher::Matcher,
    text,
};
use file::{Cache, Source};
#[cfg(unix)]
use std::os::unix::fs::FileExt;
#[cfg(windows)]
trait WinRead {
    fn read_exact_at(&self, buf: &mut [u8], pos: u64) -> io::Result<()>;
}
#[cfg(windows)]
impl WinRead for File {
    fn read_exact_at(&self, mut buf: &mut [u8], mut pos: u64) -> io::Result<()> {
        use std::os::windows::fs::FileExt;
        while !buf.is_empty() {
            let count = self.seek_read(buf, pos)?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            buf = &mut buf[count..];
            pos += count as u64;
        }
        Ok(())
    }
}
use std::{
    cell::RefCell,
    fs::File,
    io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub internal: bool,
    pub line_numbers: bool,
    pub word_wrap: bool,
    pub tab_width: usize,
    pub encoding: Option<Encoding>,
    pub syntax: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            internal: true,
            line_numbers: true,
            word_wrap: false,
            tab_width: 4,
            encoding: None,
            syntax: true,
        }
    }
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Encoding {
    Utf8,
    Korean,
    Le,
    Be,
}
impl Encoding {
    pub fn parse(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "utf8" | "utf-8" => Some(Self::Utf8),
            "cp949" | "euc-kr" | "euckr" => Some(Self::Korean),
            "utf-16" | "utf-16le" | "utf16le" => Some(Self::Le),
            "utf-16be" | "utf16be" => Some(Self::Be),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Korean => "CP949",
            Self::Le => "UTF-16LE",
            Self::Be => "UTF-16BE",
        }
    }
    fn unit(self) -> usize {
        if matches!(self, Self::Le | Self::Be) {
            2
        } else {
            1
        }
    }
    pub(crate) fn detect(b: &[u8]) -> Self {
        if b.starts_with(&[255, 254]) {
            return Self::Le;
        }
        if b.starts_with(&[254, 255]) {
            return Self::Be;
        }
        if b.len() >= 6 {
            for (at, enc) in [(1, Self::Le), (0, Self::Be)] {
                if b.as_chunks::<2>()
                    .0
                    .iter()
                    .filter(|v| v[at] == 0 && v[1 - at] != 0)
                    .count()
                    * 4
                    > b.len()
                {
                    return enc;
                }
            }
        }
        if std::str::from_utf8(b).is_err_and(|e| e.error_len().is_some())
            && (crate::archive::cp949::decode(b).is_some()
                || crate::archive::cp949::decode(&b[..b.len() - 1]).is_some())
        {
            Self::Korean
        } else {
            Self::Utf8
        }
    }
    pub(crate) fn decode(self, bytes: &[u8]) -> String {
        match self {
            Self::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            Self::Korean => crate::archive::cp949::decode(bytes).unwrap_or_else(|| {
                let mut s = String::new();
                let mut i = 0;
                while i < bytes.len() {
                    if bytes[i].is_ascii() {
                        s.push(bytes[i] as char)
                    } else if let Some(pair) =
                        bytes.get(i..i + 2).and_then(crate::archive::cp949::decode)
                    {
                        s.push_str(&pair);
                        i += 1
                    } else {
                        s.push('�')
                    }
                    i += 1
                }
                s
            }),
            Self::Le | Self::Be => char::decode_utf16(bytes.as_chunks::<2>().0.iter().map(|p| {
                if self == Self::Le {
                    u16::from_le_bytes([p[0], p[1]])
                } else {
                    u16::from_be_bytes([p[0], p[1]])
                }
            }))
            .map(|r| r.unwrap_or('�'))
            .collect(),
        }
    }
}
struct Search {
    stop: Arc<AtomicBool>,
    rx: mpsc::Receiver<io::Result<Option<usize>>>,
}
impl Drop for Search {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}
enum Prompt {
    Find,
    Goto,
}
pub struct Viewer {
    src: Source,
    cache: RefCell<Cache>,
    name: String,
    options: Options,
    hex: bool,
    indexed: bool,
    top: usize,
    sub: usize,
    left: usize,
    byte: u64,
    crlf: bool,
    count: usize,
    done: bool,
    pending: Option<usize>,
    pending_byte: bool,
    help: bool,
    prompt: Option<Prompt>,
    input: CmdLine,
    query: String,
    matcher: Option<Matcher>,
    search: Option<Search>,
    notice: String,
}
impl Drop for Viewer {
    fn drop(&mut self) {
        self.src.cancel()
    }
}
impl Viewer {
    pub fn open(path: &Path, options: Options) -> io::Result<Self> {
        let mut opts = File::options();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut opts, libc::O_NONBLOCK);
        let file = Arc::new(opts.read(true).open(path)?);
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::other(pick(
                "일반 파일만 볼 수 있습니다",
                "Only regular files can be viewed",
            )));
        }
        let size = meta.len();
        let mut sample = vec![0; size.min(8192) as usize];
        file.read_exact_at(&mut sample, 0)?;
        let encoding = options
            .encoding
            .unwrap_or_else(|| Encoding::detect(&sample));
        let hex = options.encoding.is_none() && encoding.unit() == 1 && sample.contains(&0);
        let src = Source::new(file, size, encoding);
        if !hex {
            src.start()?
        }
        let (count, done, _) = src.status();
        Ok(Self {
            src,
            cache: Default::default(),
            name: text::sanitize_display(&path.file_name().unwrap_or_default().to_string_lossy()),
            options,
            hex,
            indexed: !hex,
            top: 0,
            sub: 0,
            left: 0,
            byte: 0,
            crlf: encoding.decode(&sample).contains("\r\n"),
            count,
            done,
            pending: None,
            pending_byte: false,
            help: false,
            prompt: None,
            input: Default::default(),
            query: String::new(),
            matcher: None,
            search: None,
            notice: String::new(),
        })
    }
    fn line(&self, n: usize) -> io::Result<String> {
        let (_, raw) = self.cache.borrow_mut().line(&self.src, n)?;
        Ok(expand(&raw, self.options.tab_width))
    }
    fn gutter(&self) -> usize {
        if self.options.line_numbers {
            text::display_width(&self.count.to_string()).max(4) + 2
        } else {
            0
        }
    }
    fn width(&self, width: usize) -> usize {
        width.saturating_sub(self.gutter()).max(1)
    }
    fn parts(&self, width: usize) -> usize {
        if !self.options.word_wrap {
            return 1;
        }
        self.line(self.top)
            .map_or(1, |s| text::wrap_ranges(&s, self.width(width)).len().max(1))
    }
    fn goto(&mut self, n: usize) {
        self.pending = (n >= self.count && !self.done).then_some(n);
        self.top = n.min(self.count.saturating_sub(1));
        self.sub = 0;
        self.left = 0;
    }
    fn step(&mut self, forward: bool, rows: usize, width: usize) {
        if self.hex {
            let unit = hex_width(width);
            let delta = unit * rows as u64;
            self.byte = if forward {
                (self.byte + delta).min(self.src.size.saturating_sub(1) / unit * unit)
            } else {
                self.byte.saturating_sub(delta)
            };
            return;
        }
        let mut remaining = rows;
        while remaining > 0 {
            let available = if forward {
                self.parts(width).saturating_sub(self.sub + 1)
            } else {
                self.sub
            };
            if remaining <= available {
                if forward {
                    self.sub += remaining
                } else {
                    self.sub -= remaining
                }
                break;
            }
            remaining -= available + 1;
            if forward {
                if self.top + 1 >= self.count {
                    self.sub += available;
                    break;
                }
                self.top += 1;
                self.sub = 0
            } else {
                if self.top == 0 {
                    self.sub = 0;
                    break;
                }
                self.top -= 1;
                self.sub = self.parts(width) - 1;
            }
        }
    }
    fn set_text(&mut self, recode: bool) -> io::Result<()> {
        if recode || !self.indexed {
            let encoding = if recode {
                match self.src.encoding {
                    Encoding::Utf8 => Encoding::Korean,
                    Encoding::Korean => Encoding::Le,
                    Encoding::Le => Encoding::Be,
                    Encoding::Be => Encoding::Utf8,
                }
            } else {
                self.src.encoding
            };
            let src = Source::new(self.src.file.clone(), self.src.size, encoding);
            let mut sample = vec![0; src.size.min(8192) as usize];
            src.file.read_exact_at(&mut sample, 0)?;
            src.start()?;
            self.src.cancel();
            self.crlf = encoding.decode(&sample).contains("\r\n");
            self.src = src;
            self.cache = Default::default();
            self.indexed = true;
            (self.count, self.done, _) = self.src.status();
        }
        self.hex = false;
        self.goto(0);
        self.seek_byte();
        Ok(())
    }
    fn seek_byte(&mut self) {
        let line = self.src.line_at(self.byte);
        self.pending_byte = line.is_none();
        if let Some(n) = line {
            self.goto(n)
        }
    }
    pub fn resize(&mut self, width: usize) {
        if self.sub > 0 {
            self.sub = self.sub.min(self.parts(width) - 1)
        }
    }
    fn end(&mut self, width: usize, height: usize) {
        self.goto(usize::MAX);
        self.sub = self.parts(width) - 1;
        self.step(false, height.saturating_sub(4), width);
    }
    pub fn tick(&mut self, width: usize, height: usize) -> bool {
        let (count, done, error) = self.src.status();
        let mut dirty = (count, done) != (self.count, self.done);
        if dirty {
            self.count = count;
            self.done = done;
            self.resize(width);
            if let Some(e) = error {
                self.notice = e
            }
            if self.pending_byte {
                self.seek_byte()
            } else if self.pending == Some(usize::MAX) {
                self.end(width, height)
            } else if let Some(n) = self.pending {
                self.goto(n)
            }
        }
        if let Some(job) = &self.search
            && let Ok(result) = job.rx.try_recv()
        {
            dirty = true;
            self.search = None;
            match result {
                Ok(Some(n)) => {
                    self.goto(n);
                    if let Ok(line) = self.line(n)
                        && let Some(m) = &self.matcher
                    {
                        let at = m.highlight(&line).first().map_or(0, |r| r.start);
                        let width = self.width(width);
                        if self.options.word_wrap {
                            self.sub =
                                text::wrap_ranges(&line, width).partition_point(|r| r.end <= at)
                        } else {
                            self.left = text::display_width(&line[..at]).saturating_sub(width / 3)
                        }
                    }
                }
                Ok(None) => self.notice = pick("일치 항목 없음", "No matches").into(),
                Err(e) => self.notice = crate::error::describe(&e),
            }
        }
        dirty
    }
    fn search(&mut self, reverse: bool, include: bool) {
        if self.query.is_empty() || self.hex {
            return;
        }
        let start = self.top;
        let src = self.src.clone();
        let matcher = Matcher::new(&self.query);
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.search = Some(Search {
            stop: stop.clone(),
            rx,
        });
        let tab = self.options.tab_width;
        thread::spawn(move || {
            let mut cache = Cache::default();
            let mut find = || -> io::Result<Option<usize>> {
                let mut first = true;
                let mut n = if reverse {
                    start.checked_sub(1)
                } else {
                    Some(start + usize::from(!include))
                };
                loop {
                    if stop.load(Ordering::Relaxed) {
                        return Ok(None);
                    }
                    let (count, done, _) = src.status();
                    if !done && n.is_none_or(|i| i >= count) {
                        thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    if count == 0 {
                        return Ok(None);
                    }
                    let i = n
                        .filter(|&i| i < count)
                        .unwrap_or(if reverse { count - 1 } else { 0 });
                    let (_, line) = cache.line(&src, i)?;
                    if matcher.matches_nfc(&expand(&line, tab)) {
                        return Ok(Some(i));
                    }
                    if i == start && (!include || !first) {
                        return Ok(None);
                    }
                    first = false;
                    n = if reverse {
                        i.checked_sub(1)
                    } else {
                        Some(i + 1)
                    };
                    if include && n == Some(start) {
                        return Ok(None);
                    }
                }
            };
            let _ = tx.send(find());
        });
    }
    pub fn key(&mut self, k: KeyChord, width: usize, height: usize) -> bool {
        let key = k.key;
        if self.help {
            self.help = false;
            return false;
        }
        self.notice.clear();
        self.pending = None;
        self.pending_byte = false;
        if self.search.take().is_some() && key == Key::Esc {
            return false;
        }
        if let Some(prompt) = self.prompt.take() {
            match key {
                Key::Esc => (),
                Key::Enter => {
                    let value = self.input.text.trim();
                    match prompt {
                        Prompt::Goto => {
                            let parsed = if self.hex {
                                u64::from_str_radix(value.trim_start_matches("0x"), 16)
                            } else {
                                value.parse::<u64>()
                            };
                            match parsed {
                                Ok(n) if self.hex => {
                                    self.byte = n.min(self.src.size.saturating_sub(1))
                                }
                                Ok(n) if n > 0 => self.goto((n - 1) as usize),
                                _ => self.notice = pick("잘못된 위치", "Invalid position").into(),
                            }
                        }
                        Prompt::Find => {
                            self.query = value.into();
                            self.matcher = (!value.is_empty()).then(|| Matcher::new(value));
                            self.search(false, true)
                        }
                    }
                }
                _ => {
                    self.prompt = Some(prompt);
                    self.input.edit(key)
                }
            }
            return false;
        }
        let page = height.saturating_sub(3).max(1);
        match key {
            Key::Esc | Key::F(3 | 10) | Key::Char('q' | 'Q') => return true,
            Key::F(1) | Key::Char('?') => self.help = true,
            Key::F(2) | Key::Char('w') if !self.hex => {
                self.options.word_wrap ^= true;
                self.left = 0;
                self.sub = 0
            }
            Key::Char('l') => {
                self.options.line_numbers ^= true;
                self.sub = 0
            }
            Key::Char('s') => self.options.syntax ^= true,
            Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Char(' ') => self.step(
                matches!(key, Key::Down | Key::PageDown | Key::Char(' ')),
                if matches!(key, Key::Up | Key::Down) {
                    1
                } else {
                    page
                },
                width,
            ),
            Key::Left if !self.hex => self.left = self.left.saturating_sub(4),
            Key::Right if !self.hex && !self.options.word_wrap => self.left += 4,
            Key::Home => {
                self.goto(0);
                self.byte = 0
            }
            Key::End if self.hex => {
                let unit = hex_width(width);
                self.byte =
                    (self.src.size.saturating_sub(1) / unit + 1).saturating_sub(page as u64) * unit
            }
            Key::End => self.end(width, height),
            Key::F(4) | Key::Char('x') if !self.hex => {
                self.byte = self
                    .cache
                    .borrow_mut()
                    .line(&self.src, self.top)
                    .map_or(0, |v| v.0);
                self.hex = true
            }
            Key::F(4 | 8) | Key::Char('x' | 'e') => {
                if !self.hex {
                    self.byte = self
                        .cache
                        .borrow_mut()
                        .line(&self.src, self.top)
                        .map_or(0, |v| v.0)
                }
                if let Err(e) = self.set_text(matches!(key, Key::F(8) | Key::Char('e'))) {
                    self.notice = crate::error::describe(&e)
                }
            }
            Key::F(5) | Key::Char('g') => {
                self.prompt = Some(Prompt::Goto);
                self.input = Default::default()
            }
            Key::F(7) | Key::Char('/') if !self.hex => {
                self.prompt = Some(Prompt::Find);
                self.input = Default::default()
            }
            Key::Char('n' | 'N') => self.search(key == Key::Char('N'), false),
            _ => (),
        }
        false
    }
}

fn expand(raw: &str, tab: usize) -> String {
    if raw.is_ascii() && !raw.bytes().any(|b| b.is_ascii_control()) {
        return raw.to_owned();
    }
    if !raw.contains('\t') {
        return text::sanitize_display(raw);
    }
    let tab = tab.clamp(1, 16);
    let mut out = String::new();
    let mut col = 0;
    for (i, part) in raw.split('\t').enumerate() {
        if i > 0 {
            let n = tab - col % tab;
            out.push_str(&" ".repeat(n));
            col += n
        }
        let part = text::sanitize_display(part);
        col += text::display_width(&part);
        out.push_str(&part)
    }
    out
}
fn hex_width(width: usize) -> u64 {
    if width >= 84 { 16 } else { 8 }
}
