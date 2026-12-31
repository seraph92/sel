use super::*;
use crate::ops::{self, JobEvent, JobKind, JobVfs, MetaBrief};
use crate::vfs::VfsRef;
use std::path::Component;
/// 원격 편집의 진행 단계.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum EditStep {
    #[default]
    None,
    /// 서버에서 임시 파일로 내려받는 중
    Fetch,
    /// 편집기 실행 중
    Editing,
    /// 저장/버리기 질문 중
    Asking,
    /// 서버 쪽 상태를 확인하는 중
    Checking,
    /// 서버 쪽 변경 충돌 질문 중
    Overwrite,
    /// 업로드 중
    Save,
}
pub enum Decision {
    /// 원격 편집: 저장(예)/버리기(아니오)
    EditSave,
    /// 원격 편집: 서버 쪽 변경을 덮어쓸지(기본 아니오)
    EditOverwrite,
    Run(JobSpec, JobVfs),
    Sync(Vec<(JobSpec, JobVfs)>),
    Cancel,
    Quit,
    /// 프로세스를 죽이지 않고 앱만 종료한다.
    QuitBackground,
    /// 새 버전으로 업데이트하고 재시작한다.
    Update(String),
    /// 자매 도구(LSM, RDBClient)를 설치한 뒤 실행한다.
    InstallTool {
        cmdline: String,
        cwd: PathBuf,
    },
}
pub struct JobState {
    pub started: Duration,
    pub total: u64,
    pub bytes: u64,
    pub done: u64,
    pub copied: u64,
    pub current: PathBuf,
    pub focus: Option<OsString>,
    pub rejected: Option<String>,
    /// 보기용으로 꺼내는 작업이면 완료 뒤 뷰어에 넘길 임시 파일.
    pub open: Option<PathBuf>,
    /// 압축 원본이면 완료 요약에 덧붙일 안내(숨김·상한 등)와 링크 문구 종류.
    pub archive_note: Option<String>,
    pub archive: bool,
    /// 원격 편집에 딸린 작업이면 그 단계.
    pub edit: EditStep,
}
fn describe(m: MetaBrief) -> String {
    let t = m
        .modified
        .map(chrono::DateTime::<chrono::Local>::from)
        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    crate::localized!(format, "{} 바이트 {t}", "{} bytes {t}", m.size)
}
impl AppState {
    /// 시작 전에 가능한 작업인지 검사하고 불가하면 이유를 돌려준다(P2b-01 §3 허용 조합 표).
    pub(super) fn action_guard(&self, a: Action) -> Result<(), &'static str> {
        let active = &self.panels[self.active].vfs;
        let other = &self.panels[1 - self.active].vfs;
        let caps = active.caps();
        match a {
            Delete if !caps.remove => Err(vfs::msg::readonly(active.kind())),
            Rename if !caps.rename => Err(vfs::msg::readonly(active.kind())),
            MkDir if !caps.mkdir => Err(vfs::msg::readonly(active.kind())),
            Copy | Move => vfs::copy_guard(active, other, a == Move),
            _ => Ok(()),
        }
    }
    fn job_vfs(&self, kind: JobKind) -> JobVfs {
        let active = self.panels[self.active].vfs.clone();
        if matches!(kind, JobKind::Copy | JobKind::Move) {
            JobVfs {
                src: active,
                dst: self.panels[1 - self.active].vfs.clone(),
            }
        } else {
            JobVfs {
                src: active.clone(),
                dst: active,
            }
        }
    }
    /// 압축·원격 파일 하나를 임시 디렉터리로 꺼내 뷰어에 넘긴다.
    pub(super) fn begin_stage(&mut self) -> Option<Effect> {
        if self.job.is_some() || self.edit.is_some() {
            self.message(crate::i18n::pick("작업이 진행 중입니다", "Operation in progress").into());
            return None;
        }
        let p = &self.panels[self.active];
        let e = p.get_entry(p.cursor)?;
        if e.directory() {
            return None;
        }
        let view_max = p
            .vfs
            .limits()
            .map_or(vfs::stage::VIEW_MAX_BYTES, |l| l.view_max_bytes);
        if e.size > view_max {
            self.message(crate::i18n::message(vfs::msg::TOO_BIG).into());
            return None;
        }
        if !ops::valid_name(&e.name) {
            self.message(
                crate::i18n::pick(
                    "이 이름의 파일은 보기용으로 꺼낼 수 없습니다",
                    "Cannot extract this filename for viewing",
                )
                .into(),
            );
            return None;
        }
        let source = p.cwd.join(&e.name);
        let name = e.name.clone();
        let src = p.vfs.clone();
        // 이전 스테이징은 새로 만들기 전에 지운다.
        self.stage = None;
        let dir = match vfs::stage::StageDir::create() {
            Ok(dir) => dir,
            Err(e) => {
                self.message(crate::localized!(
                    format,
                    "임시 디렉터리를 만들 수 없습니다: {}",
                    "Cannot create temporary directory: {}",
                    crate::error::describe(&e)
                ));
                return None;
            }
        };
        let dest = dir.path().join(name);
        self.stage = Some(dir);
        let spec = JobSpec {
            kind: JobKind::Stage,
            sources: vec![source],
            dest: Some(dest.clone()),
        };
        let jv = JobVfs {
            src,
            dst: VfsRef::local(),
        };
        self.start_job(spec, jv, Some(dest))
    }
    pub(super) fn file_action(&mut self, a: Action) {
        if self.job.is_some() && !(self.transfers.background && matches!(a, Copy | Move)) {
            return self.message(
                crate::i18n::pick("작업이 진행 중입니다", "Operation in progress").into(),
            );
        }
        let p = &self.panels[self.active];
        if p.loading {
            return self.message(
                crate::i18n::pick("목록을 불러오는 중입니다", "Loading directory").into(),
            );
        }
        if let Err(reason) = self.action_guard(a) {
            return self.message(reason.into());
        }
        let items: Vec<_> = if a == MkDir {
            vec![]
        } else if p.marked.is_empty() {
            let Some(e) = p.get_entry(p.cursor) else {
                return;
            };
            if e.name == ".." {
                return self.message(
                    crate::i18n::pick(
                        "상위 디렉터리 항목에는 사용할 수 없습니다",
                        "Cannot operate on the parent directory entry",
                    )
                    .into(),
                );
            }
            vec![e]
        } else {
            p.selected().collect()
        };
        let sources = items.iter().map(|e| p.cwd.join(&e.name)).collect();
        if a == Delete {
            let mut lines = vec![crate::localized!(
                format,
                "{}개 항목을 영구 삭제하시겠습니까?",
                "Permanently delete {} item(s)?",
                items.len()
            )];
            if items.iter().any(|e| matches!(e.kind, EntryKind::Dir)) {
                lines.push(
                    crate::i18n::pick(
                        "하위 항목까지 모두 삭제됩니다",
                        "All contents will also be deleted.",
                    )
                    .into(),
                )
            }
            if p.concealed_marks() > 0 {
                lines.push(
                    crate::i18n::pick("가려진 항목 포함", "Includes hidden selections").into(),
                )
            }
            lines.extend(items.iter().take(5).map(|e| e.display.clone()));
            self.dialog = Some(Dialog::Confirm {
                lines,
                yes: false,
                decision: Decision::Run(
                    JobSpec {
                        kind: JobKind::Delete,
                        sources,
                        dest: None,
                    },
                    self.job_vfs(JobKind::Delete),
                ),
            });
            return;
        }
        let value = match a {
            Rename => {
                if items.len() != 1 {
                    return self.message(
                        crate::i18n::pick(
                            "이름 변경은 한 항목만 선택하세요",
                            "Select only one item to rename",
                        )
                        .into(),
                    );
                }
                let Some(name) = items[0].name.to_str() else {
                    return self.message(
                        crate::i18n::pick(
                            "이 이름은 UTF-8이 아니어서 Move로 이름을 바꾸세요",
                            "Use Move to rename a non-UTF-8 filename",
                        )
                        .into(),
                    );
                };
                name.to_owned()
            }
            MkDir => String::new(),
            _ => self.panels[1 - self.active]
                .cwd
                .to_string_lossy()
                .into_owned(),
        };
        let mut line = CmdLine {
            text: value,
            cursor: 0,
        };
        line.edit(Key::End);
        self.dialog = Some(Dialog::Input {
            action: a,
            sources,
            line,
            conflict: false,
        });
    }
    fn begin_job(&mut self, spec: JobSpec, jv: JobVfs) -> Option<Effect> {
        let guard = match spec.kind {
            JobKind::Copy | JobKind::Move => {
                vfs::copy_guard(&jv.src, &jv.dst, spec.kind == JobKind::Move)
            }
            JobKind::Delete if !jv.src.caps().remove => Err(vfs::msg::readonly(jv.src.kind())),
            JobKind::Rename if !jv.src.caps().rename => Err(vfs::msg::readonly(jv.src.kind())),
            JobKind::MkDir if !jv.src.caps().mkdir => Err(vfs::msg::readonly(jv.src.kind())),
            _ => Ok(()),
        };
        if let Err(reason) = guard {
            self.message(reason.into());
            return None;
        }
        if self.job.is_some() {
            self.transfers.queue.push_back((spec, jv));
            self.message(crate::i18n::pick("전송 대기열에 추가했습니다", "Transfer queued").into());
            return None;
        }
        self.start_job(spec, jv, None)
    }
    pub(super) fn start_job(
        &mut self,
        spec: JobSpec,
        jv: JobVfs,
        open: Option<PathBuf>,
    ) -> Option<Effect> {
        let focus = if matches!(spec.kind, JobKind::MkDir | JobKind::Rename) {
            spec.dest.as_ref().and_then(|p| {
                p.strip_prefix(&self.panels[self.active].cwd)
                    .ok()?
                    .iter()
                    .next()
                    .map(Into::into)
            })
        } else {
            None
        };
        if matches!(
            spec.kind,
            JobKind::Copy | JobKind::Move | JobKind::Rename | JobKind::MkDir | JobKind::Delete
        ) {
            self.activity.record(
                "start",
                &format!(
                    "{:?} {} → {}",
                    spec.kind,
                    spec.sources
                        .iter()
                        .take(8)
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                    spec.dest
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                ),
            );
        }
        self.transfers.selected = 0;
        self.transfers.paused = false;
        self.transfers.transferable = matches!(spec.kind, JobKind::Copy | JobKind::Move);
        self.job = Some(JobState {
            started: self.now,
            total: 0,
            bytes: 0,
            done: 0,
            copied: 0,
            current: PathBuf::new(),
            focus,
            rejected: None,
            open,
            archive: jv.src.kind() == VfsKind::Archive,
            archive_note: jv.src.note(),
            edit: EditStep::None,
        });
        self.dialog = Some(Dialog::Progress);
        Some(if jv.src.is_local() && jv.dst.is_local() {
            Effect::StartJob(spec)
        } else {
            Effect::StartJobVfs { spec, vfs: jv }
        })
    }
    pub(super) fn job_event(&mut self, event: JobEvent) -> Vec<Effect> {
        self.dirty = true;
        let Some(j) = &mut self.job else {
            return vec![];
        };
        match event {
            JobEvent::Planned { files, dirs, bytes } => {
                j.total = files + dirs;
                j.bytes = bytes
            }
            JobEvent::Progress {
                done_files,
                done_bytes,
                current,
            } => {
                j.done = done_files;
                j.copied = done_bytes;
                j.current = current
            }
            JobEvent::AskConflict {
                src,
                dst,
                src_meta,
                dst_meta,
            } => {
                self.dialog = Some(Dialog::Conflict {
                    lines: vec![
                        crate::localized!(
                            format,
                            "대상이 이미 있습니다: {}",
                            "Destination already exists: {}",
                            dst.display()
                        ),
                        crate::localized!(format, "원본: {}", "Source: {}", src.display()),
                        describe(src_meta),
                        crate::localized!(
                            format,
                            "대상: {}",
                            "Destination: {}",
                            describe(dst_meta)
                        ),
                    ],
                    selected: 1,
                })
            }
            JobEvent::AskError { path, error } => {
                self.error_log.record("file", &error);
                self.dialog = Some(Dialog::Error {
                    lines: vec![path.display().to_string(), error],
                    selected: 0,
                    waiting: true,
                })
            }
            JobEvent::Rejected(message) => {
                self.error_log.record("file", &message);
                j.rejected = Some(message)
            }
            JobEvent::Fetched { modified, size } => self.edit_fetched(modified, size),
            JobEvent::Done { summary } | JobEvent::Cancelled { summary } => {
                let cancelled = matches!(event, JobEvent::Cancelled { .. });
                let j = self.job.take().unwrap();
                let ok = !cancelled && summary.failed == 0 && summary.success > 0;
                match j.edit {
                    EditStep::Fetch => {
                        self.dialog = j.rejected.map(|m| Dialog::Error {
                            lines: vec![m],
                            selected: 0,
                            waiting: false,
                        });
                        if cancelled {
                            self.message(crate::i18n::pick("취소", "Cancel").into());
                        }
                        return self.edit_fetch_done(ok);
                    }
                    EditStep::Save => {
                        self.dialog = None;
                        let reason = if cancelled {
                            Some(
                                crate::i18n::pick("저장이 취소되었습니다", "Save canceled")
                                    .to_owned(),
                            )
                        } else {
                            j.rejected
                        };
                        self.edit_save_done(ok, reason);
                        return if ok { self.reload() } else { vec![] };
                    }
                    _ => (),
                }
                self.dialog = j.rejected.map(|m| Dialog::Error {
                    lines: vec![m],
                    selected: 0,
                    waiting: false,
                });
                if let Some(path) = j.open {
                    // 보기용 꺼내기: 성공하면 뷰어로, 아니면 임시 디렉터리를 바로 지운다.
                    if !cancelled && summary.failed == 0 && summary.success > 0 {
                        return vec![Effect::OpenPager(path)];
                    }
                    self.stage = None;
                    if cancelled {
                        self.message(crate::i18n::pick("취소", "Cancel").into());
                    }
                    return vec![];
                }
                let mut line = crate::localized!(
                    format,
                    "{} · 성공 {} 건너뜀 {} 실패 {}",
                    "{} · {} succeeded, {} skipped, {} failed",
                    if cancelled {
                        crate::i18n::pick("취소", "Cancel")
                    } else {
                        crate::i18n::pick("완료", "Done")
                    },
                    summary.success,
                    summary.skipped,
                    summary.failed
                );
                if summary.links > 0 {
                    line.push_str(&if j.archive {
                        crate::localized!(
                            format,
                            " · 링크·특수 항목 {}개 건너뜀",
                            " · skipped {} links or special files",
                            summary.links
                        )
                    } else {
                        crate::localized!(
                            format,
                            " · 링크 {}개 건너뜀",
                            " · skipped {} links",
                            summary.links
                        )
                    })
                }
                if let Some(note) = &j.archive_note {
                    line.push_str(&format!(" · {note}"))
                }
                self.activity.record("finish", &line);
                self.message(line);
                let effects = if self.transfers.background {
                    self.panels
                        .iter_mut()
                        .enumerate()
                        .filter(|(_, p)| !p.loading)
                        .map(|(i, p)| p.request(i, p.cwd.clone()))
                        .collect()
                } else {
                    self.reload()
                };
                if summary.success > 0 && j.focus.is_some() {
                    self.panels[self.active].focus = j.focus
                }
                return effects;
            }
        }
        vec![]
    }
    pub(super) fn reload(&mut self) -> Vec<Effect> {
        self.panels
            .iter_mut()
            .enumerate()
            .map(|(i, p)| p.load(i, p.cwd.clone()))
            .collect()
    }
    fn reply(&mut self, r: JobReply) -> Option<Effect> {
        self.dialog = Some(Dialog::Progress);
        Some(Effect::ReplyJob(r))
    }
    pub(super) fn job_key(&mut self, k: KeyChord) -> Option<Effect> {
        let mut d = self.dialog.take()?;
        let cancel = k.ctrl && k.key == Key::Char('c');
        let key = if cancel { Key::Esc } else { k.key };
        if k.alt || k.ctrl && !cancel {
            self.dialog = Some(d);
            return None;
        }
        let conflict_dialog = matches!(d, Dialog::Conflict { .. });
        match &mut d {
            Dialog::Progress => {
                if self.transfers.transferable {
                    let t = &mut self.transfers;
                    let last = t.queue.len().saturating_sub(1);
                    let i = t.selected.min(last);
                    match key {
                        Key::Char('p') => {
                            t.paused = !t.paused;
                            self.dialog = Some(Dialog::Progress);
                            return Some(Effect::PauseJob(t.paused));
                        }
                        Key::Up => t.selected = i.saturating_sub(1),
                        Key::Down => t.selected = (i + 1).min(last),
                        Key::Delete => {
                            t.queue.remove(i);
                            t.selected = i.min(t.queue.len().saturating_sub(1))
                        }
                        Key::Char('+') if i > 0 => {
                            t.queue.swap(i, i - 1);
                            t.selected -= 1
                        }
                        Key::Char('-') if i < last => {
                            t.queue.swap(i, i + 1);
                            t.selected += 1
                        }
                        _ => (),
                    }
                }
                if key == Key::Char('b') && self.transfers.transferable {
                    self.transfers.background = true;
                    return None;
                }
                if key == Key::Esc {
                    d = Dialog::Confirm {
                        yes: false,
                        lines: vec![
                            crate::i18n::pick(
                                "진행 중인 작업을 취소하시겠습니까?",
                                "Cancel this operation?",
                            )
                            .into(),
                        ],
                        decision: Decision::Cancel,
                    }
                }
            }
            Dialog::Confirm { yes, .. } => match key {
                Key::Tab | Key::Left | Key::Right => *yes = !*yes,
                Key::Enter | Key::Esc | Key::Char('y' | 'n') => {
                    let accepted = key == Key::Char('y') || key == Key::Enter && *yes;
                    let Dialog::Confirm { decision, .. } = d else {
                        unreachable!()
                    };
                    match decision {
                        Decision::EditSave => return self.edit_answer_save(accepted),
                        Decision::EditOverwrite => return self.edit_answer_overwrite(accepted),
                        _ if !accepted => {
                            if !self.transfers.background {
                                self.dialog = self.job.as_ref().map(|_| Dialog::Progress);
                            }
                            return None;
                        }
                        _ => (),
                    }
                    return match decision {
                        Decision::EditSave | Decision::EditOverwrite => None,
                        Decision::Run(spec, jv) => self.begin_job(spec, jv),
                        Decision::Sync(specs) => {
                            let mut jobs = specs.into_iter();
                            let (first, jv) = jobs.next()?;
                            let effect = self.begin_job(first, jv)?;
                            self.transfers.queue.extend(jobs);
                            Some(effect)
                        }
                        Decision::Cancel => {
                            self.transfers.queue.clear();
                            self.dialog = Some(Dialog::Progress);
                            Some(Effect::CancelJob)
                        }
                        Decision::QuitBackground => {
                            self.should_quit = true;
                            Some(Effect::Quit)
                        }
                        Decision::Quit => {
                            let r = self.running.as_mut()?;
                            r.quitting = true;
                            Some(Effect::KillCmd { id: r.id })
                        }
                        Decision::Update(tag) => Some(Effect::ApplyUpdate(tag)),
                        Decision::InstallTool { cmdline, cwd } => Some(Effect::RunInteractive {
                            cmdline,
                            cwd,
                            pause_after: true,
                        }),
                    };
                }
                _ => (),
            },
            Dialog::Input {
                action,
                sources,
                line,
                conflict,
            } => match key {
                Key::Esc => {
                    return if *conflict {
                        self.reply(JobReply::Skip)
                    } else {
                        None
                    };
                }
                Key::Enter => {
                    let value = &line.text;
                    if matches!(action, MarkAll | UnmarkAll) {
                        self.panels[self.active].mark_pattern(*action, value);
                        return None;
                    }
                    let path = PathBuf::from(value);
                    if value.is_empty()
                        || value.contains('\0')
                        || *action == Rename && !ops::valid_name(path.as_os_str())
                        || *action == MkDir
                            && path
                                .components()
                                .any(|c| !matches!(c, Component::Normal(_)))
                    {
                        self.message(
                            crate::i18n::pick(
                                "올바른 이름이나 경로를 입력하세요",
                                "Enter a valid name or path",
                            )
                            .into(),
                        );
                    } else if *conflict {
                        return self.reply(JobReply::Rename(value.into()));
                    } else {
                        let active = &self.panels[self.active];
                        let other = &self.panels[1 - self.active];
                        let cross = matches!(action, Copy | Move);
                        // 로컬↔로컬은 기존대로 활성 패널 기준, 그 밖의 복사·이동은 대상 패널 기준이다.
                        let base = if cross && !(active.vfs.is_local() && other.vfs.is_local()) {
                            &other.cwd
                        } else {
                            &active.cwd
                        };
                        let dest = if cross && other.cwd.to_string_lossy() == *value {
                            other.cwd.clone()
                        } else {
                            base.join(path)
                        };
                        if *action == Rename && sources.first() == Some(&dest) {
                            return None;
                        }
                        let kind = match action {
                            Copy => JobKind::Copy,
                            Move => JobKind::Move,
                            Rename => JobKind::Rename,
                            _ => JobKind::MkDir,
                        };
                        let spec = JobSpec {
                            kind,
                            sources: std::mem::take(sources),
                            dest: Some(dest.clone()),
                        };
                        let jv = self.job_vfs(kind);
                        if *action == Copy {
                            // 원격 대상이면 어디로 가는지 드러낸다.
                            let n = spec.sources.len();
                            let mut route = None;
                            let first = match (jv.src.server_label(), jv.dst.server_label()) {
                                (Some(from), Some(_)) if jv.src.id == jv.dst.id => {
                                    route = Some(crate::localized!(
                                        format,
                                        "sftp 서버({from}) 안에서",
                                        "On SFTP server {from}"
                                    ));
                                    crate::localized!(
                                        format,
                                        "{n}개 항목을 복사하시겠습니까?",
                                        "Copy {n} item(s)?"
                                    )
                                }
                                (Some(from), Some(to)) => {
                                    route = Some(crate::localized!(
                                        format,
                                        "sftp 서버({from})에서 서버({to})로",
                                        "From SFTP server {from} to {to}"
                                    ));
                                    crate::localized!(
                                        format,
                                        "{n}개 항목을 복사하시겠습니까?",
                                        "Copy {n} item(s)?"
                                    )
                                }
                                (_, Some(server)) => {
                                    crate::localized!(
                                        format,
                                        "{n}개 항목을 sftp 서버({server})로 복사하시겠습니까?",
                                        "Copy {n} item(s) to SFTP server {server}?"
                                    )
                                }
                                _ => crate::localized!(
                                    format,
                                    "{n}개 항목을 복사하시겠습니까?",
                                    "Copy {n} item(s)?"
                                ),
                            };
                            let mut lines = vec![first];
                            lines.extend(route);
                            if self.panels[self.active].concealed_marks() > 0 {
                                lines.push(
                                    crate::i18n::pick(
                                        "가려진 항목 포함",
                                        "Includes hidden selections",
                                    )
                                    .into(),
                                )
                            }
                            lines.push(if jv.dst.is_local() {
                                dest.display().to_string()
                            } else {
                                jv.dst.label(&dest)
                            });
                            d = Dialog::Confirm {
                                lines,
                                yes: true,
                                decision: Decision::Run(spec, jv),
                            }
                        } else {
                            return self.begin_job(spec, jv);
                        }
                    }
                }
                _ => line.edit(key),
            },
            Dialog::Error { waiting: false, .. } => {
                if matches!(key, Key::Esc | Key::Enter) {
                    return None;
                }
            }
            Dialog::Error { selected, .. } | Dialog::Conflict { selected, .. } => {
                let n = if conflict_dialog { 6 } else { 4 };
                match key {
                    Key::Left | Key::Up => *selected = (*selected + n - 1) % n,
                    Key::Right | Key::Down | Key::Tab => *selected = (*selected + 1) % n,
                    Key::Esc => return self.reply(JobReply::Cancel),
                    Key::Enter | Key::Char('1'..='6') => {
                        if let Key::Char(c) = key {
                            let i = c as usize - '1' as usize;
                            if i < n {
                                *selected = i
                            } else {
                                self.dialog = Some(d);
                                return None;
                            }
                        }
                        if conflict_dialog && *selected == 2 {
                            self.dialog = Some(Dialog::Input {
                                action: Rename,
                                sources: vec![],
                                line: Default::default(),
                                conflict: true,
                            });
                            return None;
                        }
                        return self.reply(if conflict_dialog {
                            match selected {
                                0 => JobReply::Overwrite,
                                1 => JobReply::Skip,
                                3 => JobReply::OverwriteAll,
                                4 => JobReply::SkipAll,
                                _ => JobReply::Cancel,
                            }
                        } else {
                            match selected {
                                0 => JobReply::Retry,
                                1 => JobReply::SkipError,
                                2 => JobReply::SkipAllErrors,
                                _ => JobReply::Abort,
                            }
                        });
                    }
                    _ => (),
                }
            }
            _ => (),
        }
        self.dialog = Some(d);
        None
    }
}
#[derive(Default)]
pub struct Transfers {
    pub paused: bool,
    pub selected: usize,
    pub background: bool,
    pub queue: std::collections::VecDeque<(JobSpec, JobVfs)>,
    pub deferred: Option<JobEvent>,
    pub transferable: bool,
}
impl AppState {
    pub(super) fn show_transfers(&mut self) {
        if self.transfers.deferred.is_some() {
            return;
        }
        if self.job.is_some() {
            self.transfers.background = false;
            self.dialog = Some(Dialog::Progress);
        } else {
            self.message(crate::i18n::pick("진행 중인 전송 없음", "No active transfers").into())
        }
    }
    pub(super) fn receive_transfer(&mut self, event: JobEvent) -> Vec<Effect> {
        if self.transfers.background
            && (self.dialog.is_some() || self.viewer.is_some() || self.peek.is_some())
            && matches!(
                event,
                JobEvent::AskError { .. }
                    | JobEvent::AskConflict { .. }
                    | JobEvent::Done { .. }
                    | JobEvent::Cancelled { .. }
            )
        {
            self.transfers.deferred = Some(event);
            return vec![];
        }
        if matches!(
            event,
            JobEvent::AskError { .. } | JobEvent::AskConflict { .. }
        ) {
            self.transfers.background = false;
        }
        let finished = matches!(event, JobEvent::Done { .. } | JobEvent::Cancelled { .. });
        if matches!(event, JobEvent::Cancelled { .. }) {
            self.transfers.queue.clear()
        }
        let mut effects = self.job_event(event);
        if finished {
            self.transfers.background = false;
            if self.dialog.is_none() {
                effects.extend(self.next_transfer())
            }
        }
        effects
    }
    pub(super) fn next_transfer(&mut self) -> Option<Effect> {
        if self.job.is_some() {
            return None;
        }
        let (spec, jv) = self.transfers.queue.pop_front()?;
        let effect = self.begin_job(spec, jv)?;
        self.transfers.background = true;
        self.dialog = None;
        Some(effect)
    }
}
