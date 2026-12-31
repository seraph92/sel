use crate::fs::entry::Entry;
pub enum AppEvent {
    Find {
        id: u64,
        event: crate::search::FindEvent,
    },
    Resolved {
        panel: usize,
        generation: u64,
        path: std::path::PathBuf,
    },
    CmdOutput {
        id: u64,
        chunk: Vec<u8>,
    },
    CmdError {
        id: u64,
        message: String,
    },
    CmdExited {
        id: u64,
        status: Option<i32>,
        signal: Option<i32>,
        /// 셸은 끝났지만 백그라운드 프로세스가 출력 파이프를 계속 잡고 있다.
        background: bool,
    },
    BgOutput {
        id: u64,
        chunk: Vec<u8>,
    },
    BgEnded {
        id: u64,
    },
    InteractiveDone {
        label: String,
        result: Result<String, String>,
    },
    Job(crate::ops::JobEvent),
    /// 원격 편집의 저장 직전 서버 상태 조회 결과. `None`이면 서버에 파일이 없다.
    EditChecked {
        result: Result<Option<(Option<std::time::SystemTime>, u64)>, String>,
    },
    Input(crossterm::event::Event),
    DirLoaded {
        panel: usize,
        r#gen: u64,
        result: Result<Vec<Entry>, String>,
    },
    /// 비로컬 목록의 안내 문구(`ListOut.note`).
    ListNote {
        panel: usize,
        r#gen: u64,
        note: String,
    },
    /// 압축 색인 진행(항목 수).
    OpenProgress {
        panel: usize,
        r#gen: u64,
        count: usize,
    },
    /// 압축 열기 결과. 성공이면 (VFS, 시작 경로).
    Opened {
        panel: usize,
        r#gen: u64,
        result: Result<(crate::vfs::VfsRef, std::path::PathBuf), String>,
        note: Option<String>,
    },
    /// 원격 연결이 끊겼다.
    ConnLost {
        id: crate::vfs::VfsId,
        reason: String,
    },
    /// 서브셸 방문이 끝났다(복귀·종료·거절·시작 실패).
    SubshellDone {
        message: Option<String>,
        error: Option<String>,
        /// 셸의 현재 디렉터리(활성 로컬 패널을 옮길 후보).
        sync: Option<std::path::PathBuf>,
    },
    /// 서브셸 화면 복제본(오버레이 열기·갱신). `None`이면 서브셸이 실행 중이 아니다.
    ShellScreen {
        snapshot: Option<Box<crate::vt::Snapshot>>,
        /// 사용자가 방금 열기를 요청했다(`false`는 주기 갱신).
        open: bool,
    },
    /// SSH 대화형 인증 질문(암호·패스프레이즈·호스트 키 확인).
    AskPass(crate::sftp::askpass::AskReq),
    /// 백그라운드 최신 버전 확인 결과(현재보다 새 버전 태그).
    UpdateAvailable(String),
    /// 패널 디렉터리 용량 계산 결과.
    DirSize {
        panel: usize,
        r#gen: u64,
        name: std::ffi::OsString,
        bytes: u64,
    },
    Tick,
}
