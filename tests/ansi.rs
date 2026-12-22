use ratatui::{
    Terminal,
    backend::TestBackend,
    style::{Color, Modifier},
};
use sel::{
    app::*,
    exec::{
        capture,
        output_log::{
            AnsiStyle, BOLD, CmdState, OutputLog, Run, StyledLine, UNDERLINE, wrap_styled,
        },
    },
    input::profile,
    ui::{
        self,
        theme::{Theme, color::Depth},
    },
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

fn red() -> AnsiStyle {
    AnsiStyle {
        fg: Some(Color::Red),
        ..Default::default()
    }
}
fn state() -> AppState {
    let mut s = AppState::new(
        ["/".into(), "/".into()],
        profile::load(Some("classic".into())).unwrap(),
    );
    s.view = ViewMode::Output;
    s
}
fn draw(s: &AppState) -> Terminal<TestBackend> {
    let mut t = Terminal::new(TestBackend::new(80, 24)).unwrap();
    t.draw(|f| ui::draw(f, s)).unwrap();
    t
}
fn cell_style(t: &Terminal<TestBackend>, symbol: &str) -> ratatui::style::Style {
    let buffer = t.backend().buffer();
    let cell = buffer
        .content
        .iter()
        .find(|c| c.symbol() == symbol)
        .unwrap_or_else(|| panic!("{symbol} 셀이 없습니다"));
    ratatui::style::Style::new()
        .fg(cell.fg)
        .bg(cell.bg)
        .add_modifier(cell.modifier)
}
fn feed(log: &mut OutputLog, bytes: &[u8]) {
    log.push_bytes(bytes)
}
fn rows(log: &OutputLog, width: usize) -> Vec<StyledLine> {
    log.styled_window(width, 1000)
}

#[test]
fn sgr_cells_in_output_view() {
    let mut s = state();
    s.theme = ui::theme::Theme::default();
    s.output.begin_command("printf");
    s.output.set_depth(Depth::True);
    feed(&mut s.output, "\x1b[31m빨강\x1b[0m 보통\n".as_bytes());
    s.output.finish();
    let t = draw(&s);
    let base = s.theme.output;
    assert_eq!(cell_style(&t, "빨").fg, Some(Color::Red));
    assert_eq!(cell_style(&t, "강").fg, Some(Color::Red));
    assert_eq!(cell_style(&t, "빨").bg, base.bg);
    assert_eq!(cell_style(&t, "보").fg, base.fg);
    assert_eq!(cell_style(&t, "통").fg, base.fg);
    assert_eq!(s.output.visual_lines(80)[1], "빨강 보통");
}

#[test]
fn extended_colors_and_depth() {
    for (depth, c256, rgb) in [
        (Depth::True, Color::Indexed(208), Color::Rgb(255, 136, 0)),
        (Depth::Indexed256, Color::Indexed(208), Color::Indexed(208)),
        (Depth::Ansi, Color::LightYellow, Color::LightYellow),
    ] {
        let mut log = OutputLog::default();
        log.set_depth(depth);
        feed(
            &mut log,
            b"\x1b[38;5;208mA\x1b[48;2;255;136;0mB\x1b[39;49mC\x1b[38;5;3mD\x1b[91;102mE\x1b[38;2;255;136;0mF\n",
        );
        let line = &rows(&log, 80)[0];
        let at = |ch: char| {
            line.runs
                .iter()
                .rev()
                .find(|r| r.start as usize <= line.text.find(ch).unwrap())
                .unwrap()
                .style
        };
        assert_eq!(at('A').fg, Some(c256), "{depth:?}");
        assert_eq!(at('B').bg, Some(rgb), "{depth:?}");
        assert_eq!(at('C'), AnsiStyle::default());
        assert_eq!(at('D').fg, Some(Color::Yellow));
        assert_eq!(
            (at('E').fg, at('E').bg),
            (Some(Color::LightRed), Some(Color::LightGreen))
        );
        assert_eq!(at('F').fg, Some(rgb));
    }
}

#[test]
fn attributes_and_unsupported_values() {
    let mut log = OutputLog::default();
    // 3(기울임)과 9(취소선)는 그 값만 무시하고 31과 굵게는 반영한다.
    feed(
        &mut log,
        b"\x1b[1;3;31;9mA\x1b[22;4mB\x1b[24;7mC\x1b[27mD\x1b[2mE\n",
    );
    let line = &rows(&log, 80)[0];
    let styles: Vec<_> = line.runs.iter().map(|r| r.style).collect();
    assert_eq!(
        styles[0],
        AnsiStyle {
            fg: Some(Color::Red),
            bg: None,
            attrs: BOLD
        }
    );
    assert_eq!(
        styles[1],
        AnsiStyle {
            fg: Some(Color::Red),
            bg: None,
            attrs: UNDERLINE
        }
    );
    assert_eq!(styles[2].attrs, 8);
    assert_eq!(styles[3].attrs, 0);
    assert_eq!(styles[4].attrs, 2);
    assert_eq!(line.text, "ABCDE");
}

#[test]
fn chunk_boundaries_do_not_change_result() {
    let input =
        "\x1b[31m한\x1b[1;38;2;1;2;3m글\x1b[0m\x1b]0;제목\x07 ok\x1b[2J\x1b[10;5Hz\n\x1b[?25h끝\n";
    let mut whole = OutputLog::default();
    feed(&mut whole, input.as_bytes());
    let expected = rows(&whole, 80);
    assert_eq!(expected[0].text, "한글 okz");
    for size in 1..8 {
        let mut log = OutputLog::default();
        for chunk in input.as_bytes().chunks(size) {
            feed(&mut log, chunk)
        }
        assert_eq!(rows(&log, 80), expected, "chunk {size}");
    }
}

#[test]
fn style_carries_over_lines_and_resets() {
    let mut log = OutputLog::default();
    feed(&mut log, b"\x1b[31ma\nb\n\x1b[0mc\nd");
    let lines = rows(&log, 80);
    assert_eq!(
        lines[0].runs,
        [Run {
            start: 0,
            style: red()
        }]
    );
    assert_eq!(
        lines[1].runs,
        [Run {
            start: 0,
            style: red()
        }]
    );
    assert!(lines[2].runs.is_empty() && lines[3].runs.is_empty());
    // 명령이 끝나면 다음 명령으로 스타일이 넘어가지 않는다.
    let mut log = OutputLog::default();
    feed(&mut log, b"\x1b[31mx\n");
    log.finish();
    feed(&mut log, b"y\n");
    assert!(rows(&log, 80)[1].runs.is_empty());
}

#[test]
fn unsupported_sequences_are_hidden() {
    let mut log = OutputLog::default();
    feed(
        &mut log,
        b"a\x1b[2Jb\x1b[10;5Hc\x1b[?25l\x1b[>4;2m\x1b(Bd\x1b[1;2;3Xe\n",
    );
    assert_eq!(log.visual_lines(80), ["abcde"]);
    assert!(rows(&log, 80)[0].runs.is_empty());
}

#[test]
fn carriage_return_clears_runs() {
    let mut log = OutputLog::default();
    feed(&mut log, b"\x1b[31mabc\r\x1b[0mxy\n");
    let line = &rows(&log, 80)[0];
    assert_eq!(line.text, "xy");
    assert!(line.runs.is_empty());
    feed(&mut log, b"\x1b[31mabc\rxy\n");
    let line = &rows(&log, 80)[1];
    assert_eq!(
        line.runs,
        [Run {
            start: 0,
            style: red()
        }]
    );
}

#[test]
fn wrap_styled_keeps_korean_whole() {
    let mut line = StyledLine {
        text: "가나다라마".into(),
        runs: vec![
            Run {
                start: 3,
                style: red(),
            },
            Run {
                start: 9,
                style: AnsiStyle::default(),
            },
        ],
    };
    let wrapped = wrap_styled(&line, 4);
    let texts: Vec<_> = wrapped.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, ["가나", "다라", "마"]);
    assert_eq!(
        wrapped[0].runs,
        [Run {
            start: 3,
            style: red()
        }]
    );
    assert_eq!(
        wrapped[1].runs,
        [
            Run {
                start: 0,
                style: red()
            },
            Run {
                start: 3,
                style: AnsiStyle::default()
            }
        ]
    );
    assert!(wrapped[2].runs.is_empty());
    // 분해된 한글 한 글자 중간에서 시작하는 구간은 다음 문자소 경계로 미룬다.
    line = StyledLine {
        text: "\u{1112}\u{1161}\u{11ab}x".into(),
        runs: vec![Run {
            start: 3,
            style: red(),
        }],
    };
    let wrapped = wrap_styled(&line, 10);
    assert_eq!(wrapped.len(), 1);
    assert_eq!(
        wrapped[0].runs,
        [Run {
            start: 9,
            style: red()
        }]
    );
    for cells in 2..4 {
        for row in wrap_styled(&line, cells) {
            assert!(!row.text.starts_with('\u{1161}') && !row.text.starts_with('\u{11ab}'));
        }
    }
}

#[test]
fn mono_theme_drops_colors_but_keeps_attributes() {
    let mut s = state();
    s.theme = Theme::mono();
    s.output.begin_command("x");
    feed(&mut s.output, "\x1b[31;1m빨강\x1b[0m 보통\n".as_bytes());
    s.output.finish();
    let t = draw(&s);
    let style = cell_style(&t, "빨");
    assert_eq!(style.fg, Some(Color::Reset));
    assert!(style.add_modifier.contains(Modifier::BOLD) || style.sub_modifier.is_empty());
    let buffer = t.backend().buffer();
    let cell = buffer.content.iter().find(|c| c.symbol() == "빨").unwrap();
    assert!(cell.modifier.contains(Modifier::BOLD));
    assert!(
        buffer
            .content
            .iter()
            .all(|c| c.fg == Color::Reset && c.bg == Color::Reset)
    );
}

#[test]
fn limits_count_runs() {
    let mut log = OutputLog::default();
    feed(&mut log, b"\x1b[31ma\x1b[32mb\x1b[33mc");
    assert_eq!(log.byte_count(), 3 + 3 * 16);
    feed(&mut log, "\x1b[31ma\x1b[32mb\n".repeat(12000).as_bytes());
    assert_eq!(log.visual_lines(10).len(), 10000);
    // 구간 비용 때문에 8 MiB를 넘는 줄은 앞부분부터 잘리지만 화면 텍스트는 유지된다.
    let mut log = OutputLog::default();
    let line = "\x1b[31mx\x1b[0my".repeat(200_000);
    feed(&mut log, line.as_bytes());
    assert!(log.byte_count() <= 8 * 1024 * 1024);
    assert!(
        log.visual_lines(100)
            .iter()
            .all(|l| l.chars().all(|c| c == 'x' || c == 'y'))
    );
}

#[test]
fn force_color_environment() {
    assert_eq!(
        capture::color_env(true, false),
        [("CLICOLOR_FORCE", "1"), ("FORCE_COLOR", "1")]
    );
    assert!(capture::color_env(true, true).is_empty());
    assert!(capture::color_env(false, false).is_empty());
    let run = |force| {
        let (tx, rx) = mpsc::sync_channel(8);
        capture::spawn_with(
            1,
            "printf '[%s,%s]' \"${CLICOLOR_FORCE-x}\" \"${FORCE_COLOR-x}\"".into(),
            "/".into(),
            (80, 24),
            tx,
            force,
        );
        let mut out = vec![];
        loop {
            match rx.recv_timeout(Duration::from_secs(3)).unwrap() {
                sel::event::AppEvent::CmdOutput { chunk, .. } => out.extend(chunk),
                sel::event::AppEvent::CmdExited { .. } => break,
                _ => (),
            }
        }
        String::from_utf8(out).unwrap()
    };
    if std::env::var_os("NO_COLOR").is_none() {
        assert_eq!(run(true), "[1,1]");
    }
    // 같은 환경변수를 상속받아 값이 있을 수 있으므로 형식만 확인한다.
    assert!(run(false).starts_with('['));
}

#[test]
fn real_command_colors_reach_cells() {
    let mut s = state();
    s.theme = ui::theme::Theme::default();
    s.output.set_depth(Depth::True);
    let (tx, rx) = mpsc::sync_channel(8);
    s.output.begin_command("printf");
    s.running = Some(RunningCmd {
        id: 1,
        quitting: false,
    });
    capture::spawn(
        1,
        "printf '\\033[31m빨강\\033[0m 보통\\n'".into(),
        "/".into(),
        (80, 24),
        tx,
    );
    while s.running.is_some() {
        update(&mut s, rx.recv_timeout(Duration::from_secs(3)).unwrap());
    }
    assert_eq!(s.output.state, CmdState::Exited(0));
    let t = draw(&s);
    assert_eq!(cell_style(&t, "빨").fg, Some(Color::Red));
    assert_eq!(cell_style(&t, "보").fg, s.theme.output.fg);
}

// 증분 줄바꿈 캐시가 전체 줄바꿈과 같은 결과를 내는지 무작위로 비교한다.
#[test]
fn incremental_layout_matches_full_layout() {
    let units = [
        "a",
        "bc",
        "한",
        "글자",
        "🙂",
        "e\u{301}",
        "👨‍👩‍👧",
        "\t",
        "x y",
        "ｗ",
        "\u{1112}\u{1161}\u{11ab}",
    ];
    let styles: [&[u8]; 4] = [b"\x1b[0m", b"\x1b[31m", b"\x1b[1;44m", b"\x1b[38;5;99m"];
    let mut seed = 12345u64;
    let mut next = |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % n
    };
    for round in 0..30 {
        let mut input = vec![];
        for _ in 0..(50 + next(300)) {
            match next(10) {
                0 => input.push(b'\n'),
                1 => input.extend_from_slice(styles[next(4)]),
                2 if round % 3 == 0 => input.extend_from_slice(b"\r"),
                _ => input.extend_from_slice(units[next(units.len())].as_bytes()),
            }
        }
        let mut log = OutputLog::default();
        let mut fresh_input = vec![];
        let mut at = 0;
        while at < input.len() {
            let n = (1 + next(40)).min(input.len() - at);
            log.push_bytes(&input[at..at + n]);
            fresh_input.extend_from_slice(&input[at..at + n]);
            at += n;
            let width = 4 + next(20);
            let height = 1 + next(6);
            log.follow = true;
            let tail = log.window(width, height);
            // 새 로그에 한 번에 넣은 결과(캐시 없음)와 비교한다.
            let mut whole = OutputLog::default();
            whole.push_bytes(&fresh_input);
            let all = whole.visual_lines(width);
            assert_eq!(
                tail,
                all[all.len().saturating_sub(height)..],
                "round {round} width {width}"
            );
            assert_eq!(log.visual_len(width), all.len());
            log.follow = false;
            log.scroll = next(all.len().max(1));
            assert_eq!(
                log.window(width, height),
                all.iter()
                    .skip(log.scroll)
                    .take(height)
                    .cloned()
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn streaming_one_mebibyte_without_newline() {
    let chunk = "한글출력".repeat(2730); // 약 32 KiB
    let mut s = state();
    s.output.begin_command("stream");
    s.output.set_depth(Depth::True);
    let mut times = vec![];
    for i in 0..32 {
        let started = Instant::now();
        s.output.push_bytes(chunk.as_bytes());
        if i % 2 == 0 {
            s.output.push_bytes(b"\x1b[31m");
        }
        let _ = draw(&s);
        times.push(started.elapsed());
    }
    let avg = |r: &[Duration]| r.iter().sum::<Duration>() / r.len() as u32;
    let (early, late) = (avg(&times[1..9]), avg(&times[24..32]));
    println!(
        "early {early:?} late {late:?} total {} bytes",
        s.output.byte_count()
    );
    assert!(
        late < early * 4 + Duration::from_millis(5),
        "{early:?} {late:?}"
    );
    let visible = s.output.window(80, 3);
    assert_eq!(visible.len(), 3);
    // 스크롤한 상태에서도 입력 크기에 비례해 느려지지 않는다.
    s.output.follow = false;
    s.output.scroll = 10;
    let t = Instant::now();
    s.output.push_bytes(chunk.as_bytes());
    let _ = draw(&s);
    assert!(
        t.elapsed() < Duration::from_millis(200),
        "{:?}",
        t.elapsed()
    );
    // 위쪽 키 스크롤마다 전체를 다시 줄바꿈하지 않는다.
    let mut times = vec![];
    for _ in 0..10 {
        let t = Instant::now();
        update(
            &mut s,
            sel::event::AppEvent::Input(crossterm::event::Event::Key(
                crossterm::event::KeyEvent::new(
                    crossterm::event::KeyCode::Up,
                    crossterm::event::KeyModifiers::NONE,
                ),
            )),
        );
        s.output.push_bytes("한글".as_bytes());
        let _ = draw(&s);
        times.push(t.elapsed());
    }
    times.sort();
    println!("scroll median {:?} max {:?}", times[5], times[9]);
    assert!(times[5] < Duration::from_millis(50), "{times:?}");
}
