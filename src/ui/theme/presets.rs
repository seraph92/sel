//! 각 테마의 대표색을 파일 관리자 역할에 맞춰 구성한 팔레트.
use super::{Depth, Theme};
use ratatui::style::{Color, Modifier, Style};

pub const BUILTINS: &[&str] = &[
    "default",
    "dracula",
    "nord",
    "tokyo-night",
    "catppuccin-mocha",
    "gruvbox-dark",
    "one-dark",
    "solarized-dark",
    "solarized-light",
    "github-light",
    "catppuccin-latte",
    "light",
    "mono",
];

pub fn preset(name: &str, depth: Depth) -> Option<Theme> {
    // 배경, 대화상자, 본문, 강조, 링크, 실행 파일, 표시, 오류
    let colors = match name {
        "dracula" => [
            0x282a36, 0x44475a, 0xf8f8f2, 0xbd93f9, 0x8be9fd, 0x50fa7b, 0xf1fa8c, 0xff5555,
        ],
        "nord" => [
            0x2e3440, 0x3b4252, 0xeceff4, 0x88c0d0, 0xb48ead, 0xa3be8c, 0xebcb8b, 0xff8585,
        ],
        "tokyo-night" => [
            0x1a1b26, 0x24283b, 0xc0caf5, 0x7aa2f7, 0x7dcfff, 0x9ece6a, 0xe0af68, 0xf7768e,
        ],
        "catppuccin-mocha" => [
            0x1e1e2e, 0x313244, 0xcdd6f4, 0xcba6f7, 0x89dceb, 0xa6e3a1, 0xf9e2af, 0xf38ba8,
        ],
        "gruvbox-dark" => [
            0x282828, 0x3c3836, 0xebdbb2, 0xfabd2f, 0x83a598, 0xb8bb26, 0xfe8019, 0xfb4934,
        ],
        "one-dark" => [
            0x282c34, 0x353b45, 0xabb2bf, 0x61afef, 0x56b6c2, 0x98c379, 0xe5c07b, 0xe06c75,
        ],
        "solarized-dark" => [
            0x002b36, 0x073642, 0x93a1a1, 0x43a6e8, 0x2aa198, 0x9daf1a, 0xd9a820, 0xff6560,
        ],
        "solarized-light" => [
            0xfdf6e3, 0xeee8d5, 0x465c64, 0x17699d, 0x6c5198, 0x526700, 0x985100, 0xbb302f,
        ],
        "github-light" => [
            0xffffff, 0xeaeef2, 0x24292f, 0x0969da, 0x8250df, 0x116329, 0x953800, 0xcf222e,
        ],
        "catppuccin-latte" => [
            0xeff1f5, 0xdce0e8, 0x4c4f69, 0x8839ef, 0x1e66c9, 0x23722c, 0xa34a04, 0xd20f39,
        ],
        _ => return None,
    };
    let [bg, surface, fg, accent, link, exec, mark, error] = if depth == Depth::Ansi {
        // 16색에서 서로 비슷한 RGB가 같은 색으로 변환되는 것을 방지한다.
        use Color::*;
        if colors[0] > 0x808080 {
            [White, Gray, Black, Blue, Magenta, Green, Red, Red]
        } else {
            let accent = match name {
                "dracula" | "catppuccin-mocha" => LightMagenta,
                "gruvbox-dark" => LightYellow,
                "nord" | "solarized-dark" => LightCyan,
                _ => LightBlue,
            };
            [
                Black,
                Black,
                White,
                accent,
                LightCyan,
                LightGreen,
                LightYellow,
                LightRed,
            ]
        }
    } else {
        colors.map(|v: u32| {
            let [_, r, g, b] = v.to_be_bytes();
            depth.rgb(r, g, b)
        })
    };
    let panel = Style::new().fg(fg).bg(bg);
    let dialog = panel.bg(surface);
    let active = panel.fg(bg).bg(accent);
    let bold = Modifier::BOLD;
    Some(Theme {
        panel,
        panel_title_active: active.add_modifier(bold),
        cursor_active: active,
        cursor_inactive: panel.add_modifier(Modifier::UNDERLINED),
        dir: panel.fg(accent).add_modifier(bold),
        link: panel.fg(link),
        broken: panel.fg(error),
        exec: panel.fg(exec),
        mark: panel.fg(mark).add_modifier(bold),
        dialog,
        dialog_title: dialog.fg(accent).add_modifier(bold),
        dialog_selected: active,
        info: dialog,
        cmdline: panel,
        hint_odd: active,
        hint_even: dialog,
        output: panel,
        output_title: active,
        error: panel.fg(bg).bg(error),
        filter_bar: active,
        match_highlight: panel.fg(bg).bg(mark).add_modifier(bold),
        color: true,
        mark_cursor: Modifier::UNDERLINED,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preset_roles_stay_distinct_at_all_color_depths() {
        for depth in [Depth::True, Depth::Indexed256, Depth::Ansi] {
            for &name in BUILTINS {
                if matches!(name, "default" | "light" | "mono") {
                    continue;
                }
                let t = preset(name, depth).unwrap();
                for style in [
                    t.panel,
                    t.dialog,
                    t.dialog_title,
                    t.cursor_active,
                    t.mark,
                    t.link,
                    t.broken,
                    t.dir,
                    t.exec,
                    t.match_highlight,
                    t.error,
                ] {
                    assert!(
                        !super::super::color::equivalent(style.fg.unwrap(), style.bg.unwrap()),
                        "{name} {depth:?} {style:?}"
                    )
                }
            }
        }
    }
}
