//! 자체 VT 에뮬레이터 단위·퍼징 시험.
use sel::vt::{self, Color, Screen, Snapshot};

fn run(cols: usize, rows: usize, input: &str) -> Snapshot {
    run_bytes(cols, rows, input.as_bytes())
}
/// 한 번에 넣은 결과와 바이트 단위로 쪼개 넣은 결과가 같음을 항상 확인한다.
fn run_bytes(cols: usize, rows: usize, input: &[u8]) -> Snapshot {
    let mut whole = Screen::new(cols, rows);
    whole.feed(input);
    let mut split = Screen::new(cols, rows);
    for b in input {
        split.feed(std::slice::from_ref(b));
    }
    assert_eq!(whole.snapshot(), split.snapshot(), "분할 입력 결과 불일치");
    whole.snapshot()
}
fn lines(s: &Snapshot) -> Vec<String> {
    (0..s.rows).map(|y| s.row_text(y)).collect()
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn prints_newlines_cr_and_overwrite() {
    let s = run(10, 3, "abc\r\nde\rX");
    assert_eq!(lines(&s), ["abc", "Xe", ""]);
    assert_eq!(s.cursor, (1, 1));
}

#[test]
fn lf_keeps_column_and_scrolls_at_bottom() {
    let s = run(10, 3, "a\nb\nc\nd\ne");
    assert_eq!(lines(&s), ["  c", "   d", "    e"]);
    let s = run(10, 3, "1\r\n2\r\n3\r\n4");
    assert_eq!(lines(&s), ["2", "3", "4"]);
}

#[test]
fn tabs_and_backspace() {
    let s = run(20, 2, "a\tb\tc\x08\x08Z");
    assert_eq!(lines(&s)[0], "a       b      Zc");
    let s = run(10, 1, "\t\t\tX");
    assert_eq!(s.cell(9, 0).ch, 'X');
}

#[test]
fn autowrap_and_deferred_wrap() {
    let s = run(5, 3, "abcdefgh");
    assert_eq!(lines(&s), ["abcde", "fgh", ""]);
    // 마지막 칸에서는 아직 줄바꿈하지 않는다.
    let s = run(5, 3, "abcde");
    assert_eq!(s.cursor, (4, 0));
    let s = run(5, 3, "abcde\r\nf");
    assert_eq!(lines(&s), ["abcde", "f", ""]);
    // DECAWM 끄기: 마지막 칸을 덮어쓴다.
    let s = run(5, 2, "\x1b[?7labcdefg");
    assert_eq!(lines(&s), ["abcdg", ""]);
}

#[test]
fn korean_is_two_cells_and_wraps_at_boundary() {
    let s = run(6, 2, "한글ab");
    assert_eq!(s.cell(0, 0).width, 2);
    assert_eq!(s.cell(1, 0).width, 0);
    assert_eq!(s.cell(2, 0).ch, '글');
    assert_eq!(s.row_text(0), "한글ab");
    // 5칸 폭: 두 번째 글자는 3~4 칸에 들어가고 세 번째는 다음 줄로 간다.
    let s = run(5, 3, "한글자");
    assert_eq!(lines(&s), ["한글", "자", ""]);
    // 마지막 칸 하나만 남았을 때 2칸 문자는 줄을 넘긴다.
    let s = run(5, 3, "abcd한");
    assert_eq!(lines(&s), ["abcd", "한", ""]);
    assert_eq!(s.cursor, (2, 1));
    // 2칸 문자의 한쪽을 덮어쓰면 짝을 지운다.
    let s = run(6, 1, "한\x1b[2DX");
    assert_eq!(s.row_text(0), "X");
    let s = run(6, 1, "한\x1b[2GX");
    assert_eq!(s.row_text(0), " X");
}

#[test]
fn cursor_movement_and_erase() {
    let s = run(10, 5, "\x1b[3;4HX\x1b[AY\x1b[2B\x1b[3DZ");
    assert_eq!(s.cell(3, 2).ch, 'X');
    assert_eq!(s.cell(4, 1).ch, 'Y');
    assert_eq!(s.cell(2, 3).ch, 'Z');
    let s = run(6, 3, "aaaaaa\r\nbbbbbb\r\ncccccc\x1b[2;3H\x1b[J");
    assert_eq!(lines(&s), ["aaaaaa", "bb", ""]);
    let s = run(6, 3, "aaaaaa\r\nbbbbbb\r\ncccccc\x1b[2;3H\x1b[1J");
    assert_eq!(lines(&s), ["", "   bbb", "cccccc"]);
    let s = run(6, 3, "aaaaaa\r\nbbbbbb\r\ncccccc\x1b[2J");
    assert_eq!(lines(&s), ["", "", ""]);
    let s = run(6, 1, "abcdef\x1b[3G\x1b[K");
    assert_eq!(lines(&s), ["ab"]);
    let s = run(6, 1, "abcdef\x1b[3G\x1b[1K");
    assert_eq!(lines(&s), ["   def"]);
    let s = run(6, 1, "abcdef\x1b[3G\x1b[2K");
    assert_eq!(lines(&s), [""]);
    let s = run(6, 1, "abcdef\x1b[2G\x1b[3X");
    assert_eq!(lines(&s), ["a   ef"]);
    let s = run(6, 2, "ab\x1b[2E\x1b[5Gc\x1b[F");
    assert_eq!(s.cursor, (0, 0));
    let s = run(6, 4, "\x1b[3dx\x1b[2Gy");
    assert_eq!((s.cell(0, 2).ch, s.cell(1, 2).ch), ('x', 'y'));
}

#[test]
fn insert_and_delete_chars_and_lines() {
    let s = run(8, 1, "abcdef\x1b[3G\x1b[2@");
    assert_eq!(lines(&s), ["ab  cdef"]);
    let s = run(8, 1, "abcdef\x1b[3G\x1b[2P");
    assert_eq!(lines(&s), ["abef"]);
    let s = run(4, 4, "1\r\n2\r\n3\r\n4\x1b[2;1H\x1b[L");
    assert_eq!(lines(&s), ["1", "", "2", "3"]);
    let s = run(4, 4, "1\r\n2\r\n3\r\n4\x1b[2;1H\x1b[M");
    assert_eq!(lines(&s), ["1", "3", "4", ""]);
    let s = run(4, 3, "1\r\n2\r\n3\x1b[S");
    assert_eq!(lines(&s), ["2", "3", ""]);
    let s = run(4, 3, "1\r\n2\r\n3\x1b[T");
    assert_eq!(lines(&s), ["", "1", "2"]);
}

#[test]
fn scroll_region() {
    let s = run(4, 5, "a\r\nb\r\nc\r\nd\r\ne\x1b[2;4r\x1b[4;1H\n");
    assert_eq!(lines(&s), ["a", "c", "d", "", "e"]);
    // 영역 위쪽에서 역방향 인덱스.
    let s = run(4, 5, "a\r\nb\r\nc\r\nd\r\ne\x1b[2;4r\x1b[2;1H\x1bM");
    assert_eq!(lines(&s), ["a", "", "b", "c", "e"]);
    // 영역 밖에서는 스크롤하지 않는다.
    let s = run(4, 3, "\x1b[1;2r\x1b[3;1Hx\n\ny");
    assert_eq!((s.cell(0, 2).ch, s.cell(1, 2).ch), ('x', 'y'));
    // 잘못된 영역은 무시.
    let s = run(4, 3, "\x1b[3;1r\x1b[2;2Hq");
    assert_eq!(s.cell(1, 1).ch, 'q');
}

#[test]
fn sgr_all() {
    let s = run(
        40,
        1,
        "\x1b[1ma\x1b[2mb\x1b[3mc\x1b[4md\x1b[7me\x1b[9mf\x1b[0mg\
         \x1b[1;4;7m\x1b[22mh\x1b[24mi\x1b[27mj\x1b[23;29mk",
    );
    let m = |x: usize| s.cell(x, 0).mods;
    assert_eq!(m(0), vt::BOLD);
    assert_eq!(m(1), vt::BOLD | vt::DIM);
    assert_eq!(m(2), vt::BOLD | vt::DIM | vt::ITALIC);
    assert_eq!(m(3) & vt::UNDERLINE, vt::UNDERLINE);
    assert_eq!(m(4) & vt::REVERSE, vt::REVERSE);
    assert_eq!(m(5) & vt::STRIKE, vt::STRIKE);
    assert_eq!(m(6), 0);
    assert_eq!(m(7), vt::UNDERLINE | vt::REVERSE);
    assert_eq!(m(8), vt::REVERSE);
    assert_eq!(m(9), 0);
    let s = run(
        40,
        1,
        "\x1b[31ma\x1b[47mb\x1b[91mc\x1b[101md\x1b[38;5;200me\x1b[48;5;17mf\
         \x1b[38;2;1;2;3mg\x1b[48;2;4;5;6mh\x1b[39mi\x1b[49mj\x1b[mk",
    );
    let c = |x: usize| (s.cell(x, 0).fg, s.cell(x, 0).bg);
    assert_eq!(c(0), (Color::Indexed(1), Color::Default));
    assert_eq!(c(1), (Color::Indexed(1), Color::Indexed(7)));
    assert_eq!(c(2).0, Color::Indexed(9));
    assert_eq!(c(3).1, Color::Indexed(9));
    assert_eq!(c(4).0, Color::Indexed(200));
    assert_eq!(c(5).1, Color::Indexed(17));
    assert_eq!(c(6).0, Color::Rgb(1, 2, 3));
    assert_eq!(c(7).1, Color::Rgb(4, 5, 6));
    assert_eq!(c(8).0, Color::Default);
    assert_eq!(c(9).1, Color::Default);
    assert_eq!(c(10), (Color::Default, Color::Default));
}

#[test]
fn alternate_screen_restores_primary() {
    for mode in ["1049", "47", "1047"] {
        let input = format!("main\x1b[?{mode}hALT\x1b[2J\x1b[?{mode}l!");
        let s = run(10, 3, &input);
        assert_eq!(s.row_text(0), "main!", "{mode}");
    }
    let s = run(10, 3, "main\x1b[?1049hxyz");
    assert_eq!(s.row_text(0), "xyz");
    // 1049 는 커서도 복원한다.
    let s = run(10, 3, "ab\x1b[?1049h\x1b[3;3Hq\x1b[?1049lZ");
    assert_eq!(s.row_text(0), "abZ");
}

#[test]
fn save_and_restore_cursor() {
    let s = run(10, 3, "\x1b[2;4H\x1b7\x1b[1;1H\x1b8X");
    assert_eq!(s.cell(3, 1).ch, 'X');
    let s = run(10, 3, "\x1b[2;4H\x1b[s\x1b[1;1H\x1b[uY");
    assert_eq!(s.cell(3, 1).ch, 'Y');
    // 색도 저장한다.
    let s = run(10, 3, "\x1b[31m\x1b7\x1b[0m\x1b8a");
    assert_eq!(s.cell(0, 0).fg, Color::Indexed(1));
}

#[test]
fn split_input_matches_for_every_sequence_and_utf8() {
    let input = "\x1b[1;31m한글\x1b[0m \x1b]0;제목\x07\x1b[2;3Hxyz\x1b(0qq\x1b(B\x1bP1;2zignored\x1b\\ok\r\n\u{1f600}é";
    let s = run(20, 4, input);
    assert_eq!(s.title, "제목");
    assert!(s.row_text(0).starts_with("한글"));
    assert!(s.text().contains("ok"));
}

#[test]
fn reverse_index_next_line_and_reset() {
    let s = run(4, 3, "a\x1bEb\x1bDc");
    assert_eq!(s.cell(0, 1).ch, 'b');
    assert_eq!(s.cell(1, 2).ch, 'c');
    let s = run(4, 3, "abc\x1b[31m\x1bcX");
    assert_eq!(lines(&s)[0], "X");
    assert_eq!(s.cell(0, 0).fg, Color::Default);
}

#[test]
fn osc_title_forms_and_ignored_strings() {
    let s = run(10, 1, "\x1b]2;hello\x1b\\x");
    assert_eq!(s.title, "hello");
    assert_eq!(s.row_text(0), "x");
    let s = run(10, 1, "\x1b]0;a;b\x07");
    assert_eq!(s.title, "a;b");
    let s = run(10, 1, "\x1b]8;;http://x\x07link\x1b]8;;\x07");
    assert_eq!(s.row_text(0), "link");
    assert_eq!(s.title, "");
    let s = run(10, 1, "\x1b_application\x1b\\\x1b^pm\x1b\\\x1bXsos\x1b\\ok");
    assert_eq!(s.row_text(0), "ok");
    let s = run(10, 1, "\x1b[?25l\x1b[?25h");
    assert!(s.cursor_visible);
    let s = run(10, 1, "\x1b[?25l");
    assert!(!s.cursor_visible);
}

#[test]
fn charset_designation_consumes_one_byte_and_line_drawing_approximates() {
    let s = run(10, 1, "\x1b(0lqk\x1b(Bq");
    assert_eq!(s.row_text(0), "+-+q");
    let s = run(10, 1, "\x1b)0\x1b*B\x1b+Bz");
    assert_eq!(s.row_text(0), "z");
}

#[test]
fn limits_for_params_and_osc() {
    // 매개변수 값·개수 상한.
    let long: String = std::iter::repeat_n("9;", 5000).collect();
    let s = run(10, 3, &format!("\x1b[{long}99999999999999999999Hz"));
    assert_eq!(s.cell(8, 2).ch, 'z');
    let s = run(10, 3, "\x1b[99999999999999999999;99999999999999999999Hq");
    assert_eq!(s.cell(9, 2).ch, 'q');
    // OSC 길이 상한 4 KiB: 제목이 잘리고 이후 입력은 정상.
    let big = "x".repeat(100_000);
    let s = run(10, 1, &format!("\x1b]0;{big}\x07ok"));
    assert!(s.title.chars().count() <= 256);
    assert_eq!(s.row_text(0), "ok");
    assert_eq!(vt::OSC_LIMIT, 4096);
    // 끝나지 않는 OSC 에서도 메모리가 늘지 않는다(패닉 없음).
    let mut sc = Screen::new(10, 2);
    sc.feed(b"\x1b]0;");
    for _ in 0..1000 {
        sc.feed(&[b'a'; 1000]);
    }
    sc.feed(b"\x07z");
    assert_eq!(sc.snapshot().row_text(0), "z");
}

#[test]
fn can_and_sub_abort_sequences() {
    let s = run(10, 1, "a\x1b[3\x18b\x1b[3\x1ac");
    assert_eq!(s.row_text(0), "abc");
}

#[test]
fn dimension_limits_and_resize() {
    let s = Screen::new(100_000, 100_000);
    assert_eq!((s.cols(), s.rows()), (vt::MAX_COLS, vt::MAX_ROWS));
    let s = Screen::new(0, 0);
    assert_eq!((s.cols(), s.rows()), (1, 1));

    let mut s = Screen::new(6, 3);
    s.feed("abcdef\r\nghijkl\r\nmnopqr\x1b[3;6H".as_bytes());
    s.resize(4, 2);
    let snap = s.snapshot();
    assert_eq!(snap.text(), "abcd\nghij");
    assert_eq!(s.cursor(), (3, 1));
    s.resize(8, 4);
    let snap = s.snapshot();
    assert_eq!(snap.text(), "abcd\nghij\n\n");
    s.feed(b"Z");
    assert_eq!(s.snapshot().cell(3, 1).ch, 'Z');
    // 2칸 문자가 잘리면 조각을 남기지 않는다.
    let mut s = Screen::new(4, 1);
    s.feed("ab한".as_bytes());
    s.resize(3, 1);
    assert_eq!(s.snapshot().row_text(0), "ab");
    // 대체 화면 중 크기 변경 후에도 복귀 가능.
    let mut s = Screen::new(6, 3);
    s.feed(b"main\x1b[?1049hALT");
    s.resize(3, 2);
    s.feed(b"\x1b[?1049l");
    assert_eq!(s.snapshot().row_text(0), "mai");
}

fn check_invariants(s: &Screen) {
    let snap = s.snapshot();
    assert_eq!(snap.cells.len(), snap.cols * snap.rows);
    assert!(snap.cursor.0 < snap.cols && snap.cursor.1 < snap.rows);
    for y in 0..snap.rows {
        for x in 0..snap.cols {
            let c = snap.cell(x, y);
            match c.width {
                2 => {
                    assert!(
                        x + 1 < snap.cols && snap.cell(x + 1, y).width == 0,
                        "{x},{y}"
                    )
                }
                0 => assert!(x > 0 && snap.cell(x - 1, y).width == 2, "{x},{y}"),
                1 => {}
                w => panic!("폭 {w}"),
            }
        }
    }
}

#[test]
fn fuzz_random_bytes_one_million_no_panic() {
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let mut screen = Screen::new(80, 24);
    let mut total = 0usize;
    while total < 1_000_000 {
        let len = (rng.next() % 4000) as usize + 1;
        let mode = rng.next() % 4;
        let chunk: Vec<u8> = (0..len)
            .map(|_| {
                let r = rng.next();
                match mode {
                    0 => r as u8,
                    1 => {
                        let p = b"\x1b[;?0123456789mHJKLMP@XrsuhlABCD()]\x07\\";
                        p[(r % p.len() as u64) as usize]
                    }
                    2 => {
                        if r.is_multiple_of(5) {
                            0x1b
                        } else {
                            (r >> 8) as u8
                        }
                    }
                    _ => {
                        let pool = "한글é😀ab \r\n\t\x1b[31m".as_bytes();
                        pool[(r % pool.len() as u64) as usize]
                    }
                }
            })
            .collect();
        total += len;
        screen.feed(&chunk);
        check_invariants(&screen);
        if rng.next().is_multiple_of(50) {
            screen.resize((rng.next() % 120) as usize, (rng.next() % 40) as usize);
            check_invariants(&screen);
        }
    }
}

#[test]
fn fuzz_chunking_does_not_change_result() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for round in 0..200 {
        let len = (rng.next() % 3000) as usize + 1;
        let data: Vec<u8> = (0..len)
            .map(|_| {
                let r = rng.next();
                if r.is_multiple_of(3) {
                    {
                        let p = b"\x1b[;?0123456789mHJKLMP@XrsuhlABCD]\x07\\";
                        p[(r >> 8) as usize % p.len()]
                    }
                } else if r.is_multiple_of(7) {
                    "한é".as_bytes()[(r >> 8) as usize % 5]
                } else {
                    (r >> 16) as u8
                }
            })
            .collect();
        let mut whole = Screen::new(30, 10);
        whole.feed(&data);
        let mut parts = Screen::new(30, 10);
        let mut at = 0;
        while at < data.len() {
            let n = ((rng.next() % 9) as usize + 1).min(data.len() - at);
            parts.feed(&data[at..at + n]);
            at += n;
        }
        assert_eq!(whole.snapshot(), parts.snapshot(), "round {round}");
    }
}

#[test]
fn throughput_is_reported_and_fast_in_release() {
    // 일반 출력 비슷한 입력: 긴 줄 + 색 + 개행 + 가끔 한글.
    let mut block = Vec::new();
    for i in 0..400 {
        block.extend_from_slice(
            format!("\x1b[3{}mline {i:05} lorem ipsum dolor sit amet, consectetur adipiscing elit\x1b[0m 한글 ok\r\n", i % 8)
                .as_bytes(),
        );
    }
    let mut screen = Screen::new(120, 40);
    let rounds = 200;
    let start = std::time::Instant::now();
    for _ in 0..rounds {
        screen.feed(&block);
    }
    let secs = start.elapsed().as_secs_f64();
    let mb = (block.len() * rounds) as f64 / 1e6;
    let rate = mb / secs;
    println!("VT 처리량: {rate:.1} MB/s ({mb:.1} MB, {secs:.3}s)");
    // ASCII 위주(최선 경로)
    let ascii = vec![b'a'; 1 << 20];
    let start = std::time::Instant::now();
    for _ in 0..50 {
        screen.feed(&ascii);
    }
    let rate_ascii = 52.4288 / start.elapsed().as_secs_f64();
    println!("VT 처리량(ASCII): {rate_ascii:.1} MB/s");
    if !cfg!(debug_assertions) {
        assert!(rate >= 50.0, "처리량 {rate:.1} MB/s");
    }
}
