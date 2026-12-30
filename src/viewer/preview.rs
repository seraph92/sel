//! 커서가 멈추면 한 번에 한 항목만 읽는다. 취소된 결과는 표시하지 않는다.
use super::{Encoding, Options, syntax};
use crate::{
    app::PanelState,
    fs::entry::EntryKind,
    i18n::pick,
    text,
    ui::{put, theme::Theme},
    vfs::{self, Cancel, Location, VfsId},
};
use ratatui::{Frame, layout::Rect};
use std::{
    io::{self, Read},
    sync::mpsc,
    time::Duration,
};

const LIMIT: usize = 64 * 1024;
type Selection = (usize, VfsId, u64, usize, bool);
#[derive(Default)]
pub struct Preview {
    pub enabled: bool,
    selection: Option<Selection>,
    due: Duration,
    pending: Option<(Cancel, mpsc::Receiver<io::Result<Content>>)>,
    content: Option<io::Result<Content>>,
}
struct Content {
    picture: Option<super::image::Picture>,
    lines: Vec<String>,
    syntax: bool,
    info: String,
}
impl Preview {
    pub fn update(
        &mut self,
        side: usize,
        p: &PanelState,
        now: Duration,
        config: &crate::config::Config,
    ) -> bool {
        let entry = p
            .get_entry(p.cursor)
            .filter(|e| self.enabled && !p.loading && e.name != "..");
        let key = entry.map(|_| {
            (
                side,
                p.vfs.id,
                p.load_gen,
                p.entries[p.cursor],
                p.show_hidden,
            )
        });
        let changed = self.selection != key;
        if changed {
            if let Some((token, _)) = &self.pending {
                token.cancel()
            }
            self.selection = key;
            self.content = None;
            self.due = now + Duration::from_millis(160);
        }
        if let Some((token, rx)) = &self.pending {
            let result = match rx.try_recv() {
                Ok(value) => value,
                Err(mpsc::TryRecvError::Empty) => return changed,
                Err(_) => Err(io::ErrorKind::Interrupted.into()),
            };
            if !token.is_cancelled() {
                self.content = Some(result)
            }
            self.pending = None;
            return true;
        }
        if let Some(e) = entry
            && self.content.is_none()
            && now >= self.due
        {
            let mut loc = p.location();
            loc.path.push(&e.name);
            let hidden = p.show_hidden;
            let regular = matches!(e.kind, EntryKind::File);
            let options = config.viewer;
            let archive_config = config.archive;
            let encoding = config.archive_name_encoding;
            let (tx, rx) = mpsc::channel();
            let cancel = Cancel::new();
            let token = cancel.clone();
            match std::thread::Builder::new()
                .name("preview".into())
                .spawn(move || {
                    vfs::set_current_cancel(token.clone());
                    let result = if regular
                        && loc.vfs.is_local()
                        && matches!(
                            crate::archive::classify(&loc.path),
                            crate::archive::Classified::Supported(_)
                        ) {
                        crate::archive::open_with_encoding(
                            &loc.path,
                            true,
                            archive_config,
                            encoding,
                            &token,
                            &|_| {},
                        )
                        .and_then(|v| {
                            read(
                                &Location {
                                    path: "/".into(),
                                    vfs: vfs::VfsRef::new(v),
                                },
                                hidden,
                                options,
                                &token,
                            )
                        })
                    } else {
                        read(&loc, hidden, options, &token)
                    };
                    let _ = tx.send(result);
                }) {
                Ok(_) => self.pending = Some((cancel, rx)),
                Err(err) => {
                    self.content = Some(Err(err));
                    return true;
                }
            }
        }
        changed
    }
    pub fn draw(&self, f: &mut Frame, r: Rect, p: &PanelState, t: &Theme) {
        let name = p.get_entry(p.cursor).map_or("", |e| &e.display);
        let title = format!(
            " {} · {}",
            pick("미리보기", "Quick View"),
            text::sanitize_display(name)
        );
        put(f, r.x, r.y, r.width, &title, t.panel_title_active);
        let content = match &self.content {
            Some(Ok(c)) => Some(c),
            _ => None,
        };
        let message = match &self.content {
            Some(Err(e)) => text::sanitize_display(&crate::error::describe(e)),
            None if self.selection.is_none() => pick("항목을 선택하세요", "Select an item").into(),
            None => pick("읽는 중…", "Loading…").into(),
            Some(Ok(_)) => String::new(),
        };
        for i in 0..r.height - 2 {
            let y = r.y + 1 + i;
            let line = content
                .and_then(|c| c.lines.get(usize::from(i)))
                .map_or(if i == 0 { message.as_str() } else { "" }, String::as_str);
            let line = text::truncate_end(line, r.width.into(), "");
            put(f, r.x, y, r.width, &line, t.panel);
            if content.is_some_and(|c| c.syntax) {
                for (range, style) in syntax::spans(name, &line, t) {
                    let x = r.x + text::display_width(&line[..range.start]) as u16;
                    let part = &line[range];
                    let w = text::display_width(part) as u16;
                    if x + w <= r.right() {
                        put(f, x, y, w, part, style)
                    }
                }
            }
        }
        if let Some(pic) = content.and_then(|c| c.picture.as_ref()) {
            pic.draw(f, r, t)
        }
        put(
            f,
            r.x,
            r.bottom() - 1,
            r.width,
            content.map_or("", |c| &c.info),
            t.panel_title_active,
        );
    }
}
fn read(loc: &Location, hidden: bool, options: Options, cancel: &Cancel) -> io::Result<Content> {
    cancel.check()?;
    let entry = loc.vfs.stat(&loc.path)?;
    match entry.kind {
        EntryKind::Dir => {
            let mut entries = loc.vfs.list(&loc.path, cancel)?.entries;
            entries.retain(|e| hidden || !e.hidden());
            entries.sort_by(|a, b| b.directory().cmp(&a.directory()).then(a.name.cmp(&b.name)));
            let info = crate::localized!(format, "{}개 항목", "{} items", entries.len());
            let lines = entries
                .into_iter()
                .take(512)
                .map(|e| {
                    format!(
                        "{}{}",
                        text::sanitize_display(&e.display),
                        if e.directory() { "/" } else { "" }
                    )
                })
                .collect();
            Ok(Content {
                picture: None,
                info,
                lines,
                syntax: false,
            })
        }
        EntryKind::File
            if loc.vfs.is_local()
                && entry.size <= 16 * 1024 * 1024
                && loc
                    .path
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(|v| {
                        matches!(
                            v.to_ascii_lowercase().as_str(),
                            "png" | "gif" | "jpg" | "jpeg" | "bmp" | "webp"
                        )
                    }) =>
        {
            let picture = super::image::Picture::load(&loc.path, cancel)?;
            Ok(Content {
                picture: Some(picture),
                lines: vec![],
                syntax: false,
                info: format!(" {} B", entry.size),
            })
        }
        EntryKind::File => {
            let mut reader = loc.vfs.open_prefix(&loc.path, LIMIT as u64)?;
            let mut bytes = vec![0; LIMIT];
            let mut used = 0;
            while used < LIMIT {
                cancel.check()?;
                let n = reader.read(&mut bytes[used..])?;
                if n == 0 {
                    break;
                }
                used += n;
            }
            Ok(decode(&bytes[..used], entry.size, options))
        }
        _ => Err(io::ErrorKind::Unsupported.into()),
    }
}
fn decode(bytes: &[u8], size: u64, options: Options) -> Content {
    let enc = options.encoding.unwrap_or_else(|| Encoding::detect(bytes));
    let hex = enc.unit() == 1 && bytes.contains(&0);
    let lines = if hex {
        bytes
            .chunks(8)
            .take(512)
            .enumerate()
            .map(|(i, b)| {
                format!(
                    "{:04X}  {}",
                    i * 8,
                    b.iter()
                        .map(|v| format!("{v:02X}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                )
            })
            .collect()
    } else {
        enc.decode(bytes)
            .trim_start_matches('\u{feff}')
            .lines()
            .take(512)
            .map(|s| {
                text::sanitize_display(&s.replace('\t', &" ".repeat(options.tab_width.min(32))))
            })
            .collect()
    };
    let mode = if hex { "HEX" } else { enc.name() };
    Content {
        picture: None,
        lines,
        syntax: !hex && options.syntax,
        info: format!(" {mode} · {size} B"),
    }
}
