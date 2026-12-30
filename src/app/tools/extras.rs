use super::*;
use std::{io, path::Path, process::Command};

pub(super) fn io_report(r: io::Result<Vec<String>>) -> Lines {
    r.map(Into::into).map_err(|e| e.to_string())
}
pub(super) fn root(s: &AppState) -> Option<PathBuf> {
    s.bookmarks_path.as_ref().map(|p| p.with_file_name("trash"))
}
impl Tool {
    pub(super) fn input(&mut self, value: String) {
        let mut line = CmdLine {
            text: value,
            cursor: 0,
        };
        line.edit(Key::End);
        self.rule = Some(line);
    }
    pub(super) fn prepare(&mut self, s: &AppState) -> Result<(), String> {
        let p = &s.panels[s.active];
        let action = self.action;
        let local = || {
            p.local_path()
                .map(Path::to_owned)
                .ok_or_else(|| pick("로컬 폴더에서 실행하세요", "Use a local directory").to_owned())
        };
        let trash =
            || root(s).ok_or_else(|| pick("저장 경로 없음", "No state directory").to_owned());
        match action {
            EditKeys => {
                self.lines = Action::ALL
                    .iter()
                    .map(|a| {
                        format!(
                            "{}  {}  {}",
                            text::pad_end(&a.name(), 22),
                            text::pad_end(a.label(), 24),
                            s.keymap.labels(*a)
                        )
                    })
                    .collect();
                self.input(String::new())
            }
            CompletePath => {
                let dir = local()?;
                let word = current_word(&s.cmdline).to_owned();
                self.start(move |c| files::completion(&dir, &word, &c))
            }
            RestoreTrash => {
                let dir = trash()?;
                self.start(move |_| files::trashed(&dir))
            }
            Activity | ErrorSearch => {
                let log = if action == Activity {
                    &s.activity
                } else {
                    &s.error_log
                };
                let paths = log.recent_files().map_err(|e| e.to_string())?;
                self.input(String::new());
                self.start(move |c| {
                    use std::io::{BufRead, Read, Seek};
                    let mut lines = vec![];
                    for path in paths {
                        c.check().map_err(|e| e.to_string())?;
                        let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
                        let size = f.metadata().map_err(|e| e.to_string())?.len();
                        f.seek(io::SeekFrom::Start(size.saturating_sub(4 * 1024 * 1024)))
                            .map_err(|e| e.to_string())?;
                        let day: Vec<_> = io::BufReader::new(f.take(4 * 1024 * 1024))
                            .lines()
                            .skip(usize::from(size > 4 * 1024 * 1024))
                            .map_while(Result::ok)
                            .collect();
                        lines.extend(day.into_iter().rev().take(10000 - lines.len()));
                        if lines.len() >= 10000 {
                            break;
                        }
                    }
                    Ok(lines.into())
                })
            }
            GitPanel => {
                let dir = local()?;
                self.start(move |_| git_badges(dir))
            }
            Trash | Checksum | CreateZip | CreateTar | CopyName | CopyPath | CopyRelative
            | GitStage | GitUnstage => {
                let entries: Vec<_> = if p.marked.is_empty() {
                    p.get_entry(p.cursor)
                        .into_iter()
                        .filter(|e| e.name != "..")
                        .collect()
                } else {
                    p.selected().collect()
                };
                if entries.is_empty() || p.concealed_marks() > 0 {
                    return Err(pick("보이는 항목을 선택하세요", "Select visible items").into());
                }
                let paths: Vec<_> = entries.iter().map(|e| p.cwd.join(&e.name)).collect();
                if matches!(action, CopyName | CopyPath | CopyRelative) {
                    let cwd = std::env::current_dir().unwrap_or_else(|_| p.cwd.clone());
                    let content = paths
                        .iter()
                        .map(|path| match action {
                            CopyPath => p.vfs.label(path),
                            CopyRelative if p.vfs.is_local() => {
                                relative(&cwd, path).to_string_lossy().into_owned()
                            }
                            _ => path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    self.start(move |_| files::clipboard(&content));
                    return Ok(());
                }
                let dir = local()?;
                if action == Checksum {
                    if entries.iter().any(|e| !matches!(e.kind, EntryKind::File)) {
                        return Err(
                            pick("일반 파일만 선택하세요", "Select regular files only").into()
                        );
                    }
                    self.start(move |c| {
                        let mut lines = vec![];
                        for path in paths {
                            c.check().map_err(|e| e.to_string())?;
                            let hash =
                                crate::update::compute_sha256(&path).map_err(|e| e.to_string())?;
                            lines.push(format!("{hash}  {}", path.display()))
                        }
                        Ok(lines.into())
                    });
                } else {
                    if action == Trash {
                        trash()?;
                    }
                    self.lines = paths.iter().map(|p| p.display().to_string()).collect();
                    self.paths = paths.into_iter().map(Some).collect();
                    if matches!(action, CreateZip | CreateTar) {
                        self.input(
                            if action == CreateZip {
                                "archive.zip"
                            } else {
                                "archive.tar"
                            }
                            .into(),
                        );
                    }
                    self.dir = dir;
                }
            }
            _ => (),
        }
        Ok(())
    }
    pub(super) fn hint(&self) -> Option<&'static str> {
        if self.worker.is_some() {
            return Some(if self.writing {
                pick("적용 중…", "Applying…")
            } else {
                pick("처리 중 · Esc 취소", "Working · Esc cancel")
            });
        }
        if self.finished && !matches!(self.action, ErrorSearch | Activity) {
            return Some(pick("Esc 닫기", "Esc close"));
        }
        if self.confirm {
            return None;
        }
        Some(match self.action {
            EditKeys => pick(
                "↑↓ 동작 · 단축키 입력(alt+g) · Enter 저장",
                "↑↓ action · type chord (alt+g) · Enter save",
            ),
            ErrorSearch | Activity => pick(
                "검색 · Ctrl+Y 복사 · Ctrl+R 재연결",
                "Filter · Ctrl+Y copy · Ctrl+R reconnect",
            ),
            CompletePath => pick("↑↓ 선택 · Enter 입력", "↑↓ select · Enter insert"),
            RestoreTrash => pick(
                "Enter 복원 검토 · Esc 닫기",
                "Enter review restore · Esc close",
            ),
            Trash | GitStage | GitUnstage | CreateZip | CreateTar => {
                pick("Enter 검토 · Esc 닫기", "Enter review · Esc close")
            }
            _ => return None,
        })
    }
}
fn current_word(line: &CmdLine) -> &str {
    line.text[..line.byte()]
        .rsplit(char::is_whitespace)
        .next()
        .unwrap_or("")
}
fn relative(base: &Path, path: &Path) -> PathBuf {
    for (depth, parent) in base.ancestors().enumerate() {
        if let Ok(rest) = path.strip_prefix(parent) {
            let mut result = PathBuf::new();
            for _ in 0..depth {
                result.push("..")
            }
            return result.join(rest);
        }
    }
    path.into()
}
pub(super) fn git_badges(dir: PathBuf) -> Lines {
    let output = Command::new("git")
        .current_dir(&dir)
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "status",
            "-z",
            "--branch",
            "--porcelain=v1",
            "--no-renames",
            "--untracked-files=all",
            "--",
            ".",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(pick("Git 저장소가 아닙니다", "Not a Git repository").into());
    }
    let prefix = Command::new("git")
        .current_dir(&dir)
        .args(["rev-parse", "--show-prefix"])
        .output()
        .map_err(|e| e.to_string())?;
    let prefix = String::from_utf8_lossy(&prefix.stdout);
    let mut rows = vec![];
    for row in String::from_utf8_lossy(&output.stdout).split_terminator('\0') {
        if row.starts_with("## ") {
            rows.push(row.to_owned())
        } else if let Some(name) = row
            .get(3..)
            .and_then(|s| s.strip_prefix(prefix.trim_end_matches(['\n', '\r'])))
        {
            rows.push(format!(
                "{} {}",
                &row[..2],
                name.split('/').next().unwrap_or(name)
            ));
        }
    }
    Ok(rows.into())
}
pub(super) fn git_index(dir: &Path, paths: &[PathBuf], stage: bool) -> Lines {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        .args(["--literal-pathspecs", "-c", "core.fsmonitor=false"]);
    if stage {
        cmd.args(["add", "--"]);
    } else {
        cmd.args(["reset", "-q", "--"]);
    }
    let output = cmd.args(paths).output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(vec![pick("Git 인덱스 변경 완료", "Git index updated").into()].into())
}
impl AppState {
    pub(super) fn extra_enter(&mut self) -> Option<Effect> {
        let root = root(self);
        let Some(Dialog::Tool(t)) = &mut self.dialog else {
            return None;
        };
        let a = t.action;
        if t.worker.is_some() || t.finished {
            return None;
        }
        match a {
            CompletePath => {
                let word = t.paths.get(t.at)?.as_ref()?.to_str()?;
                let at = self.cmdline.byte();
                let start = at - current_word(&self.cmdline).len();
                let replacement = commands::shell_quote(word);
                self.cmdline.text.replace_range(start..at, &replacement);
                self.cmdline.cursor =
                    text::clusters(&self.cmdline.text[..start + replacement.len()]).count();
                self.dialog = None
            }
            EditKeys => {
                let field = t.rule.as_ref()?.text.trim().to_ascii_lowercase();
                let value = Action::ALL.get(t.at)?.name();
                let save = || -> Result<(), String> {
                    crate::input::keymap::binding(&field, &value)?;
                    let path = self
                        .config_path
                        .as_deref()
                        .ok_or(pick("설정 경로 없음", "No config path"))?;
                    crate::config::save_field(path, "keys", &field, &value)
                };
                if let Err(e) = save() {
                    self.message(e);
                    return None;
                }
                self.dialog = None;
                return Some(Effect::ReloadConfig);
            }
            Trash | RestoreTrash | CreateZip | CreateTar | GitStage | GitUnstage => {
                if !t.confirm {
                    t.confirm = true;
                    return None;
                }
                let dest = t.rule.as_ref().map(|r| r.text.clone()).unwrap_or_default();
                if matches!(a, CreateZip | CreateTar) && !crate::ops::valid_name(dest.as_ref()) {
                    t.confirm = false;
                    self.message(pick("잘못된 파일명", "Invalid filename").into());
                    return None;
                }
                let original = t.lines.get(t.at)?.clone();
                let selected = t.paths.get(t.at)?.as_ref()?.clone();
                let paths = t.paths.iter().flatten().cloned().collect::<Vec<_>>();
                let dir = t.dir.clone();
                t.confirm = false;
                t.rule = None;
                t.writing = !matches!(a, CreateZip | CreateTar);
                t.start(move |c| match a {
                    Trash => io_report(files::trash(&root.unwrap(), &paths)),
                    RestoreTrash => io_report(files::restore(&selected, Path::new(&original))),
                    CreateZip | CreateTar => io_report(files::pack(
                        &dir,
                        paths,
                        &dir.join(dest),
                        a == CreateZip,
                        &c,
                    )),
                    _ => git_index(&dir, &paths, a == GitStage),
                })
            }
            _ => (),
        }
        None
    }
}

#[test]
fn stage_and_unstage_only_selected_file() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    assert!(
        Command::new("git")
            .current_dir(dir)
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success()
    );
    let sub = dir.join("nested");
    std::fs::create_dir(&sub).unwrap();
    let target = sub.join("a.txt");
    std::fs::write(&target, b"hello").unwrap();
    std::fs::write(sub.join("b.txt"), b"other").unwrap();
    let paths = [target];
    git_index(&sub, &paths, true).unwrap();
    let rows = git_badges(sub.clone()).unwrap().lines;
    assert!(rows.iter().any(|s| s == "A  a.txt"), "{rows:?}");
    assert!(rows.iter().any(|s| s == "?? b.txt"), "{rows:?}");
    git_index(&sub, &paths, false).unwrap();
    assert!(
        git_badges(sub)
            .unwrap()
            .lines
            .iter()
            .any(|l| l == "?? a.txt")
    );
    assert_eq!(std::fs::read(&paths[0]).unwrap(), b"hello");
}
