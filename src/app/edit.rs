//! 원격 파일 편집(F4): 내려받기 → 편집기 → 변경 검사 → 저장 확인 → 충돌 확인 → 업로드 → 임시 삭제.
use super::jobs::{Decision, EditStep};
use super::*;
use crate::ops;
use crate::ops::{JobKind, JobVfs};
use std::{hash::Hasher, io::Read, time::SystemTime};
/// 임시 파일의 변경 검사 값(mtime, 크기, 내용 해시 중 하나라도 다르면 변경).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Snapshot {
    modified: Option<SystemTime>,
    size: u64,
    hash: u64,
}
impl Snapshot {
    fn of(path: &std::path::Path) -> std::io::Result<Self> {
        let meta = std::fs::metadata(path)?;
        let mut file = std::fs::File::open(path)?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let mut buf = vec![0; 1 << 16];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.write(&buf[..n]);
        }
        Ok(Self {
            modified: meta.modified().ok(),
            size: meta.len(),
            hash: hasher.finish(),
        })
    }
}
/// 서버 쪽 상태(mtime, 크기). `None`이면 파일이 없다.
pub type Remote = Option<(Option<SystemTime>, u64)>;
/// 진행 중인 원격 편집 한 건.
pub struct EditSession {
    dir: StageDir,
    /// 편집기에 넘기는 임시 파일.
    pub file: PathBuf,
    vfs: VfsRef,
    remote: PathBuf,
    name: String,
    /// 내려받을 때 확인한 서버 쪽 상태.
    base: Remote,
    snap: Option<Snapshot>,
    step: EditStep,
}
impl EditSession {
    pub fn remote_path(&self) -> &std::path::Path {
        &self.remote
    }
    /// 임시 파일을 지우지 않고 남기고 그 경로를 돌려준다.
    fn keep(self) -> PathBuf {
        let name = self.file.file_name().map(PathBuf::from).unwrap_or_default();
        self.dir.keep().join(name)
    }
}
impl AppState {
    /// F4: 원격 파일을 임시 디렉터리로 내려받는 작업을 시작한다.
    pub(super) fn begin_edit(&mut self) -> Option<Effect> {
        if self.job.is_some() || self.edit.is_some() {
            self.message(crate::i18n::pick("작업이 진행 중입니다", "Operation in progress").into());
            return None;
        }
        let p = &self.panels[self.active];
        let e = p.get_entry(p.cursor)?;
        if e.directory() {
            return None;
        }
        let max = self.config.remote.edit_max_bytes;
        if e.size > max {
            self.message(crate::localized!(
                format,
                "파일이 너무 커서 편집할 수 없습니다(상한 {}, [remote] edit_max_bytes)",
                "File too large to edit (limit {}, [remote] edit_max_bytes)",
                crate::archive::human(max)
            ));
            return None;
        }
        if !ops::valid_name(&e.name) || e.name.to_str().is_none() {
            self.message(
                crate::i18n::pick(
                    "이 이름의 파일은 편집용으로 꺼낼 수 없습니다",
                    "Cannot extract this filename for editing",
                )
                .into(),
            );
            return None;
        }
        let name = e.name.to_string_lossy().into_owned();
        let remote = p.cwd.join(&e.name);
        let vfs = p.vfs.clone();
        let dir = match StageDir::create() {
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
        let file = dir.path().join(&name);
        let spec = JobSpec {
            kind: JobKind::Edit(max),
            sources: vec![remote.clone()],
            dest: Some(file.clone()),
        };
        let jv = JobVfs {
            src: vfs.clone(),
            dst: VfsRef::local(),
        };
        self.edit = Some(EditSession {
            dir,
            file,
            vfs,
            remote,
            name,
            base: None,
            snap: None,
            step: EditStep::Fetch,
        });
        let effect = self.start_job(spec, jv, None);
        if let Some(j) = &mut self.job {
            j.edit = EditStep::Fetch
        }
        effect
    }
    pub(super) fn edit_fetched(&mut self, modified: Option<SystemTime>, size: u64) {
        if let Some(e) = &mut self.edit {
            e.base = Some((modified, size))
        }
    }
    /// 내려받기 작업이 끝났다. 성공하면 편집기를 연다.
    pub(super) fn edit_fetch_done(&mut self, ok: bool) -> Vec<Effect> {
        if !ok {
            self.edit = None;
            return vec![];
        }
        let Some(e) = &mut self.edit else {
            return vec![];
        };
        match Snapshot::of(&e.file) {
            Ok(snap) => {
                e.snap = Some(snap);
                e.step = EditStep::Editing;
                vec![Effect::OpenEditor(e.file.clone())]
            }
            Err(err) => {
                self.edit = None;
                self.message(crate::localized!(
                    format,
                    "임시 파일을 읽을 수 없습니다: {}",
                    "Cannot read temporary file: {}",
                    crate::error::describe(&err)
                ));
                vec![]
            }
        }
    }
    /// 편집기가 끝났다. `label`이 이 편집의 것이 아니면 무시한다.
    pub(super) fn edit_editor_done(&mut self, label: &str, ok: bool) {
        let Some(e) = &mut self.edit else { return };
        if e.step != EditStep::Editing
            || label != crate::localized!(format, "편집 {}", "Edit {}", e.file.display())
        {
            return;
        }
        if !ok {
            // 편집기를 실행하지 못했다(오류 메시지는 이미 표시했다). 아무것도 바뀌지 않았다.
            self.edit = None;
            return;
        }
        let now = Snapshot::of(&e.file);
        let changed = match (&now, &e.snap) {
            (Ok(now), Some(before)) => now != before,
            _ => true,
        };
        if !changed {
            let name = e.name.clone();
            self.edit = None;
            self.message(crate::localized!(
                format,
                "'{name}'이(가) 변경되지 않았습니다",
                "'{name}' is unchanged"
            ));
            return;
        }
        e.step = EditStep::Asking;
        let lines = vec![
            crate::localized!(
                format,
                "원격 파일 '{}'이(가) 수정되었습니다.",
                "Remote file '{}' was edited.",
                e.name
            ),
            crate::i18n::pick("서버에 저장하시겠습니까?", "Save to the server?").into(),
        ];
        self.dialog = Some(Dialog::Confirm {
            lines,
            yes: true,
            decision: Decision::EditSave,
        });
    }
    /// 저장 확인 대화상자의 답. 저장이면 서버 상태를 확인하는 효과를 낸다.
    pub(super) fn edit_answer_save(&mut self, save: bool) -> Option<Effect> {
        let e = self.edit.as_mut()?;
        if !save {
            let name = e.name.clone();
            self.edit = None;
            self.message(crate::localized!(
                format,
                "'{name}'의 변경을 버렸습니다(서버는 그대로)",
                "Discarded changes to '{name}'. Server unchanged."
            ));
            return None;
        }
        e.step = EditStep::Checking;
        let effect = Effect::EditCheck {
            vfs: e.vfs.clone(),
            path: e.remote.clone(),
        };
        self.message(
            crate::i18n::pick(
                "서버의 파일 상태를 확인하는 중입니다",
                "Checking the file on the server",
            )
            .into(),
        );
        Some(effect)
    }
    /// 서버 상태 확인 결과.
    pub(super) fn edit_checked(&mut self, result: Result<Remote, String>) -> Option<Effect> {
        let e = self.edit.as_mut()?;
        if e.step != EditStep::Checking {
            return None;
        }
        match result {
            Err(msg) => {
                self.edit_failed(&msg);
                None
            }
            Ok(now) if now != e.base => {
                e.step = EditStep::Overwrite;
                self.dialog = Some(Dialog::Confirm {
                    lines: vec![
                        crate::i18n::pick(
                            "서버의 파일이 편집 중에 변경되었습니다.",
                            "The server file changed while you were editing.",
                        )
                        .into(),
                        crate::i18n::pick("덮어쓰시겠습니까?", "Overwrite it?").into(),
                    ],
                    yes: false,
                    decision: Decision::EditOverwrite,
                });
                None
            }
            Ok(_) => self.edit_upload(),
        }
    }
    /// 덮어쓰기 확인의 답. 아니오면 편집 내용을 보존한다.
    pub(super) fn edit_answer_overwrite(&mut self, yes: bool) -> Option<Effect> {
        if yes {
            return self.edit_upload();
        }
        self.edit_failed(crate::i18n::pick("저장하지 않았습니다", "Not saved"));
        None
    }
    fn edit_upload(&mut self) -> Option<Effect> {
        let e = self.edit.as_mut()?;
        e.step = EditStep::Save;
        let spec = JobSpec {
            kind: JobKind::Save,
            sources: vec![e.file.clone()],
            dest: Some(e.remote.clone()),
        };
        let jv = JobVfs {
            src: VfsRef::local(),
            dst: e.vfs.clone(),
        };
        let effect = self.start_job(spec, jv, None);
        if let Some(j) = &mut self.job {
            j.edit = EditStep::Save
        }
        effect
    }
    /// 저장하지 못했다. 임시 파일을 남기고 그 경로를 오류 대화상자로 알린다.
    pub(super) fn edit_failed(&mut self, reason: &str) {
        let Some(e) = self.edit.take() else { return };
        let path = e.keep();
        self.dialog = Some(Dialog::Error {
            lines: vec![
                reason.to_owned(),
                crate::i18n::pick(
                    "편집한 내용은 다음 파일에 보존했습니다(직접 복구하세요).",
                    "Recover your edits from the following file:",
                )
                .into(),
                path.display().to_string(),
            ],
            selected: 0,
            waiting: false,
        });
        self.message(crate::localized!(
            format,
            "편집 내용 보존: {}",
            "Edits preserved in {}",
            path.display()
        ));
    }
    /// 저장 작업이 끝났다.
    pub(super) fn edit_save_done(&mut self, ok: bool, reason: Option<String>) {
        if ok {
            self.edit = None;
            self.message(crate::i18n::pick("원격 파일을 저장했습니다", "Saved remote file").into());
        } else {
            self.edit_failed(&reason.unwrap_or_else(|| {
                crate::i18n::pick("저장하지 못했습니다", "Could not save").into()
            }))
        }
    }
}
