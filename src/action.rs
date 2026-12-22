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
}
