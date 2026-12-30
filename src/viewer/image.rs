use crate::{
    helper,
    i18n::pick,
    ui::{put, theme::Theme},
    vfs::Cancel,
};
use ratatui::{Frame, layout::Rect, style::Color};
use std::{
    io::{self, Read},
    path::Path,
};

const SCRIPT: &str = r#"
from PIL import Image,ImageOps
import io,sys,struct
im=Image.open(io.BytesIO(sys.stdin.buffer.read()),formats=['JPEG','GIF','PNG','WEBP','BMP'])
if im.width*im.height>32000000: raise ValueError()
im.thumbnail((200,160))
im=ImageOps.exif_transpose(im).convert('RGB')
sys.stdout.buffer.write(struct.pack('>HH',*im.size)+im.tobytes())
"#;
pub(super) struct Picture {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}
impl Picture {
    pub fn load(path: &Path, c: &Cancel) -> io::Result<Self> {
        let mut data = vec![];
        std::fs::File::open(path)?
            .take(16 * 1024 * 1024)
            .read_to_end(&mut data)?;
        let out = helper::python(SCRIPT, data, c).map_err(|_| {
            io::Error::other(pick(
                "이미지 오류 또는 Python Pillow 없음",
                "Invalid image or missing Python Pillow",
            ))
        })?;
        if out.len() < 4 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let width = u16::from_be_bytes([out[0], out[1]]) as usize;
        let height = u16::from_be_bytes([out[2], out[3]]) as usize;
        if width * height == 0 || out.len() != 4 + width * height * 3 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self {
            width,
            height,
            rgb: out[4..].to_vec(),
        })
    }
    pub fn draw(&self, f: &mut Frame, r: Rect, t: &Theme) {
        let w = usize::from(r.width);
        let h = usize::from(r.height - 2);
        let scale = (w as f64 / self.width as f64).min(2.0 * h as f64 / self.height as f64);
        let cols = (self.width as f64 * scale).round().clamp(1., w as f64) as usize;
        let rows = (self.height as f64 * scale / 2.)
            .round()
            .clamp(1., h as f64) as usize;
        let mono = Theme::color_disabled() || crate::text::display_width("▀") != 1;
        for y in 0..rows {
            for x in 0..cols {
                let sample = |dy| {
                    let off = 3
                        * (((2 * y + dy) * self.height / (2 * rows)) * self.width
                            + x * self.width / cols);
                    (self.rgb[off], self.rgb[off + 1], self.rgb[off + 2])
                };
                let (a, b, c) = sample(0usize);
                let (d, e, g) = sample(1usize);
                let (glyph, style) = if mono {
                    (
                        [" ", ".", ":", "-", "=", "+", "*", "#", "%", "@"]
                            [(a as usize + b as usize + c as usize) * 10 / 768],
                        t.panel,
                    )
                } else {
                    ("▀", t.panel.fg(Color::Rgb(a, b, c)).bg(Color::Rgb(d, e, g)))
                };
                put(
                    f,
                    r.x + ((w - cols) / 2 + x) as u16,
                    r.y + 1 + ((h - rows) / 2 + y) as u16,
                    1,
                    glyph,
                    style,
                )
            }
        }
    }
}

#[test]
fn thumbnail_dimensions_are_bounded() {
    if !std::process::Command::new("python3")
        .args(["-I", "-c", "import PIL"])
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let p = Picture::load(Path::new("docs/assets/screenshot.png"), &Cancel::new()).unwrap();
    assert!(p.width <= 200 && p.height <= 160);
}
