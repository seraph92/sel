use ratatui::style::Color::{self, *};
use toml::Value;

const ANSI: [Color; 16] = [
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    Gray,
    DarkGray,
    LightRed,
    LightGreen,
    LightYellow,
    LightBlue,
    LightMagenta,
    LightCyan,
    White,
];
const NAMES: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright_black",
    "bright_red",
    "bright_green",
    "bright_yellow",
    "bright_blue",
    "bright_magenta",
    "bright_cyan",
    "bright_white",
];

fn rgb(i: u8) -> [u8; 3] {
    const LEVEL: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match i {
        0..=15 => [
            [0, 0, 0],
            [128, 0, 0],
            [0, 128, 0],
            [128, 128, 0],
            [0, 0, 128],
            [128, 0, 128],
            [0, 128, 128],
            [192, 192, 192],
            [128, 128, 128],
            [255, 0, 0],
            [0, 255, 0],
            [255, 255, 0],
            [0, 0, 255],
            [255, 0, 255],
            [0, 255, 255],
            [255, 255, 255],
        ][i as usize],
        16..=231 => {
            let n = usize::from(i - 16);
            [LEVEL[n / 36], LEVEL[n / 6 % 6], LEVEL[n % 6]]
        }
        _ => [8 + (i - 232) * 10; 3],
    }
}
fn nearest(target: [u8; 3], indices: std::ops::RangeInclusive<u8>) -> u8 {
    indices
        .min_by_key(|&i| {
            rgb(i)
                .into_iter()
                .zip(target)
                .map(|(a, b)| i32::from(a.abs_diff(b)).pow(2))
                .sum::<i32>()
        })
        .unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    Ansi,
    Indexed256,
    True,
}
impl Depth {
    pub fn current() -> Self {
        if matches!(
            std::env::var("COLORTERM").as_deref(),
            Ok("truecolor" | "24bit")
        ) || (cfg!(windows) && std::env::var_os("WT_SESSION").is_some())
        {
            Self::True
        } else if std::env::var("TERM").is_ok_and(|t| t.contains("256")) {
            Self::Indexed256
        } else {
            Self::Ansi
        }
    }
    /// ANSI 16색 번호(0~15)에 해당하는 색.
    pub fn basic(i: u8) -> Color {
        ANSI[usize::from(i & 15)]
    }
    /// 256색 번호를 터미널 능력에 맞는 색으로 바꾼다. 0~15는 항상 이름 색이다.
    pub fn indexed(self, i: u8) -> Color {
        if i < 16 {
            Self::basic(i)
        } else if matches!(self, Self::Ansi) {
            ANSI[nearest(rgb(i), 0..=15) as usize]
        } else {
            Indexed(i)
        }
    }
    /// 트루컬러 값을 지원하지 않으면 256색, 다시 16색으로 한 단계씩 강등한다.
    pub fn rgb(self, r: u8, g: u8, b: u8) -> Color {
        if matches!(self, Self::True) {
            return Rgb(r, g, b);
        }
        self.indexed(nearest([r, g, b], 16..=255))
    }
    pub fn parse(self, v: &Value) -> Option<Color> {
        let i = match v {
            Value::Integer(n) => u8::try_from(*n).ok()?,
            Value::String(s) if s.starts_with('#') => {
                let hex = &s[1..];
                if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                let [_, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
                if matches!(self, Self::True) {
                    return Some(Rgb(r, g, b));
                }
                nearest([r, g, b], 16..=255)
            }
            Value::String(s) => {
                return match s.as_str() {
                    "default" => Some(Reset),
                    "gray" => Some(Gray),
                    _ => NAMES.iter().position(|name| name == s).map(|n| ANSI[n]),
                };
            }
            _ => return None,
        };
        Some(if matches!(self, Self::Ansi) {
            ANSI[nearest(rgb(i), 0..=15) as usize]
        } else {
            Indexed(i)
        })
    }
}
pub(super) fn equivalent(a: Color, b: Color) -> bool {
    let components = |c| match c {
        Rgb(r, g, b) => Some([r, g, b]),
        Indexed(i) => Some(rgb(i)),
        _ => ANSI.iter().position(|&x| x == c).map(|i| rgb(i as u8)),
    };
    components(a) == components(b)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversion_table() {
        for (s, true_color, index, ansi) in [
            ("#ff8800", Rgb(255, 136, 0), 208, LightYellow),
            ("#808080", Rgb(128, 128, 128), 244, DarkGray),
            ("#000000", Rgb(0, 0, 0), 16, Black),
            ("#ffffff", Rgb(255, 255, 255), 231, White),
            ("#005fff", Rgb(0, 95, 255), 27, LightBlue),
        ] {
            for (depth, expected) in [
                (Depth::True, true_color),
                (Depth::Indexed256, Indexed(index)),
                (Depth::Ansi, ansi),
            ] {
                assert_eq!(depth.parse(&Value::from(s)), Some(expected), "{s}");
            }
        }
    }
}
