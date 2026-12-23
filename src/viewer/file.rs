//! 파일 전체 대신 블록별 첫 줄 위치와 현재 블록 하나만 메모리에 둔다.
use super::Encoding;
#[cfg(windows)]
use crate::viewer::WinRead;
#[cfg(unix)]
use std::os::unix::fs::FileExt;
use std::{
    fs::File,
    io,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
const BLOCK: usize = 65536;

#[derive(Clone, Copy, Default)]
struct Block {
    offset: u64,
    first: usize,
    bytes: usize,
    lines: usize,
}
#[derive(Default)]
struct Index {
    blocks: Vec<Block>,
    done: bool,
    error: Option<String>,
}
impl Index {
    fn count(&self) -> usize {
        self.blocks.last().map_or(0, |b| b.first + b.lines)
    }
}
#[derive(Clone)]
pub(super) struct Source {
    pub file: Arc<File>,
    pub size: u64,
    pub encoding: Encoding,
    index: Arc<RwLock<Index>>,
    stop: Arc<AtomicBool>,
}
fn breaks(bytes: &[u8], enc: Encoding) -> impl Iterator<Item = usize> + '_ {
    let unit = enc.unit();
    bytes
        .chunks_exact(unit)
        .enumerate()
        .filter_map(move |(i, b)| {
            let lf = match enc {
                Encoding::Le => b == [10, 0],
                Encoding::Be => b == [0, 10],
                _ => b == [10],
            };
            lf.then_some((i + 1) * unit)
        })
}
// 개행 없는 긴 줄도 메모리 상한을 지키되 인코딩의 중간 바이트에서 끊지 않는다.
fn boundary(data: &[u8], enc: Encoding) -> usize {
    let n = data.len();
    match enc {
        Encoding::Utf8 => match std::str::from_utf8(data) {
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            _ => n,
        },
        Encoding::Korean => {
            let mut i = 0;
            while i < n {
                if data[i].is_ascii() {
                    i += 1
                } else if i + 1 < n {
                    i += 2
                } else {
                    break;
                }
            }
            i
        }
        Encoding::Le | Encoding::Be => {
            let high = if enc == Encoding::Le {
                data[n - 1]
            } else {
                data[n - 2]
            };
            if (0xd8..=0xdb).contains(&high) {
                n - 2
            } else {
                n
            }
        }
    }
}
impl Source {
    pub fn new(file: Arc<File>, size: u64, encoding: Encoding) -> Self {
        Self {
            file,
            size,
            encoding,
            index: Default::default(),
            stop: Default::default(),
        }
    }
    pub fn start(&self) -> io::Result<()> {
        let mut buffer = vec![0; BLOCK];
        let mut next = self.scan(0, &mut buffer)?;
        if next < self.size {
            let src = self.clone();
            thread::Builder::new()
                .name("viewer-index".into())
                .spawn(move || {
                    while next < src.size && !src.stop.load(Ordering::Relaxed) {
                        match src.scan(next, &mut buffer) {
                            Ok(offset) => next = offset,
                            Err(e) => {
                                let mut index = src.index.write().unwrap();
                                index.error = Some(crate::error::describe(&e));
                                index.done = true;
                                break;
                            }
                        }
                    }
                })?;
        }
        Ok(())
    }
    fn scan(&self, offset: u64, buffer: &mut [u8]) -> io::Result<u64> {
        let n = (self.size - offset).min(BLOCK as u64) as usize;
        let data = &mut buffer[..n];
        self.file.read_exact_at(data, offset)?;
        let mut lines = 0;
        let mut end = 0;
        for i in breaks(data, self.encoding) {
            lines += 1;
            end = i
        }
        let last = offset + n as u64 == self.size;
        if last || end == 0 {
            let limit = if last {
                n
            } else {
                boundary(data, self.encoding)
            };
            if end < limit {
                lines += 1
            }
            end = limit;
        }
        let mut index = self.index.write().unwrap();
        let first = index.count();
        index.blocks.push(Block {
            offset,
            first,
            bytes: end,
            lines,
        });
        index.done = last;
        Ok(offset + end as u64)
    }
    pub fn status(&self) -> (usize, bool, Option<String>) {
        let i = self.index.read().unwrap();
        (i.count(), i.done, i.error.clone())
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed)
    }
    fn block(&self, line: usize) -> Option<Block> {
        let index = self.index.read().unwrap();
        let i = index.blocks.partition_point(|b| b.first <= line);
        index.blocks.get(i.checked_sub(1)?).copied()
    }
    pub fn line_at(&self, byte: u64) -> Option<usize> {
        let block = {
            let index = self.index.read().unwrap();
            if !index.done
                && index
                    .blocks
                    .last()
                    .is_none_or(|b| byte >= b.offset + b.bytes as u64)
            {
                return None;
            }
            let n = index.blocks.partition_point(|b| b.offset <= byte);
            index
                .blocks
                .get(n.saturating_sub(1))
                .copied()
                .unwrap_or_default()
        };
        let mut data =
            vec![0; (byte.saturating_sub(block.offset)).min(block.bytes as u64) as usize];
        if self.file.read_exact_at(&mut data, block.offset).is_err() {
            return Some(block.first);
        }
        Some(block.first + breaks(&data, self.encoding).count())
    }
}
#[derive(Default)]
pub(super) struct Cache {
    block: Block,
    data: Vec<u8>,
    starts: Vec<usize>,
}
impl Cache {
    pub fn line(&mut self, src: &Source, line: usize) -> io::Result<(u64, String)> {
        if line < self.block.first || line >= self.block.first + self.block.lines {
            let b = src.block(line).ok_or(io::ErrorKind::UnexpectedEof)?;
            self.block = Block::default();
            self.data.resize(b.bytes, 0);
            src.file.read_exact_at(&mut self.data, b.offset)?;
            self.starts.clear();
            self.starts.push(0);
            self.starts.extend(breaks(&self.data, src.encoding));
            if self.starts.last() != Some(&b.bytes) {
                self.starts.push(b.bytes)
            }
            self.block = b;
        }
        let i = line - self.block.first;
        let Some(pair) = self.starts.get(i..=i + 1) else {
            return Err(io::ErrorKind::UnexpectedEof.into());
        };
        let offset = self.block.offset + pair[0] as u64;
        let raw = src.encoding.decode(&self.data[pair[0]..pair[1]]);
        let raw = if offset == 0 {
            raw.trim_start_matches('\u{feff}')
        } else {
            &raw
        };
        Ok((offset, raw.trim_end_matches(['\r', '\n']).into()))
    }
}
