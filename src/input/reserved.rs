//! 클라이언트 OS별 "호스트가 가로챌 가능성이 높은 키" 추정 표.
//! 설계자의 지식 기반 추정이며 실제 도달 여부는 `sel --keytest --check <프로파일>`로 확인한다.
//! `remote-win`·`remote-mac` 프로파일은 해당 표의 키를 쓰지 않는다(tests/remote_sets.rs 가 강제).
use super::chord::KeyChord;
/// (키 문자열, 피하는 이유)
pub type Entry = (&'static str, &'static str);
/// Windows 클라이언트(OS + Chrome 계열 + antigravity/VS Code 계열). Ctrl+문자는 전부 예약으로 본다.
pub const WINDOWS: &[Entry] = &[
    ("ctrl+a", "전체 선택(브라우저·IDE)"),
    ("ctrl+b", "사이드바 토글(IDE)·북마크 표시줄"),
    ("ctrl+c", "복사·인터럽트"),
    ("ctrl+d", "북마크(Chrome)·다음 일치 선택(IDE)"),
    ("ctrl+e", "주소창 검색(Chrome)·빠른 열기(IDE)"),
    ("ctrl+f", "찾기(브라우저·IDE)"),
    ("ctrl+g", "줄 이동(IDE)·다음 찾기(Chrome)"),
    ("ctrl+h", "방문 기록(Chrome)·바꾸기(IDE)"),
    ("ctrl+i", "채팅·제안(IDE)"),
    ("ctrl+j", "다운로드(Chrome)·패널 토글(IDE)"),
    (
        "ctrl+k",
        "antigravity 대화 검색(사용자 확인)·IDE chord 접두",
    ),
    ("ctrl+l", "주소창 선택(Chrome)·채팅(IDE)"),
    ("ctrl+m", "Enter 와 같은 바이트"),
    ("ctrl+n", "새 창(브라우저·IDE)"),
    ("ctrl+o", "열기(브라우저·IDE)"),
    ("ctrl+p", "빠른 열기(IDE)·인쇄(Chrome)"),
    ("ctrl+q", "종료(일부 브라우저)"),
    ("ctrl+r", "새로고침(Chrome)"),
    ("ctrl+s", "저장(브라우저·IDE)"),
    ("ctrl+t", "새 탭(Chrome)"),
    ("ctrl+u", "소스 보기(Chrome)"),
    ("ctrl+v", "붙여넣기"),
    ("ctrl+w", "탭 닫기(Chrome)·편집기 닫기(IDE)"),
    ("ctrl+x", "잘라내기"),
    ("ctrl+y", "다시 실행"),
    ("ctrl+z", "실행 취소"),
    ("ctrl+tab", "탭 전환(Chrome·IDE)"),
    ("ctrl+pageup", "탭 전환(Chrome·IDE)"),
    ("ctrl+pagedown", "탭 전환(Chrome·IDE)"),
    ("ctrl+`", "터미널 토글(IDE)"),
    ("ctrl+1", "탭·편집기 그룹 선택"),
    ("ctrl+2", "탭·편집기 그룹 선택"),
    ("ctrl+3", "탭·편집기 그룹 선택"),
    (
        "ctrl+4",
        "탭·편집기 그룹 선택(터미널은 Ctrl+\\ 와 같은 바이트)",
    ),
    (
        "ctrl+5",
        "탭·편집기 그룹 선택(터미널은 Ctrl+] 와 같은 바이트)",
    ),
    ("ctrl+6", "탭·편집기 그룹 선택"),
    ("ctrl+7", "탭·편집기 그룹 선택"),
    ("ctrl+8", "탭·편집기 그룹 선택"),
    ("ctrl+9", "탭·편집기 그룹 선택"),
    ("ctrl+f4", "탭 닫기"),
    ("f1", "도움말(Chrome)·명령 팔레트(IDE)"),
    ("f5", "새로고침·디버그 시작"),
    ("f6", "주소창·패널 포커스 이동"),
    ("f7", "캐럿 브라우징(Chrome)"),
    ("f9", "중단점(IDE)"),
    ("f10", "메뉴 막대 포커스(Windows)·디버그"),
    ("f11", "전체 화면"),
    ("f12", "개발자 도구"),
];
/// Windows 에서 접두로 전부 예약되는 계열.
pub const WINDOWS_PREFIXES: &[Entry] = &[
    ("alt+", "메뉴 막대 포커스·창 전환·브라우저/IDE Alt 조합"),
    (
        "ctrl+shift+",
        "브라우저·IDE 단축키(Ctrl+Shift+P/N/T/W/Esc 등)",
    ),
];
/// macOS 클라이언트. Cmd 는 터미널로 전달되지 않으므로 표에 없다. F 키는 Fn 이 필요해 쓰지 않는다.
pub const MAC: &[Entry] = &[
    ("ctrl+k", "antigravity 대화 검색(사용자 확인)"),
    ("ctrl+g", "줄 이동(IDE)"),
    ("ctrl+p", "빠른 열기(IDE)"),
    ("ctrl+ ", "입력 소스 전환(macOS)"),
    ("ctrl+tab", "탭 전환(브라우저·IDE)"),
    ("ctrl+`", "터미널 토글(IDE)"),
    ("ctrl+-", "뒤로 이동(IDE)"),
    ("ctrl+left", "Mission Control·Spaces 이동"),
    ("ctrl+right", "Mission Control·Spaces 이동"),
    ("ctrl+up", "Mission Control"),
    ("ctrl+down", "앱 Exposé"),
    ("f1", "Fn 필요(기본은 미디어 키)"),
    ("f2", "Fn 필요(기본은 미디어 키)"),
    ("f3", "Fn 필요(기본은 미디어 키)"),
    ("f4", "Fn 필요(기본은 미디어 키)"),
    ("f5", "Fn 필요(기본은 미디어 키)"),
    ("f6", "Fn 필요(기본은 미디어 키)"),
    ("f7", "Fn 필요(기본은 미디어 키)"),
    ("f8", "Fn 필요(기본은 미디어 키)"),
    ("f9", "Fn 필요(기본은 미디어 키)"),
    ("f10", "Fn 필요(기본은 미디어 키)"),
    ("f11", "Fn 필요·바탕화면 보기"),
    ("f12", "Fn 필요(기본은 미디어 키)"),
];
pub const MAC_PREFIXES: &[Entry] = &[
    ("alt+", "Option 문자 입력과 충돌"),
    ("ctrl+shift+", "시스템·IDE 단축키"),
    ("ctrl+f", "Ctrl+F1~F8 키보드 탐색"),
];
/// 프로파일 대상 환경.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Client {
    Windows,
    Mac,
}
/// 해당 클라이언트에서 키가 예약(추정)이면 그 이유를 돌려준다.
pub fn reason(client: Client, chord: KeyChord) -> Option<&'static str> {
    let (exact, prefixes) = match client {
        Client::Windows => (WINDOWS, WINDOWS_PREFIXES),
        Client::Mac => (MAC, MAC_PREFIXES),
    };
    let name = chord.to_string();
    exact
        .iter()
        .find(|(k, _)| *k == name)
        .or_else(|| {
            prefixes
                .iter()
                // 접두 "ctrl+f" 는 ctrl+f1~f8 만 해당한다(ctrl+f 자체는 아님).
                .find(|(p, _)| {
                    name.starts_with(p)
                        && (*p != "ctrl+f"
                            || name.len() > 6 && name[6..].bytes().all(|b| b.is_ascii_digit()))
                })
        })
        .map(|(_, why)| *why)
}
