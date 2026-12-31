macro_rules! actions {
    ($($action:ident => $label:literal, $en:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Action { $($action),* }

        impl Action {
            pub const ALL: &'static [Self] = &[$(Self::$action),*];

            pub fn label(self) -> &'static str {
                match self { $(Self::$action => crate::i18n::pick($label,$en)),* }
            }
        }
    }
}

actions! {
    CursorUp => "위로", "Up",
    CursorDown => "아래로", "Down",
    PageUp => "이전 페이지", "Page up",
    PageDown => "다음 페이지", "Page down",
    CursorHome => "처음으로", "First",
    CursorEnd => "끝으로", "Last",
    Enter => "진입 또는 실행", "Open or run",
    GoParent => "상위 디렉터리", "Parent directory",
    SwitchPanel => "패널 전환", "Switch panel",
    SwapPanels => "패널 교환", "Swap panels",
    MirrorPanel => "반대 패널 경로 맞춤", "Match other panel",
    ToggleMark => "선택 전환", "Toggle selection",
    MarkAll => "전체 선택", "Select all",
    UnmarkAll => "전체 해제", "Clear selection",
    InvertMarks => "선택 반전", "Invert selection",
    View => "보기", "View",
    Edit => "편집", "Edit",
    Copy => "복사", "Copy",
    Move => "이동", "Move",
    Rename => "이름 변경", "Rename",
    MkDir => "새폴더", "Mkdir",
    Delete => "삭제", "Delete",
    ToggleHidden => "숨김 파일 표시 전환", "Show hidden files",
    SortByName => "이름 정렬", "Sort by name",
    SortBySize => "크기 정렬", "Sort by size",
    SortByTime => "시간 정렬", "Sort by time",
    ReverseSort => "역순 정렬", "Reverse order",
    Refresh => "새로고침", "Refresh",
    ToggleOutput => "출력 전환", "Toggle output",
    OpenPalette => "팔레트", "Palette",
    Help => "도움말", "Help",
    Quit => "종료", "Quit",
    QuickFilter => "빠른 필터", "Quick filter",
    Find => "찾기", "Find",
    History => "명령 히스토리", "Command history",
    ReloadConfig => "설정 다시 읽기", "Reload config",
    Connect => "연결", "Connect",
    Disconnect => "연결 끊기", "Disconnect",
    OpenAsArchive => "압축 파일로 열기", "Open as archive",
    Subshell => "서브셸", "Subshell",
    ShellPeek => "서브셸 화면 보기", "View subshell",
    SwitchProfile => "키 프로파일 변경", "Settings / Language",
    InsertName => "이름을 명령줄에 넣기", "Insert name to cmdline",
    QuickView => "미리보기", "Quick View",
    DirBack => "이전 디렉터리", "Back in directory history",
    DirForward => "다음 디렉터리", "Forward in directory history",
    Bookmarks => "로컬 즐겨찾기", "Local bookmarks",
    ViewLogs => "오류 로그", "View logs",
    NewTab => "새 탭", "New tab",
    CloseTab => "탭 닫기", "Close tab",
    NextTab => "다음 탭", "Next tab",
    PrevTab => "이전 탭", "Previous tab",
    BulkRename => "일괄 이름 변경", "Bulk rename",
    Transfers => "전송 대기열", "Transfers",
    CompareDirs => "폴더 비교 및 동기화", "Compare directories and sync",
    FileDiff => "파일 차이 보기", "File diff",
    GitStatus => "Git 브랜치 및 상태", "Git status",
    GitDiff => "Git 변경 내역", "Git diff",
    GitStaged => "Git 스테이징 차이", "Git staged diff",
    GitLog => "Git 커밋 이력", "Git log",
    DiskUsage => "디스크 사용량", "Disk usage",
    CycleLayout => "화면 배치 전환", "Cycle layout",
    SizeUnit => "크기 단위 전환", "Size units",
    DuplicateTab => "탭 복제", "Duplicate tab",
    ReopenTab => "닫은 탭 복원", "Reopen closed tab",
    CompletePath => "경로 자동완성", "Complete path",
    EditKeys => "단축키 설정", "Edit key bindings",
    Trash => "휴지통으로 이동", "Move to trash",
    RestoreTrash => "휴지통 복원", "Restore from trash",
    Checksum => "파일 체크섬", "SHA-256 checksum",
    CreateZip => "ZIP 압축 생성", "Create ZIP",
    CreateTar => "TAR 압축 생성", "Create TAR",
    RecentFiles => "최근 파일", "Recent files",
    CopyName => "파일명 복사", "Copy filename",
    CopyPath => "절대경로 복사", "Copy absolute path",
    CopyRelative => "상대경로 복사", "Copy relative path",
    Activity => "작업 이력", "Operation history",
    ErrorSearch => "오류 검색 및 재연결", "Search errors and reconnect",
    GitStage => "Git 스테이징", "Git stage",
    GitUnstage => "Git 스테이징 해제", "Git unstage",
    GitPanel => "Git 패널 표시", "Git panel badges",
    DirSize => "폴더 크기 계산", "Calculate folder size",
    AllDirSizes => "전체 폴더 크기 계산", "Calculate all folder sizes",
    LaunchLsm => "LSM 실행/설치", "Run/Install LSM",
    LaunchRdb => "RDBClient 실행/설치", "Run/Install RDBClient",
    LaunchDcm => "DCM 실행/설치", "Run/Install DCM",
}

impl Action {
    pub fn name(self) -> String {
        let mut name = String::new();
        for c in format!("{self:?}").chars() {
            if c.is_ascii_uppercase() && !name.is_empty() {
                name.push('_')
            }
            name.push(c.to_ascii_lowercase());
        }
        name
    }
    pub fn named(value: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|a| a.name() == value)
    }
    /// 팔레트 2단계 빠른 실행(`Esc+m` → 그룹 키 → 명령 키) 그룹 정의.
    pub fn palette_groups() -> &'static [PaletteGroup] {
        PALETTE_GROUPS
    }
}

/// 팔레트 2단계 빠른 실행 메뉴 그룹.
pub struct PaletteGroup {
    pub key: char,
    ko: &'static str,
    en: &'static str,
    pub items: &'static [(char, Action)],
}

impl PaletteGroup {
    pub const ALL: &'static [Self] = PALETTE_GROUPS;

    pub fn label(&self) -> &'static str {
        crate::i18n::pick(self.ko, self.en)
    }

    pub fn find(c: char) -> Option<&'static Self> {
        let lower = c.to_ascii_lowercase();
        Self::ALL.iter().find(|g| g.key == lower)
    }

    pub fn action(&self, c: char) -> Option<Action> {
        let lower = c.to_ascii_lowercase();
        self.items
            .iter()
            .find(|(k, _)| *k == lower)
            .map(|(_, a)| *a)
    }
}

const PALETTE_GROUPS: &[PaletteGroup] = {
    use Action::*;
    &[
        PaletteGroup {
            key: 'n',
            ko: "이동 · 탐색",
            en: "Navigate",
            items: &[
                ('u', CursorUp),
                ('d', CursorDown),
                ('p', PageUp),
                ('n', PageDown),
                ('h', CursorHome),
                ('e', CursorEnd),
                ('o', Enter),
                ('b', GoParent),
                ('w', SwitchPanel),
                ('x', SwapPanels),
                ('m', MirrorPanel),
                ('l', DirBack),
                ('r', DirForward),
            ],
        },
        PaletteGroup {
            key: 's',
            ko: "선택 · 검색",
            en: "Select / Search",
            items: &[
                ('t', ToggleMark),
                ('a', MarkAll),
                ('u', UnmarkAll),
                ('i', InvertMarks),
                ('q', QuickFilter),
                ('f', Find),
                ('c', CompletePath),
                ('n', InsertName),
            ],
        },
        PaletteGroup {
            key: 'f',
            ko: "파일 작업",
            en: "File",
            items: &[
                ('v', View),
                ('e', Edit),
                ('c', Copy),
                ('m', Move),
                ('r', Rename),
                ('b', BulkRename),
                ('n', MkDir),
                ('d', Delete),
                ('t', Trash),
                ('u', RestoreTrash),
                ('z', CreateZip),
                ('a', CreateTar),
                ('o', OpenAsArchive),
                ('k', Checksum),
            ],
        },
        PaletteGroup {
            key: 'y',
            ko: "복사 · 경로",
            en: "Copy / Path",
            items: &[
                ('n', CopyName),
                ('p', CopyPath),
                ('r', CopyRelative),
                ('i', InsertName),
            ],
        },
        PaletteGroup {
            key: 'v',
            ko: "보기 · 정렬",
            en: "View / Sort",
            items: &[
                ('h', ToggleHidden),
                ('q', QuickView),
                ('l', CycleLayout),
                ('u', SizeUnit),
                ('n', SortByName),
                ('s', SortBySize),
                ('t', SortByTime),
                ('r', ReverseSort),
                ('f', Refresh),
                ('d', DirSize),
                ('a', AllDirSizes),
                ('p', GitPanel),
            ],
        },
        PaletteGroup {
            key: 't',
            ko: "탭 · 북마크",
            en: "Tabs / Places",
            items: &[
                ('n', NewTab),
                ('c', CloseTab),
                ('j', NextTab),
                ('k', PrevTab),
                ('d', DuplicateTab),
                ('r', ReopenTab),
                ('b', Bookmarks),
                ('f', RecentFiles),
            ],
        },
        PaletteGroup {
            key: 'g',
            ko: "Git · 비교",
            en: "Git / Diff",
            items: &[
                ('s', GitStatus),
                ('d', GitDiff),
                ('t', GitStaged),
                ('l', GitLog),
                ('a', GitStage),
                ('u', GitUnstage),
                ('p', GitPanel),
                ('c', CompareDirs),
                ('f', FileDiff),
            ],
        },
        PaletteGroup {
            key: 'r',
            ko: "원격 · 도구",
            en: "Remote / Tools",
            items: &[
                ('c', Connect),
                ('d', Disconnect),
                ('t', Transfers),
                ('u', DiskUsage),
                ('h', History),
                ('a', Activity),
                ('e', ErrorSearch),
                ('v', ViewLogs),
                ('l', LaunchLsm),
                ('b', LaunchRdb),
                ('m', LaunchDcm),
            ],
        },
        PaletteGroup {
            key: 'o',
            ko: "셸 · 시스템",
            en: "Shell / System",
            items: &[
                ('s', Subshell),
                ('p', ShellPeek),
                ('o', ToggleOutput),
                ('m', OpenPalette),
                ('h', Help),
                ('c', SwitchProfile),
                ('k', EditKeys),
                ('r', ReloadConfig),
                ('q', Quit),
            ],
        },
    ]
};
