use anyhow::{Context, Result, bail};
use crossterm::{cursor::Show, event::*, execute, terminal::*};
use sel::config::{self, Settings};
use sel::exec::{capture, interactive};
use sel::{app::*, event::AppEvent, fs::listing, ui};
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
use std::process::Command;
use std::time::{Duration, Instant};
use std::{io::stdout, panic, path::PathBuf};
#[derive(Default)]
struct Options {
    config: Option<PathBuf>,
    check: bool,
    init: bool,
    keys: Option<String>,
    theme: Option<String>,
    keytest: bool,
    check_keys: Option<String>,
    cwd_file: Option<PathBuf>,
    wide: bool,
    paths: Vec<PathBuf>,
}
fn parse() -> Result<Option<Options>> {
    let mut opts = Options::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-V" | "--version") => {
                println!("sel {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            Some("-h" | "--help") => {
                activate_cli_language(opts.config.as_deref());
                sel::localized!(
                    println,
                    "사용법: sel [왼쪽경로 [오른쪽경로]]\n 언어: Esc 9, 설정, L (English / 한국어)\n  sel update [--check|--list|-l|--force|<VERSION>]  자체 업데이트 및 버전 교체\n --keys classic|mac|remote|remote-win|remote-mac  키 프로파일\n --theme 이름  테마 지정\n --config 경로  설정 파일 지정\n --check-config  설정 검사\n --init-config  설정 예제 생성\n --cwd-file 경로  종료 시 활성 패널 경로를 기록 (SEL_CWD_FILE)\n --keytest  키 입력 진단\n --keytest --check 프로파일  프로파일의 키가 호스트를 거쳐 도달하는지 점검(실행 안 함)\n --ambiguous-wide  모호한 폭을 두 칸으로 표시\n -h, --help  도움말\n -V, --version  버전",
                    "Usage: sel [LEFT [RIGHT]]\n Language: Esc 9, Settings, L (English / 한국어)\n  sel update [--check|--list|-l|--force|<VERSION>]  Update or switch versions\n --keys classic|mac|remote|remote-win|remote-mac  Keyboard profile\n --theme NAME  Select theme\n --config PATH  Use a config file\n --check-config  Validate config\n --init-config  Create sample config\n --cwd-file PATH  Save active directory on exit (SEL_CWD_FILE)\n --keytest  Inspect keys\n --keytest --check PROFILE  Test key delivery without executing actions\n --ambiguous-wide  Treat ambiguous characters as two cells\n -h, --help  Show help\n -V, --version  Show version"
                );
                return Ok(None);
            }
            Some("--config") => {
                opts.config = Some(
                    args.next()
                        .context(sel::i18n::pick(
                            "설정 파일 경로를 지정하세요",
                            "Specify a config file path",
                        ))?
                        .into(),
                )
            }
            Some("--cwd-file") => {
                opts.cwd_file = Some(
                    args.next()
                        .context(sel::i18n::pick("경로를 지정하세요", "Specify a path"))?
                        .into(),
                )
            }
            Some("--check-config") => opts.check = true,
            Some("--init-config") => opts.init = true,
            Some("--keytest") => opts.keytest = true,
            Some("--check") => {
                opts.check_keys = Some(
                    args.next()
                        .and_then(|v| v.into_string().ok())
                        .unwrap_or_default(),
                )
            }
            Some("--ambiguous-wide") => opts.wide = true,
            Some("--theme") => {
                opts.theme = Some(args.next().and_then(|v| v.into_string().ok()).ok_or_else(
                    || {
                        sel::localized!(
                            anyhow::anyhow,
                            "테마 이름이 필요합니다",
                            "Theme name required"
                        )
                    },
                )?)
            }
            Some("--keys") => match args.next().and_then(|v| v.into_string().ok()) {
                Some(v) if sel::input::profile::NAMES.contains(&v.as_str()) => opts.keys = Some(v),
                _ => sel::localized!(
                    bail,
                    "키 프로파일을 확인하세요",
                    "Check the keyboard profile"
                ),
            },
            Some(s) if s.starts_with('-') => {
                sel::localized!(bail, "알 수 없는 옵션: {s}", "Unknown option: {s}")
            }
            _ if opts.paths.len() < 2 => opts.paths.push(arg.into()),
            _ => sel::localized!(
                bail,
                "경로는 두 개까지 지정하세요",
                "Specify at most two paths"
            ),
        }
    }
    Ok(Some(opts))
}
struct Restore;
fn restore() {
    let _ = disable_raw_mode();
    let _ = execute!(stdout(), DisableMouseCapture, LeaveAlternateScreen, Show);
}
impl Drop for Restore {
    fn drop(&mut self) {
        restore()
    }
}
type Screen = ratatui::Terminal<ratatui::backend::CrosstermBackend<std::io::Stdout>>;
fn screen() -> std::io::Result<Screen> {
    ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(stdout()))
}
fn activate_cli_language(path: Option<&std::path::Path>) {
    let path = config::config_path(path, &config::Env::current());
    if let Some(lang) = config::load(path.as_deref()).config.language {
        lang.activate()
    }
}
fn main() -> std::process::ExitCode {
    // ssh가 SSH_ASKPASS로 실행한 경우(소켓·토큰 환경변수 + 인자 하나)에는 TUI·설정·히스토리 없이 응답만 전달한다.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(unix)]
    if let Some(code) = sel::sftp::askpass::maybe_run(&args) {
        return std::process::ExitCode::from(code);
    }
    sel::i18n::initialize(
        std::env::var("SEL_LANGUAGE")
            .ok()
            .as_deref()
            .and_then(sel::i18n::Language::parse)
            .unwrap_or_default(),
    );
    if args.first().and_then(|s| s.to_str()) == Some("update") {
        activate_cli_language(None);
        let result = sel::update::parse_args(&args[1..]).and_then(sel::update::run_cli);
        return match result {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                sel::localized!(eprintln, "오류: {e}", "Error: {e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    match run() {
        Ok(warnings) => {
            // 화면 복원이 끝난 뒤에 보이도록 마지막에 출력한다.
            for warning in warnings {
                sel::localized!(eprintln, "경고: {warning}", "Warning: {warning}")
            }
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            let msg = e
                .downcast_ref::<std::io::Error>()
                .map_or_else(|| e.to_string(), sel::error::describe);
            sel::localized!(eprintln, "오류: {msg}", "Error: {msg}");
            std::process::ExitCode::FAILURE
        }
    }
}
fn run() -> Result<Vec<String>> {
    let Some(opts) = parse()? else {
        return Ok(vec![]);
    };
    if opts.init && opts.check {
        sel::localized!(
            bail,
            "설정 생성과 검사는 따로 실행하세요",
            "Run config creation and validation separately"
        )
    }
    if opts.init {
        let path = config::init(opts.config.as_deref(), &config::Env::current())?;
        sel::localized!(
            println,
            "설정 예제를 생성했습니다: {}",
            "Created sample config: {}",
            path.display()
        );
        return Ok(vec![]);
    }
    if let Some(name) = &opts.check_keys {
        if !opts.keytest {
            sel::localized!(
                bail,
                "--check 는 --keytest 와 함께 사용하세요: sel --keytest --check <프로파일>",
                "Use --check with --keytest: sel --keytest --check <profile>"
            )
        }
        if !sel::input::profile::NAMES.contains(&name.as_str()) {
            sel::localized!(
                bail,
                "사용법: sel --keytest --check <프로파일>\n프로파일: {}",
                "Usage: sel --keytest --check <profile>\nProfiles: {}",
                sel::input::profile::NAMES.join(", ")
            )
        }
    }
    let read_settings = || {
        Settings::read_with_theme(
            opts.config.as_deref(),
            opts.keys.as_deref(),
            opts.wide,
            opts.theme.as_deref(),
        )
    };
    let settings = read_settings()?;
    if opts.check {
        for issue in &settings.loaded.warnings {
            println!("{}", issue.line())
        }
        if settings.failed() {
            sel::localized!(bail, "설정 파일을 읽을 수 없습니다", "Cannot read config")
        }
        return Ok(vec![]);
    }
    let hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        restore();
        hook(info)
    }));
    enable_raw_mode()?;
    let _guard = Restore;
    execute!(stdout(), EnterAlternateScreen, Clear(ClearType::All))?;
    let mut terminal = screen()?;

    if let Some(name) = &opts.check_keys {
        sel::text::set_ambiguous_wide(settings.wide);
        let mut check = sel::keycheck::Check::new(&sel::input::profile::load(Some(name.clone()))?);
        sel::keycheck::run(&mut terminal, &mut check, &settings.theme)?;
        drop(terminal);
        drop(_guard);
        print!("{}", check.report());
        return Ok(vec![]);
    }
    if opts.keytest {
        sel::text::set_ambiguous_wide(settings.wide);
        sel::keytest::run(&mut terminal, settings.keymap, &settings.theme)?;
        return Ok(vec![]);
    }
    let cwd_file = sel::cwd_file::target(opts.cwd_file, std::env::var_os("SEL_CWD_FILE"));
    execute!(stdout(), EnableMouseCapture)?;
    let cwd = std::env::current_dir()?;
    let explicit = opts.paths.len();
    let mut paths = opts.paths.into_iter();
    let left = paths.next().unwrap_or_else(|| cwd.clone());
    let right = paths
        .next()
        .or_else(std::env::home_dir)
        .unwrap_or_else(|| cwd.clone());
    let mut state = AppState::new([cwd.join(left), cwd.join(right)], settings.keymap.clone());
    {
        let env = config::Env::current();
        state.config_path = config::save_path(opts.config.as_deref(), &env);
        state.keys_forced = opts.keys.is_some() || env.keys.is_some();
    }
    let state_dir = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    let home = std::env::home_dir();
    state.history.set_path(sel::history::default_path(
        state_dir.as_deref(),
        home.as_deref(),
    ));
    let recent_path = sel::history::default_path(state_dir.as_deref(), home.as_deref())
        .map(|p| p.with_file_name("recent_hosts"));
    state.bookmarks_path = recent_path
        .as_ref()
        .map(|p| p.with_file_name("bookmarks.toml"));
    state.activity =
        sel::error_log::ErrorLog::new(recent_path.as_ref().map(|p| p.with_file_name("activity")));
    state.set_recent_hosts_path(recent_path);
    state.error_log = sel::error_log::ErrorLog::new(sel::error_log::default_dir(
        state_dir.as_deref(),
        home.as_deref(),
    ));
    settings.apply(&mut state, false);
    let session_file = state
        .bookmarks_path
        .as_ref()
        .map(|p| p.with_file_name("tabs.toml"));
    if state.config.restore_tabs
        && let Some(file) = &session_file
        && let Err(e) = state.restore_tabs(file, explicit)
    {
        state.message(sel::error::describe(&e));
    }
    // 이전 실행이 남긴 보기용 임시 디렉터리 중 죽은 프로세스의 것만 정리한다.
    sel::vfs::stage::cleanup_stale(&sel::vfs::stage::base_dir());
    let (tx, rx) = std::sync::mpsc::channel();
    let orig_args: Vec<_> = std::env::args_os().skip(1).collect();
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            if let Some(tag) = sel::update::fetch_latest_tag_quick() {
                let _ = tx.send(AppEvent::UpdateAvailable(tag));
            }
        });
    }
    let mut effects: Vec<_> = state
        .panels
        .iter_mut()
        .enumerate()
        .map(|(i, p)| p.load(i, p.cwd.clone()))
        .collect();
    let size = terminal.size()?;
    update(
        &mut state,
        AppEvent::Input(Event::Resize(size.width, size.height)),
    );

    let (output_tx, output_rx) = std::sync::mpsc::sync_channel(16);
    let mut command: Option<(u64, capture::Cancel)> = None;
    let mut find = None;
    let mut job: Option<sel::ops::Job> = None;
    let mut dir_size_cancel: [Option<sel::vfs::Cancel>; 2] = [None, None];
    let start = Instant::now();
    let mut subshell = sel::subshell::Subshell::new();
    let mut last_peek = Instant::now();
    let mut last_screen = (state.view == ViewMode::Output, state.viewer.is_some());
    loop {
        for effect in std::mem::take(&mut effects) {
            if let Effect::OpenPager(path) | Effect::OpenEditor(path) = &effect {
                state.add_recent_file(path)
            }
            match effect {
                Effect::LoadDir { panel, path, r#gen } => {
                    let p = &state.panels[panel];
                    if p.pending_vfs.is_local() {
                        listing::spawn(tx.clone(), panel, path, r#gen, p.sort, p.resolve)
                    } else {
                        sel::vfs::load::spawn(
                            tx.clone(),
                            panel,
                            p.pending_vfs.clone(),
                            path,
                            r#gen,
                            p.sort,
                            p.resolve,
                        )
                    }
                }
                Effect::CalcDirSizes {
                    panel,
                    r#gen,
                    vfs,
                    root,
                    names,
                } => {
                    if let Some(old) = dir_size_cancel[panel].take() {
                        old.cancel();
                    }
                    let cancel = sel::vfs::Cancel::new();
                    dir_size_cancel[panel] = Some(cancel.clone());
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        for name in names {
                            if cancel.check().is_err() {
                                break;
                            }
                            let path = root.join(&name);
                            if let Some(bytes) = sel::app::tools::dir_bytes(&vfs, &path, &cancel) {
                                let _ = tx.send(AppEvent::DirSize {
                                    panel,
                                    r#gen,
                                    name,
                                    bytes,
                                });
                            }
                        }
                    });
                }
                Effect::OpenArchive {
                    panel,
                    path,
                    r#gen,
                    by_ext,
                } => {
                    if let Some(cancel) = state.panels[panel].open_cancel.clone() {
                        sel::archive::spawn_open_with_encoding(
                            tx.clone(),
                            panel,
                            path,
                            r#gen,
                            by_ext,
                            state.config.archive,
                            state.config.archive_name_encoding,
                            cancel,
                        )
                    }
                }
                Effect::Connect { panel, spec, r#gen } => {
                    if let Some(cancel) = state.panels[panel].open_cancel.clone() {
                        let remote = state.config.remote_for(&spec);
                        sel::sftp::spawn_connect(tx.clone(), panel, spec, r#gen, remote, cancel)
                    }
                }
                Effect::Disconnect { id } => sel::sftp::disconnect(id),
                Effect::StartFind { id, spec } => {
                    find = Some((id, sel::search::spawn(spec, tx.clone(), id)))
                }
                Effect::CancelFind { id } => {
                    if find.as_ref().is_some_and(|(i, _)| *i == id) {
                        find = None
                    }
                }
                Effect::StartJob(spec) => job = Some(sel::ops::spawn(spec, tx.clone())),
                Effect::StartJobVfs { spec, vfs } => {
                    job = Some(sel::ops::spawn_vfs(spec, vfs, tx.clone()))
                }
                Effect::EditCheck { vfs, path } => {
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        let result = match vfs.stat_follow(&path) {
                            Ok(e) => Ok(Some((e.modified, e.size))),
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                            Err(e) => Err(sel::localized!(
                                format,
                                "서버의 파일 상태를 확인하지 못했습니다: {}",
                                "Cannot check remote file: {}",
                                sel::error::describe(&e)
                            )),
                        };
                        let _ = tx.send(AppEvent::EditChecked { result });
                    });
                }
                Effect::ReplyJob(reply) => {
                    if let Some(j) = &job {
                        let _ = j.replies.send(reply);
                    }
                }
                Effect::PauseJob(paused) => {
                    if let Some(j) = &job {
                        j.pause(paused)
                    }
                }
                Effect::CancelJob => {
                    if let Some(j) = &job {
                        j.cancel()
                    }
                }
                Effect::RunCapture { id, cmdline, cwd } => {
                    command = Some((
                        id,
                        capture::spawn_with(
                            id,
                            cmdline,
                            cwd,
                            (state.width as u16, (state.rows + 2) as u16),
                            output_tx.clone(),
                            state.config.commands.force_color,
                        ),
                    ))
                }
                Effect::KillCmd { id } => {
                    if let Some((current, cancel)) = &command
                        && id == *current
                    {
                        cancel.request()
                    }
                }
                Effect::ReloadConfig => read_settings()?.apply(&mut state, true),
                Effect::Subshell => {
                    let active = &state.panels[state.active];
                    let request = sel::subshell::EnterRequest {
                        local: active.local_path().map(Into::into),
                        last_local: active.last_local.clone(),
                        config: state.config.subshell.clone(),
                    };
                    let visit = subshell
                        .enter(&request)
                        .unwrap_or_else(|e| sel::subshell::Visit {
                            message: Some(sel::localized!(
                                format,
                                "서브셸 오류: {}",
                                "Subshell error: {}",
                                sel::error::describe(&e)
                            )),
                            ..Default::default()
                        });
                    // 패널 화면은 새로 그린다. 새 버퍼는 빈 화면을 가정하므로 화면 전환이 없었던 경로
                    // (중첩 거절, 시작 실패)에서도 실제 화면을 지워 둔다.
                    execute!(stdout(), Clear(ClearType::All))?;
                    terminal = screen()?;
                    let size = terminal.size()?;
                    effects.extend(update(
                        &mut state,
                        AppEvent::Input(Event::Resize(size.width, size.height)),
                    ));
                    state.now = start.elapsed();
                    effects.extend(update(
                        &mut state,
                        AppEvent::SubshellDone {
                            message: visit.message,
                            error: visit.error,
                            sync: visit.sync,
                        },
                    ));
                    for event in visit.pending {
                        effects.extend(update(&mut state, AppEvent::Input(event)))
                    }
                }
                Effect::PeekOutput => {
                    if let Err(e) = interactive::peek_screen() {
                        state.message(sel::error::describe(&e));
                    }
                    terminal = screen()?;
                    let size = terminal.size()?;
                    effects.extend(update(
                        &mut state,
                        AppEvent::Input(Event::Resize(size.width, size.height)),
                    ));
                    state.dirty = true;
                }
                Effect::ShellPeek => {
                    state.now = start.elapsed();
                    last_peek = Instant::now();
                    effects.extend(update(
                        &mut state,
                        AppEvent::ShellScreen {
                            snapshot: subshell.peek().map(Box::new),
                            open: true,
                        },
                    ));
                }
                Effect::ApplyUpdate(tag) => {
                    // 터미널 상태를 잠시 복원하고 업데이트를 내려받아 적용한다.
                    restore();
                    let update_result = sel::update::download_and_install(&tag);
                    match update_result {
                        Ok(exe) => {
                            subshell.shutdown();
                            sel::sftp::close_all();
                            let _ = state.history.finish();
                            let err = sel::update::exec_restart(&exe, &orig_args);
                            sel::localized!(
                                eprintln,
                                "오류: 재시작에 실패했습니다: {err}",
                                "Error: restart failed: {err}"
                            );
                            sel::localized!(
                                eprint,
                                "계속하려면 Enter를 누르세요...",
                                "Press Enter to continue..."
                            );
                            let _ = std::io::Write::flush(&mut std::io::stderr());
                            let mut buf = String::new();
                            let _ = std::io::stdin().read_line(&mut buf);
                            enable_raw_mode()?;
                            execute!(
                                stdout(),
                                EnterAlternateScreen,
                                EnableMouseCapture,
                                Clear(ClearType::All)
                            )?;
                            terminal = screen()?;
                            let size = terminal.size()?;
                            effects.extend(update(
                                &mut state,
                                AppEvent::Input(Event::Resize(size.width, size.height)),
                            ));
                            state.message(sel::localized!(
                                format,
                                "재시작 실패: {err}",
                                "Restart failed: {err}"
                            ));
                        }
                        Err(e) => {
                            sel::localized!(
                                eprintln,
                                "오류: 업데이트에 실패했습니다: {e}",
                                "Error: update failed: {e}"
                            );
                            sel::localized!(
                                eprint,
                                "계속하려면 Enter를 누르세요...",
                                "Press Enter to continue..."
                            );
                            let _ = std::io::Write::flush(&mut std::io::stderr());
                            let mut buf = String::new();
                            let _ = std::io::stdin().read_line(&mut buf);
                            enable_raw_mode()?;
                            execute!(
                                stdout(),
                                EnterAlternateScreen,
                                EnableMouseCapture,
                                Clear(ClearType::All)
                            )?;
                            terminal = screen()?;
                            let size = terminal.size()?;
                            effects.extend(update(
                                &mut state,
                                AppEvent::Input(Event::Resize(size.width, size.height)),
                            ));
                            state.message(sel::localized!(
                                format,
                                "업데이트 실패: {e}",
                                "Update failed: {e}"
                            ));
                        }
                    }
                }
                Effect::Quit => {
                    // 앱이 실제로 끝나는 유일한 지점이다. 남은 ssh 자식과 서브셸을 모두 정리한다.
                    subshell.shutdown();
                    sel::sftp::close_all();
                    let mut warnings: Vec<_> = state.history.finish().into_iter().collect();
                    warnings.extend(state.error_log.take_warning());
                    if state.config.restore_tabs
                        && let Some(file) = &session_file
                        && let Err(e) = state.save_tabs(file)
                    {
                        warnings.push(sel::error::describe(&e));
                    }
                    // 비로컬 위치에서는 마지막 로컬 위치를 기록한다.
                    let last = state.panels[state.active].cwd_file_path();
                    if let Some(file) = &cwd_file
                        && let Err(e) = sel::cwd_file::write(file, last)
                    {
                        warnings.push(sel::localized!(
                            format,
                            "{}에 경로를 기록하지 못했습니다: {}",
                            "Cannot write directory to {}: {}",
                            file.display(),
                            sel::error::describe(&e)
                        ))
                    }
                    return Ok(warnings);
                }
                Effect::OpenPager(path) if state.config.viewer.internal => state.open_viewer(&path),
                interactive_effect => {
                    // 외부 프로그램은 로컬 디렉터리에서만 실행한다.
                    let active = &state.panels[state.active];
                    let cwd = active
                        .local_path()
                        .unwrap_or(&active.last_local)
                        .to_path_buf();
                    let (cmd, label, dir, pause) = match interactive_effect {
                        Effect::RunInteractive {
                            cmdline,
                            cwd,
                            pause_after,
                        } => (interactive::shell(&cmdline), cmdline, cwd, pause_after),
                        Effect::OpenEditor(path) => (
                            if let Some(ed) = state.config.editor.as_deref() {
                                interactive::tool_with(&path, ed)
                            } else {
                                interactive::tool(&path, true)
                            },
                            sel::localized!(format, "편집 {}", "Edit {}", path.display()),
                            cwd,
                            false,
                        ),
                        Effect::OpenPager(path) => (
                            interactive::tool(&path, false),
                            sel::localized!(format, "보기 {}", "View {}", path.display()),
                            cwd,
                            false,
                        ),
                        Effect::RunFile(path) => {
                            (Command::new(&path), path.display().to_string(), cwd, true)
                        }
                        _ => unreachable!(),
                    };
                    let result = interactive::run(cmd, &dir, pause)
                        .map(|status| match status.code() {
                            Some(n) => sel::localized!(format, "종료 코드 {n}", "Exit code {n}"),
                            #[cfg(windows)]
                            None => sel::i18n::pick("명령 중단", "Command interrupted").to_owned(),
                            #[cfg(unix)]
                            None => sel::localized!(
                                format,
                                "시그널 {}",
                                "Signal {}",
                                status.signal().unwrap_or_default()
                            ),
                        })
                        .map_err(|e| {
                            sel::localized!(
                                format,
                                "실행 실패: {}",
                                "Execution failed: {}",
                                sel::error::describe(&e)
                            )
                        });
                    terminal = screen()?;
                    let size = terminal.size()?;
                    effects.extend(update(
                        &mut state,
                        AppEvent::Input(Event::Resize(size.width, size.height)),
                    ));
                    state.now = start.elapsed();
                    effects.extend(update(
                        &mut state,
                        AppEvent::InteractiveDone { label, result },
                    ));
                }
            }
        }
        if state.dirty {
            let screen_id = (state.view == ViewMode::Output, state.viewer.is_some());
            if screen_id != last_screen {
                // Terminal::clear는 커서 위치 응답을 기다린다. 전체 화면 전환에는
                // 실제 화면과 이전 프레임을 비우는 것만으로 충분하다.
                execute!(stdout(), Clear(ClearType::All))?;
                terminal.swap_buffers();
                last_screen = screen_id;
            }
            terminal.draw(|f| ui::draw(f, &state))?;
            state.dirty = false
        }
        state.now = start.elapsed();
        for event in output_rx.try_iter().take(8).chain(rx.try_iter()) {
            effects.extend(update(&mut state, event))
        }
        state.now = start.elapsed();
        if !subshell.is_running() {
            state.subshell_busy = false;
        } else {
            let tick = subshell.tick();
            state.subshell_busy = tick.busy;
            if let Some(message) = tick.exited {
                state.subshell_busy = false;
                effects.extend(update(
                    &mut state,
                    AppEvent::SubshellDone {
                        message: Some(message),
                        error: None,
                        sync: None,
                    },
                ))
            }
        }
        if state.peek.is_some() && last_peek.elapsed() >= Duration::from_millis(100) {
            last_peek = Instant::now();
            effects.extend(update(
                &mut state,
                AppEvent::ShellScreen {
                    snapshot: subshell.peek().map(Box::new),
                    open: false,
                },
            ));
        }
        effects.extend(update(&mut state, AppEvent::Tick));
        if !effects.is_empty() {
            continue;
        }
        if poll(if state.dirty {
            Duration::ZERO
        } else {
            Duration::from_millis(25)
        })? {
            state.now = start.elapsed();
            effects.extend(update(&mut state, AppEvent::Input(read()?)));
        }
    }
}
